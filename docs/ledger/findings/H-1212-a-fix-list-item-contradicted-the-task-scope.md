---
id: H-1212-a-fix-list-item-contradicted-the-task-scope
kind: harness
title: 'A fix-list item contradicted the task scope'
date: '2026-12-12'
bin: null
---
### H-1212-a-fix-list-item-contradicted-the-task-scope — A fix-list item contradicted the task scope
- **Date:** 2026-12-12 (HTF-04 fix round 1)
- **Claim:** the orchestrator forwarded a minor review finding as a fix (key the partial directory by set name plus a hash id) without checking it against the task's Scope 4, which names `<destination>/.usenaut-partial/<set name>/`. The builder had to edit two acceptance tests to follow it, flagged that, and the change was reverted. Checkable: before forwarding a fix, the orchestrator greps the task file for the behaviour it changes; a fix that contradicts Scope or Acceptance is a question for the human, not a fix-round item.
- **Action:** reverted in the next commit; the limitation accepted (L1 × I2 = 2).
- **Notes:** in HTF-03 round 1 an orchestrator fix item called an acceptance assertion "weak", and the builder deleted it (logged under H-1210-fixture-changed-after-the-red-commit-went-unreported). Same root: the fix list is written faster than the task file is reread.
