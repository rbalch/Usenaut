---
id: F-1216-search-steps-share-an-uncleared-activity-line
kind: finding
title: 'Search steps share an uncleared activity line'
date: '2026-12-16'
bin: '2'
---
### F-1216-search-steps-share-an-uncleared-activity-line
- **Claim**. When stdout and stderr share a terminal, a search step can follow an active frame on the same line. A held fixture reply makes the overlap visible.
- **Action**. Clear the frame before the step and preserve the stdout write result.
