//! The deterministic hard filter. It never consults the LLM and nothing can override it.

use super::ScorePart;
use super::candidate::{language_code, language_name};
use super::{ArchiveSet, Candidate};
use crate::llm::jobs::Rescued;
use crate::prefs::VideoPrefs;
use crate::release::{Source, title_matches, title_year};
use crate::request::{Overrides, Request, RequestKind};

/// The reason a row is dropped when its name does not begin with the request's title.
pub(super) const TITLE_MISMATCH: &str = "title mismatch";

/// Every rule `c` fails for `request`, in a fixed order; empty means it passes. A reason
/// never depends on which check ran first, because every check runs.
pub fn reasons(c: &Candidate, request: &Request, prefs: &VideoPrefs) -> Vec<String> {
    let mut out = Vec::new();
    if c.row.passwd {
        out.push("password protected".to_owned());
    }
    if c.row.virus {
        out.push("virus".to_owned());
    }
    if c.parsed.is_sample
        || c.runtime_secs
            .is_some_and(|s| s < u64::from(prefs.limits.min_runtime_mins) * 60)
    {
        out.push("sample".to_owned());
    }
    if let Some(source) = c.parsed.source
        && source_blocked(source, prefs)
    {
        out.push(format!("blocked source {}", source.as_str()));
    }
    size_reasons(c, request, prefs, &mut out);
    if prefs.language.require
        && let Some(reason) = missing_audio(c, prefs)
    {
        out.push(reason);
    }
    // The year is not the filter's: a row labelled with another year ranks lower instead.
    let title_ok = match &c.archive {
        Some(set) => set_title_matches(set, &request.title, &[]),
        None => title_matches(&c.row.name, &request.title, None),
    };
    if !title_ok {
        out.push(TITLE_MISMATCH.to_owned());
    }
    out.extend(tv_reason(c, request));
    if excluded_by_request(c, &request.overrides) {
        out.push("excluded by request".to_owned());
    }
    out
}

/// The title with everything but letters and digits removed, lower-cased.
fn run_together(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The looser title check for a set: the run-together title, or any of the set's own
/// `aliases` (the words of the queries that found it), appears anywhere in the set's name, or
/// in the first volume's quoted file name (`transformers 2` is found in `bdr-transformers2`).
pub(super) fn set_title_matches(set: &ArchiveSet, title: &str, aliases: &[String]) -> bool {
    let quoted = set
        .volumes
        .first()
        .and_then(|v| super::archive::quoted_file(&v.subject));
    let texts: Vec<String> = [Some(set.name.as_str()), quoted]
        .into_iter()
        .flatten()
        .map(run_together)
        .collect();
    std::iter::once(title)
        .chain(aliases.iter().map(String::as_str))
        .map(run_together)
        .any(|want| !want.is_empty() && texts.iter().any(|text| text.contains(&want)))
}

/// `reasons`, plus `too short for the episode` for a row under half of `episode_runtime_mins`.
/// TVmaze's runtime is the slot length, which a release runs shorter than, so this is a floor
/// only: nothing is dropped for being long, and nothing without a runtime on either side.
pub fn reasons_with_runtime(
    c: &Candidate,
    request: &Request,
    prefs: &VideoPrefs,
    episode_runtime_mins: Option<u32>,
) -> Vec<String> {
    let mut out = reasons(c, request, prefs);
    if let (Some(secs), Some(mins)) = (c.runtime_secs, episode_runtime_mins)
        && secs.saturating_mul(2) < u64::from(mins) * 60
    {
        out.push("too short for the episode".to_owned());
    }
    out
}

/// How many points a row labelled with a year other than the one asked for loses: more than any
/// other component can earn, so such a row ranks below every row that is not.
pub(super) const YEAR_DIFFERS_PENALTY: i32 = 1000;

/// `year differs` when `request` has a year and `c`'s name labels another right after the
/// title. A name with no year label is neither marked down nor dropped.
pub(super) fn year_part(c: &Candidate, request: &Request) -> Option<ScorePart> {
    let wanted = request.year?;
    let found = title_year(c.name(), &request.title)??;
    (found != wanted).then(|| ScorePart {
        component: "year".to_owned(),
        points: -YEAR_DIFFERS_PENALTY,
        detail: "differs".to_owned(),
    })
}

/// `reasons`, plus `runtime mismatch` for a row whose runtime is more than 25% off
/// `movie_runtime_mins`. Nothing is dropped for it when either side is unknown.
pub fn reasons_for_movie(
    c: &Candidate,
    request: &Request,
    prefs: &VideoPrefs,
    movie_runtime_mins: Option<u32>,
) -> Vec<String> {
    let mut out = reasons(c, request, prefs);
    if let (Some(secs), Some(mins)) = (c.runtime_secs, movie_runtime_mins) {
        let expected = u64::from(mins) * 60;
        // More than a quarter off, either way.
        if secs.abs_diff(expected).saturating_mul(4) > expected {
            out.push("runtime mismatch".to_owned());
        }
    }
    out
}

/// Does the user's own wording (`not 4k`, `under 10gb`) rule `c` out? A row whose resolution
/// is unknown is never excluded by a resolution limit. 480 stands for SD: every known
/// resolution below 720.
fn excluded_by_request(c: &Candidate, o: &Overrides) -> bool {
    c.resolution
        .is_some_and(|height| resolution_excluded(height, o))
        || o.max_size_gb.is_some_and(|max| c.size_gib > max)
}

/// Does the request exclude, or cap out, a resolution of `height`?
fn resolution_excluded(height: u16, o: &Overrides) -> bool {
    let named = |limit: u16| {
        if limit <= 480 {
            height < 720
        } else {
            height == limit
        }
    };
    let above_cap = |cap: u16| {
        if cap <= 480 {
            height >= 720
        } else {
            height > cap
        }
    };
    o.exclude_resolutions.iter().any(|&limit| named(limit))
        || o.max_resolution.is_some_and(above_cap)
}

/// Do the prefs never accept `source`? The block list is compared without regard to case.
fn source_blocked(source: Source, prefs: &VideoPrefs) -> bool {
    prefs
        .sources
        .block
        .iter()
        .any(|b| b.eq_ignore_ascii_case(source.as_str()))
}

/// `rescued` without what the user's own limits rule out: a resolution the request excludes
/// or caps out, and a source the prefs block. The LLM may fill a field; it may not fill one
/// with a value the filters would have dropped a row for.
pub(super) fn allowed(rescued: &Rescued, request: &Request, prefs: &VideoPrefs) -> Rescued {
    let mut kept = rescued.clone();
    if kept
        .resolution
        .is_some_and(|height| resolution_excluded(height, &request.overrides))
    {
        kept.resolution = None;
    }
    if kept
        .source
        .is_some_and(|source| source_blocked(source, prefs))
    {
        kept.source = None;
    }
    kept
}

/// `too large` and `too small`, from the global limits with the media-kind overrides applied.
fn size_reasons(c: &Candidate, request: &Request, prefs: &VideoPrefs, out: &mut Vec<String>) {
    let (over_min, over_max) = match request.kind {
        RequestKind::Movie => (prefs.movies.min_size_gb, prefs.movies.max_size_gb),
        RequestKind::Episode | RequestKind::Season => (prefs.tv.min_size_gb, prefs.tv.max_size_gb),
    };
    let max = over_max.or(prefs.limits.max_size_gb);
    let min = over_min.or(prefs.limits.min_size_gb);
    if max.is_some_and(|m| c.size_gib > m) {
        out.push("too large".to_owned());
    }
    if min.is_some_and(|m| c.size_gib < m) {
        out.push("too small".to_owned());
    }
}

/// The wanted audio languages as ISO 639-2/B codes.
pub(super) fn wanted_languages(prefs: &VideoPrefs) -> Vec<String> {
    prefs
        .language
        .audio
        .iter()
        .map(|l| language_code(l))
        .collect()
}

/// `no English audio` when the release is known to lack every wanted language. `alangs`
/// decides when present; otherwise a dub tag with no `MULTI`, `DUAL` or `DL` and no tag for a wanted language does
/// (a dub plus `ENG` is secondary audio, which scoring penalises).
fn missing_audio(c: &Candidate, prefs: &VideoPrefs) -> Option<String> {
    let wanted = wanted_languages(prefs);
    if wanted.is_empty() {
        return None;
    }
    let lacks = match &c.audio_langs {
        Some(langs) => !langs.iter().any(|l| wanted.contains(l)),
        None => {
            let tags_wanted = c.name_langs.iter().any(|l| wanted.contains(l));
            let tags_dub = c.name_langs.iter().any(|l| !wanted.contains(l));
            !c.multi_tag && tags_dub && !tags_wanted
        }
    };
    lacks.then(|| {
        let names: Vec<&str> = wanted.iter().map(|w| language_name(w)).collect();
        format!("no {} audio", names.join(" or "))
    })
}

/// `wrong season`, `wrong episode` or `extras` for a TV request; extras never match.
fn tv_reason(c: &Candidate, request: &Request) -> Option<String> {
    let p = &c.parsed;
    match request.kind {
        RequestKind::Movie => None,
        _ if p.extras => Some("extras".to_owned()),
        RequestKind::Season => (p.season != request.season).then(|| "wrong season".to_owned()),
        RequestKind::Episode => {
            let hit = p.season == request.season
                && p.episodes.iter().any(|e| request.episodes.contains(e));
            (!hit).then(|| "wrong episode".to_owned())
        }
    }
}
