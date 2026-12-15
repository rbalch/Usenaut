---
name: finding-triage
description: Sort a human's dislike of agent output into already-lintable, articulable-as-a-control, or genuine taste — then apply the rule of three before promoting anything to a CI-enforced control. Use whenever the user rejects a pattern, says "don't do that", or asks for a new rule. Also logs the observation for the ledger.
---

Read `docs/codex.md` first, then read `.claude/skills/finding-triage/SKILL.md` in full.
Follow that workflow with the Codex tool, model, and worktree mappings in the guide.
Resolve both paths from the repository root, not this skill's folder.
When the workflow calls another skill, use its entry under `.agents/skills/`.
