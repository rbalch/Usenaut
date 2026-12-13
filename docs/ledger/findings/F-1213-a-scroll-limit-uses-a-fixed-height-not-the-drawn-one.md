---
id: F-1213-a-scroll-limit-uses-a-fixed-height-not-the-drawn-one
kind: finding
title: 'A scroll limit uses a fixed height, not the drawn one'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-scroll-limit-uses-a-fixed-height-not-the-drawn-one — A scroll limit uses a fixed height, not the drawn one
- **Date:** 2026-12-13 (TP-04, #121)
- **Bin:** 2
- **Claim:** PgDn in the explain pane stopped at the breakdown length minus a fixed 14-line pane height, while the layout drew a smaller pane on a short terminal, so the last lines could not be reached; the table also lost its cursor row. Checkable: a scroll bound and the layout read one height function fed the drawn frame's size, tested at a short height.
- **Action:** soft — fixed in TP-04 with a shared `pane_height`.
- **Notes:** the fixed height came from the orchestrator's own round-1 fix brief; see H-1213-a-fix-shape-in-a-brief-caused-a-regression.
