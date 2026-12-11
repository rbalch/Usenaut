---
id: H-1210-review-brief-dropped-a-change-the-builder-reported
kind: harness
title: 'Review brief dropped a change the builder reported'
date: '2026-12-10'
bin: null
---
### H-1210-review-brief-dropped-a-change-the-builder-reported — Review brief dropped a change the builder reported
- **Date:** 2026-12-10 (G-10, PR #63)
- **Claim:** the builder reported a post-red change to an acceptance test file in its return, but the orchestrator's review brief listed only the items under "Deviations", so the code reviewer found the change by diff and blocked the task on it (3/5) for a round.
- **Action:** soft — a review brief carries every change to a test file after the red commit that the builder's return mentions anywhere, not only its deviations list.
