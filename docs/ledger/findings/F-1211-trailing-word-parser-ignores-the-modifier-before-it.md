---
id: F-1211-trailing-word-parser-ignores-the-modifier-before-it
kind: finding
title: 'Trailing-word parser ignores the modifier before it'
date: '2026-12-11'
bin: '2'
---
### F-1211-trailing-word-parser-ignores-the-modifier-before-it — Trailing-word parser ignores the modifier before it
- **Date:** 2026-12-11 (HTF-01 round 1, boundary review)
- **Bin:** 2
- **Claim:** `parse_request`'s new positive bar ask took a trailing resolution word as "I want this" without looking at the word before it, so `without 4k`, `max 1080p`, `under 1080p` and `-4k` set the bar to that resolution and left `without`/`max`/`under` in the title. Checkable: a rule that reads the last token of free text as a positive request has a test for each limiting or negating word the grammar knows (`no`, `not`, `without`, `max`, `under`, `-`) in front of it.
- **Action:** soft — fixed in the task with a `MODIFIERS` list and tests; no control yet.
- **Notes:** The report showed "meets your 2160p bar" to a user who said "without 4k": the opposite of the ask, though only a label. Related to F-1210-parser-accepts-a-partial-match-and-drops-the-rest (another rule parser reading less of the text than it should).
