---
id: P-1212-ci-pushes-run-on-develop-only-and-nothing-caches-nix
title: "CI pushes run on develop only, and nothing caches Nix."
date: '2026-12-12'
---
- **P-1212-ci-pushes-run-on-develop-only-and-nothing-caches-nix: CI pushes run on develop only, and nothing caches Nix.**
  `ci.yml` runs on every pull request and on pushes to `develop` only. A push run that only
  re-checks what a PR already checked is dropped: `main` gets no `ci.yml` push run, since
  `release.yml` builds and flake-checks `main`. A PR into `main` runs no `ci.yml` either: its
  head is `develop`'s tip, whose push run already shows on it, so the release PR shows one set
  of checks. Asked on PR #83 (2026-12-11) why everything ran twice, the human kept the `develop`
  push run, then asked that the release PR show only one set of checks.
  No workflow caches the Nix store (`cache-nix-action`); Cargo's build cache stays. This replaces
  P-1211-ci-push-runs-exist-to-warm-the-cache-on-develop-only, which kept the `develop` push run
  to warm a Nix cache for PRs. On 2026-12-12 every restore of that cache seen in this repo had
  failed merging the store databases, and PRs into an epic could never see it
  (H-1211-ci-nix-cache-merge-failed-with-the-same-nix-version). Shown that, the human said to fix
  CI; dropping the cache was chosen over finding the merge failure's cause first, since the cache
  had never once sped a run up. Bring a cache back only with a run that restored it green.
