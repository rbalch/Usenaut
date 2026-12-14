---
id: F-1213-a-cleanup-on-the-failure-arms-has-no-test
kind: finding
title: 'A cleanup on the failure arms has no test'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-cleanup-on-the-failure-arms-has-no-test — A cleanup on the failure arms has no test
- **Date:** 2026-12-13 (TP-10, #130)
- **Bin:** 2
- **Claim:** a season episode's progress entry was dropped in all three outcome arms (saved, failed, interrupted), but only the success arm had a test; deleting the call on either failure arm passed the suite, and a regression would leave a dead 0% bar for the rest of the season. Checkable: a cleanup call repeated across a match's outcome arms has a test per arm, including the error arms.
- **Action:** soft — fixed in TP-10 with failed and interrupted episode tests.
