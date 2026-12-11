---
id: F-1209-acceptance-criterion-observable-only-on-an-uncached-run
kind: finding
title: 'Acceptance criterion observable only on an uncached run'
date: '2026-12-09'
bin: '3'
---
### F-1209-acceptance-criterion-observable-only-on-an-uncached-run — Acceptance criterion observable only on an uncached run
- **Date:** 2026-12-09 (RL-01 task file, plan-time and dispatch critic)
- **Bin:** 3
- **Claim:** A criterion asks for output ("`nix flake check` shows the check being built") that appears only when the result is not already in the store; a re-run prints `running 0 flake checks`. `nix flake check` has no `--rebuild`.
- **Action:** worked around: reviewers forced it with `nix build .#checks.<system>.<name> --rebuild`. A planning note, not a control.
