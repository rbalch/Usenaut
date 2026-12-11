---
id: P-1211-ci-push-runs-exist-to-warm-the-cache-on-develop-only
title: "CI push runs exist to warm the cache, on develop only."
date: '2026-12-11'
---
- **P-1211-ci-push-runs-exist-to-warm-the-cache-on-develop-only: CI push runs exist to warm the cache, on develop only.**
  `ci.yml` runs on every pull request and on pushes to `develop` only. The `develop` push run
  repeats the landing PR's checks, and that duplicate is accepted because it is the only run
  that saves the Nix cache PRs restore (G-16). A push run that only re-checks what a PR already
  checked is dropped: `main` gets no `ci.yml` push run, since `release.yml` builds and
  flake-checks `main`. A PR into `main` runs no `ci.yml` either: its head is `develop`'s tip, whose
  push run already shows on it, so the release PR shows one set of checks. Asked on PR #83 (2026-12-11) why everything
  ran twice, the human chose this over cache-warm-only push runs and over dropping every push
  trigger, which would leave every PR with a cold cache, then asked that the release PR show
  only one set of checks.
