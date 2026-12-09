---
id: H-1209-untracking-task-files-lets-git-delete-the-only-copy
kind: harness
title: 'Untracking task files lets git delete the only copy'
date: '2026-12-09'
bin: null
---
### H-1209-untracking-task-files-lets-git-delete-the-only-copy — Untracking task files lets git delete the only copy
- **Date:** 2026-12-09 (HS-01, PR #6)
- **What happened:** Task files are now gitignored working notes, so git treats them as disposable. A reviewer's red-proof `git checkout <sha>` in the builder's worktree deleted the builder's edited task files, and pulling the commit that untracked them deleted the first-slice task files from the root checkout, the only copy. The orchestrator backed them up and restored them by hand.
- **Lesson:** Reviewer briefs now run the red proof in a separate scratch worktree, never by checking out a SHA in the builder's worktree. Anyone pulling a commit that untracks files must copy them aside first.
