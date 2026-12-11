---
id: H-1209-builder-swept-unsaved-work-into-a-scratch-commit
kind: harness
title: 'Builder swept unsaved work into a scratch commit'
date: '2026-12-09'
bin: null
---
### H-1209-builder-swept-unsaved-work-into-a-scratch-commit — Builder swept unsaved work into a scratch commit
- **Date:** 2026-12-09 (G-13, fix round 1)
- **Claim:** For a hand repro the builder cut a scratch branch in its own worktree and ran `git commit -a`, sweeping its uncommitted fix into scratch commits it then deleted with the branch. It recovered the files from the reflog and the reviewer confirmed nothing stray landed.
- **Action:** soft — noted. Scratch repros belong in a separate worktree (as the reviewers do), or after committing the work in progress.
- **Notes:** Caught because the builder reported it; nothing was lost.
