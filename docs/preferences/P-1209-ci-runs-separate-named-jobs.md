---
id: P-1209-ci-runs-separate-named-jobs
title: 'CI runs separate named jobs.'
date: '2026-12-09'
---
- **P-1209-ci-runs-separate-named-jobs: CI runs separate named jobs.** CI is split into parallel,
  named checks (Rust lint, Rust build and test, the governance harness) with caching, so one
  failure never hides another and the PR shows which part is red. Preferred over one fail-fast
  `make check` job, accepting more runner minutes. Decided planning `ci-checks`, 2026-12-09. The
  Nix build job was later dropped from PR CI and moved to `main`
  (P-1209-develop-ci-runs-only-fast-checks-builds-run-on-main).
