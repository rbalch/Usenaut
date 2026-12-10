---
id: F-1209-body-from-an-external-service-read-without-a-cap
kind: finding
title: 'Body from an external service read without a cap'
date: '2026-12-09'
bin: '2'
---
### F-1209-body-from-an-external-service-read-without-a-cap — Body from an external service read without a cap
- **Date:** 2026-12-09 (G-04, PR #49)
- **Bin:** 2
- **Claim:** the single-stream download wrote a body longer than the expected `rawSize` to disk without limit and checked the size only at EOF, so a misbehaving server could fill the disk. Checkable: every body read from an outside service (Easynews, the LLM, TVmaze, TMDB) is capped, at an expected length or a fixed ceiling, while it streams.
- **Action:** soft — the read loop fails with `SizeMismatch` once bytes written exceed the expected size.
- **Notes:** an earlier site exists: the Easynews search body is read with `resp.text()` and no cap (`easynews/search.rs`, G-01). G-05, G-07, G-08 and G-10 each add an HTTP client, so expect more sites.
