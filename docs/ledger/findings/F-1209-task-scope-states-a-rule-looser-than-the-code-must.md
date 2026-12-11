---
id: F-1209-task-scope-states-a-rule-looser-than-the-code-must
kind: finding
title: 'Task scope states a rule looser than the code must'
date: '2026-12-09'
bin: '3'
---
### F-1209-task-scope-states-a-rule-looser-than-the-code-must — Task scope states a rule looser than the code must
- **Date:** 2026-12-09 (HF-01, dispatch-time critic)
- **Bin:** 3
- **Claim:** a task's Scope words a matching rule or trigger more loosely than the implementation must be ("name starts with" for a substring filter; "git is not available" for three distinct fallback cases). Not machine-checkable: judging it needs the domain.
- **Action:** soft — the human approved four scope-preserving clarifications before dispatch.
- **Notes:** the plan-time critic passed the file; the dispatch-time critic found them.
