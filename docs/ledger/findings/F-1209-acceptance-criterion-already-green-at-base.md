---
id: F-1209-acceptance-criterion-already-green-at-base
kind: finding
title: 'Acceptance criterion already green at base'
date: '2026-12-09'
bin: '2'
---
### F-1209-acceptance-criterion-already-green-at-base — Acceptance criterion already green at base
- **Date:** 2026-12-09 (HF-01, #16)
- **Bin:** 2
- **Claim:** every acceptance test in a task's `test(<id>):` commit fails when run at that commit; a test that passes there proves nothing new.
- **Action:** soft — noted, no control yet. The task-critic could flag criteria that only exercise existing plumbing.
- **Notes:** HF-01's "a failing `control_` command fails check 9" stubbed the whole command list, so it passed before any change. The reviewer caught it; the fix patched the real command so removing the wiring turns it red.
