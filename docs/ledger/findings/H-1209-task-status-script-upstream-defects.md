---
id: H-1209-task-status-script-upstream-defects
kind: harness
title: 'task-status script upstream defects'
date: '2026-12-09'
bin: null
---
### H-1209-task-status-script-upstream-defects — task-status script upstream defects
- **Date:** 2026-12-09 (HS-01, PR #6)
- **What happened:** Two small defects in the template's `scripts/task-status.py`, adopted verbatim: `gh pr list --limit 200` silently truncates, so once the repo passes 200 PRs older merged tasks show as ready; and the frontmatter parser does not strip YAML quotes, so a quoted title (T-04) prints with its quotes.
- **Lesson:** Upstream items for the new-project template, alongside the traceback in F-1209-external-cli-failure-escapes-as-a-raw-traceback. Record them in docs/template-sync.md's open upstream list.
