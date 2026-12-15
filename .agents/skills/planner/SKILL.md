---
name: planner
description: Plan a piece of work with the human, then write the spec, the task files, and an ADR if the plan chose between real alternatives. Runs in the main session because planning is a conversation. Use at the start of any feature, milestone, or change larger than a one-line fix — before any code is written.
---

Read `docs/codex.md` first, then read `.claude/skills/planner/SKILL.md` in full.
Then read `docs/codex-review.md`; its named Codex-only replacements take precedence
over shared scoring, check repetition, and repeat-review instructions. Follow the
remaining workflow with the guide's tool, model, and worktree mappings. Pass the
review policy to every worker brief; do not edit `.claude/` to tune Codex.
Resolve both paths from the repository root, not this skill's folder.
When the workflow calls another skill, use its entry under `.agents/skills/`.
