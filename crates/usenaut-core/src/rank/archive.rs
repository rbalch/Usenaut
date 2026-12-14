//! RAR sets: archive volumes grouped into one candidate per set, and ranked as such.
//!
//! Easynews lists every volume of a set as its own row (hundreds for one film). A set is
//! the volumes of one name from one poster; it is judged as a whole. Set names, posters and
//! subjects are untrusted text: they are compared and displayed, never obeyed.

use std::collections::{HashMap, HashSet};

use crate::config::BehaviourConfig;
use crate::easynews::Row;
use crate::prefs::VideoPrefs;
use crate::request::Request;

use super::filter::TITLE_MISMATCH;
use super::filter::{reasons, set_title_matches};
use super::{Candidate, Dropped, Ranking, rank_candidates};

/// One RAR set: the distinct volumes of one name from one poster.
#[derive(Debug, Clone)] // Row holds a Secret, which has no PartialEq
pub struct ArchiveSet {
    pub name: String,
    pub poster: String,
    /// Distinct, in volume order: `.rar`, `.r00` ... `.r99`, `.s00` ...; `.partN.rar` by N;
    /// `.001`, `.002` ... by number.
    pub volumes: Vec<Row>,
    pub size_bytes: u64,
    pub passworded: bool,
}

/// The sets found in a page of archive rows, and the rows that are not RAR volumes with why.
#[derive(Debug, Clone)]
pub struct Grouped {
    pub sets: Vec<ArchiveSet>,
    pub skipped: Vec<(Row, String)>,
}

/// Why a row that is not a RAR volume is left out.
const NOT_A_VOLUME: &str = "not a RAR volume";

/// A volume's place in its set: its kind (`.rar` first, then `.rNN`, `.sNN`, `.NNN`), then
/// its number.
type VolumeKey = (u8, u64);

/// The set a volume belongs to (its `fn` without a trailing `.partN`) and its place in that
/// set; `None` when `extension` is not a RAR volume's.
fn volume_of<'a>(name: &'a str, extension: &str) -> Option<(&'a str, VolumeKey)> {
    let ext = extension.strip_prefix('.')?.to_ascii_lowercase();
    // Only `.partN.rar` names a part; `Film.part1.r00` is a set called `Film.part1`.
    let (set, part) = if ext == "rar" {
        strip_part(name)
    } else {
        (name, None)
    };
    let numbered = |digits: &str, min_len: usize| {
        (digits.len() >= min_len && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse::<u64>().ok())
            .flatten()
    };
    let key = if ext == "rar" {
        (0, part.unwrap_or(0))
    } else if let Some(n) = ext.strip_prefix('r').and_then(|d| numbered(d, 2)) {
        (1, n)
    } else if let Some(n) = ext.strip_prefix('s').and_then(|d| numbered(d, 2)) {
        (2, n)
    } else {
        (3, numbered(&ext, 3)?)
    };
    Some((set, key))
}

/// `name` without a trailing `.partN` (any number of digits, `part` in any case), and N. The
/// rest of the name keeps its case.
fn strip_part(name: &str) -> (&str, Option<u64>) {
    // ASCII lower-casing keeps byte offsets, so the index is good for `name` too.
    let lower = name.to_ascii_lowercase();
    if let Some(at) = lower.rfind(".part")
        && let digits = &lower[at + 5..]
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n) = digits.parse::<u64>()
    {
        return (&name[..at], Some(n));
    }
    (name, None)
}

/// Group archive rows into one [`ArchiveSet`] per (set name, poster), in order of first
/// sight. The same (fn, extension) seen twice counts once. Rows that are not RAR volumes
/// are skipped, with the reason `not a RAR volume`.
pub fn group_sets(rows: &[Row]) -> Grouped {
    let mut sets: Vec<(ArchiveSet, Vec<VolumeKey>)> = Vec::new();
    let mut at: HashMap<(String, String), usize> = HashMap::new();
    let mut seen: HashSet<(String, String, String)> = HashSet::new();
    let mut skipped = Vec::new();
    for row in rows {
        let Some((set_name, key)) = volume_of(&row.name, &row.extension) else {
            skipped.push((row.clone(), NOT_A_VOLUME.to_owned()));
            continue;
        };
        // The same file again (pages overlap, reposts) adds nothing.
        if !seen.insert((row.name.clone(), row.extension.clone(), row.poster.clone())) {
            continue;
        }
        let i = *at
            .entry((set_name.to_owned(), row.poster.clone()))
            .or_insert_with(|| {
                sets.push((
                    ArchiveSet {
                        name: set_name.to_owned(),
                        poster: row.poster.clone(),
                        volumes: Vec::new(),
                        size_bytes: 0,
                        passworded: false,
                    },
                    Vec::new(),
                ));
                sets.len() - 1
            });
        let (set, keys) = &mut sets[i];
        set.size_bytes = set.size_bytes.saturating_add(row.raw_size);
        set.passworded |= row.passwd;
        set.volumes.push(row.clone());
        keys.push(key);
    }
    let sets = sets
        .into_iter()
        .map(|(mut set, keys)| {
            let mut ordered: Vec<(VolumeKey, Row)> = keys.into_iter().zip(set.volumes).collect();
            ordered.sort_by_key(|(key, _)| *key);
            set.volumes = ordered.into_iter().map(|(_, row)| row).collect();
            set
        })
        .collect();
    Grouped { sets, skipped }
}

/// The text between the first pair of quotes in a subject: the volume's file name.
pub(super) fn quoted_file(subject: &str) -> Option<&str> {
    let rest = &subject[subject.find('"')? + 1..];
    Some(&rest[..rest.find('"')?])
}

/// The text before a subject's first quote: the poster's prefix (`HD_esp[001/193] - `).
pub(super) fn subject_prefix(subject: &str) -> &str {
    subject.find('"').map_or("", |i| &subject[..i])
}

/// Where the closing `(<inner>.<ext> AutoUnRAR)` parenthetical of `subject` opens. The inner
/// name may hold parentheses of its own (`(USA).mp4`), so the match is balanced from the end.
fn mark_start(subject: &str) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, c) in subject.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// The (set name, poster) pairs that video rows say Easynews unpacked: a subject ending in
/// `(<inner>.<ext> AutoUnRAR)` that names, earlier, a volume file of the set.
fn unpacked_sets(video_rows: &[Row]) -> HashSet<(String, String)> {
    let mut out = HashSet::new();
    for row in video_rows {
        let subject = row.subject.trim_end();
        if !subject.ends_with("AutoUnRAR)") {
            continue;
        }
        // Only the text before the parenthetical: the unpacked file's own name is not a volume.
        let Some(cut) = mark_start(subject) else {
            continue;
        };
        for (i, piece) in subject[..cut].split('"').enumerate() {
            // Odd pieces sit between quotes; the rest holds bare file names.
            let names: Vec<&str> = if i % 2 == 1 {
                vec![piece]
            } else {
                piece.split_whitespace().collect()
            };
            for file in names {
                if let Some((name, ext)) = file.rsplit_once('.')
                    && let Some((set, _)) = volume_of(name, &format!(".{ext}"))
                {
                    out.insert((set.to_owned(), row.poster.clone()));
                }
            }
        }
    }
    out
}

/// Filter, score and sort `sets` for `request` as [`super::rank`] does video rows. A set is
/// dropped as `passworded` (any volume is), as `unpacked by Easynews` when one of
/// `video_rows` says Easynews unpacked it, and for every hard rule it fails: with the title
/// check loosened for sets. A set's own `aliases` (the words of the queries that found it, by
/// its first volume's hash) are titles it may be named by as well as the request's.
pub fn rank_sets(
    sets: &[ArchiveSet],
    video_rows: &[Row],
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
    aliases: &HashMap<String, Vec<String>>,
) -> Ranking {
    let unpacked = unpacked_sets(video_rows);
    let candidates = sets.iter().filter_map(Candidate::from_set).collect();
    let why = |c: &Candidate| {
        let mut why = Vec::new();
        if let Some(set) = &c.archive {
            if set.passworded {
                why.push("passworded".to_owned());
            }
            if unpacked.contains(&(set.name.clone(), set.poster.clone())) {
                why.push("unpacked by Easynews".to_owned());
            }
        }
        let mut rest = reasons(c, request, prefs);
        if let Some(set) = &c.archive
            && let Some(own) = aliases.get(&c.row.hash)
            && set_title_matches(set, &request.title, own)
        {
            rest.retain(|r| r != TITLE_MISMATCH);
        }
        why.extend(rest);
        why
    };
    rank_candidates(candidates, request, prefs, behaviour, why, &HashMap::new())
}

/// Rank the archive rows of one search as sets: group them, rank the sets, and list every row
/// that is not a RAR volume after the dropped sets, with the reason `not a RAR volume`.
/// `video_rows` are the video rows of the same results, for the unpacked check.
pub fn rank_archive_rows(
    rows: &[Row],
    video_rows: &[Row],
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
) -> Ranking {
    let grouped = group_sets(rows);
    let mut ranking = rank_sets(
        &grouped.sets,
        video_rows,
        request,
        prefs,
        behaviour,
        &HashMap::new(),
    );
    ranking
        .dropped
        .extend(grouped.skipped.iter().map(|(row, why)| Dropped {
            candidate: Candidate::from_row(row),
            reasons: vec![why.clone()],
        }));
    ranking
}
