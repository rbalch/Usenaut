//! RAR store-mode extractor, pure Rust: reads RAR4 and RAR5 volume headers, refuses what it
//! cannot unpack, and copies a stored file across its volumes.

mod header;

use std::fmt;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Why a set cannot be unpacked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnpackError {
    Compressed,
    Encrypted,
    MultipleFiles(usize),
    /// 0-based index of the first volume missing or out of order.
    MissingVolume(usize),
    CrcMismatch,
    Unrecognised(String),
}

impl fmt::Display for UnpackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compressed => write!(f, "compressed"),
            Self::Encrypted => write!(f, "encrypted"),
            Self::MultipleFiles(n) => write!(f, "{n} files inside"),
            Self::MissingVolume(n) => write!(f, "volume {n} missing"),
            Self::CrcMismatch => write!(f, "CRC mismatch"),
            Self::Unrecognised(what) => write!(f, "unrecognised: {what}"),
        }
    }
}

impl std::error::Error for UnpackError {}

/// The one file inside a set.
#[derive(Debug, Clone, PartialEq)]
pub struct Inner {
    pub name: String,
    pub size: u64,
}

/// How many files begin in `volumes` (a file continued from the volume before does not).
fn files_starting(volumes: &[header::Volume]) -> usize {
    volumes
        .iter()
        .flat_map(|v| &v.files)
        .filter(|f| !f.split_before)
        .count()
}

fn is_encrypted(volumes: &[header::Volume]) -> bool {
    volumes
        .iter()
        .any(|v| v.headers_encrypted || v.files.iter().any(|f| f.encrypted))
}

/// Reads only `first` (a whole first volume): what is inside, or why it cannot be unpacked.
pub fn inspect(first: &Path) -> Result<Inner, UnpackError> {
    let volume = header::read(first)?;
    let volumes = [volume];
    if is_encrypted(&volumes) {
        return Err(UnpackError::Encrypted);
    }
    let n = files_starting(&volumes);
    if n > 1 {
        return Err(UnpackError::MultipleFiles(n));
    }
    let Some(file) = volumes[0].files.first() else {
        return Err(UnpackError::Unrecognised("no file inside".to_owned()));
    };
    if !file.store {
        return Err(UnpackError::Compressed);
    }
    if file.split_before {
        return Err(UnpackError::MissingVolume(0));
    }
    Ok(Inner {
        name: file.name.clone(),
        size: file.unpacked,
    })
}

/// `volumes` in order; writes the file to `out`; checks the CRC.
///
/// Everything is checked against the headers before a byte is written, in this order: encrypted,
/// more than one file, compressed, volume continuity. The CRC is last, once the bytes are
/// copied; a file that fails it is removed.
pub fn extract(volumes: &[PathBuf], out: &Path) -> Result<Inner, UnpackError> {
    if volumes.is_empty() {
        return Err(UnpackError::Unrecognised("no volumes".to_owned()));
    }
    let read: Vec<header::Volume> = volumes
        .iter()
        .map(|v| header::read(v))
        .collect::<Result<_, _>>()?;
    if is_encrypted(&read) {
        return Err(UnpackError::Encrypted);
    }
    let n = files_starting(&read);
    if n > 1 {
        return Err(UnpackError::MultipleFiles(n));
    }
    if read.iter().flat_map(|v| &v.files).any(|f| !f.store) {
        return Err(UnpackError::Compressed);
    }
    if n == 0 {
        // Every volume carries the middle of a file: the first is not here. A continuity
        // failure, so it comes after the method.
        return Err(UnpackError::MissingVolume(0));
    }
    let parts = continuity(&read)?;
    let expected = parts.last().and_then(|p| p.crc);
    let crc = match copy_out(volumes, &parts, out) {
        Ok(crc) => crc,
        Err(e) => {
            // Ignored on purpose: the copy's own error is the news; a half file is clutter.
            let _ = std::fs::remove_file(out);
            return Err(e);
        }
    };
    match expected {
        Some(want) if want == crc => Ok(Inner {
            name: parts[0].name.clone(),
            size: parts[0].unpacked,
        }),
        found => {
            // Ignored on purpose: the refusal is the news; a file that fails its CRC is not kept.
            let _ = std::fs::remove_file(out);
            Err(match found {
                Some(_) => UnpackError::CrcMismatch,
                None => UnpackError::Unrecognised("no CRC32 to check".to_owned()),
            })
        }
    }
}

/// The file's part in each volume, once the volumes are known to follow one another from the
/// start of the file to its end.
fn continuity(read: &[header::Volume]) -> Result<Vec<header::Entry>, UnpackError> {
    let mut parts: Vec<header::Entry> = Vec::new();
    let mut consumed = 0_u64;
    for (k, volume) in read.iter().enumerate() {
        if volume.number.is_some_and(|number| number != k as u64) {
            return Err(UnpackError::MissingVolume(k));
        }
        let [part] = volume.files.as_slice() else {
            return Err(UnpackError::MissingVolume(k));
        };
        if part.split_before != (k > 0) {
            return Err(UnpackError::MissingVolume(k));
        }
        if let Some(first) = parts.first()
            && (first.name != part.name || first.unpacked != part.unpacked)
        {
            return Err(UnpackError::MissingVolume(k));
        }
        consumed = consumed.saturating_add(part.packed);
        parts.push(part.clone());
        if !part.split_after {
            if consumed < part.unpacked {
                return Err(UnpackError::MissingVolume(k));
            }
            if consumed > part.unpacked {
                return Err(UnpackError::Unrecognised("sizes disagree".to_owned()));
            }
            if k + 1 != read.len() {
                return Err(UnpackError::Unrecognised(
                    "volumes after the end".to_owned(),
                ));
            }
            return Ok(parts);
        }
    }
    Err(UnpackError::MissingVolume(read.len()))
}

/// Copy each part's stored bytes, in order, into `out`; the CRC32 of what was copied.
fn copy_out(volumes: &[PathBuf], parts: &[header::Entry], out: &Path) -> Result<u32, UnpackError> {
    let io = |e: std::io::Error| UnpackError::Unrecognised(format!("cannot write the file: {e}"));
    let mut sink = std::io::BufWriter::new(std::fs::File::create(out).map_err(io)?);
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0_u8; 256 * 1024];
    for (path, part) in volumes.iter().zip(parts) {
        let mut file = std::fs::File::open(path)
            .map_err(|e| UnpackError::Unrecognised(format!("cannot read volume: {e}")))?;
        file.seek(SeekFrom::Start(part.data_at))
            .map_err(|e| UnpackError::Unrecognised(format!("cannot read volume: {e}")))?;
        let mut left = part.packed;
        while left > 0 {
            let want = usize::try_from(left).unwrap_or(buf.len()).min(buf.len());
            file.read_exact(&mut buf[..want])
                .map_err(|_| UnpackError::Unrecognised("truncated volume".to_owned()))?;
            hasher.update(&buf[..want]);
            sink.write_all(&buf[..want]).map_err(io)?;
            left -= want as u64;
        }
    }
    sink.flush().map_err(io)?;
    sink.get_ref().sync_all().map_err(io)?;
    Ok(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use header::{Entry, Volume};

    fn part(name: &str, packed: u64, unpacked: u64, before: bool, after: bool) -> Entry {
        Entry {
            name: name.to_owned(),
            packed,
            unpacked,
            store: true,
            crc: Some(0),
            split_before: before,
            split_after: after,
            encrypted: false,
            data_at: 0,
        }
    }

    fn volume(number: Option<u64>, entry: Entry) -> Volume {
        Volume {
            headers_encrypted: false,
            number,
            files: vec![entry],
        }
    }

    /// Three volumes of a file of 30 bytes, 10 each.
    fn three() -> Vec<Volume> {
        vec![
            volume(Some(0), part("f", 10, 30, false, true)),
            volume(Some(1), part("f", 10, 30, true, true)),
            volume(Some(2), part("f", 10, 30, true, false)),
        ]
    }

    #[test]
    fn volumes_that_follow_one_another_are_the_files_parts() {
        let parts = continuity(&three());
        assert_eq!(parts.map(|p| p.len()), Ok(3));
        // A set that does not say its volumes' numbers is trusted on its sizes.
        let mut unnumbered = three();
        for v in &mut unnumbered {
            v.number = None;
        }
        assert_eq!(continuity(&unnumbered).map(|p| p.len()), Ok(3));
    }

    #[test]
    fn a_volume_whose_number_is_not_its_place_is_missing_whatever_the_sizes_say() {
        let mut v = three();
        v[1].number = Some(2);
        assert_eq!(continuity(&v), Err(UnpackError::MissingVolume(1)));
        let mut v = three();
        v[2].number = Some(0);
        assert_eq!(continuity(&v), Err(UnpackError::MissingVolume(2)));
    }

    #[test]
    fn a_volume_of_another_file_or_size_does_not_continue_the_first() {
        let mut v = three();
        v[1].files[0].name = "g".to_owned();
        assert_eq!(continuity(&v), Err(UnpackError::MissingVolume(1)));
        let mut v = three();
        v[2].files[0].unpacked = 31;
        assert_eq!(continuity(&v), Err(UnpackError::MissingVolume(2)));
    }

    #[test]
    fn without_volume_numbers_packed_sizes_that_stop_short_are_a_missing_volume() {
        let mut v = three();
        for volume in &mut v {
            volume.number = None;
        }
        // The middle volume is gone: the last one ends the file with 10 bytes too few.
        v.remove(1);
        assert_eq!(continuity(&v), Err(UnpackError::MissingVolume(1)));
    }

    #[test]
    fn more_stored_bytes_than_the_file_has_is_not_a_missing_volume() {
        let mut v = three();
        v[2].files[0].packed = 11;
        assert_eq!(
            continuity(&v),
            Err(UnpackError::Unrecognised("sizes disagree".to_owned()))
        );
    }

    #[test]
    fn a_volume_after_the_end_of_the_file_is_refused() {
        let mut v = three();
        v.push(volume(Some(3), part("f", 10, 30, true, false)));
        v[2].files[0].split_after = false;
        assert_eq!(
            continuity(&v),
            Err(UnpackError::Unrecognised(
                "volumes after the end".to_owned()
            ))
        );
    }

    #[test]
    fn a_set_that_stops_before_the_file_ends_misses_the_next_volume() {
        assert_eq!(
            continuity(&three()[..2]),
            Err(UnpackError::MissingVolume(2))
        );
    }

    #[test]
    fn a_volume_with_no_file_or_two_is_missing() {
        let mut v = three();
        v[1].files.clear();
        assert_eq!(continuity(&v), Err(UnpackError::MissingVolume(1)));
        let mut v = three();
        let again = v[1].files[0].clone();
        v[1].files.push(again);
        assert_eq!(continuity(&v), Err(UnpackError::MissingVolume(1)));
    }
}
