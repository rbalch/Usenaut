//! Request parsing: what the user typed, read by plain pattern matching, and, for requests the
//! patterns cannot read, with the LLM's help.
//!
//! The parsed request is used for filtering and scoring. What Easynews is sent is
//! [`search_text`]: the title words, never a clause of limits.

use crate::llm::jobs::{Understood, understand};
use crate::llm::{Job, LlmClient, RulesOnlyReason};
use crate::prefs::Bar;

/// What kind of thing the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    Movie,
    Episode,
    Season,
}

/// Hard limits the user put in words, applied by the filter like the prefs' own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overrides {
    /// 2160, 1080, 720, or 480 meaning SD: every known resolution below 720.
    pub exclude_resolutions: Vec<u16>,
    pub max_resolution: Option<u16>,
    pub max_size_gb: Option<f64>,
    /// The quality bar this request asks for (`in 4k`), when it says one.
    pub bar: Option<Bar>,
}

impl Overrides {
    /// Nothing is limited.
    pub fn is_empty(&self) -> bool {
        self.exclude_resolutions.is_empty()
            && self.max_resolution.is_none()
            && self.max_size_gb.is_none()
            && self.bar.is_none()
    }

    /// `self` with `other` added: exclusions are united, a new limit or bar replaces the old one.
    pub fn merge(mut self, other: &Overrides) -> Overrides {
        for r in &other.exclude_resolutions {
            if !self.exclude_resolutions.contains(r) {
                self.exclude_resolutions.push(*r);
            }
        }
        self.max_resolution = other.max_resolution.or(self.max_resolution);
        self.max_size_gb = other.max_size_gb.or(self.max_size_gb);
        self.bar = other.bar.or(self.bar);
        self
    }
}

/// A parsed request.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub kind: RequestKind,
    pub title: String,
    pub year: Option<u16>,
    pub season: Option<u32>,
    /// The episodes asked for: one for `s02e03`, several for `s02e01-e03`.
    pub episodes: Vec<u32>,
    pub overrides: Overrides,
}

/// A request read with the LLM's help, and what the reading cost.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedRequest {
    pub request: Request,
    pub latest_season: bool,
    /// None when the LLM's parse stood or no call was needed; otherwise why the rules
    /// decided (`Disabled` when `llm` was None and a call would have been made).
    pub degraded: Option<RulesOnlyReason>,
    pub ignored_clause: Option<String>,
    /// Lines for the banner list, for example a dropped LLM number.
    pub notes: Vec<String>,
}

/// Read `text` with the LLM where the patterns alone cannot (see the trigger words), and
/// fall back on the patterns when it cannot be asked or answers badly.
///
/// The LLM is asked only when the text holds a trigger word (see [`TRIGGERS`]). It extracts
/// the title, the kind and the limits; every fact (year, season, episodes, `latest_season`)
/// comes from the user's own words, and a number it returns counts only if the user typed it.
pub async fn parse_request_llm(text: &str, llm: Option<&dyn LlmClient>) -> ParsedRequest {
    let triggers = triggers_in(text);
    if triggers.is_empty() {
        return ParsedRequest {
            request: parse_request(text),
            latest_season: false,
            degraded: None,
            ignored_clause: None,
            notes: Vec::new(),
        };
    }
    let (head, clause) = split_clause(text);
    let rules = parse_request(&head);
    let tokens = scan_tokens(text);
    let latest_season = tokens.season.is_none() && says_latest(text);

    let understood = match llm {
        Some(llm) => understand(llm, Job::ReadRequest, text).await,
        None => Err(RulesOnlyReason::Disabled),
    };
    let understood = match understood {
        Ok(understood) => understood,
        Err(reason) => {
            return ParsedRequest {
                request: rules,
                latest_season,
                degraded: Some(reason),
                // With no clause to strip, the words that sent us to the LLM are what the
                // rules could not weigh.
                ignored_clause: clause.or_else(|| Some(triggers.join(" "))),
                notes: Vec::new(),
            };
        }
    };

    // The end-of-text match wins; otherwise a token anywhere but the first word.
    let (season, episodes) = if rules.season.is_some() {
        (rules.season, rules.episodes.clone())
    } else {
        (tokens.season, tokens.episodes.clone())
    };
    let year = rules.year.or(tokens.year);
    let kind = match (season, understood.kind) {
        (Some(_), _) if !episodes.is_empty() => RequestKind::Episode,
        (Some(_), _) => RequestKind::Season,
        (None, RequestKind::Movie) => RequestKind::Movie,
        (None, _) => RequestKind::Season,
    };
    let title = understood
        .title
        .as_deref()
        .and_then(|t| title_from_users_words(t, &head))
        // The ask for a bar is not part of the title, whichever reading found it.
        .map(|t| strip_bar_ask(&t))
        .filter(|t| !t.is_empty())
        .unwrap_or(rules.title);
    let (mut overrides, notes) = checked_overrides(&understood, text);
    // A bar the rules read from the request's own words stands when the LLM carries none.
    // Not when the same answer excludes that resolution: the exclusion stands.
    overrides.bar = overrides.bar.or(rules
        .overrides
        .bar
        .filter(|bar| !overrides.exclude_resolutions.contains(&bar.height())));
    ParsedRequest {
        request: Request {
            kind,
            title,
            year,
            season,
            episodes,
            overrides,
        },
        latest_season,
        degraded: None,
        ignored_clause: None,
        notes,
    }
}

/// What a `Refine` made of the user's words: limits only, and what to tell the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Refinement {
    pub overrides: Overrides,
    pub notes: Vec<String>,
    /// Why the LLM was needed and did not help, if it was needed.
    pub degraded: Option<RulesOnlyReason>,
}

/// The limits in a `Refine`'s `text`: the regex first, and the LLM for what it cannot read.
/// Nothing else the LLM says is used.
pub async fn refine_overrides(text: &str, llm: Option<&dyn LlmClient>) -> Refinement {
    if let Some(overrides) = parse_overrides(text) {
        return Refinement {
            overrides,
            notes: Vec::new(),
            degraded: None,
        };
    }
    let understood = match llm {
        Some(llm) => understand(llm, Job::ReadRefinement, text).await,
        None => Err(RulesOnlyReason::Disabled),
    };
    match understood {
        Ok(understood) => {
            let (overrides, notes) = checked_overrides(&understood, text);
            Refinement {
                overrides,
                notes,
                degraded: None,
            }
        }
        Err(reason) => Refinement {
            overrides: Overrides::default(),
            notes: Vec::new(),
            degraded: Some(reason),
        },
    }
}

/// The LLM's limits, with its size limit kept only if the user typed that number as a size,
/// and its bar only if the user typed a word for it.
fn checked_overrides(understood: &Understood, typed: &str) -> (Overrides, Vec<String>) {
    let mut notes = Vec::new();
    let max_size_gb = understood.max_size_gb.and_then(|gb| {
        if gb.is_finite() && sizes_typed(typed).contains(&gb) {
            Some(gb)
        } else {
            notes.push(format!(
                "LLM size limit {gb} GB dropped: not in your request"
            ));
            None
        }
    });
    // A bar counts only if the user typed a word for it.
    let bar = understood.bar.and_then(|bar| {
        if !bar_typed(typed).contains(&bar) {
            notes.push(format!("LLM bar {bar} dropped: not in your request"));
            None
        } else if understood.exclude_resolutions.contains(&bar.height()) {
            notes.push(format!(
                "LLM bar {bar} dropped: you excluded that resolution"
            ));
            None
        } else {
            Some(bar)
        }
    });
    let overrides = Overrides {
        exclude_resolutions: understood.exclude_resolutions.clone(),
        max_resolution: understood.max_resolution,
        max_size_gb,
        bar,
    };
    (overrides, notes)
}

/// Words that make the LLM worth asking: a limit, a negation, or a way of saying "the
/// newest". A title that holds one (`New Girl`) is asked too; the LLM only advises.
const TRIGGERS: [&str; 7] = ["but", "without", "not", "except", "only", "new", "latest"];
/// The trigger words that start a trailing clause of limits.
const CLAUSE_STARTS: [&str; 4] = ["but", "without", "not", "except"];

/// The alphanumeric runs of `text`, lower-cased: `new-york` is `new` and `york`.
fn word_runs(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The trigger words in `text`, in order, with `season of` as one phrase.
fn triggers_in(text: &str) -> Vec<String> {
    let words = word_runs(text);
    let mut found = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if TRIGGERS.contains(&w.as_str()) {
            found.push(w.clone());
        } else if w == "season" && words.get(i + 1).is_some_and(|n| n == "of") {
            found.push("season of".to_owned());
        }
    }
    found
}

/// Does the user ask for the newest (`new`, `latest`)?
fn says_latest(text: &str) -> bool {
    word_runs(text).iter().any(|w| w == "new" || w == "latest")
}

/// A word as it is compared: lower-cased, without the punctuation around it.
fn normalised(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// `text` split at the first of `but`, `without`, `not`, `except` that is not its first word:
/// what comes before, and the clause from there to the end.
fn split_clause(text: &str) -> (String, Option<String>) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let at = words
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, w)| CLAUSE_STARTS.contains(&normalised(w).as_str()))
        .map(|(i, _)| i);
    match at {
        Some(i) => (words[..i].join(" "), Some(words[i..].join(" "))),
        None => (words.join(" "), None),
    }
}

/// The year and season markers found anywhere but in the first word.
#[derive(Default)]
struct Tokens {
    year: Option<u16>,
    season: Option<u32>,
    episodes: Vec<u32>,
}

fn scan_tokens(text: &str) -> Tokens {
    let mut found = Tokens::default();
    for word in text.split_whitespace().skip(1) {
        let word = word.trim_end_matches([',', '.', ';', ':', '!', '?']);
        if found.season.is_none()
            && let Some((season, episodes)) = season_episode(word)
        {
            found.season = Some(season);
            found.episodes = episodes;
        } else if found.year.is_none()
            && let Some(year) = year_word(word)
        {
            found.year = Some(year);
        }
    }
    found
}

/// `title` as the user's own words: each word must be one of `head`'s (compared without case
/// or punctuation), is spelt as the user spelt it, and year and season markers are dropped.
/// None when nothing is left or a word is not the user's.
fn title_from_users_words(title: &str, head: &str) -> Option<String> {
    let users: Vec<(String, &str)> = head
        .split_whitespace()
        .map(|w| {
            (
                normalised(w),
                w.trim_matches(|c: char| !c.is_alphanumeric()),
            )
        })
        .collect();
    let mut out = Vec::new();
    for word in title.split_whitespace() {
        let n = normalised(word);
        if n.is_empty() || year_word(&n).is_some() || season_episode(&n).is_some() {
            continue;
        }
        let (_, spelt) = users.iter().find(|(norm, _)| *norm == n)?;
        out.push(*spelt);
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// The bars the user's words name: `4k`, `uhd` and `2160p` for 2160p, and `1080p`, `720p`.
fn bar_typed(text: &str) -> Vec<Bar> {
    word_runs(text).iter().filter_map(|w| bar_word(w)).collect()
}

/// The numbers the user typed as a size: followed, with or without a space, by `gb`, `gig`,
/// `gigs` or `g`. The `4` of `4k` is not one.
fn sizes_typed(text: &str) -> Vec<f64> {
    let chars: Vec<char> = text.chars().collect();
    number_spans(text)
        .into_iter()
        .filter(|&(_, end)| {
            let unit: String = chars[end..]
                .iter()
                .skip_while(|c| **c == ' ')
                .take_while(|c| c.is_alphabetic())
                .collect();
            matches!(unit.to_lowercase().as_str(), "gb" | "gig" | "gigs" | "g")
        })
        .map(|(n, _)| n)
        .collect()
}

/// Every number written in `text` as a run of digits with an optional fraction (`10` in
/// `10gb`, but not in `100gb`), each with the index (in chars) just past its last digit.
fn number_spans(text: &str) -> Vec<(f64, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
        }
        if let Ok(n) = chars[start..i].iter().collect::<String>().parse::<f64>() {
            found.push((n, i));
        }
    }
    found
}

/// `no <res>` (also `not` and `without`), `in <res>` or a bare `<res>` (a bar), `max <res>`,
/// `under <n>gb`; None when the regex does not understand it.
///
/// `<res>` is `2160p`, `4k`, `uhd`, `1080p`, `720p` or `sd`; `<n>gb` may be `10gb` or
/// `10 gb`, and a bare `10gb` counts too. Every word must belong to one of these patterns, or
/// the whole text is the LLM's to read.
pub fn parse_overrides(text: &str) -> Option<Overrides> {
    let words: Vec<String> = text
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let mut found = Overrides::default();
    let mut understood = false;
    let mut i = 0;
    while i < words.len() {
        let word = words[i].as_str();
        let next = words.get(i + 1).map(String::as_str);
        let after = words.get(i + 2).map(String::as_str);
        if matches!(word, "no" | "not" | "without")
            && let Some(height) = next.and_then(resolution_word)
        {
            if !found.exclude_resolutions.contains(&height) {
                found.exclude_resolutions.push(height);
            }
            understood = true;
            i += 2;
        } else if word == "max"
            && let Some(height) = next.and_then(resolution_word)
        {
            found.max_resolution = Some(height);
            understood = true;
            i += 2;
        } else if word == "under"
            && let Some((gb, used)) = next.and_then(|n| gigabytes(n, after))
        {
            found.max_size_gb = Some(gb);
            understood = true;
            i += 1 + used;
        } else if word == "in"
            && let Some(bar) = next.and_then(bar_word)
        {
            found.bar = Some(bar);
            understood = true;
            i += 2;
        } else if let Some(bar) = bar_word(word) {
            found.bar = Some(bar);
            understood = true;
            i += 1;
        } else if let Some((gb, used)) = gigabytes(word, next) {
            found.max_size_gb = Some(gb);
            understood = true;
            i += used;
        } else {
            // A word no pattern reads: the LLM gets the whole text.
            return None;
        }
    }
    understood.then_some(found)
}

/// A resolution as the user writes it, as the height it means (`sd` is 480).
fn resolution_word(word: &str) -> Option<u16> {
    match word {
        "2160p" | "4k" | "uhd" => Some(2160),
        "1080p" => Some(1080),
        "720p" => Some(720),
        "sd" => Some(480),
        _ => None,
    }
}

/// A bar as the user asks for it: `4k`, `uhd` and `2160p` are 2160p, then `1080p` and `720p`.
fn bar_word(word: &str) -> Option<Bar> {
    match word {
        "2160p" | "4k" | "uhd" => Some(Bar::P2160),
        "1080p" => Some(Bar::P1080),
        "720p" => Some(Bar::P720),
        _ => None,
    }
}

/// `10gb`, or `10` followed by `gb`: the number, and how many words it took (1 or 2).
fn gigabytes(word: &str, following: Option<&str>) -> Option<(f64, usize)> {
    let positive = |n: f64| (n.is_finite() && n > 0.0).then_some(n);
    if let Some(number) = word.strip_suffix("gb")
        && !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return number.parse().ok().and_then(positive).map(|n| (n, 1));
    }
    let number: f64 = word.parse().ok()?;
    (following == Some("gb"))
        .then(|| positive(number))
        .flatten()
        .map(|n| (n, 2))
}

/// What Easynews is sent for `request`: the title, plus for `Episode` and `Season` the
/// canonical marker (`s02`, `s02e03`, `s02e01-e03`), never the year.
pub fn search_text(request: &Request) -> String {
    let marker = match (request.kind, request.season) {
        (RequestKind::Movie, _) | (_, None) => None,
        (RequestKind::Season, Some(s)) => Some(format!("s{s:02}")),
        (RequestKind::Episode, Some(s)) => {
            let first = request.episodes.iter().min();
            let last = request.episodes.iter().max();
            Some(match (first, last) {
                (Some(a), Some(b)) if a != b => format!("s{s:02}e{a:02}-e{b:02}"),
                (Some(a), _) => format!("s{s:02}e{a:02}"),
                (None, _) => format!("s{s:02}"),
            })
        }
    };
    match marker {
        Some(m) => format!("{} {m}", request.title),
        None => request.title.clone(),
    }
}

/// How many episodes past the first a range request expands to; a wider range is cut here.
const MAX_RANGE: u32 = 100;

/// Parse `title`, `title 2024`, `title (2024)`, `title s02`, `title s02e03` or
/// `title s02e01-e03`, case-insensitively. The markers are read from the end of the text, so
/// a `5` in `babylon 5` is part of the title, and the title keeps the user's casing.
pub fn parse_request(text: &str) -> Request {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    // A trailing ask for a resolution comes off first, so the markers before it are the last
    // words, as they are without it.
    let ask = trailing_ask(&mut words);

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
        overrides: Overrides {
            bar: ask.bar,
            exclude_resolutions: ask.excluded.into_iter().collect(),
            ..Overrides::default()
        },
    }
}

/// What the end of a request said about resolution.
#[derive(Default)]
struct Ask {
    bar: Option<Bar>,
    excluded: Option<u16>,
}

/// Remove a trailing `in <res>`, `<res>`, `no <res>` or `not <res>` from `words`, and say which
/// it was. A title never loses its last word to it: `4k` and `in 4k` alone stay titles.
fn trailing_ask(words: &mut Vec<&str>) -> Ask {
    let n = words.len();
    let before = n.checked_sub(2).map(|i| normalised(words[i]));
    let last = n.checked_sub(1).map(|i| normalised(words[i]));
    if n > 2
        && matches!(before.as_deref(), Some("no" | "not" | "without"))
        && let Some(height) = last.as_deref().and_then(resolution_word)
    {
        words.truncate(n - 2);
        return Ask {
            excluded: Some(height),
            bar: None,
        };
    }
    Ask {
        bar: positive_ask(words),
        excluded: None,
    }
}

/// Words that turn a resolution after them into a limit rather than a wish.
const MODIFIERS: [&str; 9] = [
    "no", "not", "without", "max", "under", "below", "over", "above", "to",
];

/// Remove a trailing `in <res>`, or a `<res>` no modifier word leads, from `words`, and say
/// which bar it asked for.
fn positive_ask(words: &mut Vec<&str>) -> Option<Bar> {
    let n = words.len();
    let last = *words.last()?;
    let bar = bar_word(&normalised(last))?;
    // `-4k` is a way of writing "not 4k".
    if last.starts_with('-') {
        return None;
    }
    let before = n.checked_sub(2).map(|i| normalised(words[i]));
    if n > 2 && before.as_deref() == Some("in") {
        words.truncate(n - 2);
        return Some(bar);
    }
    let modified = before
        .as_deref()
        .is_some_and(|w| w == "in" || MODIFIERS.contains(&w));
    if n > 1 && !modified {
        words.truncate(n - 1);
        return Some(bar);
    }
    None
}

/// `title` without a trailing ask for a bar.
fn strip_bar_ask(title: &str) -> String {
    let mut words: Vec<&str> = title.split_whitespace().collect();
    positive_ask(&mut words);
    words.join(" ")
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

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers_in(text: &str) -> Vec<f64> {
        number_spans(text).into_iter().map(|(n, _)| n).collect()
    }

    #[test]
    fn numbers_are_digit_runs_with_an_optional_fraction() {
        assert_eq!(numbers_in("10gb"), [10.0]);
        assert_eq!(numbers_in("under 7.5gb"), [7.5]);
        assert_eq!(numbers_in("100gb 3 files"), [100.0, 3.0]);
        assert_eq!(numbers_in("10.gb"), [10.0]);
        assert_eq!(numbers_in("1.2.3"), [1.2, 3.0]);
        assert_eq!(numbers_in(".5"), [5.0]);
        assert_eq!(numbers_in("a12b34"), [12.0, 34.0]);
        assert_eq!(numbers_in("7.5"), [7.5]);
        assert_eq!(numbers_in("7."), [7.0]);
        assert_eq!(numbers_in("7.50 and 0.25"), [7.5, 0.25]);
        assert!(numbers_in("none").is_empty());
        assert!(numbers_in("").is_empty());
    }

    #[test]
    fn sizes_are_numbers_followed_by_a_size_unit() {
        assert_eq!(sizes_typed("under 10gb"), [10.0]);
        assert_eq!(sizes_typed("under 10 gigs"), [10.0]);
        assert_eq!(sizes_typed("7.5 GB or 3 g"), [7.5, 3.0]);
        assert_eq!(sizes_typed("12 gig"), [12.0]);
        assert!(sizes_typed("but not 4k").is_empty());
        assert!(sizes_typed("4 kids").is_empty());
        assert!(sizes_typed("5 gold").is_empty());
        assert!(sizes_typed("5").is_empty());
        // A dot with no digit after it ends the number: the unit must follow at once.
        assert!(sizes_typed("10.gb").is_empty());
    }

    #[test]
    fn half_understood_text_is_not_parsed() {
        for text in [
            "over 5gb",
            "no 4k but under 20 gigs",
            "x under 10 gb",
            "no 4k please",
        ] {
            assert_eq!(parse_overrides(text), None, "{text}");
        }
        assert!(parse_overrides("no 4k, under 10 gb").is_some());
    }
}
