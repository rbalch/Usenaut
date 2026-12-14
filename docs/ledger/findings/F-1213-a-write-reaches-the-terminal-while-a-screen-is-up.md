---
id: F-1213-a-write-reaches-the-terminal-while-a-screen-is-up
kind: finding
title: 'A write reaches the terminal while a screen is up'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-write-reaches-the-terminal-while-a-screen-is-up — A write reaches the terminal while a screen is up
- **Date:** 2026-12-13 (TP-10, #130)
- **Bin:** 2
- **Claim:** once the shortlist screen was carried from a pick into the progress view, `screen_loop`'s write of deferred notes to stderr ran while the screen was still alive, so a note could land on the alternate screen. Checkable: no write to stdout or stderr happens between `enter_screen` and the drop of its guard (`Screen`/`Held`); notes go to a buffer printed after.
- **Action:** soft — fixed in TP-10 (the buffer travels with the pick and is written after the screen drops). The code reviewer later showed the buffer is always empty at a pick today, so the risk was latent.
- **Notes:** TP-07 introduced deferred notes for the same reason; TP-08 and TP-10 each restated the rule in their task files.
