//! Additive scoring, driven entirely by the prefs file. Every component is a whole number
//! of points, rounded before it is summed, so the breakdown adds up to the score exactly.

use super::Candidate;
use super::candidate::codec_from_tag;
use super::filter::wanted_languages;
use crate::prefs::{CodecTier, VideoPrefs};

/// One line of a candidate's breakdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScorePart {
    pub component: String,
    pub points: i32,
    pub detail: String,
}

fn part(component: &str, points: i32, detail: impl Into<String>) -> ScorePart {
    ScorePart {
        component: component.to_owned(),
        points,
        detail: detail.into(),
    }
}

/// The breakdown for `c`; the score is the sum of the points. Resolution, source and codec
/// always appear (earning nothing when the value is missing or unlisted); the others appear
/// when they apply.
pub fn score(c: &Candidate, prefs: &VideoPrefs) -> Vec<ScorePart> {
    let mut parts = vec![resolution(c, prefs), source(c, prefs), codec(c, prefs)];
    parts.extend(size(c, prefs));
    parts.extend(hdr(c, prefs));
    parts.extend(atmos(c, prefs));
    parts.extend(dual_audio(c, prefs));
    for (tag, bonus) in [
        ("proper", prefs.releases.proper_bonus),
        ("repack", prefs.releases.repack_bonus),
    ] {
        if c.parsed.edition.iter().any(|e| e == tag) {
            parts.push(part(tag, bonus, tag.to_uppercase()));
        }
    }
    parts
}

/// Points for place `position` in a list of `len`: the first earns the whole weight, the
/// last earns `weight / len`, and a value that is not listed earns nothing.
fn ladder(weight: i32, position: Option<usize>, len: usize) -> i32 {
    match position {
        Some(i) => (f64::from(weight) * (len - i) as f64 / len as f64).round() as i32,
        None => 0,
    }
}

fn index_of(list: &[String], value: &str) -> Option<usize> {
    list.iter().position(|v| v.eq_ignore_ascii_case(value))
}

fn resolution(c: &Candidate, prefs: &VideoPrefs) -> ScorePart {
    let list = &prefs.quality.resolutions;
    let Some(res) = c.resolution else {
        return part("resolution", 0, "unknown");
    };
    let label = format!("{res}p");
    let pos = index_of(list, &label);
    let detail = if pos.is_some() {
        label
    } else {
        format!("{label}, not listed")
    };
    part(
        "resolution",
        ladder(prefs.weights.resolution, pos, list.len()),
        detail,
    )
}

fn source(c: &Candidate, prefs: &VideoPrefs) -> ScorePart {
    let list = &prefs.sources.ladder;
    let Some(source) = c.parsed.source.map(|s| s.as_str()) else {
        return part("source", 0, "none");
    };
    let pos = index_of(list, source);
    let detail = if pos.is_some() {
        source.to_owned()
    } else {
        format!("{source}, not listed")
    };
    part(
        "source",
        ladder(prefs.weights.source, pos, list.len()),
        detail,
    )
}

fn codec(c: &Candidate, prefs: &VideoPrefs) -> ScorePart {
    let tiers = &prefs.quality.codecs;
    let Some(codec) = c.codec else {
        return part("codec", 0, "none");
    };
    let pos = tiers.iter().position(|tier| match tier {
        CodecTier::One(name) => codec_from_tag(name) == Some(codec),
        CodecTier::Group(names) => names.iter().any(|n| codec_from_tag(n) == Some(codec)),
    });
    let name = codec.as_str();
    let detail = if pos.is_some() {
        name.to_owned()
    } else {
        format!("{name}, not listed")
    };
    part(
        "codec",
        ladder(prefs.weights.codec, pos, tiers.len()),
        detail,
    )
}

/// How well the size fits the sweet spot for the release's source tier: the whole weight
/// inside the band, shrinking in proportion to how far outside it the GiB per hour lies.
fn size(c: &Candidate, prefs: &VideoPrefs) -> Option<ScorePart> {
    let tier = c.parsed.source?.as_str();
    let band = prefs.size_bands.get(tier)?;
    let hours = c.runtime_secs.filter(|&s| s > 0)? as f64 / 3600.0;
    let per_hour = c.size_gib / hours;
    let fit = if per_hour < band.min_gb_per_hour {
        per_hour / band.min_gb_per_hour
    } else if per_hour > band.max_gb_per_hour {
        band.max_gb_per_hour / per_hour
    } else {
        1.0
    };
    let points = (f64::from(prefs.weights.size) * fit).round() as i32;
    Some(part(
        "size",
        points,
        format!(
            "{per_hour:.1} GiB/h, {tier} band {}-{}",
            band.min_gb_per_hour, band.max_gb_per_hour
        ),
    ))
}

/// The HDR policy: bonuses (capped in total by `weights.hdr`) for HDR10, HDR10+ and Dolby
/// Vision with a fallback layer, and a penalty, not capped, for DV with none.
fn hdr(c: &Candidate, prefs: &VideoPrefs) -> Vec<ScorePart> {
    let tags = &c.parsed.hdr;
    let has = |t: &str| tags.iter().any(|x| x == t);
    let hdr10_plus = has("hdr10+");
    let hdr10 = has("hdr10") || has("hdr");
    let dv = has("dv");
    let fallback = hdr10 || hdr10_plus || has("hybrid");

    let policy = &prefs.hdr;
    let mut labels = Vec::new();
    let mut bonus = 0;
    if hdr10 {
        labels.push("HDR10");
        bonus += policy.hdr10;
    }
    if hdr10_plus {
        labels.push("HDR10+");
        bonus += policy.hdr10_plus;
    }
    if dv && fallback {
        labels.push("DV with fallback");
        bonus += policy.dolby_vision_with_fallback;
    }
    let mut parts = Vec::new();
    if !labels.is_empty() {
        let capped = if bonus > 0 {
            bonus.min(prefs.weights.hdr)
        } else {
            bonus
        };
        parts.push(part("hdr", capped, labels.join(", ")));
    }
    if dv && !fallback {
        parts.push(part("hdr", policy.dolby_vision_only, "DV, no fallback"));
    }
    parts
}

/// The Atmos bonus, capped by `weights.audio`.
fn atmos(c: &Candidate, prefs: &VideoPrefs) -> Option<ScorePart> {
    c.parsed.audio.iter().any(|a| a == "atmos").then(|| {
        let bonus = prefs.hdr.atmos;
        let capped = if bonus > 0 {
            bonus.min(prefs.weights.audio)
        } else {
            bonus
        };
        part("audio", capped, "Atmos")
    })
}

/// The penalty when the wanted language is only a secondary track: the first `alangs`
/// entry is not wanted though another is, or, with no `alangs`, the name says MULTI, DUAL
/// or DL, or tags a wanted language together with another.
fn dual_audio(c: &Candidate, prefs: &VideoPrefs) -> Option<ScorePart> {
    let wanted = wanted_languages(prefs);
    let secondary = match &c.audio_langs {
        Some(langs) => {
            let first_wanted = langs.first().is_some_and(|l| wanted.contains(l));
            !first_wanted && langs.iter().any(|l| wanted.contains(l))
        }
        None => {
            let tags_wanted = c.name_langs.iter().any(|l| wanted.contains(l));
            let tags_other = c.name_langs.iter().any(|l| !wanted.contains(l));
            c.multi_tag || (tags_wanted && tags_other)
        }
    };
    secondary.then(|| {
        let penalty = i32::try_from(prefs.language.dual_audio_penalty).unwrap_or(i32::MAX);
        part("dual-audio", -penalty, "English is a secondary track")
    })
}
