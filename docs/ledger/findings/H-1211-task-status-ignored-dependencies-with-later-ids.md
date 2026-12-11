---
id: H-1211-task-status-ignored-dependencies-with-later-ids
kind: harness
title: 'task status ignored dependencies with later ids'
date: '2026-12-11'
bin: null
---
### H-1211-task-status-ignored-dependencies-with-later-ids — task status ignored dependencies with later ids
- **Date:** 2026-12-11 (G-08 unheld; `make tasks` showed it `blocked`, "waits on" nothing)
- **Claim:** `scripts/task-status.py` derived status in id order, assuming every dependency has a smaller id. G-08 depends on G-10, so G-10's status was unknown when G-08 was judged, and a ready task read as blocked. Checkable: a task whose dependencies are all merged is `ready` whatever their ids.
- **Action:** fixed in this check-in (dependency order, cycle error, two tests).
