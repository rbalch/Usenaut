---
id: F-1213-an-adapter-matches-core-s-message-text
kind: finding
title: "An adapter matches core's message text"
date: '2026-12-13'
bin: '2'
---
### F-1213-an-adapter-matches-core-s-message-text — An adapter matches core's message text
- **Date:** 2026-12-13 (TP-07, #125)
- **Bin:** 2
- **Claim:** the screen found core's "nothing matched" refine note by rebuilding its wording in the CLI and comparing strings, so a wording change in core would silently break the status line. Checkable: an adapter that needs to recognise a core message gets it from a core function or a typed value, never from a string literal that copies core's text.
- **Action:** soft — fixed in TP-07 with `get::nothing_matched_note`, the one place the wording lives.
- **Notes:** related to F-1209-report-recomputes-a-decision-another-module-owns.
