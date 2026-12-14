---
id: F-1213-a-y-n-prompt-tested-only-with-the-no-answer
kind: finding
title: 'A y/N prompt tested only with the no answer'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-y-n-prompt-tested-only-with-the-no-answer — A y/N prompt tested only with the no answer
- **Date:** 2026-12-13 (TP-03, #118)
- **Bin:** 2
- **Claim:** the `prefs set` confirm was tested with `n` only, so a prompt that wrote on any answer, or on an empty line, passed. Checkable: a y/N prompt that guards a write has tests for `y`, `yes`, an empty line and another word, and only the first two write.
- **Action:** soft — fixed in TP-03.
