//! Request parsing: what the user typed, read by plain pattern matching (the LLM path is
//! G-07).
//!
//! The parsed request is used for filtering and scoring. The text sent to Easynews is the
//! user's text unchanged.

/// What kind of thing the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    Movie,
    Episode,
    Season,
}

/// A parsed request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub kind: RequestKind,
    pub title: String,
    pub year: Option<u16>,
    pub season: Option<u32>,
    /// The episodes asked for: one for `s02e03`, several for `s02e01-e03`.
    pub episodes: Vec<u32>,
}

/// How many episodes past the first a range request expands to; a wider range is cut here.
const MAX_RANGE: u32 = 100;

/// Parse `title`, `title 2024`, `title (2024)`, `title s02`, `title s02e03` or
/// `title s02e01-e03`, case-insensitively. The markers are read from the end of the text, so
/// a `5` in `babylon 5` is part of the title, and the title keeps the user's casing.
pub fn parse_request(text: &str) -> Request {
    let mut words: Vec<&str> = text.split_whitespace().collect();

    let mut season = None;
    let mut episodes = Vec::new();
    if words.len() > 1
        && let Some(last) = words.last()
        && let Some((s, eps)) = season_episode(last)
    {
        season = Some(s);
        episodes = eps;
        words.pop();
    }

    let mut year = None;
    if words.len() > 1
        && let Some(last) = words.last()
        && let Some(y) = year_word(last)
    {
        year = Some(y);
        words.pop();
    }

    let kind = match (season, episodes.is_empty()) {
        (None, _) => RequestKind::Movie,
        (Some(_), true) => RequestKind::Season,
        (Some(_), false) => RequestKind::Episode,
    };
    Request {
        kind,
        title: words.join(" "),
        year,
        season,
        episodes,
    }
}

/// `s02`, `s02e03`, `s02e01-e03` or `s02e01-03` as a season and its episodes.
fn season_episode(word: &str) -> Option<(u32, Vec<u32>)> {
    let lower = word.to_ascii_lowercase();
    let rest = lower.strip_prefix('s')?;
    let (season, rest) = number(rest)?;
    if rest.is_empty() {
        return Some((season, Vec::new()));
    }
    let (first, rest) = number(rest.strip_prefix('e')?)?;
    if rest.is_empty() {
        return Some((season, vec![first]));
    }
    let rest = rest.strip_prefix('-')?;
    let (last, rest) = number(rest.strip_prefix('e').unwrap_or(rest))?;
    if !rest.is_empty() {
        return None;
    }
    // A reversed range is the same range; one wider than the cap is cut at the cap.
    let (lo, hi) = (first.min(last), first.max(last));
    Some((season, (lo..=hi.min(lo + MAX_RANGE)).collect()))
}

/// Up to three leading digits as a number, and what follows them.
fn number(s: &str) -> Option<(u32, &str)> {
    let len = s.bytes().take_while(u8::is_ascii_digit).count();
    if len == 0 || len > 3 {
        return None;
    }
    let (digits, rest) = s.split_at(len);
    Some((digits.parse().ok()?, rest))
}

/// `2024` or `(2024)`, a year from 1900 to 2099.
fn year_word(word: &str) -> Option<u16> {
    let bare = word
        .strip_prefix('(')
        .and_then(|w| w.strip_suffix(')'))
        .unwrap_or(word);
    if bare.len() != 4 || !bare.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let y: u16 = bare.parse().ok()?;
    (1900..=2099).contains(&y).then_some(y)
}
