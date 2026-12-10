---
id: H-1210-squash-onto-a-moved-base-reverted-a-merged-pr
kind: harness
title: 'Squash onto a moved base reverted a merged PR'
date: '2026-12-10'
bin: null
---
### H-1210-squash-onto-a-moved-base-reverted-a-merged-pr — Squash onto a moved base reverted a merged PR
- **Date:** 2026-12-10 (PR #55, found while rebasing G-06)
- **Claim:** the orchestrator squashed #55 with `git reset --soft origin/epic-get`, not the merge-base the skill names, after G-05 (#56) had merged into the epic. The commit kept the branch's pre-G-05 tree on a post-G-05 parent, so merging it silently reverted all of G-05 on the epic. The skill's tree check passed (the tree equalled the reviewed tip), CI and the epic gate passed (the old code was self-consistent), and only G-06's rebase conflicts exposed it. Restored by #58.
- **Action:** soft — `orchestrate` step 4.2 and `pr-feedback` now also compare the squash commit's `git patch-id` with the reviewed range's, which fails on a stale base.
