//! The deterministic hard filter. It never consults the LLM and nothing can override it.

use super::Candidate;
use super::candidate::{language_code, language_name};
use crate::prefs::VideoPrefs;
use crate::release::title_matches;
use crate::request::{Request, RequestKind};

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
    out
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
