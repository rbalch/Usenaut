---
id: H-1211-tasks-built-in-parallel-break-only-when-combined
kind: harness
title: 'Tasks built in parallel break only when combined'
date: '2026-12-11'
bin: null
---
### H-1211-tasks-built-in-parallel-break-only-when-combined — Tasks built in parallel break only when combined
- **Date:** 2026-12-11 (HTF-01 and HTF-05, after HTF-01 merged)
- **Claim:** HTF-01 and HTF-05 were built side by side on the same epic tip, each green alone. HTF-01 added a test that builds a `Secrets` literal; HTF-05 added a field to `Secrets`. Once HTF-01 merged, HTF-05's PR failed to compile in CI (`missing field indexer_api_key`, `tests/bar.rs`). Git saw no conflict; only CI on the merged state did. Checkable: before an independent task's PR merges after a sibling, its gate runs on the epic's new tip (CI does this; the local gate did not).
- **Action:** caught by PR CI, as section 8 intends; fixed by a rebase, a one-line fix and a delta review. Worth naming in the builder brief when two parallel tasks touch the same public type.
