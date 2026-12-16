//! The sister key: what makes two releases "the same release" across the episodes of a season.
//!
//! With a release group, the group is the identity: the same set posted by two uploaders, with
//! the codec spelled `H264` on some rows and `AVC1` on others, is one release. Without one, the
//! uploader and the shape of the encode stand in for it. A throwaway poster (a random-looking
//! name) is no identity, so a groupless set under such names keys by what the files are.

use std::collections::{BTreeMap, BTreeSet};

use crate::rank::{Candidate, Scored};

/// Editions that change the encode itself. `PROPER` and `REPACK` replace a flawed episode of
/// the same release, so they are not here.
const ENCODE_EDITIONS: [&str; 1] = ["remastered"];

/// One band spans a factor of 1.44, so every bitrate in a band is within 20% of its centre.
const BAND_RATIO: f64 = 1.44;

/// What two files must share to be episodes of one release. Compare keys for equality; the
/// order is only there so ties break the same way every time.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SisterKey {
    /// The release group, lower-case. When there is one, the uploader is not part of the key.
    group: Option<String>,
    /// The poster, lower-case, when there is no group and the poster is not a throwaway.
    uploader: Option<String>,
    resolution: Option<u16>,
    codec: Option<&'static str>,
    /// With a group, or with no group and a throwaway poster.
    source: Option<&'static str>,
    /// Without a group only: the bitrate's band.
    bitrate_band: Option<i32>,
    /// The editions of `ENCODE_EDITIONS` the name carries.
    editions: Vec<String>,
}

/// The key of `c`.
pub fn sister_key(c: &Candidate) -> SisterKey {
    sister_key_with(c, &BTreeSet::new())
}

/// The key of `c`, also treating as throwaway the posters whose shown text (a local part or a
/// no-`@` string, never a display name) is in `also_throwaway`.
pub fn sister_key_with(c: &Candidate, also_throwaway: &BTreeSet<String>) -> SisterKey {
    let editions: Vec<String> = ENCODE_EDITIONS
        .iter()
        .filter(|e| c.parsed.edition.iter().any(|have| have == *e))
        .map(|e| (*e).to_owned())
        .collect();
    let codec = c.codec.map(|codec| codec.as_str());
    match &c.parsed.group {
        Some(group) => SisterKey {
            group: Some(group.clone()),
            uploader: None,
            resolution: c.resolution,
            codec,
            source: c.parsed.source.map(|source| source.as_str()),
            bitrate_band: None,
            editions,
        },
        None => {
            // A throwaway poster says nothing about the release, so it is left out of the key
            // and the source stands in for it, as it does for a group.
            let throwaway = is_throwaway(&c.row.poster) || is_listed(&c.row.poster, also_throwaway);
            SisterKey {
                group: None,
                uploader: (!throwaway).then(|| c.row.poster.trim().to_lowercase()),
                resolution: c.resolution,
                codec,
                source: throwaway
                    .then(|| c.parsed.source.map(|source| source.as_str()))
                    .flatten(),
                bitrate_band: bitrate_band(c),
                editions,
            }
        }
    }
}

/// Longest poster name asked about, in characters.
const MAX_ASKED_CHARS: usize = 64;
/// The fewest uncertain posters worth a question.
const MIN_ASKED: usize = 3;

/// The shown names of the groupless posters worth asking the LLM about, sorted.
///
/// A poster is uncertain when it has no display name, G-22's rule does not call it throwaway,
/// its name is at most 64 characters, and it covers at most a fifth (rounded up) of the aired
/// episodes, counted by lower-case name as the keys are. Rows of episodes outside `aired` do
/// not count. Fewer than 3 uncertain posters give none.
pub(crate) fn uncertain_posters(
    rows_by_episode: &BTreeMap<u32, Vec<Scored>>,
    aired: &[u32],
) -> Vec<String> {
    let aired: BTreeSet<u32> = aired.iter().copied().collect();
    // By lower-case name, as the keys are: the episodes it covers and the spellings seen.
    let mut covers: BTreeMap<String, (BTreeSet<u32>, BTreeSet<&str>)> = BTreeMap::new();
    for episode in &aired {
        for scored in rows_by_episode.get(episode).into_iter().flatten() {
            let c = &scored.candidate;
            if c.parsed.group.is_some() || is_throwaway(&c.row.poster) {
                continue;
            }
            let (Shown::Local(text) | Shown::Whole(text)) = Shown::of(&c.row.poster) else {
                continue;
            };
            if text.chars().count() <= MAX_ASKED_CHARS {
                let slot = covers.entry(text.to_lowercase()).or_default();
                slot.0.insert(*episode);
                slot.1.insert(text);
            }
        }
    }
    let most = aired.len().div_ceil(5);
    let mut names: Vec<String> = covers
        .into_values()
        .filter(|(episodes, _)| episodes.len() <= most)
        .flat_map(|(_, spellings)| spellings.into_iter().map(str::to_owned))
        .collect();
    names.sort();
    if names.len() < MIN_ASKED {
        return Vec::new();
    }
    names
}

/// Whether the poster's shown text, when it is no display name, is in `also_throwaway`,
/// compared without regard to case, as the keys are.
fn is_listed(poster: &str, also_throwaway: &BTreeSet<String>) -> bool {
    match Shown::of(poster) {
        Shown::Local(text) | Shown::Whole(text) => {
            let text = text.to_lowercase();
            also_throwaway
                .iter()
                .any(|name| name.to_lowercase() == text)
        }
        Shown::Display(_) => false,
    }
}

/// The band of the file's average bitrate, when the row says how long it runs.
fn bitrate_band(c: &Candidate) -> Option<i32> {
    let secs = c.row.runtime_secs.filter(|&s| s > 0)?;
    let bits_per_sec = c.row.raw_size.checked_mul(8)? as f64 / secs as f64;
    (bits_per_sec > 0.0).then(|| (bits_per_sec.ln() / BAND_RATIO.ln()).round() as i32)
}

/// The release traits an ordering request can include without exposing its uploader.
#[derive(serde::Serialize)]
pub(crate) struct PlanRelease<'a> {
    group: Option<&'a str>,
    resolution: Option<u16>,
    codec: Option<&'static str>,
    source: Option<&'static str>,
}

impl SisterKey {
    pub(crate) fn for_advice(&self, keep_group: impl FnOnce(&str) -> bool) -> PlanRelease<'_> {
        PlanRelease {
            group: self.group.as_deref().filter(|g| keep_group(g)),
            resolution: self.resolution,
            codec: self.codec,
            source: self.source,
        }
    }

    /// What names the release: its group, else its uploader. Lower-case. Empty for a groupless
    /// release with a throwaway poster, which has no uploader in its key; show
    /// [`SisterKey::describe`] then.
    pub fn name(&self) -> &str {
        self.group
            .as_deref()
            .or(self.uploader.as_deref())
            .unwrap_or("")
    }

    /// What a plan line calls the release: its group, else its uploader's display name, else
    /// `unknown uploader` for a bare address (which is often a throwaway), else the poster as is.
    /// A groupless key with no uploader (a throwaway poster, left out of the key) is
    /// `unknown uploader` too: the `(None, None)` arm.
    fn label(&self, in_full: bool) -> String {
        match (&self.group, &self.uploader) {
            (None, Some(poster)) => uploader_label(poster, in_full),
            (None, None) => "unknown uploader".to_owned(),
            _ => self.name().to_owned(),
        }
    }

    /// The release as a line of a plan reads: `mmi DVD h264`, `bob h264`.
    pub fn describe(&self) -> String {
        let mut parts = vec![self.label(false)];
        if let Some(source) = self.source {
            parts.push(source.to_uppercase());
        }
        if let Some(codec) = self.codec {
            parts.push(codec.to_owned());
        }
        parts.retain(|p| !p.is_empty());
        parts.join(" ")
    }

    /// As [`SisterKey::describe`], plus everything else that tells two keys apart: the
    /// resolution, the editions and, without a group, the bitrate band's centre.
    pub fn describe_in_full(&self) -> String {
        let mut parts = vec![self.label(true)];
        if let Some(resolution) = self.resolution {
            parts.push(format!("{resolution}p"));
        }
        if let Some(source) = self.source {
            parts.push(source.to_uppercase());
        }
        if let Some(codec) = self.codec {
            parts.push(codec.to_owned());
        }
        parts.extend(self.editions.iter().cloned());
        if let Some(band) = self.bitrate_band {
            parts.push(format!("~{:.1} Mb/s", BAND_RATIO.powi(band) / 1e6));
        }
        parts.retain(|p| !p.is_empty());
        parts.join(" ")
    }
}

/// The longest local part `describe_in_full` shows for a bare address.
const LOCAL_PART_CHARS: usize = 12;

/// How a poster reads, split once so the label and the throwaway test cannot disagree.
enum Shown<'a> {
    /// The display name of `Name <addr>`.
    Display(&'a str),
    /// The local part of an address, bare or as `addr (Name)`.
    Local(&'a str),
    /// No display name and no `@`: the poster, trimmed.
    Whole(&'a str),
}

fn split_angle_poster(poster: &str) -> (&str, &str) {
    match poster.trim().split_once('<') {
        Some((name, addr)) => (
            name.trim().trim_matches('"').trim(),
            addr.trim_end_matches('>').trim(),
        ),
        None => ("", poster),
    }
}

impl<'a> Shown<'a> {
    fn of(poster: &'a str) -> Self {
        let (display, addr) = split_angle_poster(poster);
        if !display.is_empty() {
            return Shown::Display(display);
        }
        let addr = addr.trim();
        match addr.split_once('@') {
            Some((local, _)) => Shown::Local(local),
            None => Shown::Whole(addr),
        }
    }

    /// The text a person would read.
    fn text(&self) -> &'a str {
        match self {
            Shown::Display(t) | Shown::Local(t) | Shown::Whole(t) => t,
        }
    }
}

/// The known forms of a poster to remove from release data sent for plan advice.
/// An address can appear on its own or in either "Name <addr>" or "addr (Name)" form.
fn poster_forms(poster: &str) -> [&str; 4] {
    let poster = poster.trim();
    let (mut display, mut addr) = split_angle_poster(poster);
    if addr == poster
        && let Some((mailbox, name)) = addr.split_once('(')
        && mailbox.contains('@')
        && let Some(name) = name.strip_suffix(')')
    {
        addr = mailbox.trim();
        display = name.trim();
    }
    let local = addr.split_once('@').map_or("", |(local, _)| local);
    [poster, display, addr, local]
}

/// Match complete identifiers without changing unrelated words such as "AlphaMax".
/// Release names often use dots, dashes or underscores where a display name has spaces.
pub(super) fn poster_matchers<'a>(
    posters: impl Iterator<Item = &'a str>,
) -> Result<Vec<regex::Regex>, regex::Error> {
    let forms: BTreeSet<_> = posters
        .flat_map(poster_forms)
        .filter(|s| !s.is_empty())
        .collect();
    forms
        .into_iter()
        .map(|form| {
            let pattern = form
                .split_whitespace()
                .map(regex::escape)
                .collect::<Vec<_>>()
                .join(r"[ ._-]+");
            regex::RegexBuilder::new(&pattern)
                .case_insensitive(true)
                .build()
        })
        .collect()
}

/// Find redaction ranges for whole identifiers. Check each alias independently so
/// rejecting a longer match cannot hide a valid shorter one.
pub(super) fn poster_ranges(matchers: &[regex::Regex], text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    for matcher in matchers {
        let mut from = 0;
        while let Some(hit) = matcher.find_at(text, from) {
            if is_whole_poster(text, hit.range()) {
                ranges.push(hit.range());
            }
            // Start after the first character of this hit. The same multiword alias
            // can start again inside the match, whether or not we accepted it.
            let Some(next) = text[hit.start()..].chars().next() else {
                break;
            };
            from = hit.start() + next.len_utf8();
        }
    }
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

fn is_whole_poster(text: &str, range: std::ops::Range<usize>) -> bool {
    !text[..range.start]
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric)
        && !text[range.end..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric)
}

/// A poster as a plan line names it. `Name <addr@host>` reads as `Name`; a bare `addr@host`
/// as `unknown uploader`, or in full as `uploader <local part>`; anything without an `@`
/// as it is.
fn uploader_label(poster: &str, in_full: bool) -> String {
    match Shown::of(poster) {
        Shown::Display(name) => name.to_owned(),
        Shown::Whole(_) => poster.to_owned(),
        Shown::Local(local) if in_full && !local.is_empty() => {
            let local: String = local.chars().take(LOCAL_PART_CHARS).collect();
            format!("uploader {local}")
        }
        Shown::Local(_) => "unknown uploader".to_owned(),
    }
}

/// Whether a poster looks machine-made: its shown part is one token of at least 8 hex digits,
/// or of at least 10 letters and digits holding both. An empty poster is throwaway too.
fn is_throwaway(poster: &str) -> bool {
    let shown = Shown::of(poster).text();
    if shown.is_empty() {
        return true;
    }
    let hex = shown.len() >= 8 && shown.chars().all(|c| c.is_ascii_hexdigit());
    let mixed = shown.len() >= 10
        && shown.chars().all(|c| c.is_ascii_alphanumeric())
        && shown.chars().any(|c| c.is_ascii_digit())
        && shown.chars().any(|c| c.is_ascii_alphabetic());
    hex || mixed
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{is_throwaway, sister_key, sister_key_with, uncertain_posters, uploader_label};
    use crate::easynews::Row;
    use crate::rank::{Candidate, Scored};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn scored(
        episode: u32,
        poster: &str,
        group: Option<&str>,
    ) -> Result<Scored, serde_json::Error> {
        let name = match group {
            Some(g) => format!("Show.S01E{episode:02}.1080p.WEB-DL.x264-{g}"),
            None => format!("Show - S01E{episode:02} - Title WEBDL-1080p"),
        };
        let row: Row = serde_json::from_value(serde_json::json!({
            "hash": format!("{name}-{poster}"), "fn": name, "extension": ".mkv",
            "rawSize": 1_000_000_u64, "runtime": 1000, "sig": "s",
            "poster": poster, "vcodec": "H264", "xres": 1920,
        }))?;
        Ok(Scored {
            candidate: Candidate::from_row(&row),
            score: 50,
            parts: Vec::new(),
        })
    }

    /// `(episode, poster)` pairs as a season's rows.
    fn rows(pairs: &[(u32, &str)]) -> Result<BTreeMap<u32, Vec<Scored>>, serde_json::Error> {
        let mut rows: BTreeMap<u32, Vec<Scored>> = BTreeMap::new();
        for (e, poster) in pairs {
            rows.entry(*e).or_default().push(scored(*e, poster, None)?);
        }
        Ok(rows)
    }

    #[test]
    fn uncertain_posters_are_bare_names_covering_a_fifth_or_less_three_at_least() -> TestResult {
        let aired: Vec<u32> = (1..=10).collect();
        // Two episodes each qualify (10.div_ceil(5) = 2); three do not.
        let pairs = [
            (1, "Zed"),
            (2, "Zed"),
            (3, "Yan@x.y"),
            (4, "Yan@x.y"),
            (5, "Xi"),
            (6, "Wu"),
            (7, "Wu"),
            (8, "Wu"),
            (9, "Vee <v@x.y>"),
            (10, "5e1f2ec466"),
        ];
        assert_eq!(
            uncertain_posters(&rows(&pairs)?, &aired),
            ["Xi", "Yan", "Zed"]
        );
        // Fewer than three qualifying: none.
        assert!(uncertain_posters(&rows(&pairs[..4])?, &aired).is_empty());
        Ok(())
    }

    #[test]
    fn uncertain_posters_skip_long_names_grouped_rows_and_unaired_episodes() -> TestResult {
        let aired: Vec<u32> = (1..=10).collect();
        let long = "z".repeat(65);
        let ok = "z".repeat(64);
        let mut by = rows(&[(1, "A"), (2, "B"), (3, "C"), (4, &long), (5, &ok)])?;
        by.entry(6)
            .or_default()
            .push(scored(6, "Grouped", Some("grp"))?);
        by.entry(99).or_default().push(scored(99, "Unaired", None)?);
        assert_eq!(uncertain_posters(&by, &aired), ["A", "B", "C", ok.as_str()]);
        // 99 is not aired, so only A, B, C remain once the 64-char name is gone.
        let by = rows(&[(1, "A"), (2, "B"), (3, "C"), (99, "D")])?;
        assert_eq!(uncertain_posters(&by, &aired), ["A", "B", "C"]);
        Ok(())
    }

    #[test]
    fn uncertain_posters_count_spellings_that_differ_only_in_case_as_one() -> TestResult {
        let aired: Vec<u32> = (1..=10).collect();
        // `Zed` and `zed` are one poster covering 3 episodes, over the bound of 2.
        let pairs = [
            (1, "Zed"),
            (2, "zed"),
            (3, "zed"),
            (4, "Yan"),
            (5, "Xi"),
            (6, "Wu"),
        ];
        assert_eq!(
            uncertain_posters(&rows(&pairs)?, &aired),
            ["Wu", "Xi", "Yan"]
        );
        Ok(())
    }

    #[test]
    fn a_listed_spelling_keys_every_spelling_of_the_poster_alike() -> TestResult {
        let also: BTreeSet<String> = ["zed".to_owned()].into();
        let key = |poster: &str| -> Result<_, serde_json::Error> {
            Ok(sister_key_with(&scored(1, poster, None)?.candidate, &also))
        };
        assert_eq!(key("Zed")?, key("zed")?);
        assert_eq!(key("ZED@x.y")?, key("zed")?);
        assert_eq!(
            key("zed")?,
            sister_key(&scored(1, "5e1f2ec466", None)?.candidate)
        );
        Ok(())
    }

    #[test]
    fn uncertain_names_key_as_throwaway_but_a_display_name_never_does() -> TestResult {
        let also: BTreeSet<String> = ["JohnSmith".to_owned()].into();
        let key = |poster: &str, set: &BTreeSet<String>| -> Result<_, serde_json::Error> {
            Ok(sister_key_with(&scored(1, poster, None)?.candidate, set))
        };
        let throwaway = sister_key(&scored(1, "5e1f2ec466", None)?.candidate);
        assert_eq!(key("JohnSmith", &also)?, throwaway);
        assert_eq!(key("JohnSmith@x.y", &also)?, throwaway);
        assert_ne!(key("JohnSmith", &BTreeSet::new())?, throwaway);
        let named = "JohnSmith <j@x.y>";
        assert_eq!(key(named, &also)?, key(named, &BTreeSet::new())?);
        assert_ne!(key(named, &also)?, throwaway);
        Ok(())
    }

    #[test]
    fn throwaway_posters() {
        let yes = [
            "5e1f2ec466",
            "nqhwlvxii0hcy",
            "deadbeef",
            "x7rcoedkrtd2p@ngpost.com",
            "x7rcoedkrtd2p@ngpost.com (nobody)",
            "5e1f2ec466 <a@b>",
            "\"5e1f2ec466\" <a@b>",
            "0123456789012",
            "",
            "   ",
        ];
        let no = [
            "bob",
            "Yenc Poster",
            "power-post",
            "abc12",
            "deadbee",
            "abcdefghijk",
            "bob <5e1f2ec466@x.y>",
            "a@b",
            "bob@x.y",
            "5e1f2ec4 66",
            "ééééééééé1",
        ];
        for poster in yes {
            assert!(is_throwaway(poster), "{poster:?}");
        }
        for poster in no {
            assert!(!is_throwaway(poster), "{poster:?}");
        }
    }

    #[test]
    fn uploader_labels() {
        // (poster, short, in full)
        let table = [
            ("bob <b@x.y>", "bob", "bob"),
            ("\"bob smith\" <a@b>", "bob smith", "bob smith"),
            ("  bob   <b@x.y>", "bob", "bob"),
            ("bob <b@x.y", "bob", "bob"),
            ("<a@b>", "unknown uploader", "uploader a"),
            ("\"\" <a@b>", "unknown uploader", "uploader a"),
            (
                "nqhwlvxii0hcy@ngpost.com",
                "unknown uploader",
                "uploader nqhwlvxii0hc",
            ),
            (
                "ééééééééééééééé@x.y",
                "unknown uploader",
                "uploader éééééééééééé",
            ),
            ("@x.y", "unknown uploader", "unknown uploader"),
            ("<@x.y>", "unknown uploader", "unknown uploader"),
            ("alice", "alice", "alice"),
        ];
        for (poster, short, full) in table {
            assert_eq!(uploader_label(poster, false), short, "{poster}");
            assert_eq!(uploader_label(poster, true), full, "{poster}");
        }
    }
}
