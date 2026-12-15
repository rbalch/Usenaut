---
name: ledger-ops
description: Mechanics of the ledger governance harness in this repo — author a decision, supersede a rule, add a control and its pragma, rebuild the generated view, and run the integrity check. Use whenever a rule needs to be created, changed, retired, or debugged, or when check-governance fails.
---

Read `docs/codex.md` first, then read `.claude/skills/ledger-ops/SKILL.md` in full.
Then read `docs/codex-review.md`; its named Codex-only replacements take precedence
over shared scoring, check repetition, and repeat-review instructions. Follow the
remaining workflow with the guide's tool, model, and worktree mappings. Pass the
review policy to every worker brief; do not edit `.claude/` to tune Codex.
Resolve both paths from the repository root, not this skill's folder.
When the workflow calls another skill, use its entry under `.agents/skills/`.
