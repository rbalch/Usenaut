//! Reading an NZB: the files a release was posted as.
//!
//! An NZB's `<head>` carries values that look like per-account watermarks, so nothing from it
//! is read. Subjects are untrusted text; they are only split, never interpreted.

use roxmltree::{Document, Node, ParsingOptions};
use std::cmp::Ordering;

use super::PostedFile;
use crate::error::{Error, Result};

/// Parse options for every document NZBGeek sends: NZBs declare a DTD, which is never fetched.
pub(super) fn options<'a>() -> ParsingOptions<'a> {
    ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    }
}

/// The files of an NZB, largest first: most parts, then most bytes, then the name that sorts
/// first. (A committed NZB may be cut to a few segments per file, so the part count, which a
/// full NZB shares, comes before the byte total.)
pub fn parse_nzb(xml: &str) -> Result<Vec<PostedFile>> {
    let doc = Document::parse_with_options(xml, options()).map_err(|_| unreadable())?;
    files_of(&doc)
}

pub(super) fn unreadable() -> Error {
    Error::IndexerRequest {
        message: "the answer is not the XML expected".to_owned(),
    }
}

/// The files of an already-parsed NZB document, largest first.
pub(super) fn files_of(doc: &Document<'_>) -> Result<Vec<PostedFile>> {
    let root = doc.root_element();
    if root.tag_name().name() != "nzb" {
        return Err(unreadable());
    }
    let mut files: Vec<PostedFile> = root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "file")
        .map(file_of)
        .collect();
    files.sort_by(largest_first);
    Ok(files)
}

fn largest_first(a: &PostedFile, b: &PostedFile) -> Ordering {
    b.parts
        .unwrap_or(0)
        .cmp(&a.parts.unwrap_or(0))
        .then(b.size_bytes.cmp(&a.size_bytes))
        .then_with(|| a.name.cmp(&b.name))
}

fn file_of(file: Node<'_, '_>) -> PostedFile {
    let subject = file.attribute("subject").unwrap_or_default();
    let mut groups = Vec::new();
    let mut segment_bytes: u64 = 0;
    for child in file.descendants().filter(Node::is_element) {
        match child.tag_name().name() {
            "group" => {
                let g = child.text().unwrap_or_default().trim();
                if !g.is_empty() {
                    groups.push(g.to_owned());
                }
            }
            "segment" => {
                let bytes = child
                    .attribute("bytes")
                    .and_then(|b| b.trim().parse::<u64>().ok())
                    .unwrap_or(0);
                segment_bytes = segment_bytes.saturating_add(bytes);
            }
            _ => {}
        }
    }
    let parsed = split_subject(subject);
    PostedFile {
        name: parsed.name,
        size_bytes: parsed.yenc_bytes.unwrap_or(segment_bytes),
        groups,
        parts: parsed.parts,
    }
}

struct Subject {
    name: String,
    /// The byte count after `yEnc`, when there is one.
    yenc_bytes: Option<u64>,
    /// The `N` of a trailing `(1/N)`.
    parts: Option<u32>,
}

/// The `N` of a trailing `(1/N)`.
fn trailing_parts(subject: &str) -> Option<u32> {
    let (_, n) = trailing_group(subject.trim_end())?.1;
    n.parse().ok()
}

/// Split a trailing `(digits/digits)` off `text`: what is before it, and the two numbers.
fn trailing_group(text: &str) -> Option<(&str, (&str, &str))> {
    let inner = text.strip_suffix(')')?;
    let open = inner.rfind('(')?;
    let (a, b) = inner[open + 1..].split_once('/')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    (digits(a) && digits(b)).then(|| (&text[..open], (a, b)))
}

/// The byte count that follows `yEnc` at the end of `text`, as in `yEnc  40432 (1/1)`.
fn yenc_bytes(text: &str) -> Option<u64> {
    let text = text.trim_end();
    let before_parts = match trailing_group(text) {
        Some((before, _)) => before.trim_end(),
        None => text,
    };
    let (before, number) = before_parts.rsplit_once(char::is_whitespace)?;
    if number.is_empty() || !number.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    before.trim_end().ends_with("yEnc").then_some(())?;
    number.parse().ok()
}

/// `text` without a leading `[n/m]` and the ` - ` after it.
fn without_leading_index(text: &str) -> &str {
    let rest = text.trim_start();
    let Some(inner) = rest.strip_prefix('[') else {
        return text;
    };
    let Some((index, after)) = inner.split_once(']') else {
        return text;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    match index.split_once('/') {
        Some((a, b)) if digits(a) && digits(b) => {
            let after = after.trim_start();
            after.strip_prefix('-').map_or(after, str::trim_start)
        }
        _ => text,
    }
}

/// Split a Usenet subject such as `[1/8] - "name.mkv" yEnc  6695891573 (1/9342)`.
fn split_subject(subject: &str) -> Subject {
    let parts = trailing_parts(subject);
    let quoted = subject
        .find('"')
        .zip(subject.rfind('"'))
        .filter(|(first, last)| first < last);
    let (name, after) = match quoted {
        Some((first, last)) => (
            subject[first + 1..last].trim().to_owned(),
            &subject[last + 1..],
        ),
        None => {
            let rest = without_leading_index(subject);
            let name = rest.split(" yEnc").next().unwrap_or(rest).trim().to_owned();
            (name, subject)
        }
    };
    let name = if name.is_empty() {
        subject.trim().to_owned()
    } else {
        name
    };
    Subject {
        name,
        yenc_bytes: yenc_bytes(after),
        parts,
    }
}
