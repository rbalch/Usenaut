---
name: orchestrate
description: >-
  Run task files through the build→review→triage loop. For each task, in dependency order: a builder in its own worktree, acceptance tests first, two reviewers, findings mediated by you until approved, then squash, push, and a PR to the spec's epic branch, which you merge there once CI is green and review is handled. The epic lands on develop by a landing PR from the epic branch itself, always at spec end (or once only human-run work is left) and sooner if it grows (on average 4 to 10 merged PRs as a guide; suggest one to the human when well past that, never force it). Triage findings into the ledger after each task. Use with a task directory or a single task file written by the planner skill.
---

Read `docs/codex.md` first, then read `.claude/skills/orchestrate/SKILL.md` in full.
Then read `docs/codex-review.md`; its named Codex-only replacements take precedence
over shared scoring, check repetition, and repeat-review instructions. Follow the
remaining workflow with the guide's tool, model, and worktree mappings. Pass the
review policy to every worker brief; do not edit `.claude/` to tune Codex.
Resolve both paths from the repository root, not this skill's folder.
When the workflow calls another skill, use its entry under `.agents/skills/`.
