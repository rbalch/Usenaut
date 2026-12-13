//! The quality bar: the highest bar a candidate meets, and what a shortlist says about it.
//!
//! The bar labels and reports; it never drops a row or reorders a ranking. A row meets a bar
//! when its resolution reaches the bar's and it is not too small for its runtime, which is
//! the one way a 1080p label can be a lie.

use crate::prefs::{Bar, VideoPrefs};
use crate::request::{Request, RequestKind};

use super::{Candidate, Ranking};

/// The highest bar a candidate meets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    /// Resolution and size both reach this bar (and every lower one).
    Meets(Bar),
    /// Under 720p, or too small for its runtime to be what its resolution says.
    Below,
    /// No runtime to measure the size against: it meets no bar.
    SizeUnchecked,
}

impl std::fmt::Display for Grade {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Grade::Meets(bar) => write!(f, "{bar}"),
            Grade::Below => f.write_str("below 720p"),
            Grade::SizeUnchecked => f.write_str("size unchecked"),
        }
    }
}

impl Grade {
    /// Does this grade reach `bar`?
    pub fn meets(self, bar: Bar) -> bool {
        matches!(self, Grade::Meets(reached) if reached >= bar)
    }
}

/// The highest bar `c` meets. `film_runtime_mins` is the length to measure the size against
/// when the row carries no runtime of its own.
///
/// Checked in this order: no resolution, or one under 720, is `Below`; no runtime at all is
/// `SizeUnchecked`; a size under the source tier's minimum GiB per hour is `Below`.
pub fn grade(c: &Candidate, prefs: &VideoPrefs, film_runtime_mins: Option<u32>) -> Grade {
    let Some(resolution) = c.resolution.filter(|&r| r >= Bar::P720.height()) else {
        return Grade::Below;
    };
    let runtime_secs = c.runtime_secs.filter(|&s| s > 0).or_else(|| {
        film_runtime_mins
            .filter(|&m| m > 0)
            .map(|m| u64::from(m) * 60)
    });
    let Some(runtime_secs) = runtime_secs else {
        return Grade::SizeUnchecked;
    };
    let per_hour = c.size_gib / (runtime_secs as f64 / 3600.0);
    if per_hour < min_gb_per_hour(c, prefs) {
        return Grade::Below;
    }
    let reached = [Bar::P2160, Bar::P1080, Bar::P720]
        .into_iter()
        .find(|&bar| resolution >= bar.height())
        .unwrap_or(Bar::P720);
    Grade::Meets(reached)
}

/// The smallest GiB per hour the candidate's source tier allows; a source with no band, or
/// none at all, gets the smallest minimum of every band.
fn min_gb_per_hour(c: &Candidate, prefs: &VideoPrefs) -> f64 {
    let band = c
        .parsed
        .source
        .and_then(|s| prefs.size_bands.get(s.as_str()));
    match band {
        Some(band) => band.min_gb_per_hour,
        None => prefs
            .size_bands
            .values()
            .map(|b| b.min_gb_per_hour)
            .reduce(f64::min)
            .unwrap_or(0.0),
    }
}

/// The bar a request is held to: `--bar` if given, else the request's own words, else the
/// prefs' default for a movie or for TV.
pub fn effective_bar(flag: Option<Bar>, request: &Request, prefs: &VideoPrefs) -> Bar {
    flag.or(request.overrides.bar)
        .unwrap_or(match request.kind {
            RequestKind::Movie => prefs.bar.movies,
            RequestKind::Episode | RequestKind::Season => prefs.bar.tv,
        })
}

/// What a shortlist says about the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct BarReport {
    pub bar: Bar,
    /// Ranked candidates that meet `bar`.
    pub met: usize,
    /// Ranked candidates, not only the page on show.
    pub of: usize,
    /// Names (without extension, raw) of the ranked candidates that meet 2160p, best first.
    pub good_4k: Vec<String>,
}

impl BarReport {
    /// The report's lines, in the order they print. Names are raw: the adapter makes them
    /// printable.
    pub fn lines(&self) -> Vec<String> {
        let bar = self.bar;
        let first = if self.met >= 1 {
            format!("meets your {bar} bar: {} of {}", self.met, self.of)
        } else {
            format!("nothing meets your {bar} bar")
        };
        let second = match self.good_4k.first() {
            None => "good 4K: none".to_owned(),
            Some(best) => format!("good 4K: {} (best: {best})", self.good_4k.len()),
        };
        vec![first, second]
    }
}

/// How many of `ranking`'s candidates meet `bar`, and which are good 4K (meet 2160p), whatever
/// the bar. Uses only the rows already ranked: no search is made for it.
pub fn bar_report(
    ranking: &Ranking,
    bar: Bar,
    prefs: &VideoPrefs,
    film_runtime_mins: Option<u32>,
) -> BarReport {
    let grades: Vec<(Grade, &Candidate)> = ranking
        .candidates
        .iter()
        .map(|s| (grade(&s.candidate, prefs, film_runtime_mins), &s.candidate))
        .collect();
    BarReport {
        bar,
        met: grades.iter().filter(|(g, _)| g.meets(bar)).count(),
        of: grades.len(),
        good_4k: grades
            .iter()
            .filter(|(g, _)| g.meets(Bar::P2160))
            .map(|(_, c)| c.name().to_owned())
            .collect(),
    }
}
