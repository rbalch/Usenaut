---
id: F-1212-a-presence-check-counted-search-hits-as-matches
kind: finding
title: 'A presence check counted search hits as matches'
date: '2026-12-12'
bin: '2'
---
### F-1212-a-presence-check-counted-search-hits-as-matches — A presence check counted search hits as matches
- **Date:** 2026-12-12 (HTF-05's `--on-easynews`, found at its live checkpoint; fixed by HTF-09, #103)
- **Bin:** 2
- **Claim:** a check that answers "is X on the service" printed yes whenever a search for X's name returned any rows, without comparing any row to X. Short or generic names (`MwRV.mkv`, `00003.m2ts`) matched 228-250 unrelated rows. Checkable: wherever a search result is reported as presence or as "found", some row is compared to the item searched for (name, and where it matters size or runtime), and a test feeds a page of near-misses that must not count.
- **Why it matters:** the check existed to settle a plan decision (build HTF-06 or not); a false yes nearly kept a task the evidence ruled out. The fixtures had only exact or empty pages, so no test could see it.
- **Action:** soft, first sighting. HTF-09 compares `fn` exactly and its fixture holds near-misses.
