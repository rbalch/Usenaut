---
id: H-1213-an-agent-s-script-in-the-shared-scratchpad-was-overwritten
kind: harness
title: "An agent's script in the shared scratchpad was overwritten"
date: '2026-12-13'
bin: null
---
### H-1213-an-agent-s-script-in-the-shared-scratchpad-was-overwritten — An agent's script in the shared scratchpad was overwritten
- **Date:** 2026-12-13 (TP-06 and TP-07, run in parallel)
- **What happened:** two agents running Try its at once wrote helper scripts under the same name in the session's shared scratchpad; one ran the other's script, and its transcript described the wrong task until it was rerun.
- **Lesson:** briefs for parallel agents name a private scratch directory per agent (for example `build/<task>/` in its worktree); the orchestrator now says so in every builder and reviewer brief.
