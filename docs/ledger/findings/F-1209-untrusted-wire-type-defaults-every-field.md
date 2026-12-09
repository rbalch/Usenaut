---
id: F-1209-untrusted-wire-type-defaults-every-field
kind: finding
title: 'Untrusted wire type defaults every field'
date: '2026-12-09'
bin: '2'
---
### F-1209-untrusted-wire-type-defaults-every-field — Untrusted wire type defaults every field
- **Date:** 2026-12-09 (G-01, PR #30)
- **Bin:** 2
- **Claim:** A `Deserialize` type for an untrusted response (Easynews JSON, later LLM output) puts `#[serde(default)]` on the fields that identify a valid response, so an unrecognised reply (`{}`, `{"error":"Too many requests"}`) parses as an empty, valid result. Checkable: for each such type, removing any one required key from a valid body must give a parse error.
- **Action:** soft — fixed in review (core fields required, a drop-one-key table test). No control yet.
- **Notes:** The visible failure is false success: `usenaut search` printed `no results` and exited 0 on a non-search reply. The same round found a lenient number parser mapping a bad `perPage` to 0 or `u32::MAX`, one cause, counted once. Likely to recur in G-07 (LLM JSON) and G-08/G-10 (TMDB, TVmaze).
