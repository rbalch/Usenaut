---
id: F-1216-a-move-label-hides-its-result
kind: finding
title: 'A move label hides its result'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-move-label-hides-its-result
- **Claim**. Passing a full search line into a short status field can clip the only outcome.
- **Risk**. L5 × I1. A long query takes all the space and users must read the full line elsewhere.
- **Evidence**. The screen reused the long move text for a 44-cell status field. It also repeated the brand and used the result color for the move.
- **Action**. Render a short outcome, test the colors separately and assert the header names the app once.
