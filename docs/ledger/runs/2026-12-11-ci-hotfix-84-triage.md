---
date: '2026-12-11'
title: 'CI hotfix (#84) triage'
updates: []
sights: [H-1210-ci-cache-restored-a-nix-store-from-another-nix-version]
---
### CI hotfix (#84) triage
- H-1210-ci-cache-restored-a-nix-store-from-another-nix-version: every job on PR #84's first run failed in `cache-nix-action` with `table ValidPaths has 9 columns but 10 values were supplied`. The cache (`nix-Linux-68037e38…`) was saved by `develop`'s *push* run 48893616175 eight minutes earlier, not by a PR, so G-16's fix (PRs never save) does not prevent it. The failing run hit that key on its primary key, and the merge step (`sqlite3 merged.sqlite < merge.sql`) failed on its first restore. Deleting the cache and rerunning went green. A real fix (re-key, migrate the fresh store before the merge, or drop the merge) is a CI task for the human to plan.
- **Preferences:** P-1211-ci-push-runs-exist-to-warm-the-cache-on-develop-only (in #84); P-1211-release-from-a-branch-cut-from-develop-never-from-develop (here).
