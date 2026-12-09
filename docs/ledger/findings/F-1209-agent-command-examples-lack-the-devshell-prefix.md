---
id: F-1209-agent-command-examples-lack-the-devshell-prefix
kind: finding
title: 'Agent command examples lack the devShell prefix'
date: '2026-12-09'
bin: '2'
---
### F-1209-agent-command-examples-lack-the-devshell-prefix — Agent command examples lack the devShell prefix
- **Date:** 2026-12-09 (HF-02, #19)
- **Bin:** 2
- **Claim:** a backticked `make`, `cargo` or `uv` command in `.claude/agents/` or `.claude/skills/` that an agent is told to run has a `nix develop … --command` prefix (or sits in prose that already states it). Checkable by a grep over `.claude/` with an allow-list for explanatory prose.
- **Action:** soft — fixed in review (`pr-feedback` step 4.3, `thread-judge`). No control yet.
- **Notes:** a cousin of F-1209-bare-nix-develop-used-as-an-agent-setup-step (that one is a bare `nix develop` step; this is no devShell at all). Both predate the sync. Kept separate because the checks differ.
