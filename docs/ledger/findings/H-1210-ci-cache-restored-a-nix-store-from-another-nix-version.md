---
id: H-1210-ci-cache-restored-a-nix-store-from-another-nix-version
kind: harness
title: 'CI cache restored a Nix store from another Nix version'
date: '2026-12-10'
bin: null
---
### H-1210-ci-cache-restored-a-nix-store-from-another-nix-version — CI cache restored a Nix store from another Nix version
- **Date:** 2026-12-10 (PR #62)
- **Claim:** every job on PR #62 failed in `nix-community/cache-nix-action` with `table ValidPaths has 9 columns but 10 values were supplied`: most likely the PR-scoped Nix cache was saved by a run whose Nix used a newer store schema than the runner's (the logs show only the error). A re-run failed the same way; deleting that cache (`gh cache delete <key> --ref refs/pull/62/merge`) fixed it. The cache key hashes the flake inputs, not the Nix version.
- **Action:** soft — cache deleted, CI green. If it recurs, add the Nix version (or the installer action's version) to the cache key in `.github/workflows/ci.yml`; that is a CI change for the human to review.
