---
id: H-1210-builder-ran-a-make-target-s-tool-directly
kind: harness
title: "Builder ran a make target's tool directly"
date: '2026-12-10'
bin: null
---
### H-1210-builder-ran-a-make-target-s-tool-directly — Builder ran a make target's tool directly
- **Date:** 2026-12-10 (G-06, PR #59)
- **Claim:** for a targeted re-run the builder called `cargo mutants` directly instead of `make mutants`, which writes to `build/`; its output landed in an untracked `mutants.out/` at the repo root and was committed (over 1,600 lines). Its branch predated #55, so `make mutants` had no `MUTANTS_ARGS` hook, which is why it went around the target.
- **Action:** soft — `mutants.out*/` is gitignored, and the branch was rebased onto an epic with `MUTANTS_ARGS`.
