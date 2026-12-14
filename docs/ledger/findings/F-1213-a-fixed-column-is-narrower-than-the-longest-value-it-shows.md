---
id: F-1213-a-fixed-column-is-narrower-than-the-longest-value-it-shows
kind: finding
title: 'A fixed column is narrower than the longest value it shows'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-fixed-column-is-narrower-than-the-longest-value-it-shows — A fixed column is narrower than the longest value it shows
- **Date:** 2026-12-13 (TP-01, PR #116, code review round 0)
- **Bin:** 2
- **Claim:** The TUI's Grade column was 8 wide, but `Grade`'s display set includes `below 720p` (10) and `size unchecked` (14), so every non-bar grade drew as `below 7…` on every row (L4 × I2 = 8). Checkable: a column whose cells come from a closed set of display strings (an enum's `Display`) is at least as wide as the longest of them, with a render test on that longest value.
- **Action:** soft — fixed in review: the column is 14 wide and a test renders both long grades in full beside a cut name.
- **Notes:** The tests used only bar grades (`1080p`, `2160p`), so the short width never showed. TP-04, TP-08 and TP-10 add more fixed columns.
