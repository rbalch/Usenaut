---
id: P-1209-noisy-whole-program-checks-run-as-make-targets
title: 'Noisy whole-program checks run as make targets.'
date: '2026-12-09'
---
- **P-1209-noisy-whole-program-checks-run-as-make-targets: Noisy whole-program checks run as make targets.**
  When the mechanical check on offer for a recurring finding is a whole-program tool whose
  results each need a human judgement (mutation testing, where an equivalent mutant is correct
  code), the human prefers a `make` target that builders and reviewers run, with no decision and
  no CI gate. This does not stop graduation: a finding whose check can be stated precisely and
  runs fast still goes to `control-author` under `orchestrate` section 6, and anything not
  plainly of this kind goes to the human as a fork. Chosen for `make mutants` (G-12),
  2026-12-09, over a cargo-mutants CI control and over hand plants alone.
