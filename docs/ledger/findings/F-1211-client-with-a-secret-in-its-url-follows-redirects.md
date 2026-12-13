---
id: F-1211-client-with-a-secret-in-its-url-follows-redirects
kind: finding
title: 'Client with a secret in its URL follows redirects'
date: '2026-12-11'
bin: '2'
---
### F-1211-client-with-a-secret-in-its-url-follows-redirects — Client with a secret in its URL follows redirects
- **Date:** 2026-12-11 (HTF-05 round 1, boundary review)
- **Bin:** 2
- **Claim:** the new Newznab client kept reqwest's default redirect policy while its API key travels as an `apikey=` query parameter, so a 3xx sent the key to whatever host it named (planted: server A 302 to server B; B received `?apikey=SENT`, and the call returned `Ok([])`). `download/single.rs` already sets `redirect::Policy::none()` for the same reason. Checkable: every `reqwest::Client` built where a request carries a secret in its URL or headers sets an explicit redirect policy, and a test sends a redirect to a second server and asserts it receives nothing.
- **Action:** soft — fixed in HTF-05 with `Policy::none()` and a test.
- **Notes:** The TMDB client (`metadata/tmdb.rs`, `api_key` in the query, default policy) has the same gap and predates this plan; it is raised with the human as a possible fix task, not sighted twice. Risk for TMDB: L1 (TMDB does not redirect across hosts in any capture) × I3 (a rotatable key) = 3; a credible security finding, so it waits on a fix or the human's decision.
