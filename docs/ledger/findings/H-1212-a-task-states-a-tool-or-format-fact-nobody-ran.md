---
id: H-1212-a-task-states-a-tool-or-format-fact-nobody-ran
kind: harness
title: 'A task states a tool or format fact nobody ran'
date: '2026-12-12'
bin: null
---
### H-1212-a-task-states-a-tool-or-format-fact-nobody-ran — A task states a tool or format fact nobody ran
- **Date:** 2026-12-12 (HTF-04, build and code review)
- **Claim:** HTF-04's task file gave `rar -ma4` for RAR4 fixtures with `rar` 7.23 named as the version, but RAR 7 removed RAR4 creation (`ERROR: Unknown option: ma4`), which stopped the builder at its first step. It also said RAR4 volume headers carry no volume number; the end-of-archive block does when flag 0x0008 is set, and the committed fixtures have it. Neither the planner nor the task-critic ran the command or opened a sample. Checkable: every tool invocation a task gives verbatim was run once at plan time (the task cites the output), and a format claim cites its source.
- **Action:** the orchestrator ran `nix shell github:NixOS/nixpkgs/nixos-23.11#rar` (RAR 6.21), which makes RAR4, and patched the task; the reviewer's finding added RAR4 end-block numbers. Worth a line in the planner and task-critic briefs: run any command the task quotes.
