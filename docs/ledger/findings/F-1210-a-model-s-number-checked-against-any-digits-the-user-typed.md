---
id: F-1210-a-model-s-number-checked-against-any-digits-the-user-typed
kind: finding
title: "A model's number checked against any digits the user typed"
date: '2026-12-10'
bin: '2'
---
### F-1210-a-model-s-number-checked-against-any-digits-the-user-typed — A model's number checked against any digits the user typed
- **Date:** 2026-12-10 (G-07, PR #61)
- **Bin:** 2
- **Claim:** an LLM-supplied size was kept if its digits appeared anywhere in the request, so `max_size_gb: 4` survived "but not 4k" and dropped every row. Checkable: a number the LLM returns is kept only if the user typed that number in the same role (a size with its unit, a year as a year), never on a bare digit match.
- **Action:** soft — a size counts only when typed with `gb`, `gig`, `gigs` or `g`. The task's Scope said "appears as a digit run"; the code is stricter (see the run).
- **Notes:** P-1209-the-local-llm-never-supplies-facts is the preference this enforces.
