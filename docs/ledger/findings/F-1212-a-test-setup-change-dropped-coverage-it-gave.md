---
id: F-1212-a-test-setup-change-dropped-coverage-it-gave
kind: finding
title: 'A test setup change dropped coverage it gave'
date: '2026-12-12'
bin: '2'
---
### F-1212-a-test-setup-change-dropped-coverage-it-gave — A test setup change dropped coverage it gave
- **Date:** 2026-12-12 (HTF-07 round 1, code review)
- **Bin:** 2
- **Claim:** to keep an existing test green under new behaviour, the builder changed its setup (prefs with no size minimums) rather than its assertions. The assertions still proved what the test's name says, but the old setup had also been the only below-the-bar case on the `--redownload --yes` path, so removing the new guard there left every test green. Checkable: when an existing test's setup or fixture changes in a task, each behaviour the old setup exercised is either still exercised by some test or named in the PR as dropped.
- **Action:** soft, first sighting. Two new tests restored the coverage in the same PR.
