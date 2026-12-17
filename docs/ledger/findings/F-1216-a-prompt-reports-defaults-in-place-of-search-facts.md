---
id: F-1216-a-prompt-reports-defaults-in-place-of-search-facts
kind: finding
title: 'A prompt reports defaults in place of search facts'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-prompt-reports-defaults-in-place-of-search-facts
- **Claim**. A prompt built from a partial progress record can misstate the work already done.
- **Risk**. L5 × I3. Each initial rules query disappeared from the decision prompt. The model could not tell which search produced the rows.
- **Evidence**. The offline model received an empty query list and a count of zero found with 69 kept. The single-item path also lost the actual reading and available history.
- **Action**. Capture requests for a film, episode and season. Compare the queries, counts, top row, history and reading with the session.
