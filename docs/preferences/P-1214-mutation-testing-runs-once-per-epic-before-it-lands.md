---
id: P-1214-mutation-testing-runs-once-per-epic-before-it-lands
title: "Mutation testing runs once per epic, before it lands."
date: '2026-12-14'
---
- **P-1214-mutation-testing-runs-once-per-epic-before-it-lands: Mutation testing runs once per epic, before it lands.**
  `make mutants` does not run on the task, chore or control PRs into an epic: builders and
  reviewers there use hand plants, and write `make mutants: runs at landing`. It runs once,
  over the whole epic (`BASE=origin/develop`), in the epic worktree before its landing PR opens,
  and every surviving mutant is judged there like any finding. The human wants it to run, just
  not all the time: it was eating RAM and slowing every task. This replaces
  P-1210-mutation-testing-stays-in-every-build (a run on every build) and lifts the mutation hold
  of P-1210-a-held-heavy-run-stays-held-until-the-human-lifts-it. From 2026-12-14, starting
  `tui-look`: "hold off on it on all the little PRs into the epic, and then at the very end, we
  run it once on the epic that we're opening to develop ... I just don't want it to run all the
  time and make everything take forever."
