//! Override learning: a pattern in how the user keeps overriding Usenaut becomes a proposed
//! prefs edit. Deterministic, no LLM; the edit is TP-03's, fenced and validated like any other.

use std::collections::HashSet;

use toml_edit::{Array, Value};

use crate::error::Result;
use crate::history::{ChoiceRecord, History};
use crate::prefs::{CodecTier, VideoPrefs};
use crate::prefs_edit::EditOp;
use crate::rank::codec_from_tag;
use crate::release::parse;

/// Overrides read from history.
const WINDOW: usize = 50;
/// Agreeing overrides a pattern needs.
const THRESHOLD: usize = 3;
/// How many of the newest overrides on a dimension may not contradict a pattern.
const RECENT: usize = 3;

/// One override that agrees with a suggestion.
#[derive(Debug, Clone, PartialEq)]
pub struct Evidence {
    pub at: String,
    pub request: String,
    pub picked: String,
    pub top: String,
}

/// A proposed prefs change and why.
#[derive(Debug, Clone)] // EditOp has no PartialEq (toml_edit::Value)
pub struct Suggestion {
    pub key: String,
    pub summary: String,
    pub evidence: Vec<Evidence>,
    pub ops: Vec<EditOp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dimension {
    Resolution,
    Codec,
}

impl Dimension {
    fn name(self) -> &'static str {
        match self {
            Dimension::Resolution => "resolution",
            Dimension::Codec => "codec",
        }
    }
}

/// What one override says about one dimension: the value picked and the value it beat.
struct Seen {
    preferred: String,
    over: String,
}

/// A pattern that qualifies: `agreeing` holds indexes into the overrides, newest first.
struct Pattern {
    dimension: Dimension,
    preferred: String,
    over: String,
    agreeing: Vec<usize>,
}

fn value_of(dimension: Dimension, name: &str) -> Option<String> {
    let parsed = parse(name);
    match dimension {
        Dimension::Resolution => parsed.resolution.map(|h| format!("{h}p")),
        Dimension::Codec => parsed.codec.map(|c| c.as_str().to_owned()),
    }
}

/// The picked name and the top name of an override, when the pick is on the list shown.
fn names_of(choice: &ChoiceRecord) -> Option<(&str, &str)> {
    let picked = choice.shown.get(choice.picked_rank)?;
    Some((picked.name.as_str(), choice.top.name.as_str()))
}

fn seen_in(choice: &ChoiceRecord, dimension: Dimension) -> Option<Seen> {
    let (picked, top) = names_of(choice)?;
    let preferred = value_of(dimension, picked)?;
    let over = value_of(dimension, top)?;
    (preferred != over).then_some(Seen { preferred, over })
}

/// The patterns that qualify, newest first, resolution before codec on a tie.
fn patterns(overrides: &[ChoiceRecord]) -> Vec<Pattern> {
    let mut found: Vec<Pattern> = Vec::new();
    for dimension in [Dimension::Resolution, Dimension::Codec] {
        let seen: Vec<(usize, Seen)> = overrides
            .iter()
            .enumerate()
            .filter_map(|(i, c)| seen_in(c, dimension).map(|s| (i, s)))
            .collect();
        let mut distinct: Vec<(&str, &str)> = Vec::new();
        for (_, s) in &seen {
            let pair = (s.preferred.as_str(), s.over.as_str());
            if !distinct.contains(&pair) {
                distinct.push(pair);
            }
        }
        for (preferred, over) in distinct {
            let agreeing: Vec<usize> = seen
                .iter()
                .filter(|(_, s)| s.preferred == preferred && s.over == over)
                .map(|(i, _)| *i)
                .collect();
            let contradicted = seen
                .iter()
                .take(RECENT)
                .any(|(_, s)| s.preferred == over && s.over == preferred);
            if agreeing.len() >= THRESHOLD && !contradicted {
                found.push(Pattern {
                    dimension,
                    preferred: preferred.to_owned(),
                    over: over.to_owned(),
                    agreeing,
                });
            }
        }
    }
    // Stable: resolution patterns were pushed first, so they win a tie on the newest override.
    found.sort_by_key(|p| p.agreeing.first().copied());
    found
}

fn tier_members(tier: &CodecTier) -> Vec<&str> {
    match tier {
        CodecTier::One(name) => vec![name.as_str()],
        CodecTier::Group(names) => names.iter().map(String::as_str).collect(),
    }
}

/// The index of the `quality.codecs` entry holding `codec`, matched as the ranker reads the
/// entry's members: a member it does not recognise matches nothing.
fn codec_tier(prefs: &VideoPrefs, codec: &str) -> Option<usize> {
    prefs.quality.codecs.iter().position(|tier| {
        tier_members(tier)
            .iter()
            .any(|m| codec_from_tag(m).is_some_and(|c| c.as_str() == codec))
    })
}

fn tier_value(tier: &CodecTier) -> Value {
    match tier {
        CodecTier::One(name) => Value::from(name.as_str()),
        CodecTier::Group(names) => {
            let mut array = Array::new();
            for name in names {
                array.push(name.as_str());
            }
            Value::Array(array)
        }
    }
}

/// The edit that moves the preferred value ahead of the one it beat; `None` when the prefs
/// already rank it ahead, tie the two, or lack either.
fn edit_for(pattern: &Pattern, prefs: &VideoPrefs) -> Option<EditOp> {
    match pattern.dimension {
        Dimension::Codec => {
            let want = codec_tier(prefs, &pattern.preferred)?;
            let beaten = codec_tier(prefs, &pattern.over)?;
            (want > beaten).then(|| EditOp::Move {
                key: "quality.codecs".to_owned(),
                item: tier_value(&prefs.quality.codecs[want]),
                to: beaten,
            })
        }
        Dimension::Resolution => {
            let list = &prefs.quality.resolutions;
            let find = |name: &str| list.iter().position(|r| r.eq_ignore_ascii_case(name));
            let want = find(&pattern.preferred)?;
            let beaten = find(&pattern.over)?;
            (want > beaten).then(|| EditOp::Move {
                key: "quality.resolutions".to_owned(),
                item: Value::from(list[want].as_str()),
                to: beaten,
            })
        }
    }
}

/// The suggestion the overrides in `history` support, if any: the newest pattern of at least
/// three agreeing overrides, not contradicted by the newest three on its dimension, that the
/// prefs do not already follow and the user has not answered.
///
/// The ops go through `prefs_edit::propose` where they are shown and applied (it needs the
/// config folder, which this function is not given); an op it finds nothing to change for
/// there is the same "no suggestion".
pub fn suggest(history: &History, prefs: &VideoPrefs) -> Result<Option<Suggestion>> {
    let overrides = history.recent_overrides(WINDOW)?;
    let answered: HashSet<String> = history.verdicts()?.into_iter().map(|(k, ..)| k).collect();
    for pattern in patterns(&overrides) {
        let key = format!(
            "{}:{}>{}",
            pattern.dimension.name(),
            pattern.preferred,
            pattern.over
        );
        if answered.contains(&key) {
            continue;
        }
        let Some(op) = edit_for(&pattern, prefs) else {
            continue;
        };
        let evidence = pattern
            .agreeing
            .iter()
            .filter_map(|&i| {
                let choice = &overrides[i];
                let (picked, top) = names_of(choice)?;
                Some(Evidence {
                    at: choice.at.clone(),
                    request: choice.request.clone(),
                    picked: picked.to_owned(),
                    top: top.to_owned(),
                })
            })
            .collect();
        return Ok(Some(Suggestion {
            summary: format!(
                "{} times you picked {} over a higher-ranked {}",
                pattern.agreeing.len(),
                pattern.preferred,
                pattern.over
            ),
            key,
            evidence,
            ops: vec![op],
        }));
    }
    Ok(None)
}

/// The one-line note for a new, never-answered suggestion. A history that cannot be read
/// gives no note.
pub fn nudge(history: &History, prefs: &VideoPrefs) -> Option<String> {
    let suggestion = suggest(history, prefs).ok().flatten()?;
    Some(format!(
        "Usenaut noticed: {}. See: usenaut prefs suggest",
        suggestion.summary
    ))
}
