---
id: H-1209-reviewer-evidence-masked-exit-code-and-ignored-files
kind: harness
title: 'Reviewer evidence masked exit code and ignored files'
date: '2026-12-09'
bin: null
---
### H-1209-reviewer-evidence-masked-exit-code-and-ignored-files — Reviewer evidence masked exit code and ignored files
- **Date:** 2026-12-09 (HS-01, PR #6)
- **What happened:** The boundary reviewer piped `make check` through grep, so the exit code it reported was empty, and it concluded the worktree's gitignored `tasks/` directories were empty when the files were on disk. Both were wrong evidence delivered confidently. The orchestrator re-checked the files with `ls` before acting.
- **Lesson:** Same family as H-1209-make-check-silently-stopped-testing-the-code-once-the-crate: exit status and presence claims need direct evidence. Reviewer briefs now demand `; echo exit=$?` without a pipe and `ls -la` before calling a directory empty. HS-02's reviewers, briefed that way, reported correctly.
