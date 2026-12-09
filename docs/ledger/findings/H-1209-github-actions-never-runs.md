---
id: H-1209-github-actions-never-runs
kind: harness
title: 'GitHub Actions never runs'
date: '2026-12-09'
bin: null
---
### H-1209-github-actions-never-runs — GitHub Actions never runs
- **Date:** 2026-12-09
- **What happened:** `ci.yml` is registered and active and Actions is enabled, but the repo has 0 runs ever: none for the scaffold push to `develop`, and none for PR #1 even after a close/reopen. CI enforcement is currently fiction; only local `make check` gates. Likely an account-level setting or billing problem. Waiting on the human.
