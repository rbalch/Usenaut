//! Candidates, the hard filter, and additive scoring: the "why was this picked" engine.

mod archive;
mod bar;
mod candidate;
mod filter;
mod score;

use std::collections::HashMap;

use crate::config::BehaviourConfig;
use crate::easynews::Row;
use crate::llm::jobs::Rescued;
use crate::llm::{Advice, AdviceSource};
use crate::prefs::VideoPrefs;
use crate::release::title_matches;
use crate::request::Request;

pub use archive::{ArchiveSet, Grouped, group_sets, rank_archive_rows, rank_sets};
pub use bar::{BarReport, Grade, bar_report, effective_bar, grade};
pub(crate) use candidate::codec_from_tag;
pub(crate) use candidate::repost_key;
pub use candidate::{Candidate, candidates};
use filter::{TITLE_MISMATCH, year_part};
pub use filter::{reasons, reasons_for_movie, reasons_with_runtime};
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
    rank_with(rows, request, prefs, behaviour, |c| {
        reasons(c, request, prefs)
    })
}

/// As [`rank`] for one TV episode: a row under half of `episode_runtime_mins` is also dropped
/// (`too short for the episode`). Without a runtime, nothing is dropped for it.
pub fn rank_for_episode(
    rows: &[Row],
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
    episode_runtime_mins: Option<u32>,
) -> Ranking {
    rank_with(rows, request, prefs, behaviour, |c| {
        reasons_with_runtime(c, request, prefs, episode_runtime_mins)
    })
}

/// As [`rank`] for a movie whose runtime is known: a row more than 25% off
/// `movie_runtime_mins` is also dropped (`runtime mismatch`). Without a runtime, nothing is
/// dropped for it.
pub fn rank_for_movie(
    rows: &[Row],
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
    movie_runtime_mins: Option<u32>,
) -> Ranking {
    rank_with(rows, request, prefs, behaviour, |c| {
        reasons_for_movie(c, request, prefs, movie_runtime_mins)
    })
}

/// A film's other title, under which the rows one query found may be named: the title words,
/// and the year that query added to them (or its own), which a row's name must not contradict.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleAlias {
    pub words: String,
    pub year: Option<u16>,
}

/// As [`rank_for_movie`], where a row whose hash is in `aliases` may also be named by its
/// alias: the title check passes when the name starts with the request's title or with the
/// alias, and a year right after the alias that differs from `alias.year` fails it. Every
/// other rule applies to every row alike.
///
/// The kept rows named in `rescued` (by row hash) take what the LLM read from their names before
/// they are scored. The filter has already run, on the rows as they were: a rescue changes a
/// kept row's score and never whether it is kept. A rescued resolution the request excludes, or
/// a source the prefs block, is left out: the row keeps that field unknown.
pub fn rank_for_movie_rescued(
    rows: &[Row],
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
    movie_runtime_mins: Option<u32>,
    aliases: &HashMap<String, TitleAlias>,
    rescued: &HashMap<String, Rescued>,
) -> Ranking {
    let why = |c: &Candidate| {
        let mut why = reasons_for_movie(c, request, prefs, movie_runtime_mins);
        let alias = aliases.get(&c.row.hash);
        if let Some(alias) = alias
            && title_matches(&c.row.name, &alias.words, alias.year)
        {
            why.retain(|r| r != TITLE_MISMATCH);
        }
        why
    };
    rank_candidates(candidates(rows), request, prefs, behaviour, why, rescued)
}

/// Filter with `why`, score the survivors and sort them.
fn rank_with(
    rows: &[Row],
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
    why: impl Fn(&Candidate) -> Vec<String>,
) -> Ranking {
    rank_candidates(
        candidates(rows),
        request,
        prefs,
        behaviour,
        why,
        &HashMap::new(),
    )
}

/// Filter `all` with `why`, apply `rescued` to the survivors, score them and sort them. A dropped
/// candidate is kept as it was.
fn rank_candidates(
    all: Vec<Candidate>,
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
    why: impl Fn(&Candidate) -> Vec<String>,
    rescued: &HashMap<String, Rescued>,
) -> Ranking {
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for mut candidate in all {
        let why = why(&candidate);
        if why.is_empty() {
            if let Some(rescued) = rescued.get(&candidate.row.hash) {
                candidate.apply_rescue(&filter::allowed(rescued, request, prefs));
            }
            let mut parts = score(&candidate, prefs);
            parts.extend(year_part(&candidate, request));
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
    // A row marked down for its year is never a clear winner, whatever the gap: it is
    // somebody else's film until the user says otherwise.
    let clear_winner = match kept.as_slice() {
        [] => false,
        [first] => !year_differs(first),
        [first, second, ..] => {
            !year_differs(first)
                && f64::from(first.score - second.score) >= behaviour.clear_winner_margin
        }
    };
    Ranking {
        candidates: kept,
        dropped,
        clear_winner,
    }
}

/// One ranking out of a video ranking and a set ranking: every candidate in one score order
/// (ties keep video rows first), the dropped rows of both. #1 is a clear winner as in
/// [`rank`], and never when its hash is in `unchecked`.
pub fn merge_rankings(
    video: Ranking,
    sets: Ranking,
    unchecked: &[String],
    behaviour: &BehaviourConfig,
) -> Ranking {
    let mut kept = video.candidates;
    kept.extend(sets.candidates);
    kept.sort_by_key(|s| std::cmp::Reverse(s.score));
    let mut dropped = video.dropped;
    dropped.extend(sets.dropped);
    let clear_winner = match kept.as_slice() {
        [] => false,
        [first, rest @ ..] => {
            !year_differs(first)
                && !unchecked.contains(&first.candidate.row.hash)
                && rest.first().is_none_or(|second| {
                    f64::from(first.score - second.score) >= behaviour.clear_winner_margin
                })
        }
    };
    Ranking {
        candidates: kept,
        dropped,
        clear_winner,
    }
}

/// Was `s` marked down for a year other than the one asked for?
fn year_differs(s: &Scored) -> bool {
    s.parts.iter().any(|p| p.component == "year")
}

/// #1 and the candidates after it whose gap to #1 is less than `margin`, at most
/// `max_choices` of them; empty when #1 is a clear winner.
pub fn near_ties(ranking: &Ranking, margin: f64, max_choices: usize) -> Vec<Scored> {
    let [first, second, ..] = ranking.candidates.as_slice() else {
        return Vec::new();
    };
    let gap = |s: &Scored| f64::from(first.score - s.score);
    // A gap exactly equal to the margin is a clear winner, as in `rank`.
    if gap(second) >= margin {
        return Vec::new();
    }
    ranking
        .candidates
        .iter()
        .take_while(|s| gap(s) < margin)
        .take(max_choices)
        .cloned()
        .collect()
}

/// The advised candidates first, in `advice.order`, then the rest in rule order; `ranking`
/// unchanged when `advice.source` is `RulesOnly`.
///
/// A row the advice flags as suspicious is marked down by `penalty` (a `suspicious` score part
/// carrying the reason) and moved to the end of the advised block, behind the unflagged rows
/// and in advised order among the flagged. With a `penalty` of 0 the flag changes nothing but
/// is kept. Rows outside the advised block never move and none is dropped.
///
/// Also returns the advice with `order`, `reasons` and `suspicious` permuted to match the
/// rows, so that `reason_for(rank)` and `suspicious_for(rank)` describe the row at `rank`.
pub fn apply_advice(ranking: Ranking, advice: &Advice, penalty: i32) -> (Ranking, Advice) {
    if advice.source != AdviceSource::Llm {
        return (ranking, advice.clone());
    }
    // The advised rows are the leading rows of the ranking: `order` indexes into them.
    let mut taken = vec![false; ranking.candidates.len()];
    // (row, index into the advice entries it came from)
    let mut advised: Vec<(Scored, usize)> = Vec::new();
    for (entry, &i) in advice.order.iter().enumerate() {
        if let Some(flag) = taken.get_mut(i)
            && !*flag
        {
            *flag = true;
            advised.push((ranking.candidates[i].clone(), entry));
        }
    }
    let flag_of = |entry: usize| advice.suspicious.get(entry).and_then(Option::as_deref);
    let (clean, flagged): (Vec<_>, Vec<_>) = advised
        .into_iter()
        .partition(|(_, entry)| penalty == 0 || flag_of(*entry).is_none());
    let mut kept = Advice {
        source: advice.source,
        order: Vec::new(),
        reasons: Vec::new(),
        suspicious: Vec::new(),
    };
    let mut candidates = Vec::with_capacity(ranking.candidates.len());
    for (mut row, entry) in clean.into_iter().chain(flagged) {
        if penalty != 0
            && let Some(why) = flag_of(entry)
        {
            row.score -= penalty;
            row.parts.push(ScorePart {
                component: "suspicious".to_owned(),
                points: -penalty,
                detail: why.to_owned(),
            });
        }
        kept.order.push(advice.order[entry]);
        kept.reasons.extend(advice.reasons.get(entry).cloned());
        kept.suspicious
            .push(advice.suspicious.get(entry).cloned().flatten());
        candidates.push(row);
    }
    let rest = ranking
        .candidates
        .iter()
        .zip(&taken)
        .filter(|(_, taken)| !**taken)
        .map(|(s, _)| s.clone());
    candidates.extend(rest);
    (
        Ranking {
            candidates,
            ..ranking
        },
        kept,
    )
}
