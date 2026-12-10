---
id: H-1209-orchestrator-drafted-task-promised-what-its-tools-cannot-do
kind: harness
title: 'Orchestrator-drafted task promised what its tools cannot do'
date: '2026-12-09'
bin: null
---
### H-1209-orchestrator-drafted-task-promised-what-its-tools-cannot-do — Orchestrator-drafted task promised what its tools cannot do
- **Date:** 2026-12-09 (G-12, drafted mid-run by the orchestrator)
- **Claim:** A task the orchestrator drafted itself (no planner session) shipped three claims nobody ran: a remedy (cargo-mutants) that does not mutate the cases that prompted it, a Try it step that checked out a commit lacking the new target, and exit-code passthrough that GNU make cannot give. The task-critic caught the first round of drafting errors, a check-in review caught the remedy, and the build caught the rest.
- **Action:** soft — noted. Each was corrected with the human's approval.
- **Notes:** A drafted task's Try it and its promises about a tool can be tried in a minute before the critic runs; the planner's plan-time critic does not exist for these.
