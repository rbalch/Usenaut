//! The choice model: what the user can do with a shortlist, and where a session ends up.
//! Pure state and decisions, no I/O: [`super::Usenaut::act`] does the fetching.

use std::path::PathBuf;

use super::Authorisation;
use crate::config::OnClearWinner;
use crate::history::PickedBy;
use crate::rank::{Dropped, Scored};

/// What the user asked for next.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Pick(usize),
    /// As `Pick`, saying how the user chose.
    PickVia(usize, PickedBy),
    More,
    Explain(usize),
    Skip,
    /// Yes, fetch again what history says was already downloaded.
    ConfirmRedownload,
    /// Add a constraint to the rows already found, in the user's words, for example
    /// `no 4k` or `under 10gb`.
    Refine(String),
}

/// Where a session stands.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Choosing,
    Done(PathBuf),
    Skipped,
    Failed(String),
}

/// Does Usenaut fetch #1 at once? Only when the caller pre-authorised it, the user's
/// preference says "auto", and #1 is a clear winner. Every other combination waits for a
/// `Pick`.
pub(super) fn fetches_at_once(
    auth: Authorisation,
    on_clear_winner: OnClearWinner,
    clear_winner: bool,
) -> bool {
    auth == Authorisation::PreAuthorised && on_clear_winner == OnClearWinner::Auto && clear_winner
}

/// Where the page after the one starting at `offset` begins, if there is one.
pub(super) fn next_offset(offset: usize, page_size: usize, total: usize) -> Option<usize> {
    let next = offset.saturating_add(page_size);
    (next < total).then_some(next)
}

/// Where `scored`'s points came from, one line per part, then the total. This is what history
/// keeps; it names no other release.
pub(super) fn breakdown(scored: &Scored) -> Vec<String> {
    let mut lines: Vec<String> = scored
        .parts
        .iter()
        .map(|p| format!("{:+} {} {}", p.points, p.component, p.detail))
        .collect();
    lines.push(format!("= {} total", scored.score));
    lines
}

/// The breakdown of `scored`, then the three dropped rows nearest to it. Nearest means the
/// rows that could have been alternatives first (a title mismatch is not one), then the
/// fewest reasons for being dropped, then the closest size.
pub(super) fn explain(scored: &Scored, dropped: &[Dropped]) -> Vec<String> {
    let mut lines = breakdown(scored);
    lines.push("nearest dropped:".to_owned());
    let size = scored.candidate.size_gib;
    let mut nearest: Vec<&Dropped> = dropped.iter().collect();
    nearest.sort_by(|a, b| {
        let key = |d: &Dropped| {
            (
                d.reasons.iter().any(|r| r == "title mismatch"),
                d.reasons.len(),
            )
        };
        let gap = |d: &Dropped| (d.candidate.size_gib - size).abs();
        key(a).cmp(&key(b)).then_with(|| gap(a).total_cmp(&gap(b)))
    });
    for d in nearest.into_iter().take(3) {
        let row = &d.candidate.row;
        // A set is one line under its own name, not its first volume's file.
        let name = match &d.candidate.archive {
            Some(set) => set.name.clone(),
            None => format!("{}{}", row.name, row.extension),
        };
        lines.push(format!("    {name}  [{}]", d.reasons.join(", ")));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::easynews::Row;
    use crate::rank::Candidate;

    fn candidate(name: &str, gib: f64) -> Result<Candidate, serde_json::Error> {
        let row: Row = serde_json::from_value(serde_json::json!({
            "hash": name, "fn": name, "extension": ".mkv",
            "rawSize": (gib * 1024.0 * 1024.0 * 1024.0) as u64, "sig": "s"
        }))?;
        Ok(Candidate::from_row(&row))
    }

    fn dropped(name: &str, gib: f64, reasons: &[&str]) -> Result<Dropped, serde_json::Error> {
        Ok(Dropped {
            candidate: candidate(name, gib)?,
            reasons: reasons.iter().map(|r| (*r).to_owned()).collect(),
        })
    }

    #[test]
    fn the_nearest_dropped_rows_are_real_alternatives_with_few_reasons_and_a_close_size()
    -> Result<(), serde_json::Error> {
        let scored = Scored {
            candidate: candidate("winner", 10.0)?,
            score: 7,
            parts: Vec::new(),
        };
        let others = [
            dropped("other-title", 10.0, &["title mismatch"])?,
            dropped("far", 40.0, &["sample"])?,
            dropped("below", 4.0, &["sample"])?,
            dropped("near", 13.0, &["sample"])?,
            dropped("two-reasons", 10.0, &["sample", "too small"])?,
            dropped("small", 1.0, &["sample"])?,
        ];
        let lines = explain(&scored, &others);
        assert_eq!(lines[0], "= 7 total");
        assert_eq!(lines[1], "nearest dropped:");
        let named: Vec<&str> = lines[2..]
            .iter()
            .map(|l| l.split_whitespace().next().unwrap_or(""))
            .collect();
        // One reason beats two, a close size beats a far one, a title mismatch comes last.
        assert_eq!(named, vec!["near.mkv", "below.mkv", "small.mkv"]);
        assert!(lines[2].ends_with("[sample]"));
        Ok(())
    }

    #[test]
    fn more_pages_exist_only_while_candidates_remain_past_the_page() {
        assert_eq!(next_offset(0, 2, 5), Some(2));
        assert_eq!(next_offset(2, 2, 5), Some(4));
        assert_eq!(next_offset(4, 2, 5), None);
        assert_eq!(next_offset(0, 3, 3), None);
        assert_eq!(next_offset(0, usize::MAX, 3), None);
    }

    #[test]
    fn only_a_pre_authorised_auto_clear_winner_fetches_at_once() {
        use Authorisation::{Asked, PreAuthorised};
        use OnClearWinner::{Ask, Auto};
        for auth in [Asked, PreAuthorised] {
            for pref in [Ask, Auto] {
                for clear in [false, true] {
                    let expected = auth == PreAuthorised && pref == Auto && clear;
                    assert_eq!(fetches_at_once(auth, pref, clear), expected);
                }
            }
        }
    }
}
