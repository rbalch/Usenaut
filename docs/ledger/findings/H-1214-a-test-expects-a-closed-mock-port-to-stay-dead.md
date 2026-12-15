---
id: H-1214-a-test-expects-a-closed-mock-port-to-stay-dead
kind: harness
title: 'A test expects a closed mock port to stay dead'
date: '2026-12-14'
bin: null
---
### H-1214-a-test-expects-a-closed-mock-port-to-stay-dead — A test expects a closed mock port to stay dead
- **Date:** 2026-12-14 (TL-02 review)
- **Claim:** `metadata_tmdb::the_key_never_shows_in_a_match_an_error_or_a_debug` drops a mock server and expects its port to refuse connections; under parallel builds another process likely reuses the port (the likely cause, not confirmed) and `make check` goes red for a change that did not touch it.
- **Action:** soft — noted. Five isolated reruns passed. A fix would point the test at a port it holds open and closes itself, or at an address that cannot be bound.
- **Notes:** not H-1209-parallel-try-its-share-one-fixture-port, which is the Try it's fixed fixture port; this is a test that frees an ephemeral port and assumes it stays free. Seen once, while three builders and reviewers ran `make check` at the same time.
