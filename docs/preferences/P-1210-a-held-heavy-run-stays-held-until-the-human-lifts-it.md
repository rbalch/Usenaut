---
id: P-1210-a-held-heavy-run-stays-held-until-the-human-lifts-it
title: "A held heavy run stays held until the human lifts it."
date: '2026-12-10'
---
- **P-1210-a-held-heavy-run-stays-held-until-the-human-lifts-it: A held heavy run stays held until the human lifts it.**
  When the human says the machine is struggling, every run started for them stops at once. When
  they hold a kind of run (mutation testing, say), it stays held until they lift it: work goes on
  without it, and each run skipped is listed as "held by the human". From 2026-12-10, after two
  OOM kills during G-05's mutation run: "pause your work please i think you're gobbling up ram",
  then "hold off the world gobbling mutant stuff until i say so". The memory cap and `JOBS` in
  `make mutants` (#54, #55) were the orchestrator's own response, not part of this preference.
  The mutation hold was lifted on 2026-12-14 in favour of one run per epic
  (P-1214-mutation-testing-runs-once-per-epic-before-it-lands).
