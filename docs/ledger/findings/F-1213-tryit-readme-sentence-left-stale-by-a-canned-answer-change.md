---
id: F-1213-tryit-readme-sentence-left-stale-by-a-canned-answer-change
kind: finding
title: 'Tryit README sentence left stale by a canned answer change'
date: '2026-12-13'
bin: '3'
---
### F-1213-tryit-readme-sentence-left-stale-by-a-canned-answer-change — Tryit README sentence left stale by a canned answer change
- **Date:** 2026-12-13 (TP-02, PR #114, code review round 0)
- **Bin:** 3
- **Claim:** TP-02 changed the canned `[llm.advice]` answer and added a correct new section to `tryit/README.md`, but an older sentence there still said the canned advice puts Kebab above ildragonero2 and listed only five schema names. No machine can tell which prose a fixture change invalidates, so this is taste-level doc drift.
- **Action:** soft — fixed in review (README reworded to point at the new section).
- **Notes:** Kin to F-1209-make-target-changed-meaning-while-docs-still-describe-it, but prose about fixtures rather than a target's meaning.
