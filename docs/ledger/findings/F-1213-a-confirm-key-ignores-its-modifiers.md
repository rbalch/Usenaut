---
id: F-1213-a-confirm-key-ignores-its-modifiers
kind: finding
title: 'A confirm key ignores its modifiers'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-confirm-key-ignores-its-modifiers — A confirm key ignores its modifiers
- **Date:** 2026-12-13 (TP-07, #125)
- **Bin:** 2
- **Claim:** the redownload dialog matched `KeyCode::Char('y')` alone, so Ctrl-Y and Alt-Y also meant yes and started a second download of a file already on disk. Checkable: every key that confirms a download or a write matches its modifiers too (none, or Shift for `Y`), with a test that a Ctrl and an Alt variant do not confirm.
- **Action:** soft — fixed in TP-07; only a plain y/Y confirms.
