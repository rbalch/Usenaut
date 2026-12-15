---
id: H-1214-test-fakes-are-copied-because-shared-support-trips-dead-code
kind: harness
title: 'Test fakes are copied because shared support trips dead code'
date: '2026-12-14'
bin: null
---
### H-1214-test-fakes-are-copied-because-shared-support-trips-dead-code — Test fakes are copied because shared support trips dead code
- **Date:** 2026-12-14 (TL-02, TL-05)
- **Claim:** a new integration test file that needs the shared fakes cannot `mod support;`, because `tests/support/mod.rs` is compiled whole into each test binary and clippy's dead-code lint under `-D warnings` rejects every item that file leaves unused; so the builder copies the fakes it needs into the new file, and the copies drift from the originals.
- **Action:** soft — noted. Each copy was judged acceptable by both reviewers. A fix would split `tests/support` into small modules a test pulls in by name, or allow dead code in that module alone with a reason; either is a harness change, not a task's.
- **Notes:** TL-02's `get_dropped.rs` and TL-05's `get_destination.rs` (about 400 lines) each carry their own fakes for this reason.
