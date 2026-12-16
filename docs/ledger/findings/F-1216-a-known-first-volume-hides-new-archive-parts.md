---
id: F-1216-a-known-first-volume-hides-new-archive-parts
kind: finding
title: 'A known first volume hides new archive parts'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-known-first-volume-hides-new-archive-parts
- **Claim**. Deduplicating sets by the first hash can skip fresh volumes before grouping.
- **Risk**. L2 × I4. Two searches must overlap on the first volume. An incomplete set cannot supply the whole download.
- **Evidence**. The rules found part one. A second route returned all three. The listing still showed one volume.
- **Action**. Merge by volume and retain the first source of each. Verify the whole set against the limits and confirm a pick across pages.
