---
id: P-1209-fixes-added-mid-run-go-in-the-plan-folder
title: 'Fixes added mid-run go in the plan folder.'
date: '2026-12-09'
---
- **P-1209-fixes-added-mid-run-go-in-the-plan-folder: Fixes added mid-run go in the plan folder.**
  When the human hands the orchestrator a fix task for a plan whose `epic-<slug>` still exists
  on origin (not yet landed), they want it in the plan's own directory, so `make tasks` shows
  its status and the landing waits for it, rather than under `tasks/<plan>/fixes/` as
  `tasks/README.md` (*Fixes*) says. The spec is not edited for it: the landing PR's *Pieces*
  list names the added task. Funnel fixes from `orchestrate` section 6 and `finding-triage`
  step 5, which fix harness functions rather than the plan's chain, still go in `fixes/`, and
  so does any fix for a plan already landed. The human moved HF-03 this way on 2026-12-09. If
  it recurs, `tasks/README.md` should gain it as an exception.
