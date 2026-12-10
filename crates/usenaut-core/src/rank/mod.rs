//! Candidates, the hard filter, and additive scoring: the "why was this picked" engine.

mod candidate;
mod filter;
mod score;

use crate::config::BehaviourConfig;
use crate::easynews::Row;
use crate::prefs::VideoPrefs;
use crate::request::Request;

pub use candidate::{Candidate, candidates};
pub use filter::reasons;
pub use score::{ScorePart, score};

/// A candidate that passed the filter, with its score and where the points came from.
#[derive(Debug, Clone)]
pub struct Scored {
    pub candidate: Candidate,
    pub score: i32,
    pub parts: Vec<ScorePart>,
}

/// A candidate the hard filter removed, with every rule it failed.
#[derive(Debug, Clone)]
pub struct Dropped {
    pub candidate: Candidate,
    pub reasons: Vec<String>,
}

/// The outcome of ranking one search.
#[derive(Debug, Clone)]
pub struct Ranking {
    /// Best first.
    pub candidates: Vec<Scored>,
    pub dropped: Vec<Dropped>,
    pub clear_winner: bool,
}

/// Filter, score and sort `rows` for `request` under `prefs`. Hard limits run first and are
/// final; the survivors are scored and sorted best first, ties keeping their search order.
pub fn rank(
    rows: &[Row],
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
) -> Ranking {
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for candidate in candidates(rows) {
        let why = reasons(&candidate, request, prefs);
        if why.is_empty() {
            let parts = score(&candidate, prefs);
            kept.push(Scored {
                score: parts.iter().map(|p| p.points).sum(),
                candidate,
                parts,
            });
        } else {
            dropped.push(Dropped {
                candidate,
                reasons: why,
            });
        }
    }
    kept.sort_by_key(|s| std::cmp::Reverse(s.score));
    let clear_winner = match kept.as_slice() {
        [] => false,
        [_] => true,
        [first, second, ..] => {
            f64::from(first.score - second.score) >= behaviour.clear_winner_margin
        }
    };
    Ranking {
        candidates: kept,
        dropped,
        clear_winner,
    }
}
