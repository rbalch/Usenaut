---
id: F-1216-a-second-search-updates-only-the-visible-ranking
kind: finding
title: 'A second search updates only the visible ranking'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-second-search-updates-only-the-visible-ranking
- **Claim**. A result from a later search can appear in the list while refinement still uses the first page.
- **Risk**. L3 × I3. A failed first search followed by a useful one is a main use of extra searches. A user can lose those results on refinement.
- **Evidence**. Two 720p episodes appeared without attribution on page zero of zero. Excluding 4K matched neither.
- **Action**. Use the same row pool for ranking, explanations, refinement and picks. Test all four after an empty first search.
