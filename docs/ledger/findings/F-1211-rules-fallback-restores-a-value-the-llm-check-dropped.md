---
id: F-1211-rules-fallback-restores-a-value-the-llm-check-dropped
kind: finding
title: 'Rules fallback restores a value the LLM check dropped'
date: '2026-12-11'
bin: '2'
---
### F-1211-rules-fallback-restores-a-value-the-llm-check-dropped — Rules fallback restores a value the LLM check dropped
- **Date:** 2026-12-11 (HTF-01 round 2, code review)
- **Bin:** 2
- **Claim:** `parse_request_llm` dropped an LLM `bar` that contradicted the same answer's `exclude_resolutions`, with a "dropped" note, then filled the empty field from the rules path (`overrides.bar.or(rules.overrides.bar)`), so a request ending `in 4k` got the excluded bar back. Checkable: wherever a checked LLM field falls back to the rules' value, the fallback passes the same check, and a test pins a dropped value staying dropped.
- **Action:** soft — fixed in the task; no control yet.
- **Notes:** The note and the outcome disagreed: the user was told the bar was dropped while the report used it.
