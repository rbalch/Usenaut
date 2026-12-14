---
id: F-1213-two-llm-steps-word-the-same-failure-differently
kind: finding
title: 'Two LLM steps word the same failure differently'
date: '2026-12-13'
bin: '3'
---
### F-1213-two-llm-steps-word-the-same-failure-differently — Two LLM steps word the same failure differently
- **Date:** 2026-12-13 (TP-05, #120)
- **Bin:** 3
- **Claim:** a schema-invalid LLM answer prints `step r skipped: LLM offline` at the name rescue but `LLM answer discarded` at step 2b. The task's Scope asked for "offline", so it was built as written. Wording is taste.
- **Action:** noted for the human.
