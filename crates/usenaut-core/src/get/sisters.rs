//! The sister key: what makes two releases "the same release" across the episodes of a season.
//!
//! With a release group, the group is the identity: the same set posted by two uploaders, with
//! the codec spelled `H264` on some rows and `AVC1` on others, is one release. Without one, the
//! uploader and the shape of the encode stand in for it. A throwaway poster (a random-looking
//! name) is no identity, so a groupless set under such names keys by what the files are.

use crate::rank::Candidate;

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
            let throwaway = is_throwaway(&c.row.poster);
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

/// The band of the file's average bitrate, when the row says how long it runs.
fn bitrate_band(c: &Candidate) -> Option<i32> {
    let secs = c.row.runtime_secs.filter(|&s| s > 0)?;
    let bits_per_sec = c.row.raw_size.checked_mul(8)? as f64 / secs as f64;
    (bits_per_sec > 0.0).then(|| (bits_per_sec.ln() / BAND_RATIO.ln()).round() as i32)
}

impl SisterKey {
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

impl<'a> Shown<'a> {
    fn of(poster: &'a str) -> Self {
        let (display, addr) = match poster.split_once('<') {
            Some((name, rest)) => (
                name.trim().trim_matches('"').trim(),
                rest.trim_end_matches('>'),
            ),
            None => ("", poster),
        };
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
    use super::{is_throwaway, uploader_label};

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
