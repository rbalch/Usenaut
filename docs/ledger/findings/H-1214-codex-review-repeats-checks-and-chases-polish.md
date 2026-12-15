---
id: H-1214-codex-review-repeats-checks-and-chases-polish
kind: harness
title: 'Codex review repeats checks and chases polish'
date: '2026-12-14'
bin: null
---
### H-1214-codex-review-repeats-checks-and-chases-polish
- **Claim:** The shared review checklist requires `make check` and separate runs
  of its component checks. The loop also asks for cheap nit fixes while targeting
  5/5, without stating that optional advice cannot lower the score.
- **Evidence:** `.claude/agents/reviewer.md` Required checks and Scoring;
  `.claude/skills/orchestrate/SKILL.md` section 3; the user's report that elapsed
  review time is too long. No measured speedup is claimed.
- **Action:** Add a Codex-only review policy for evidence reuse, a defined 5/5,
  focused repeat reviews, and independent checks of disputes. Leave Claude's
  files unchanged so the user can compare them. No new executable control:
  readiness judgments and useful review scope require case-specific evidence.
