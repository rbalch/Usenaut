---
date: '2026-12-12'
title: 'CI Nix cache on pull requests triage'
updates: []
sights: [H-1211-ci-nix-cache-merge-failed-with-the-same-nix-version, H-1211-ci-nix-cache-merge-failed-with-the-same-nix-version]
---
### CI Nix cache on pull requests triage
- H-1211-ci-nix-cache-merge-failed-with-the-same-nix-version (PRs #89 and #90, 2026-12-11): the sighting the finding was written from; no run file listed it until now. One batch, one sighting.
- H-1211-ci-nix-cache-merge-failed-with-the-same-nix-version (landing PR #101, 2026-12-12): every job failed in `cache-nix-action` with `table ValidPaths has 9 columns but 10 values were supplied`, on its first run and on a rerun, restoring `nix-Linux-ba63f29…` saved by develop's push run at 02:54. Both sides logged `nix-installer v3.25.0`. Task PRs #91-#100 into the epic passed the same hour because they never restored it: their logs say `No cache found`, since GitHub scopes caches to a PR's base and default branches. Across this finding and H-1210-ci-cache-restored-a-nix-store-from-another-nix-version, every restore seen (#62, #64, #84, #89, #90, #101) failed, and no develop push run ever restored one (each cache had been deleted as the workaround). The merge step's own cause is still unknown.
- **Action:** hard — `ci.yml` and `release.yml` drop `cache-nix-action`, in hotfix PR `hotfix-ci-no-nix-cache-on-prs`. Gating it to push runs only was tried first and rejected in review: the next develop push would restore the cache and fail the checks the release PR shows. The cache was deleted and #101's jobs re-run as the stopgap. `release.yml`'s one PR run (48897688695) had found no cache, so it never tested the restore.
- **Preferences:** P-1212-ci-pushes-run-on-develop-only-and-nothing-caches-nix (replaces P-1211-ci-push-runs-exist-to-warm-the-cache-on-develop-only).
