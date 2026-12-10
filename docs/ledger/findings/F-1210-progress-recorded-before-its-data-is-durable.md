---
id: F-1210-progress-recorded-before-its-data-is-durable
kind: finding
title: 'Progress recorded before its data is durable'
date: '2026-12-10'
bin: '2'
---
### F-1210-progress-recorded-before-its-data-is-durable — Progress recorded before its data is durable
- **Date:** 2026-12-10 (G-05, PR #56)
- **Bin:** 2
- **Claim:** a chunk was named done in `.part.state` before its bytes were synced, so after a power loss a resume could trust a hole of zeros and report "saved" for a corrupt file. Checkable: a record that says data exists (a sidecar, a history row, a "downloaded" flag) is written only after that data is synced.
- **Action:** soft — `record()` calls `sync_data` and then saves the sidecar. The order is untested by design (no test can cut the power).
- **Notes:** G-06 records downloads in a history database; the same order applies there.
