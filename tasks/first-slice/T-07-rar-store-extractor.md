---
id: T-07
plan: first-slice
title: RAR store-mode extractor
status: todo
depends_on: [T-01]
files:
  - crates/usenaut-core/src/unrar/mod.rs
  - crates/usenaut-core/src/unrar/rar4.rs
  - crates/usenaut-core/src/unrar/rar5.rs
  - crates/usenaut-core/tests/unrar.rs
  - tests/fixtures/rar/
rules: []
---

## Goal

A pure-Rust, safe-code extractor for **store-mode** (uncompressed) multi-volume RAR4 and
RAR5 sets, which is how scene TV and movie releases are posted. It can inspect a set's
first volume header before committing to a full download.

## Scope

1. `probe(first_volume_head: &[u8]) -> Result<ArchiveInfo>`. From the first ~64 KiB of
   volume 1, report:
   - the format (RAR4 or RAR5);
   - whether it is multi-volume;
   - the inner file name(s) and unpacked size;
   - `compression: Store | Compressed`;
   - `encrypted: bool`.
2. `extract(volumes: &[PathBuf], dest_dir) -> Result<Vec<PathBuf>>`.
   - Store mode only: copy the data spans across volumes in order.
   - Verify the CRC32 (RAR4) or the CRC32/BLAKE2 if present (RAR5) of every file and
     of the stream.
   - Write to a temp name, then rename.
3. Reject with typed errors: compressed (`Error::Compressed`), encrypted headers or data
   (`Error::Encrypted`), a missing or out-of-order volume (`Error::MissingVolume(n)`),
   a CRC mismatch (`Error::Corrupt`).
4. Volume ordering for both naming schemes: `.rar`, `.r00`, `.r01`… and
   `.part01.rar`, `.part02.rar`….
5. Guard against path traversal. Inner names with `..`, absolute paths or drive letters
   are rejected, and files are only written inside `dest_dir`.
6. Small test fixtures (a few KiB) made with `rar -m0 -v…`, or written by hand from the
   format specs, committed under `tests/fixtures/rar/` along with a README on how they
   were made.

## Non-scope

- Decompression of any kind, par2 repair, recovery records, SFX archives.

## Acceptance

- `cargo test -p usenaut-core --test unrar` → exit 0, and the tests cover:
  - a 3-volume RAR4 store set and a 3-volume RAR5 store set extracting to the expected
    bytes;
  - `probe` on the first 64 KiB reporting `Store` for both, and `Compressed` for a
    compressed fixture;
  - an encrypted fixture giving `Encrypted`;
  - deleting the middle volume giving `MissingVolume(2)`;
  - flipping one byte of data giving `Corrupt`;
  - an inner name `../evil` being rejected with nothing written outside `dest_dir`.
- `grep -rn "unsafe" crates/usenaut-core/src/unrar` → no output.
- `make check` → exit 0.

## Context

- Format references: RARLAB's RAR 5.0 archive format technote (public), and the RAR 4
  format notes in libarchive's `archive_read_support_format_rar.c` comments. Read them;
  do not port C code.
- Why: `docs/specs/easynews-api.md`, finding 5. Some releases exist only as RAR sets.

## Manual QA

None.
