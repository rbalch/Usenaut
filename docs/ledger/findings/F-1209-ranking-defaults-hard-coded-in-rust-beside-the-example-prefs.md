---
id: F-1209-ranking-defaults-hard-coded-in-rust-beside-the-example-prefs
kind: finding
title: 'Ranking defaults hard-coded in Rust beside the example prefs file'
date: '2026-12-09'
bin: '2'
---
### F-1209-ranking-defaults-hard-coded-in-rust-beside-the-example-prefs — Ranking defaults hard-coded in Rust beside the example prefs file
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 2
- **Claim:** Default preference values (orders, bands, weights, penalties) appear as literals in `crates/usenaut-core/src/**` instead of being derived from the shipped `docs/examples/prefs/*.toml`; nothing asserts the two agree.
- **Action:** soft — fixed in review (defaults now `include_str!` the example file). No control yet.
- **Notes:** Both reviewers flagged it independently. Likely to recur in T-08 (score weights) and T-09 (prompt defaults). A candidate control is a test that each `docs/examples/prefs/*.toml` is the sole source of its type's defaults.
