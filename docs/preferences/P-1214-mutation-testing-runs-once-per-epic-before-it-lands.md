---
id: P-1214-mutation-testing-runs-once-per-epic-before-it-lands
title: "Mutation testing runs once per epic, before it lands."
date: '2026-12-14'
---
- **P-1214-mutation-testing-runs-once-per-epic-before-it-lands: Mutation testing runs once per epic, before it lands.**
  `make mutants` does not run on the task, chore or control PRs into an epic: builders and
  reviewers there use hand plants, and write `make mutants: runs at landing`. It runs once,
  over the epic's logic (`BASE=origin/develop`; the drawing code is left out, below), in the epic worktree before its landing PR opens,
  and every surviving mutant is judged there like any finding. The human wants it to run, just
  not all the time: it was eating RAM and slowing every task. This replaces
  P-1210-mutation-testing-stays-in-every-build (a run on every build) and lifts the mutation hold
  of P-1210-a-held-heavy-run-stays-held-until-the-human-lifts-it. From 2026-12-14, starting
  `tui-look`: "hold off on it on all the little PRs into the epic, and then at the very end, we
  run it once on the epic that we're opening to develop ... I just don't want it to run all the
  time and make everything take forever." During the first landing run (4 jobs, the whole
  workspace's tests per mutant, no CPU cap) the human asked "are there not... dialed down
  versions?" and said "this app is simple and man this has been going for a long time"; offered
  gentle defaults, priority only, or no change, they chose gentle defaults: `make mutants` runs
  at nice 19 and idle IO, 2 jobs, CPU capped at about 8 cores, and each mutant runs only its own
  crate's tests. Then: "can we dial down how much mutant does? it seems... a lot"; told that
  about 420 of that run's 487 mutants were screen-drawing layout code under
  `crates/usenaut-cli/src/tui/`, they chose "logic only, skip tui/" over sampling the drawing
  code or keeping it all. (That hand plants and the screen tests cover the drawing code is the
  orchestrator's reason, given in the option.)
