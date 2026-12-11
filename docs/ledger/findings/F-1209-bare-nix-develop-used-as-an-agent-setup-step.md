---
id: F-1209-bare-nix-develop-used-as-an-agent-setup-step
kind: finding
title: 'Bare nix develop used as an agent setup step'
date: '2026-12-09'
bin: '2'
---
### F-1209-bare-nix-develop-used-as-an-agent-setup-step — Bare nix develop used as an agent setup step
- **Date:** 2026-12-09 (HS-03, PR #9)
- **Bin:** 2
- **Claim:** Agent-facing prose (skills, agent briefs) tells an agent to run a bare `nix develop` as a step. In a non-interactive Bash tool that opens a shell that exits or hangs, and later commands run outside the devShell. Checkable: `grep -rnE 'nix develop($|[^ -])' .claude/` finds no step that lacks `--command` (allowing prose that warns against it).
- **Action:** soft — fixed in review (every step now `nix develop --command …` or `direnv exec <wt> …`). No control yet.
- **Notes:** It appeared in builder, orchestrate and pr-feedback at once, and the old Usenaut builder had it too, so it predates this sync. Same-batch, so one sighting.
