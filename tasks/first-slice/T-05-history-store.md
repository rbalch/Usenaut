---
id: T-05
plan: first-slice
title: History store (sqlite)
status: todo
depends_on: [T-01]
files:
  - crates/usenaut-core/src/history/mod.rs
  - crates/usenaut-core/src/history/schema.sql
  - crates/usenaut-core/tests/history.rs
  - flake.nix
rules: []
---

## Goal

A small sqlite store in the data dir that records what was downloaded and why, every
choice the user made, and the job queue's state. It powers the dedupe warning,
`usenaut why`, override learning and a later `follow`.

## Scope

1. `History::open(path)` creates the database with a versioned schema migration (a
   `user_version` pragma) at `$XDG_DATA_HOME/usenaut/history.sqlite`.
2. Tables, at the level of behaviour:
   - `downloads`: what, where, size, release key, score, breakdown as JSON, timestamp;
   - `choices`: the request, the shortlist shown as JSON, the pick, whether it was #1,
     and the LLM's advice if any;
   - `jobs`: queue state `queued`, `running`, `done`, `failed` with a resumable
     `.part` path.
3. Queries:
   - `previous_download(kind, canonical_title, year?, season?, episode?)` for the
     dedupe warning;
   - `recent_overrides(n)` for learning;
   - `explain(path)` for `usenaut why`.
4. Never stores secrets: no sig, no URL, no credentials. The `jobs` row holds the row
   hash and the search query needed to re-fetch a fresh sig.

## Non-scope

- The learning logic (T-12), queue execution (T-10), and any CLI command.

## Acceptance

- `cargo test -p usenaut-core --test history` → exit 0, and the tests cover:
  - round-tripping a download, then finding it with `previous_download`;
  - recording a choice where the pick was not #1, then seeing it in
    `recent_overrides`;
  - the migration running twice idempotently;
  - after storing a job built from a row with a sentinel sig, the raw database bytes
    not containing that sentinel.
- `make check` → exit 0.

## Context

- Use `rusqlite` with `bundled`, unless the flake already provides sqlite. Keep the
  `unsafe_code = "forbid"` lint; the crate's internal unsafe is fine.

## Manual QA

None.
