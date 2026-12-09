---
id: H-1209-acceptance-grep-hit-a-verbatim-template-line
kind: harness
title: 'Acceptance grep hit a verbatim template line'
date: '2026-12-09'
bin: null
---
### H-1209-acceptance-grep-hit-a-verbatim-template-line — Acceptance grep hit a verbatim template line
- **Date:** 2026-12-09 (HS-03, PR #9)
- **What happened:** HS-03's criterion "`grep -rn '^status:' .claude/` → no output" was meant to catch task status fields, but it also matches the template's verbatim example of *decision* frontmatter in ledger-ops (`status: accepted`). The task also forbade rewording template prose, so the criterion could not pass. The builder reported it instead of editing around it; both reviewers confirmed it; the orchestrator accepted the deviation and noted it in the PR.
- **Lesson:** Before writing a negative grep into acceptance, the planner should run it against the template at the pinned commit. The task-critic agent (new in HS-03) is the place to catch this: a criterion that contradicts the scope.
