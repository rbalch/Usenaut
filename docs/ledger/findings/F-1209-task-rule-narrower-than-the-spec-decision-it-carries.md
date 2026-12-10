---
id: F-1209-task-rule-narrower-than-the-spec-decision-it-carries
kind: finding
title: 'Task rule narrower than the spec decision it carries'
date: '2026-12-09'
bin: '3'
---
### F-1209-task-rule-narrower-than-the-spec-decision-it-carries — Task rule narrower than the spec decision it carries
- **Date:** 2026-12-09 (G-03, PR #46)
- **Bin:** 3
- **Claim:** G-03's scope spelled out a sub-rule (with `alangs` null, drop any dub tag lacking MULTI/DUAL/DL) that contradicted the spec decision it was carrying ("a dub plus eng is allowed but penalised"). The builder followed the task literally and dropped all 18 English-tagged Babylon 5 season 5 releases, the human's own test season. The reviewer caught it against the spec.
- **Action:** soft — task file corrected to match the spec; code fixed in review.
- **Notes:** Bin 3: spotting that a task's paraphrase narrows a spec decision needs reading both. The task-critic reads the spec only through the task's Context links; a check that each scope rule quoting a spec decision matches it would be a critic prompt change, not a control.
