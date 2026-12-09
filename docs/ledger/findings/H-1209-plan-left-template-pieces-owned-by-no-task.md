---
id: H-1209-plan-left-template-pieces-owned-by-no-task
kind: harness
title: 'Plan left template pieces owned by no task'
date: '2026-12-09'
bin: null
---
### H-1209-plan-left-template-pieces-owned-by-no-task — Plan left template pieces owned by no task
- **Date:** 2026-12-09 (harness-sync, PRs #9 and #10)
- **What happened:** The plan split the sync across four tasks, and several template pieces fell between them: the CI comment on the all-PR trigger (in the spec's Approach table, but HS-02 owned ci.yml and did not carry it), the AGENTS.md sections "Dev environment" and "Standing preferences" that HS-03's skills cite but HS-04's scope did not list, and a task-critic row HS-04 asked for that the template's table lacks. Builders flagged each; the orchestrator folded them into HS-04.
- **Lesson:** A sync plan should end with one check that every template path and every cross-file reference has an owning task. template-sync.md now provides the path list for next time.
