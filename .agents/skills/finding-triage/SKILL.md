---
name: finding-triage
description: Sort a human's dislike of agent output into already-lintable, articulable-as-a-control, or genuine taste — then apply the rule of three before promoting anything to a CI-enforced control. Use whenever the user rejects a pattern, says "don't do that", or asks for a new rule. Also logs the observation for the ledger.
---

Read `docs/codex.md` first, then read `.claude/skills/finding-triage/SKILL.md` in full.
Then read `docs/codex-review.md`; its named Codex-only replacements take precedence
over shared scoring, check repetition, and repeat-review instructions. Follow the
remaining workflow with the guide's tool, model, and worktree mappings. Pass the
review policy to every worker brief; do not edit `.claude/` to tune Codex.
Resolve both paths from the repository root, not this skill's folder.
When the workflow calls another skill, use its entry under `.agents/skills/`.
