---
id: H-1211-fix-task-criteria-drafted-during-live-testing-were-wrong
kind: harness
title: 'fix task criteria drafted during live testing were wrong'
date: '2026-12-11'
bin: null
---
### H-1211-fix-task-criteria-drafted-during-live-testing-were-wrong — fix task criteria drafted during live testing were wrong
- **Date:** 2026-12-11 (G-19 to G-21, fix tasks for #69 drafted by the orchestrator in one sitting during live testing, without a planner session)
- **Claim:** of four fix tasks drafted in one sitting, the task-critic sent back two as unbuildable (G-19 batching broke two resume tests and needed public test seams; the first G-21 needed a streaming rig and had a race), and review found two wrong criteria (G-20 "exactly one more first hop" under parallel workers; G-21 "does not compile" against a stubbed Interface). The critic and reviewers caught every one before merge, but the orchestrator corrected the G-20 and G-21 criteria itself and merged #74 and #75 before the human confirmed them, against the rule that a wrong criterion is the human's to settle. The human confirmed both afterwards (2026-12-11, "Keep both").
- **Action:** take a wrong criterion to the human before the PR merges, as AGENTS.md says; no new control. Noted so a pattern shows if orchestrator-drafted fix tasks keep failing the critic.
