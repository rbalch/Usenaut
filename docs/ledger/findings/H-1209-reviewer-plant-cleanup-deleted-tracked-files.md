---
id: H-1209-reviewer-plant-cleanup-deleted-tracked-files
kind: harness
title: 'Reviewer plant cleanup deleted tracked files'
date: '2026-12-09'
bin: null
---
### H-1209-reviewer-plant-cleanup-deleted-tracked-files — Reviewer plant cleanup deleted tracked files
- **Date:** 2026-12-09 (HF-01, boundary review)
- **What happened:** the boundary reviewer planted a failing Rust control, then its `rm -rf` cleanup removed two tracked test files. It noticed and restored them with `git checkout`.
- **Lesson:** the separate detached checkout contained the damage; the builder's worktree was untouched. Plant cleanup should end with `git status` clean, which this reviewer did.
