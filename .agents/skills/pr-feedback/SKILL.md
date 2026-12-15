---
name: pr-feedback
description: Work through outside review threads (a human's, or any bot's) on every open PR in our stack. Judge each thread fix or decline, post the table to the human as a report (asking only about needs-human forks), fix the agreed ones with a builder and two reviewers, re-squash, restack every PR above, then give each fixed thread its commit and resolve it (never a human's thread), merge what is done into its epic branch, and triage into the ledger. Use when an outside reviewer has left threads, or the human says "handle the PR feedback".
---

Read `docs/codex.md` first, then read `.claude/skills/pr-feedback/SKILL.md` in full.
Then read `docs/codex-review.md`; its named Codex-only replacements take precedence
over shared scoring, check repetition, and repeat-review instructions. Follow the
remaining workflow with the guide's tool, model, and worktree mappings. Pass the
review policy to every worker brief; do not edit `.claude/` to tune Codex.
Resolve both paths from the repository root, not this skill's folder.
When the workflow calls another skill, use its entry under `.agents/skills/`.
