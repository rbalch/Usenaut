---
id: F-1209-credentialed-request-follows-a-url-from-untrusted-data
kind: finding
title: 'Credentialed request follows a URL from untrusted data'
date: '2026-12-09'
bin: '2'
---
### F-1209-credentialed-request-follows-a-url-from-untrusted-data — Credentialed request follows a URL from untrusted data
- **Date:** 2026-12-09 (G-04, PR #49)
- **Bin:** 2
- **Claim:** a request carrying the Easynews login took its URL from a search response (`downURL`) and never checked it against the configured host and scheme, so a tampered response could send the password anywhere, over plain http. Checkable: every request that attaches credentials takes its host from config, or compares it with config's before sending.
- **Action:** soft — `SingleStream::for_base_url` pins the host and scheme before the first hop; a get_cli test proves production wiring uses it.
- **Notes:** the boundary reviewer found it; it predates G-04 in `download_url` (G-01) and became live with the first download.
