---
id: H-1216-a-filtered-test-command-passes-with-zero-tests
kind: harness
title: 'A filtered test command passes with zero tests'
date: '2026-12-16'
bin: null
---
### H-1216-a-filtered-test-command-passes-with-zero-tests — A filtered test command passes with zero tests
- **Date** 2026-12-16 (FD-09, #176)
- **Claim** Cargo exits zero if a filter selects no tests.
- **Action** Check the output per package and propagate command failures.
