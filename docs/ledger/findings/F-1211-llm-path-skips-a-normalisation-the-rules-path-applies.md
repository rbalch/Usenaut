---
id: F-1211-llm-path-skips-a-normalisation-the-rules-path-applies
kind: finding
title: 'LLM path skips a normalisation the rules path applies'
date: '2026-12-11'
bin: '2'
---
### F-1211-llm-path-skips-a-normalisation-the-rules-path-applies — LLM path skips a normalisation the rules path applies
- **Date:** 2026-12-11 (HTF-01 round 1, code review)
- **Bin:** 2
- **Claim:** the rules path stripped a trailing `in 4k` from the title, but a title returned by the LLM kept it, and the title is the search text, so the LLM path searched for `dune part two in 4k` and found nothing. Checkable: each normalisation the rules path applies to a field (stripping a bar ask, a year, an episode marker) is applied to the same field from the LLM path, by one shared function, with a test feeding the LLM path the un-normalised form.
- **Action:** soft — fixed in the task with one shared `strip_bar_ask` used by both paths; no control yet.
- **Notes:** Fixed deterministically rather than by prompt wording, so it does not depend on the model.
