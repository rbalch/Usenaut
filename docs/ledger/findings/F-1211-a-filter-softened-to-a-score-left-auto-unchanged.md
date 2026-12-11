---
id: F-1211-a-filter-softened-to-a-score-left-auto-unchanged
kind: finding
title: 'a filter softened to a score left auto unchanged'
date: '2026-12-11'
bin: '2'
---
### F-1211-a-filter-softened-to-a-score-left-auto-unchanged — a filter softened to a score left auto unchanged
- **Date:** 2026-12-11 (G-08 round 1, boundary review)
- **Bin:** 2
- **Claim:** when a hard filter becomes a score penalty, the rows it used to drop reach the clear-winner and auto-download path. G-08 turned the year drop into a −1000 part, and a lone wrong-year row became a clear winner that `on_clear_winner = "auto"` or `--yes` would download. Checkable: every score part that stands in for a former drop reason is also consulted by `clear_winner` (or listed as not needing to be).
- **Action:** fixed in G-08 round 2 (`clear_winner` is false when #1 carries the year part). First sighting.
