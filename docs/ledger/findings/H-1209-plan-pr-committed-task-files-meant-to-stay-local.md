---
id: H-1209-plan-pr-committed-task-files-meant-to-stay-local
kind: harness
title: 'Plan PR committed task files meant to stay local'
date: '2026-12-09'
bin: null
---
### H-1209-plan-pr-committed-task-files-meant-to-stay-local — Plan PR committed task files meant to stay local
- **Date:** 2026-12-09 (harness-sync plan, PR #4)
- **What happened:** The orchestrator committed the harness-sync task files into the plan PR (#4), because HS-01 said to `git rm --cached` them, under the old tracked-tasks flow. That would have put files meant to stay local into history. The human caught it; #4 was closed and replaced by a spec-only PR (#5). The auto-mode classifier refused a force-push to fix #4 in place, which was the right call.
- **Lesson:** Plan PRs carry the spec (and an ADR if any), never `tasks/`. A task step that assumes files are tracked is a planning smell under the new flow.
