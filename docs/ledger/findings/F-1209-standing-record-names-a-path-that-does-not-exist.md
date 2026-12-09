---
id: F-1209-standing-record-names-a-path-that-does-not-exist
kind: finding
title: 'Standing record names a path that does not exist'
date: '2026-12-09'
bin: '2'
---
### F-1209-standing-record-names-a-path-that-does-not-exist — Standing record names a path that does not exist
- **Date:** 2026-12-09 (HF-02, dispatch-time critic)
- **Bin:** 2
- **Claim:** every backticked repo path in AGENTS.md exists on the branch. Checkable: extract backticked paths, test each exists (with an allow-list for user paths such as `~/.config/usenaut/`).
- **Action:** soft — HF-02 fixed AGENTS.md's `tests/fixtures/`; the critic stopped the task from adding `crates/usenaut-core/tests/fixtures/`, a planned folder. Preference P-1209-records-name-only-what-exists.
- **Notes:** two instances in one batch (the old line and the plan's replacement), one sighting.
