---
id: F-1209-unguarded-constructor-left-public-for-tests
kind: finding
title: 'Unguarded constructor left public for tests'
date: '2026-12-09'
bin: '2'
---
### F-1209-unguarded-constructor-left-public-for-tests — Unguarded constructor left public for tests
- **Date:** 2026-12-09 (G-04, PR #49)
- **Bin:** 2
- **Claim:** `SingleStream::new()` skips the credential-host guard and stays `pub` because only tests use it; a future adapter could build the transport through it and bypass the guard. Checkable: a constructor that skips a safety check is `#[cfg(test)]`, behind a test-support feature, or not public.
- **Action:** accepted (local-build), L1 × I3 = 3: no production path reaches it, and the task's Interface names `new()`.
- **Notes:** first sighting. Narrow it when the MCP adapter starts building a transport (G-04 follow-ups, `tui-and-mcp`).
