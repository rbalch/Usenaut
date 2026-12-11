---
id: P-1209-develop-ci-runs-only-fast-checks-builds-run-on-main
title: "Develop CI runs only fast checks; builds run on main."
date: '2026-12-09'
---
- **P-1209-develop-ci-runs-only-fast-checks-builds-run-on-main: Develop CI runs only fast checks; builds run on main.**
  PRs and `develop` run only the fast gate: lint, Rust tests and the harness checks. Nix builds and
  the two-architecture release build run only on pushes to `main`. A new slow job proposed for PR CI
  goes to `main`, or is asked about, never added to every PR by default. Said on the RL-02 PR (#35),
  2026-12-09: "trim it down to just run on main, we don't need builds on develop", then "develop should
  be fast and easy. we only need checks on develop to confirm lint and basic stuff", choosing to drop
  `ci.yml`'s `nix-build` job over running it only when the flake changes. The release workflow's PR
  dry run had already run once on #35 to prove the pipeline before the trigger was trimmed. Why: the
  human builds the flake locally while developing, so in theory a Nix break shows up there before `main`.
  Amended 2026-12-11: PRs *into* `main` also run the two-architecture build (not the release), after
  the first release broke at link time only once merged (#87). The human: "add the nix build on PRs
  into main." `develop`, epic and task PRs still run no build.
