---
id: P-1214-mutation-testing-runs-once-per-epic-before-it-lands
title: "Mutation testing runs once per epic, before it lands."
date: '2026-12-14'
---
- **P-1214-mutation-testing-runs-once-per-epic-before-it-lands: Mutation testing runs once per epic, before it lands.**
  Run `make mutants BASE=origin/develop` in the epic checkout before opening its
  landing PR. Review each survivor. For individual tasks, chores and controls,
  use deliberate test breaks and record that mutation testing runs at landing.
  The user chose this schedule on 2026-12-14 because repeated runs slowed every
  task. It replaces P-1210-mutation-testing-stays-in-every-build and lifts the
  hold in P-1210-a-held-heavy-run-stays-held-until-the-human-lifts-it.
  Keep the scope to logic. Skip `crates/usenaut-cli/src/tui/` and run only the
  changed crate's tests for each mutant. Keep nice 19 and idle disk priority.
  On 2026-12-16 the user chose four jobs with a shared 24 GiB memory cap and
  a 12-core CPU cap, then asked to always use four jobs going forward.
  This replaces the earlier two-job limit. Keep the separate 12 GiB cap for
  red proof.
