//! The deterministic hard filter. It never consults the LLM and nothing can override it.

use super::Candidate;
use super::candidate::{language_code, language_name};
use crate::prefs::VideoPrefs;
use crate::release::title_matches;
use crate::request::{Overrides, Request, RequestKind};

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
    if let Some(source) = c.parsed.source.map(|s| s.as_str())
        && prefs
            .sources
            .block
            .iter()
            .any(|b| b.eq_ignore_ascii_case(source))
    {
        out.push(format!("blocked source {source}"));
    }
    size_reasons(c, request, prefs, &mut out);
    if prefs.language.require
        && let Some(reason) = missing_audio(c, prefs)
    {
        out.push(reason);
    }
    if !title_matches(&c.row.name, &request.title, request.year) {
        out.push("title mismatch".to_owned());
    }
    out.extend(tv_reason(c, request));
    if excluded_by_request(c, &request.overrides) {
        out.push("excluded by request".to_owned());
    }
    out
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

/// Does the user's own wording (`not 4k`, `under 10gb`) rule `c` out? A row whose resolution
/// is unknown is never excluded by a resolution limit. 480 stands for SD: every known
/// resolution below 720.
fn excluded_by_request(c: &Candidate, o: &Overrides) -> bool {
    if let Some(height) = c.resolution {
        let named = |limit: u16| {
            if limit <= 480 {
                height < 720
            } else {
                height == limit
            }
        };
        if o.exclude_resolutions.iter().any(|&limit| named(limit)) {
            return true;
        }
        let above_cap = |cap: u16| {
            if cap <= 480 {
                height >= 720
            } else {
                height > cap
            }
        };
        if o.max_resolution.is_some_and(above_cap) {
            return true;
        }
    }
    o.max_size_gb.is_some_and(|max| c.size_gib > max)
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
