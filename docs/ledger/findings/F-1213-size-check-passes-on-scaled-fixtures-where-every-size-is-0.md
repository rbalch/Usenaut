---
id: F-1213-size-check-passes-on-scaled-fixtures-where-every-size-is-0
kind: finding
title: 'Size check passes on scaled fixtures where every size is 0'
date: '2026-12-13'
bin: '2'
---
### F-1213-size-check-passes-on-scaled-fixtures-where-every-size-is-0 — Size check passes on scaled fixtures where every size is 0
- **Date:** 2026-12-13 (TP-01, PR #116, code review round 0)
- **Bin:** 2
- **Claim:** The TUI cell-order test compared the model's size cell with the plain line's, but built both from `scaled_fixture`, where every size prints `0.0 GiB`, so a wrong unit (1000³ for 1024³) still matched. Checkable: a test that asserts a size, a score or another derived number builds it from a fixture whose value is non-zero and distinct, never from a scaled fixture that flattens it.
- **Action:** soft — fixed in review: the test uses the unscaled fixture, and a planted 1000³ goes red.
- **Notes:** `--scale` exists so Try its download small files; tests that reuse it inherit the flattening.
