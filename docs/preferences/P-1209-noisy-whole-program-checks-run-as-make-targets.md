---
id: P-1209-noisy-whole-program-checks-run-as-make-targets
title: 'Noisy whole-program checks run as make targets.'
date: '2026-12-09'
---
- **P-1209-noisy-whole-program-checks-run-as-make-targets: Noisy whole-program checks run as make targets.**
  When the mechanical check on offer for a recurring finding is a whole-program tool whose
  results each need a human judgement (mutation testing, where an equivalent mutant is correct
  code), or one whose input never reaches CI (a task's test commit, which the squash removes),
  the human prefers a `make` target that builders and reviewers run, with no decision and
  no CI gate. This does not stop graduation: a finding whose check can be stated precisely and
  runs fast still goes to `control-author` under `orchestrate` section 6, and anything not
  plainly of this kind goes to the human as a fork. Chosen for `make mutants` (G-12),
  2026-12-09, over a cargo-mutants CI control and over hand plants alone. Chosen again for
  `make red-proof` (G-13, acceptance tests already passing at their test commit), 2026-12-09,
  over a task-critic prompt edit and over logging only: a check that needs the task's own test
  commit, which the squash removes, so CI could not run it anyway.
