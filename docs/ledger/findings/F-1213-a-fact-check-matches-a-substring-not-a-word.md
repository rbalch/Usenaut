---
id: F-1213-a-fact-check-matches-a-substring-not-a-word
kind: finding
title: 'A fact check matches a substring, not a word'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-fact-check-matches-a-substring-not-a-word — A fact check matches a substring, not a word
- **Date:** 2026-12-13 (TP-06, #123)
- **Bin:** 2
- **Claim:** the rule that the LLM never supplies facts accepted a string value when it appeared anywhere in the sentence, so "never pick automatically" supplied `on_clear_winner = "auto"`, a setting that pre-authorises downloads. Checkable: every check that a model-proposed value came from the user's text matches whole words, case-insensitively, tested with the value inside a longer word.
- **Action:** soft — fixed in TP-06 with whole-word matching; separately, the LLM may never set automatic downloads at all (the orchestrator's call, listed in #123's Choices made).
- **Notes:** whole words alone would still accept "never auto download anything", which is why the second guard exists.
