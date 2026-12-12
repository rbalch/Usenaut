//! A search row merged with what its name says about it.

use std::collections::{HashMap, HashSet};

use super::ArchiveSet;
use super::archive::{quoted_file, subject_prefix};
use crate::easynews::Row;
use crate::release::{Codec, ParsedName, parse};

const MIB: u64 = 1024 * 1024;
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// One video row with its facts merged: the parsed name and the row's own metadata.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub row: Row,
    pub parsed: ParsedName,
    /// Height in pixels; 480 stands for SD. The name's tag wins over the row's width.
    pub resolution: Option<u16>,
    pub codec: Option<Codec>,
    /// ISO 639-2/B codes from `alangs`; `None` when the row has none (or an empty list).
    pub audio_langs: Option<Vec<String>>,
    /// ISO codes of the language words in the name (`multi`, `dual`, `dl` excluded).
    pub name_langs: Vec<String>,
    /// The name says `MULTI`, `DUAL` or `DL`.
    pub multi_tag: bool,
    pub runtime_secs: Option<u64>,
    /// Size in GiB, as the CLI prints it.
    pub size_gib: f64,
    /// The RAR set this candidate stands for, when it is one.
    pub archive: Option<super::ArchiveSet>,
}

impl Candidate {
    /// What to call this candidate: the set's name for a RAR set, else the row's file name.
    pub fn name(&self) -> &str {
        self.archive.as_ref().map_or(&self.row.name, |a| &a.name)
    }

    /// A RAR set as one candidate. Its row is the first volume with the set's total size, no
    /// runtime (archive rows say `0`, which would read as a sample) and no resolution
    /// (`xres` is `0`). Release facts come from the set's name, or from the first volume's
    /// quoted file name when the name says nothing; audio languages also from the poster's
    /// prefix before the first quote. `None` for a set with no volume.
    pub(super) fn from_set(set: &ArchiveSet) -> Option<Self> {
        let first = set.volumes.first()?;
        let by_name = parse(&set.name);
        let parsed = if by_name.bare {
            let file = quoted_file(&first.subject).unwrap_or_default();
            // The extension is not part of the release name.
            let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
            let by_file = parse(stem);
            if by_file.bare { by_name } else { by_file }
        } else {
            by_name
        };
        let prefix = parse(subject_prefix(&first.subject));
        let words = || parsed.languages.iter().chain(&prefix.languages);
        let multi_tag = words().any(|w| matches!(w.as_str(), "multi" | "dual" | "dl"));
        let name_langs = words()
            .filter_map(|w| language_of_word(w))
            .map(str::to_owned)
            .collect();
        let mut row = first.clone();
        row.raw_size = set.size_bytes;
        row.runtime_secs = None;
        row.xres = None;
        row.yres = None;
        // The set's own `passworded` reason says it once.
        row.passwd = false;
        // Unlike `passwd`, a virus on any volume is a virus in the set.
        row.virus = set.volumes.iter().any(|v| v.virus);
        Some(Self {
            resolution: parsed.resolution,
            codec: parsed.codec,
            audio_langs: None,
            name_langs,
            multi_tag,
            runtime_secs: None,
            size_gib: set.size_bytes as f64 / GIB,
            parsed,
            archive: Some(set.clone()),
            row,
        })
    }

    pub fn from_row(row: &Row) -> Self {
        let parsed = parse(&row.name);
        let resolution = parsed
            .resolution
            .or_else(|| row.xres.map(resolution_from_width));
        let codec = row
            .vcodec
            .as_deref()
            .and_then(codec_from_tag)
            .or(parsed.codec);
        let audio_langs = row
            .alangs
            .as_ref()
            .filter(|l| !l.is_empty())
            .map(|l| l.iter().map(|code| language_code(code)).collect());
        let multi_tag = parsed
            .languages
            .iter()
            .any(|w| matches!(w.as_str(), "multi" | "dual" | "dl"));
        let name_langs = parsed
            .languages
            .iter()
            .filter_map(|w| language_of_word(w))
            .map(str::to_owned)
            .collect();
        Self {
            resolution,
            codec,
            audio_langs,
            name_langs,
            multi_tag,
            runtime_secs: row.runtime_secs,
            size_gib: row.raw_size as f64 / GIB,
            parsed,
            archive: None,
            row: row.clone(),
        }
    }
}

/// Candidates for `rows`: exact duplicates (same hash) removed, then reposts merged on
/// lower-cased name plus size rounded to the MiB, keeping the newest post. A row with no
/// post time loses to one with it; on a tie the first seen stays. A merged repost keeps the
/// position of the first.
pub fn candidates(rows: &[Row]) -> Vec<Candidate> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut at: HashMap<(String, u64), usize> = HashMap::new();
    let mut out: Vec<Candidate> = Vec::new();
    for row in rows {
        if !seen.insert(row.hash.as_str()) {
            continue;
        }
        let key = repost_key(row);
        match at.get(&key) {
            Some(&i) => {
                if row.posted_at > out[i].row.posted_at {
                    out[i] = Candidate::from_row(row);
                }
            }
            None => {
                at.insert(key, out.len());
                out.push(Candidate::from_row(row));
            }
        }
    }
    out
}

/// What makes two rows reposts of each other: the lower-cased name and the size to the MiB.
pub(crate) fn repost_key(row: &Row) -> (String, u64) {
    (row.name.to_lowercase(), round_to_mib(row.raw_size))
}

fn round_to_mib(bytes: u64) -> u64 {
    bytes.saturating_add(MIB / 2) / MIB
}

/// `xres` as a resolution, for names that carry no tag. Width, not `yres`: cropped releases
/// are short but not narrow.
fn resolution_from_width(xres: u32) -> u16 {
    match xres {
        3200.. => 2160,
        1800.. => 1080,
        1200.. => 720,
        _ => 480,
    }
}

/// A video codec tag as the parser normalises it (`AVC1` is H.264, `H265` is HEVC).
pub(super) fn codec_from_tag(tag: &str) -> Option<Codec> {
    match tag.to_ascii_lowercase().as_str() {
        "av1" => Some(Codec::Av1),
        "hevc" | "h265" | "x265" => Some(Codec::Hevc),
        "h264" | "x264" | "avc" | "avc1" => Some(Codec::H264),
        "xvid" | "divx" => Some(Codec::Xvid),
        _ => None,
    }
}

/// A language as an ISO 639-2/B code: two-letter codes and the 639-2/T variants are folded
/// (`fr` and `fra` are `fre`, `de` and `deu` are `ger`); anything else is lower-cased.
pub(super) fn language_code(code: &str) -> String {
    let lower = code.trim().to_ascii_lowercase();
    match lower.as_str() {
        "en" => "eng",
        "fr" | "fra" => "fre",
        "de" | "deu" => "ger",
        "it" => "ita",
        "pl" => "pol",
        "es" => "spa",
        "pt" => "por",
        "ru" => "rus",
        "nl" | "nld" => "dut",
        "sv" => "swe",
        "da" => "dan",
        "no" => "nor",
        "fi" => "fin",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" | "zho" => "chi",
        "cs" | "ces" => "cze",
        "tr" => "tur",
        "hu" => "hun",
        "el" | "ell" => "gre",
        _ => return lower,
    }
    .to_owned()
}

/// The code for a language word the parser puts in `ParsedName::languages`; `multi`,
/// `dual` and `dl` are not languages.
fn language_of_word(word: &str) -> Option<&'static str> {
    Some(match word {
        "french" => "fre",
        "italian" => "ita",
        "german" => "ger",
        "polish" => "pol",
        "spanish" | "latin spanish" => "spa",
        "rus" => "rus",
        "nordic" | "norwegian" => "nor",
        "english" => "eng",
        "danish" => "dan",
        "swedish" => "swe",
        "dutch" => "dut",
        "finnish" => "fin",
        "portuguese" => "por",
        _ => return None,
    })
}

/// An English name for a language code, for messages; unknown codes stand for themselves.
pub(super) fn language_name(code: &str) -> &str {
    match code {
        "eng" => "English",
        "fre" => "French",
        "ger" => "German",
        "ita" => "Italian",
        "spa" => "Spanish",
        "por" => "Portuguese",
        "rus" => "Russian",
        "pol" => "Polish",
        _ => code,
    }
}
