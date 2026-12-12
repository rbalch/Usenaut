//! RAR4 and RAR5 volume headers: just enough to find the files in a volume, where their
//! stored bytes lie, and what must hold for them to be copied out. Everything read here is
//! untrusted: every size is bounds-checked and nothing is allocated from a size the volume
//! claims without a cap.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::UnpackError;

const RAR4_SIGNATURE: &[u8] = b"Rar!\x1a\x07\x00";
const RAR5_SIGNATURE: &[u8] = b"Rar!\x1a\x07\x01\x00";
/// The largest header either format may have (RAR5 documents 2 MiB).
const MAX_HEADER: u64 = 2 * 1024 * 1024;

/// One file's part in one volume.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Entry {
    pub name: String,
    /// Bytes of it stored in this volume.
    pub packed: u64,
    /// The whole file's size.
    pub unpacked: u64,
    pub store: bool,
    /// CRC32 as the header holds it: of the whole file in the last volume, of this part in
    /// the others.
    pub crc: Option<u32>,
    pub split_before: bool,
    pub split_after: bool,
    pub encrypted: bool,
    /// Where the stored bytes begin in the volume file.
    pub data_at: u64,
}

/// What one volume says.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Volume {
    /// The headers themselves are encrypted: nothing past the first block can be read.
    pub headers_encrypted: bool,
    /// The volume's own number (0 for the first): always known for RAR5, and for RAR4 when
    /// its end block says (flag 0x0008).
    pub number: Option<u64>,
    /// Files, not directories, in order.
    pub files: Vec<Entry>,
}

fn unreadable(e: impl std::fmt::Display) -> UnpackError {
    UnpackError::Unrecognised(format!("cannot read volume: {e}"))
}

fn bad(what: &str) -> UnpackError {
    UnpackError::Unrecognised(what.to_owned())
}

/// Read the headers of the volume at `path`.
pub(super) fn read(path: &Path) -> Result<Volume, UnpackError> {
    let file = File::open(path).map_err(unreadable)?;
    let len = file.metadata().map_err(unreadable)?.len();
    let mut reader = BufReader::new(file);
    let mut signature = [0_u8; 8];
    let got = read_up_to(&mut reader, &mut signature).map_err(unreadable)?;
    if got >= RAR5_SIGNATURE.len() && signature[..] == *RAR5_SIGNATURE {
        read_rar5(&mut reader, len)
    } else if got >= RAR4_SIGNATURE.len() && signature[..RAR4_SIGNATURE.len()] == *RAR4_SIGNATURE {
        read_rar4(&mut reader, len)
    } else {
        Err(bad("not a RAR volume"))
    }
}

/// Fill `buf` as far as the file goes; how many bytes it got.
fn read_up_to(reader: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut at = 0;
    while at < buf.len() {
        let n = reader.read(&mut buf[at..])?;
        if n == 0 {
            break;
        }
        at += n;
    }
    Ok(at)
}

fn seek(reader: &mut BufReader<File>, to: u64) -> Result<(), UnpackError> {
    reader
        .seek(SeekFrom::Start(to))
        .map(|_| ())
        .map_err(unreadable)
}

fn read_exact(reader: &mut impl Read, buf: &mut [u8]) -> Result<(), UnpackError> {
    reader.read_exact(buf).map_err(|_| bad("truncated volume"))
}

/// Little-endian fields of a header, read in order and bounds-checked.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], UnpackError> {
        let end = self.at.checked_add(n).ok_or_else(|| bad("bad header"))?;
        let got = self
            .bytes
            .get(self.at..end)
            .ok_or_else(|| bad("header too short"))?;
        self.at = end;
        Ok(got)
    }

    fn u8(&mut self) -> Result<u8, UnpackError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, UnpackError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, UnpackError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A RAR5 variable-length integer: 7 bits a byte, low first, high bit set to go on.
    fn vint(&mut self) -> Result<u64, UnpackError> {
        let mut value = 0_u64;
        for shift in (0..70).step_by(7) {
            let byte = self.u8()?;
            if shift < 64 {
                value |= u64::from(byte & 0x7f) << shift;
            }
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(bad("bad integer in a header"))
    }
}

fn read_rar4(reader: &mut BufReader<File>, len: u64) -> Result<Volume, UnpackError> {
    let mut volume = Volume {
        headers_encrypted: false,
        number: None,
        files: Vec::new(),
    };
    let mut pos = RAR4_SIGNATURE.len() as u64;
    while pos.checked_add(7).is_some_and(|end| end <= len) {
        seek(reader, pos)?;
        let mut head = [0_u8; 7];
        read_exact(reader, &mut head)?;
        let stored_crc = u16::from_le_bytes([head[0], head[1]]);
        let kind = head[2];
        let flags = u16::from_le_bytes([head[3], head[4]]);
        let size = u64::from(u16::from_le_bytes([head[5], head[6]]));
        if size < 7 {
            return Err(bad("bad header size"));
        }
        let mut block = vec![0_u8; size as usize];
        block[..7].copy_from_slice(&head);
        read_exact(reader, &mut block[7..])?;
        if (crc32fast::hash(&block[2..]) & 0xffff) as u16 != stored_crc {
            return Err(bad("header CRC"));
        }
        let mut data = 0_u64;
        match kind {
            // The main header: with encrypted headers nothing after it can be read.
            0x73 => {
                if flags & 0x0080 != 0 {
                    volume.headers_encrypted = true;
                    return Ok(volume);
                }
            }
            0x74 => {
                let (entry, dir) = rar4_file(&block, flags, pos + size)?;
                data = entry.packed;
                if !dir {
                    volume.files.push(entry);
                }
            }
            // The end block holds the volume's number when its flags say so.
            0x7b => {
                volume.number = rar4_end_number(&block, flags)?;
                break;
            }
            _ if flags & 0x8000 != 0 => {
                data = u64::from(Cursor::new(&block[7..]).u32()?);
            }
            _ => {}
        }
        pos = pos
            .checked_add(size)
            .and_then(|p| p.checked_add(data))
            .ok_or_else(|| bad("bad header size"))?;
        if pos > len {
            return Err(bad("truncated volume"));
        }
    }
    Ok(volume)
}

/// The volume number of a RAR4 end-of-archive block, when it carries one (flag 0x0008, after
/// the data CRC the flag 0x0002 adds).
fn rar4_end_number(block: &[u8], flags: u16) -> Result<Option<u64>, UnpackError> {
    if flags & 0x0008 == 0 {
        return Ok(None);
    }
    let mut c = Cursor::new(&block[7..]);
    if flags & 0x0002 != 0 {
        c.u32()?; // CRC of the whole set
    }
    Ok(Some(u64::from(c.u16()?)))
}

/// A RAR4 file header (`block` is the whole header); whether it is a directory.
fn rar4_file(block: &[u8], flags: u16, data_at: u64) -> Result<(Entry, bool), UnpackError> {
    let mut c = Cursor::new(&block[7..]);
    let pack = u64::from(c.u32()?);
    let unp = u64::from(c.u32()?);
    c.take(1)?; // host OS
    let crc = c.u32()?;
    c.take(4)?; // time
    c.take(1)?; // version needed
    let method = c.u8()?;
    let name_size = usize::from(c.u16()?);
    c.take(4)?; // attributes
    let (high_pack, high_unp) = if flags & 0x0100 != 0 {
        (u64::from(c.u32()?), u64::from(c.u32()?))
    } else {
        (0, 0)
    };
    let raw = c.take(name_size)?;
    // A unicode name is the plain one, a NUL, then an encoding of the rest: the plain one
    // is enough to say what the file is.
    let raw = if flags & 0x0200 != 0 {
        raw.split(|b| *b == 0).next().unwrap_or(raw)
    } else {
        raw
    };
    let dir = flags & 0x00e0 == 0x00e0;
    Ok((
        Entry {
            name: String::from_utf8_lossy(raw).into_owned(),
            packed: pack | high_pack << 32,
            unpacked: unp | high_unp << 32,
            store: method == 0x30,
            crc: Some(crc),
            split_before: flags & 0x0001 != 0,
            split_after: flags & 0x0002 != 0,
            encrypted: flags & 0x0004 != 0,
            data_at,
        },
        dir,
    ))
}

fn read_rar5(reader: &mut BufReader<File>, len: u64) -> Result<Volume, UnpackError> {
    let mut volume = Volume {
        headers_encrypted: false,
        number: Some(0),
        files: Vec::new(),
    };
    let mut pos = RAR5_SIGNATURE.len() as u64;
    while pos.checked_add(4).is_some_and(|end| end < len) {
        seek(reader, pos)?;
        let mut crc = [0_u8; 4];
        read_exact(reader, &mut crc)?;
        // The size is a vint of up to three bytes here (the header is at most 2 MiB).
        let mut size_bytes = Vec::new();
        loop {
            let mut b = [0_u8; 1];
            read_exact(reader, &mut b)?;
            size_bytes.push(b[0]);
            if b[0] & 0x80 == 0 {
                break;
            }
            if size_bytes.len() > 3 {
                return Err(bad("bad header size"));
            }
        }
        let size = Cursor::new(&size_bytes).vint()?;
        if size == 0 || size > MAX_HEADER {
            return Err(bad("bad header size"));
        }
        let mut body = vec![0_u8; size as usize];
        read_exact(reader, &mut body)?;
        let mut all = size_bytes.clone();
        all.extend_from_slice(&body);
        if crc32fast::hash(&all) != u32::from_le_bytes(crc) {
            return Err(bad("header CRC"));
        }
        let after_header = pos + 4 + size_bytes.len() as u64 + size;

        let mut c = Cursor::new(&body);
        let kind = c.vint()?;
        let flags = c.vint()?;
        let extra_size = if flags & 0x1 != 0 { c.vint()? } else { 0 };
        let data = if flags & 0x2 != 0 { c.vint()? } else { 0 };
        let extra_size = usize::try_from(extra_size).map_err(|_| bad("bad header"))?;
        let specific_end = body
            .len()
            .checked_sub(extra_size)
            .filter(|end| *end >= c.at)
            .ok_or_else(|| bad("bad header"))?;
        let mut specific = Cursor::new(&body[c.at..specific_end]);
        let extra = &body[specific_end..];
        match kind {
            1 => {
                let archive_flags = specific.vint()?;
                if archive_flags & 0x2 != 0 {
                    volume.number = Some(specific.vint()?);
                }
            }
            // The encryption header: every block after it is encrypted.
            4 => {
                volume.headers_encrypted = true;
                return Ok(volume);
            }
            2 => {
                let (mut entry, dir) = rar5_file(&mut specific, extra, data, after_header)?;
                entry.split_before = flags & 0x8 != 0;
                entry.split_after = flags & 0x10 != 0;
                if !dir {
                    volume.files.push(entry);
                }
            }
            5 => break,
            _ => {}
        }
        pos = after_header
            .checked_add(data)
            .ok_or_else(|| bad("bad header size"))?;
        if pos > len {
            return Err(bad("truncated volume"));
        }
    }
    Ok(volume)
}

/// A RAR5 file header's own fields; whether it is a directory. `data` is the stored size.
fn rar5_file(
    c: &mut Cursor<'_>,
    extra: &[u8],
    data: u64,
    data_at: u64,
) -> Result<(Entry, bool), UnpackError> {
    let file_flags = c.vint()?;
    let unpacked = c.vint()?;
    c.vint()?; // attributes
    if file_flags & 0x2 != 0 {
        c.u32()?; // modification time
    }
    let crc = if file_flags & 0x4 != 0 {
        Some(c.u32()?)
    } else {
        None
    };
    let compression = c.vint()?;
    c.vint()?; // host OS
    let name_len = usize::try_from(c.vint()?).map_err(|_| bad("bad name"))?;
    let name = String::from_utf8_lossy(c.take(name_len)?).into_owned();
    if file_flags & 0x8 != 0 {
        return Err(bad("file of unknown size"));
    }
    Ok((
        Entry {
            name,
            packed: data,
            unpacked,
            store: (compression >> 7) & 0x7 == 0,
            crc,
            split_before: false,
            split_after: false,
            encrypted: has_encryption_record(extra)?,
            data_at,
        },
        file_flags & 0x1 != 0,
    ))
}

/// Does a RAR5 extra area hold the file encryption record (type 1)?
fn has_encryption_record(extra: &[u8]) -> Result<bool, UnpackError> {
    let mut c = Cursor::new(extra);
    while c.at < extra.len() {
        let size = usize::try_from(c.vint()?).map_err(|_| bad("bad extra area"))?;
        let record = c.take(size)?;
        if Cursor::new(record).vint()? == 1 {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A RAR4 file header block (its CRC is not what is under test): `flags` as given,
    /// `high` the `LHD_LARGE` high halves of the packed and unpacked sizes.
    fn rar4_block(
        flags: u16,
        pack: u32,
        unp: u32,
        high: Option<(u32, u32)>,
        name: &str,
    ) -> Vec<u8> {
        let mut b = vec![0, 0, 0x74];
        b.extend(flags.to_le_bytes());
        b.extend([0, 0]); // size, not read by `rar4_file`
        b.extend(pack.to_le_bytes());
        b.extend(unp.to_le_bytes());
        b.push(3); // host OS
        b.extend(0xdead_beef_u32.to_le_bytes());
        b.extend([0; 4]); // time
        b.extend([29, 0x30]); // version, store
        b.extend((name.len() as u16).to_le_bytes());
        b.extend([0; 4]); // attributes
        if let Some((hp, hu)) = high {
            b.extend(hp.to_le_bytes());
            b.extend(hu.to_le_bytes());
        }
        b.extend(name.as_bytes());
        b
    }

    #[test]
    fn a_large_rar4_file_header_carries_64_bit_sizes() -> Result<(), UnpackError> {
        let block = rar4_block(0x0100, 7, 9, Some((2, 3)), "big.mkv");
        let (entry, dir) = rar4_file(&block, 0x0100, 100)?;
        assert_eq!(entry.packed, (2 << 32) | 7);
        assert_eq!(entry.unpacked, (3 << 32) | 9);
        assert_eq!(entry.name, "big.mkv");
        assert!(!dir);
        // Without the flag the same bytes are no sizes: the name follows the attributes.
        let small = rar4_block(0, 7, 9, None, "big.mkv");
        let (entry, _) = rar4_file(&small, 0, 100)?;
        assert_eq!((entry.packed, entry.unpacked), (7, 9));
        Ok(())
    }

    #[test]
    fn a_rar4_directory_has_all_three_dictionary_bits_set() -> Result<(), UnpackError> {
        let (_, dir) = rar4_file(&rar4_block(0x00e0, 0, 0, None, "d"), 0x00e0, 0)?;
        assert!(dir);
        for flags in [0x0020_u16, 0x0040, 0x00c0, 0x0000] {
            let (_, dir) = rar4_file(&rar4_block(flags, 0, 0, None, "f"), flags, 0)?;
            assert!(!dir, "{flags:#x}");
        }
        Ok(())
    }

    #[test]
    fn a_rar4_file_header_says_which_part_of_a_file_it_holds() -> Result<(), UnpackError> {
        let flags = 0x0001 | 0x0002 | 0x0004;
        let (entry, _) = rar4_file(&rar4_block(flags, 1, 1, None, "f"), flags, 0)?;
        assert!(entry.split_before && entry.split_after && entry.encrypted);
        assert!(entry.store);
        let (entry, _) = rar4_file(&rar4_block(0, 1, 1, None, "f"), 0, 0)?;
        assert!(!entry.split_before && !entry.split_after && !entry.encrypted);
        Ok(())
    }

    #[test]
    fn a_rar4_end_block_holds_a_volume_number_only_when_flagged() -> Result<(), UnpackError> {
        let mut block = vec![0, 0, 0x7b, 0, 0, 0, 0];
        block.extend(0xaabb_ccdd_u32.to_le_bytes());
        block.extend(5_u16.to_le_bytes());
        assert_eq!(rar4_end_number(&block, 0x0008 | 0x0002)?, Some(5));
        let mut no_crc = vec![0, 0, 0x7b, 0, 0, 0, 0];
        no_crc.extend(6_u16.to_le_bytes());
        assert_eq!(rar4_end_number(&no_crc, 0x0008)?, Some(6));
        assert_eq!(rar4_end_number(&block, 0x0002)?, None);
        Ok(())
    }

    fn vint(mut n: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let low = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                out.push(low);
                return out;
            }
            out.push(low | 0x80);
        }
    }

    /// The type-specific part of a RAR5 file header, as `rar5_file` reads it.
    fn rar5_fields(file_flags: u64, unpacked: u64, method: u64, name: &str) -> Vec<u8> {
        let mut b = vint(file_flags);
        b.extend(vint(unpacked));
        b.extend(vint(0)); // attributes
        if file_flags & 0x2 != 0 {
            b.extend([0; 4]);
        }
        if file_flags & 0x4 != 0 {
            b.extend(0x1234_5678_u32.to_le_bytes());
        }
        b.extend(vint(method << 7));
        b.extend(vint(1)); // host OS
        b.extend(vint(name.len() as u64));
        b.extend(name.as_bytes());
        b
    }

    #[test]
    fn a_rar5_file_header_reads_big_sizes_methods_and_checksums() -> Result<(), UnpackError> {
        let big = 5_u64 << 32;
        let fields = rar5_fields(0x4, big, 0, "big.mkv");
        let (entry, dir) = rar5_file(&mut Cursor::new(&fields), &[], big + 1, 50)?;
        assert_eq!((entry.unpacked, entry.packed), (big, big + 1));
        assert_eq!(entry.crc, Some(0x1234_5678));
        assert!(entry.store && !dir && !entry.encrypted);
        assert_eq!(entry.data_at, 50);
        let fields = rar5_fields(0x1 | 0x2, 0, 3, "d");
        let (entry, dir) = rar5_file(&mut Cursor::new(&fields), &[], 0, 0)?;
        assert!(dir && !entry.store && entry.crc.is_none());
        Ok(())
    }

    #[test]
    fn a_rar5_file_of_unknown_size_is_refused() {
        let fields = rar5_fields(0x8, 0, 0, "f");
        let got = rar5_file(&mut Cursor::new(&fields), &[], 1, 0);
        assert!(matches!(got, Err(UnpackError::Unrecognised(_))), "{got:?}");
    }

    #[test]
    fn a_rar5_file_with_an_encryption_record_is_marked_encrypted() -> Result<(), UnpackError> {
        let fields = rar5_fields(0x4, 1, 0, "f");
        // One record: size, type 1, then its payload.
        let extra = [3, 1, 0, 0];
        let (entry, _) = rar5_file(&mut Cursor::new(&fields), &extra, 1, 0)?;
        assert!(entry.encrypted);
        // A record of another type is not.
        let other = [3, 2, 0, 0];
        let (entry, _) = rar5_file(&mut Cursor::new(&fields), &other, 1, 0)?;
        assert!(!entry.encrypted);
        Ok(())
    }
}
