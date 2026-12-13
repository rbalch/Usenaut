---
id: F-1213-a-default-copied-from-the-type-that-owns-it
kind: finding
title: 'A default copied from the type that owns it'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-default-copied-from-the-type-that-owns-it — A default copied from the type that owns it
- **Date:** 2026-12-13 (TP-03, #118)
- **Bin:** 2
- **Claim:** `prefs_edit` seeded list ops on an omitted music key with `["mp3"]` and `[]`, copies of `MusicQuality::default()`, so a change to the loader's default would leave the editor seeding a stale list. Checkable: a default value appears once, and other code reads it from the owning type's `Default`.
- **Action:** soft — fixed in TP-03.
- **Notes:** Related to F-1209-ranking-defaults-hard-coded-in-rust-beside-the-example-prefs, which is Rust against a data file; this one is Rust against Rust.
