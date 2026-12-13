---
id: F-1211-a-row-flag-not-carried-over-when-rows-are-grouped
kind: finding
title: 'A row flag not carried over when rows are grouped'
date: '2026-12-11'
bin: '2'
---
### F-1211-a-row-flag-not-carried-over-when-rows-are-grouped — A row flag not carried over when rows are grouped
- **Date:** 2026-12-11 (HTF-03 round 1, code review)
- **Bin:** 2
- **Claim:** when several Easynews rows are folded into one candidate (RAR volumes into a set), a hard-filter flag was read from one member only: `Candidate::from_set` took `virus` from the first volume while `passworded` was aggregated over all of them, so a set with a virus flag on volume 2 was kept with no reason. Checkable: every field of `Row` that a hard filter reads is combined over all members wherever rows are grouped, and a test puts the flag on a member other than the first.
- **Action:** soft — fixed in HTF-03 (`virus` = any volume), with a test placing the flag on each volume in turn.
- **Notes:** Fails open, so it falls under the security exception whatever its score. HTF-02's repost merge (rows merged on name and size kept the newest post's hash and provenance) is the same shape for a non-filter field; it was under review when this was logged and is not counted here.
