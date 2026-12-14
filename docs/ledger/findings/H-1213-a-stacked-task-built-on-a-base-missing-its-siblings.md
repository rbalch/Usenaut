---
id: H-1213-a-stacked-task-built-on-a-base-missing-its-siblings
kind: harness
title: 'A stacked task built on a base missing its siblings'
date: '2026-12-13'
bin: null
---
### H-1213-a-stacked-task-built-on-a-base-missing-its-siblings — A stacked task built on a base missing its siblings
- **Date:** 2026-12-13 (TP-11)
- **What happened:** TP-11 depends on TP-05, TP-09 and TP-10. The orchestrator stacked it on TP-10's open branch, which had branched before TP-05, TP-06 and TP-09 merged into the epic, so the base lacked `prefs`, `step r` and `tryit/PARALLEL.md`. The builder merged the epic in to proceed. TP-10 had merged by the time it was squashed, so no harm landed.
- **Lesson:** when a task depends on several tasks and only one is still open, stack it on that one only after merging the epic into it (or wait for it to merge); `make tasks` names a single parent branch and hides the others.
