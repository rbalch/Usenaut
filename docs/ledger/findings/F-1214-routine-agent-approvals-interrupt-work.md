---
id: F-1214-routine-agent-approvals-interrupt-work
kind: finding
title: 'Routine agent approvals interrupt work'
date: '2026-12-14'
bin: '3'
---
### F-1214-routine-agent-approvals-interrupt-work — Routine agent approvals interrupt work
- **Date:** 2026-12-14 (Codex setup)
- **Bin:** 3 — the user's preferred balance of prompts and access; no code control.
- **Claim:** approval prompts for a docs fetch and Nix setup interrupted the requested
  work. The user asked for fewer prompts while keeping limits on serious harm.
- **Action:** set project defaults to Auto-review with the workspace sandbox; record
  P-1214-routine-agent-work-proceeds-without-prompts. Keep managed limits and explicit
  human review steps. This does not turn off the sandbox or grant all commands access.
