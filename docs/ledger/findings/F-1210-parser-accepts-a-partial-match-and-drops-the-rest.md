---
id: F-1210-parser-accepts-a-partial-match-and-drops-the-rest
kind: finding
title: 'Parser accepts a partial match and drops the rest'
date: '2026-12-10'
bin: '2'
---
### F-1210-parser-accepts-a-partial-match-and-drops-the-rest — Parser accepts a partial match and drops the rest
- **Date:** 2026-12-10 (G-07, PR #61)
- **Bin:** 2
- **Claim:** `parse_overrides` returned a result as soon as one phrase matched, silently dropping the rest of the text: "over 5gb" became a 5 GB cap and "no 4k but under 20 gigs" lost its size limit, and neither reached the LLM meant to handle what the rules cannot. Checkable: a rule-based parser that has a fallback (the LLM, an error) accepts its input only when every word is consumed, and a test pins a half-understood input going to the fallback.
- **Action:** soft — `parse_overrides` reads all of the text or none.
