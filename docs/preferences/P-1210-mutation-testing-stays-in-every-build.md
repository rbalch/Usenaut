---
id: P-1210-mutation-testing-stays-in-every-build
title: "Mutation testing stays in every build."
date: '2026-12-10'
---
- **P-1210-mutation-testing-stays-in-every-build: Mutation testing stays in every build.**
  When builds felt slow, the human was offered running mutants less (builder only, or only on
  risky code) and kept the flow as it is: the builder's full run before returning, targeted runs
  on changed functions in fix rounds, and the reviewers' runs as `reviewer.md` describes them.
  This holds unless the human holds mutation runs
  (P-1210-a-held-heavy-run-stays-held-until-the-human-lifts-it). From 2026-12-10, G-07, asked
  "is mutation really what has this slowing to a crawl? i'm starting to think we need to scale
  back how often we use it?": "Keep as is". Recorded evidence then: G-07's surviving hint-guard
  mutant (a real untested branch), and G-05's mutant OOM, which exposed an unbounded chunk list.
