---
id: H-1211-ci-nix-cache-merge-failed-with-the-same-nix-version
kind: harness
title: 'CI Nix cache merge failed with the same Nix version'
date: '2026-12-11'
bin: null
---
### H-1211-ci-nix-cache-merge-failed-with-the-same-nix-version — CI Nix cache merge failed with the same Nix version
- **Date:** 2026-12-11 (PRs #89 and #90)
- **Claim:** every job on both PRs failed in `nix-community/cache-nix-action` merging store databases: `table ValidPaths has 9 columns but 10 values were supplied`. The cache (`nix-Linux-ba63f29…`) was saved by develop's push run at 23:32 and first restored by these PRs. Both the saving run and the failing runs logged `nix-installer v3.25.0`, so H-1210-ci-cache-restored-a-nix-store-from-another-nix-version's guess (a different Nix version) does not explain this sighting, and putting the Nix version in the key would not have prevented it. Cause unknown. Deleting the cache and re-running failed jobs was the workaround again.
- **Action:** soft — cache deleted, jobs re-run. Second sighting of the symptom with H-1210-ci-cache-restored-a-nix-store-from-another-nix-version. A fix needs the cause first (compare the `ValidPaths` schema of a saved cache with a fresh runner's); that is a CI change for the human to review.
