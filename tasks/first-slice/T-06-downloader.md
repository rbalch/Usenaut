---
id: T-06
plan: first-slice
title: Segmented, resumable downloader
status: todo
depends_on: [T-01]
files:
  - crates/usenaut-core/src/download/mod.rs
  - crates/usenaut-core/src/download/segmented.rs
  - crates/usenaut-core/tests/download.rs
rules: []
---

## Goal

A `Transport` trait and an HTTPS implementation that downloads one file in parallel
Range segments, resumes after interruption, respects a bandwidth cap, and verifies the
size. The core get-flow (T-10) drives it, and progress is reported through a channel
any adapter can render.

## Scope

1. `trait Transport { async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> Result<FetchedFile> }`.
   - `FetchRequest` carries a `Secret` URL, Basic-auth credentials, the expected size
     and the destination dir.
2. Follow the first-hop 302 manually.
   - Send Basic auth to `members.easynews.com` only.
   - **Do not** forward `Authorization` to the redirect host. The farm URL is a bearer
     `Secret`.
3. Split the file into `segments` (default 4) byte ranges and fetch them in parallel
   into `<name>.part`, with a small sidecar `<name>.part.state` (JSON: the ranges done,
   no URLs or sigs). On restart, only the missing ranges are fetched.
4. A configurable global bandwidth cap (token bucket), shared across concurrent files.
5. On completion, check that the file length equals the expected `raw_size`, then
   atomically rename `.part` to the final temporary name. A size mismatch is
   `Error::SizeMismatch`; the `.part` file is kept for inspection.
6. Errors:
   - 401/403 on either hop becomes `Error::AuthOrStaleSig`, so the caller can search
     again for a fresh sig.
   - 416 or a server that ignores Range falls back to a single stream.
7. Progress events: bytes done and total per file, plus the current rate.
8. A multi-file runner with `concurrent_files` (default 2).
9. `fetch_head(req, n_bytes) -> Vec<u8>`: one Range request for the first `n_bytes`,
   used to probe a RAR set's first volume (T-07 `probe`) before committing to the
   whole set.

## Non-scope

- Choosing what to download. Unpacking RARs (T-07). Renaming to the template (T-10).
  Retrying a stale sig (T-10 owns the re-search).

## Acceptance

- `cargo test -p usenaut-core --test download` → exit 0, against a local mock server
  that serves Range and a 302, and covers:
  - a 10 MiB body downloading in 4 segments to identical bytes;
  - a download killed mid-way and restarted fetching only the remaining ranges
    (counted on the server);
  - the redirect hop receiving **no** `Authorization` header;
  - a 401 on the farm hop giving `AuthOrStaleSig`;
  - a size mismatch giving `SizeMismatch`;
  - a server without Range support still completing via one stream;
  - `fetch_head(…, 65536)` returning exactly the first 64 KiB;
  - neither the `.part.state` file nor any error text containing the sentinel sig;
  - two files at once with a cap of N bytes/s taking at least the expected time,
    within a tolerance (injectable clock is fine).
- `make check` → exit 0.

## Context

- Live observations: `docs/specs/easynews-api.md`, section "Download". It covers the
  302 to `iad-dl-NN`, the 206 with `Content-Range`, no `Accept-Ranges` header, and a
  total equal to `rawSize`.
- Keep this behind the trait so NNTP or NZB can be added later (AGENTS.md, Transport).

## Manual QA

After T-13: download a real file, press Ctrl-C at about 30%, run it again, and watch it
resume from about 30%.
