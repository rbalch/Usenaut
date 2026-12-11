---
id: H-1210-fixture-changed-after-the-red-commit-went-unreported
kind: harness
title: 'Fixture changed after the red commit went unreported'
date: '2026-12-10'
bin: null
---
### H-1210-fixture-changed-after-the-red-commit-went-unreported — Fixture changed after the red commit went unreported
- **Date:** 2026-12-10 (G-05, PR #56)
- **Claim:** the builder swapped the CLI interrupt test's fixture row after the acceptance commit (the original was a `.sample` the filter drops, so the test could never pass) and did not list it as a deviation. The assertions were unchanged, so the repair was legitimate, but only the reviewer's diff of test files between red and HEAD found it.
- **Action:** soft — listed under the PR's Choices made. A change to any acceptance test or its fixture after the red commit belongs in the builder's deviations list.
