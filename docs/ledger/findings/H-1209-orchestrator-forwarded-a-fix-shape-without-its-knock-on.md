---
id: H-1209-orchestrator-forwarded-a-fix-shape-without-its-knock-on
kind: harness
title: 'Orchestrator forwarded a fix shape without its knock-on'
date: '2026-12-09'
bin: null
---
### H-1209-orchestrator-forwarded-a-fix-shape-without-its-knock-on — Orchestrator forwarded a fix shape without its knock-on
- **Date:** 2026-12-09 (G-04, PR #49)
- **Claim:** in G-04's first fix round the orchestrator forwarded two fix shapes as given: "pick the next name when the .part exists" (a reviewer's M2) and "redraw only when stdout is a terminal" (N2). Each fixed its finding and caused a regression the next review caught: a stale `.part` from Ctrl-C orphaned the Plex name, and the CLI tests failed in a real terminal. Both knock-ons were visible from the cases each change touched. The orchestrate skill's fix list asked for "the required fix shape and how to re-verify", but not for the existing behaviour a fix changes, so this was a gap in the skill as well as a lapse.
- **Action:** soft — the fix-list line in the orchestrate skill (section 3) now asks for the existing behaviour each fix changes and how to re-verify both.
