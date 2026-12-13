//! Prefs editing: typed operations applied with `toml_edit`, validated by the loader that
//! will read the result. Usenaut writes `prefs/video.toml`, `prefs/music.toml` and
//! `config.toml` `[behaviour]`, and nothing else.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use toml_edit::{Array, Decor, DocumentMut, Item, Table, Value};

use crate::config::{Config, describe_toml_error};
use crate::error::Error;
use crate::prefs::{MusicPrefs, VideoPrefs};

/// The shipped example video prefs: where a missing `prefs/video.toml` starts.
const EXAMPLE_VIDEO_PREFS: &str = include_str!("../../../docs/examples/prefs/video.toml");

/// `config.toml` tables Usenaut never edits.
const PLUMBING: [&str; 6] = [
    "llm",
    "downloads",
    "easynews",
    "indexer",
    "metadata",
    "secrets",
];

/// Which file an operation edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Video,
    Music,
    Behaviour,
}

/// One edit to one key. The key names its file (see [`target_of`]).
#[derive(Debug, Clone)] // toml_edit::Value has no PartialEq
pub enum EditOp {
    Set {
        key: String,
        value: toml_edit::Value,
    },
    Remove {
        key: String,
        item: toml_edit::Value,
    },
    Insert {
        key: String,
        item: toml_edit::Value,
        at: Option<usize>,
    },
    Move {
        key: String,
        item: toml_edit::Value,
        to: usize,
    },
}

/// A proposed rewrite of one file. Nothing is written until [`apply`].
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub target: Target,
    pub path: PathBuf,
    pub before: String,
    pub after: String,
    pub new_file: bool,
}

impl Proposal {
    /// A unified diff of the change, three lines of context.
    pub fn diff(&self) -> String {
        let path = self.path.display().to_string();
        // A config.toml edit shows only `[behaviour]`: the rest of that file is plumbing and
        // its lines must not reach the screen as diff context.
        if self.target != Target::Behaviour {
            return unified(&self.before, &self.after, &path);
        }
        // `propose` parsed both texts, so extracting the section cannot fail here.
        let before = behaviour_section(&self.path, &self.before).unwrap_or_default();
        let after = behaviour_section(&self.path, &self.after).unwrap_or_default();
        let diff = unified(&before, &after, &path);
        // Hunk numbers count lines of the section; shift them to lines of the file.
        let from = header_line(&self.before).saturating_sub(header_line(&before));
        let to = header_line(&self.after).saturating_sub(header_line(&after));
        diff.lines()
            .map(|line| shift_hunk(line, from, to).unwrap_or_else(|| line.to_owned()))
            .fold(String::new(), |mut acc, line| {
                acc.push_str(&line);
                acc.push('\n');
                acc
            })
    }
}

fn unified(before: &str, after: &str, path: &str) -> String {
    similar::TextDiff::from_lines(before, after)
        .unified_diff()
        .context_radius(3)
        .header(path, path)
        .to_string()
}

/// The 0-based line of the `[behaviour]` header in `text`; 0 when there is none.
fn header_line(text: &str) -> usize {
    text.lines()
        .position(|l| l.trim_start().starts_with("[behaviour]"))
        .unwrap_or(0)
}

/// Add line offsets to a `@@ -a,b +c,d @@` header.
fn shift_hunk(line: &str, from: usize, to: usize) -> Option<String> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, tail) = rest.split_once(" @@")?;
    let shift = |range: &str, by: usize| -> Option<String> {
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        let start: usize = start.parse().ok()?;
        Some(format!("{},{count}", start + by))
    };
    Some(format!(
        "@@ -{} +{} @@{tail}",
        shift(old, from)?,
        shift(new, to)?
    ))
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("{0} is not editable by Usenaut: edit the file by hand")]
    NotEditable(String),
    #[error("{0} is not a setting Usenaut knows")]
    UnknownKey(String),
    #[error("{item} is not in {key}")]
    NotInList { key: String, item: String },
    #[error("{0}")]
    Invalid(String),
    #[error("{} changed on disk since it was read: nothing was written", .0.display())]
    ChangedOnDisk(PathBuf),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

impl EditOp {
    fn key(&self) -> &str {
        match self {
            Self::Set { key, .. }
            | Self::Remove { key, .. }
            | Self::Insert { key, .. }
            | Self::Move { key, .. } => key,
        }
    }
}

/// Which file a key edits. Plumbing (every `config.toml` table but `[behaviour]`, and
/// secrets) is refused.
pub fn target_of(key: &str) -> Result<Target, EditError> {
    let first = key.split('.').next().unwrap_or_default();
    if key.starts_with("behaviour.") {
        Ok(Target::Behaviour)
    } else if key.starts_with("music.") {
        Ok(Target::Music)
    } else if PLUMBING.contains(&first) {
        Err(EditError::NotEditable(key.to_owned()))
    } else {
        Ok(Target::Video)
    }
}

fn file_path(config_dir: &Path, target: Target) -> PathBuf {
    match target {
        Target::Video => config_dir.join("prefs").join("video.toml"),
        Target::Music => config_dir.join("prefs").join("music.toml"),
        Target::Behaviour => config_dir.join("config.toml"),
    }
}

fn io_at(verb: &str, path: &Path, e: &std::io::Error) -> EditError {
    EditError::Io(std::io::Error::new(
        e.kind(),
        format!("cannot {verb} {}: {e}", path.display()),
    ))
}

/// Parse a file's text. A failure names the path, line and column only: the source line
/// may be plumbing (a URL) and is never quoted.
fn parse_doc(path: &Path, text: &str) -> Result<DocumentMut, EditError> {
    text.parse().map_err(|e: toml_edit::TomlError| {
        let at = e.span().map_or(0, |s| s.start.min(text.len()));
        let line = text[..at].matches('\n').count() + 1;
        let column = text[..at]
            .rsplit('\n')
            .next()
            .map_or(0, |l| l.chars().count())
            + 1;
        EditError::Invalid(format!(
            "{} is not valid TOML (line {line}, column {column})",
            path.display()
        ))
    })
}

/// Only the `[behaviour]` table of a `config.toml`'s text: the rest is plumbing. A file with
/// no such table gives the empty string.
pub fn behaviour_section(path: &Path, text: &str) -> Result<String, EditError> {
    let doc = parse_doc(path, text)?;
    let mut only = DocumentMut::new();
    if let Some(item) = doc.get("behaviour") {
        only.insert("behaviour", item.clone());
    }
    // A new table is written after a blank line; the section starts at its header.
    Ok(only.to_string().trim_start_matches('\n').to_owned())
}

/// One prefs file as `usenaut prefs show` prints it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub path: PathBuf,
    /// The text to print; `None` when the file is missing and the defaults apply. For
    /// [`Target::Behaviour`] it is only the `[behaviour]` table.
    pub text: Option<String>,
}

/// Read the file a target edits, ready to print.
pub fn show(config_dir: &Path, target: Target) -> Result<Shown, EditError> {
    let path = file_path(config_dir, target);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) if target == Target::Behaviour => Some(behaviour_section(&path, &text)?),
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(io_at("read", &path, &e)),
    };
    Ok(Shown { path, text })
}

/// Read a command-line value as TOML (`15`, `true`, `'["a","b"]'`); text that is not a
/// TOML value is a string.
pub fn parse_value(text: &str) -> Value {
    text.parse::<Value>().unwrap_or_else(|_| Value::from(text))
}

/// The list a loader uses for a key the user's file omits, if the key is a known list.
fn default_list(target: Target, parts: &[String]) -> Option<Array> {
    let mut list = match target {
        Target::Video => {
            let doc: DocumentMut = EXAMPLE_VIDEO_PREFS.parse().ok()?;
            let mut item = doc.as_item();
            for part in parts {
                item = item.get(part)?;
            }
            item.as_array()?.clone()
        }
        Target::Music => match parts.join(".").as_str() {
            "quality.formats" => Array::from_iter(
                MusicPrefs::default()
                    .quality
                    .formats
                    .iter()
                    .map(String::as_str),
            ),
            "quality.bitrate" => Array::from_iter(
                MusicPrefs::default()
                    .quality
                    .bitrate
                    .iter()
                    .map(String::as_str),
            ),
            _ => return None,
        },
        Target::Behaviour => return None,
    };
    for item in list.iter_mut() {
        *item.decor_mut() = Decor::default();
    }
    list.fmt();
    Some(list)
}

/// The key as the file itself spells it: `music.` is only a routing prefix.
fn path_in_file(target: Target, key: &str) -> Result<Vec<String>, EditError> {
    let inner = match target {
        Target::Music => key.strip_prefix("music.").unwrap_or(key),
        Target::Video | Target::Behaviour => key,
    };
    let parts: Vec<String> = inner.split('.').map(str::to_owned).collect();
    if parts.iter().any(String::is_empty) {
        return Err(EditError::Invalid(format!("{key} is not a valid key")));
    }
    Ok(parts)
}

/// Apply `ops` in memory and return one proposal per changed file.
pub fn propose(config_dir: &Path, ops: &[EditOp]) -> Result<Vec<Proposal>, EditError> {
    // Route every key first: a refused key must fail before any file is read.
    let mut groups: Vec<(Target, Vec<&EditOp>)> = Vec::new();
    for op in ops {
        let target = target_of(op.key())?;
        match groups.iter_mut().find(|(t, _)| *t == target) {
            Some((_, list)) => list.push(op),
            None => groups.push((target, vec![op])),
        }
    }
    let mut proposals = Vec::new();
    for (target, list) in groups {
        let path = file_path(config_dir, target);
        let (before, new_file) = match std::fs::read_to_string(&path) {
            Ok(text) => (text, false),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let start = if target == Target::Video {
                    EXAMPLE_VIDEO_PREFS.to_owned()
                } else {
                    String::new()
                };
                (start, true)
            }
            Err(e) => return Err(io_at("read", &path, &e)),
        };
        let mut doc = parse_doc(&path, &before)?;
        for op in &list {
            apply_op(&mut doc, target, op)?;
        }
        let after = doc.to_string();
        validate(target, &after, &list)?;
        if after == before {
            continue;
        }
        proposals.push(Proposal {
            target,
            path,
            before,
            after,
            new_file,
        });
    }
    Ok(proposals)
}

fn validate(target: Target, text: &str, ops: &[&EditOp]) -> Result<(), EditError> {
    let message = match target {
        Target::Video => VideoPrefs::from_toml_str(text).err().map(rejection),
        Target::Behaviour => Config::from_toml_str(text).err().map(rejection),
        Target::Music => toml::from_str::<MusicPrefs>(text)
            .err()
            .map(|e| describe_toml_error(text, &e)),
    };
    let Some(message) = message else {
        return Ok(());
    };
    if message.contains("unknown field") {
        let named = ops.iter().find(|op| {
            let last = op.key().rsplit('.').next().unwrap_or_default();
            message.contains(&format!("`{last}`"))
        });
        let key = named.or(ops.first()).map_or("", |op| op.key());
        return Err(EditError::UnknownKey(key.to_owned()));
    }
    Err(EditError::Invalid(message))
}

fn rejection(e: Error) -> String {
    match e {
        Error::Parse { message, .. } => message,
        Error::Invalid { key, reason, .. } => format!("`{key}` {reason}"),
        other => other.to_string(),
    }
}

/// A value's text with its formatting ignored, nested arrays included.
fn canonical(value: &Value) -> String {
    let mut copy = value.clone();
    normalise(&mut copy);
    copy.decorated("", "").to_string()
}

fn normalise(value: &mut Value) {
    if let Value::Array(array) = value {
        for inner in array.iter_mut() {
            normalise(inner);
        }
        array.fmt();
    }
}

fn apply_op(doc: &mut DocumentMut, target: Target, op: &EditOp) -> Result<(), EditError> {
    let key = op.key();
    let mut parts = path_in_file(target, key)?;
    let leaf = parts.pop().unwrap_or_default();
    let mut table: &mut dyn toml_edit::TableLike = doc.as_table_mut();
    for part in &parts {
        if table.get(part).is_none() {
            let mut created = Table::new();
            created.set_implicit(true);
            table.insert(part, Item::Table(created));
        }
        table = table
            .get_mut(part)
            .and_then(Item::as_table_like_mut)
            .ok_or_else(|| EditError::Invalid(format!("{key}: {part} is not a table")))?;
    }
    if !matches!(op, EditOp::Set { .. }) && table.get(&leaf).is_none() {
        let mut full = parts.clone();
        full.push(leaf.clone());
        let seed = default_list(target, &full);
        match (op, seed) {
            (_, Some(list)) => {
                table.insert(&leaf, Item::Value(Value::Array(list)));
            }
            (EditOp::Insert { .. }, None) => {
                table.insert(&leaf, Item::Value(Value::Array(Array::new())));
            }
            _ => {}
        }
    }
    match op {
        EditOp::Set { value, .. } => {
            let mut new = value.clone();
            normalise(&mut new);
            match table.get_mut(&leaf) {
                Some(Item::Value(old)) => {
                    *new.decor_mut() = old.decor().clone();
                    *old = new;
                }
                Some(slot) => *slot = Item::Value(new),
                None => {
                    table.insert(&leaf, Item::Value(new));
                }
            }
        }
        EditOp::Remove { item, .. } => {
            let array = array_at(table, &leaf, key, item)?;
            let at = position(array, item, key)?;
            array.remove(at);
            array.fmt();
        }
        EditOp::Insert { item, at, .. } => {
            let mut new = item.clone();
            normalise(&mut new);
            let array = array_at(table, &leaf, key, item)?;
            match at {
                Some(i) if *i < array.len() => array.insert(*i, new),
                _ => array.push(new),
            }
            array.fmt();
        }
        EditOp::Move { item, to, .. } => {
            let array = array_at(table, &leaf, key, item)?;
            let from = position(array, item, key)?;
            let moved = array.remove(from);
            let to = (*to).min(array.len());
            array.insert(to, moved);
            array.fmt();
        }
    }
    Ok(())
}

fn array_at<'a>(
    table: &'a mut dyn toml_edit::TableLike,
    leaf: &str,
    key: &str,
    item: &Value,
) -> Result<&'a mut Array, EditError> {
    let not_in_list = || EditError::NotInList {
        key: key.to_owned(),
        item: canonical(item),
    };
    match table.get_mut(leaf) {
        None => Err(not_in_list()),
        Some(slot) => slot
            .as_value_mut()
            .and_then(Value::as_array_mut)
            .ok_or_else(|| EditError::Invalid(format!("{key} is not a list"))),
    }
}

fn position(array: &Array, item: &Value, key: &str) -> Result<usize, EditError> {
    let wanted = canonical(item);
    array
        .iter()
        .position(|v| canonical(v) == wanted)
        .ok_or_else(|| EditError::NotInList {
            key: key.to_owned(),
            item: wanted,
        })
}

/// Write each proposal atomically, keeping a `.bak` of an existing file.
pub fn apply(proposals: &[Proposal]) -> Result<(), EditError> {
    // Check everything first so a refusal writes nothing at all.
    for p in proposals {
        let unchanged = match std::fs::read_to_string(&p.path) {
            Ok(text) => !p.new_file && text == p.before,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => p.new_file,
            Err(e) => return Err(io_at("read", &p.path, &e)),
        };
        if !unchanged {
            return Err(EditError::ChangedOnDisk(p.path.clone()));
        }
    }
    for p in proposals {
        write_one(p).map_err(|e| io_at("write", &p.path, &e))?;
    }
    Ok(())
}

fn write_one(p: &Proposal) -> std::io::Result<()> {
    // A symlinked file (home-manager) is written through: the target is replaced, the link
    // stays, and the temporary file and the `.bak` sit beside the target.
    let real = if p.new_file {
        p.path.clone()
    } else {
        std::fs::canonicalize(&p.path)?
    };
    let dir = real.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mode = if p.new_file {
        0o644
    } else {
        std::fs::metadata(&real)?.permissions().mode() & 0o7777
    };
    let name = real
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !p.new_file {
        std::fs::copy(&real, dir.join(format!("{name}.bak")))?;
    }
    let tmp = dir.join(format!(".{name}.tmp{}", std::process::id()));
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        file.write_all(p.after.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp, &real)?;
        std::fs::File::open(dir)?.sync_all()
    })();
    if written.is_err() {
        // Ignored on purpose: the write error is the one worth reporting.
        let _ = std::fs::remove_file(&tmp);
    }
    written
}
