---
id: F-1211-colon-in-search-text-breaks-easynews
kind: finding
title: 'colon in search text breaks easynews'
date: '2026-12-11'
bin: '3'
---
### F-1211-colon-in-search-text-breaks-easynews — colon in search text breaks easynews
- **Date:** 2026-12-11 (live check on landing PR #69; fixed by G-17, PR #70)
- **Bin:** 3
- **Claim:** the search edge sent `gps` verbatim, and Easynews answers a `:` with an empty 200 body and a `?` with zero rows, so a season search on a TVmaze name with a colon (`Transformers: Rescue Bots Academy`) failed. No fake could show it: the wiremock and fixture servers accept any `gps`. Not checkable by a control (it is how one undocumented API treats its input); recorded in `docs/specs/easynews-api.md` instead.
- **Action:** fixed in G-17 by sending no special characters (the human's call, 2026-12-11). The live checks listed on the landing PR are where this kind of thing surfaces; no control.
