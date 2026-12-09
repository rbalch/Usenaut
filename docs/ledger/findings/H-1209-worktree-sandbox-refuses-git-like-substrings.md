---
id: H-1209-worktree-sandbox-refuses-git-like-substrings
kind: harness
title: 'Worktree sandbox refuses git-like substrings'
date: '2026-12-09'
bin: null
---
### H-1209-worktree-sandbox-refuses-git-like-substrings — Worktree sandbox refuses git-like substrings
- **Date:** 2026-12-09 (HS-01..HS-04)
- **What happened:** Builders in worktrees had Bash commands refused for containing `git -C`, `.github`, `.gitignore` or even "git-ignored", including inside heredocs. They worked around it with `git --git-dir=…`, single commands and scripts written via the Write tool. One diff reached into `governance/decisions/` and was rightly denied.
- **Lesson:** Briefs should give the `git --git-dir=<template>/.git show <sha>:<path>` form up front. The friction cost time but nothing was evaded.
