---
id: H-1213-parallel-try-it-snippet-runs-a-command-the-sandbox-refuses
kind: harness
title: 'Parallel Try it snippet runs a command the sandbox refuses'
date: '2026-12-13'
bin: null
---
### H-1213-parallel-try-it-snippet-runs-a-command-the-sandbox-refuses — Parallel Try it snippet runs a command the sandbox refuses
- **Date:** 2026-12-13 (TP-04 builder, TP-03/TP-05 rounds)
- **What happened:** `tryit/PARALLEL.md` opened with `rm -rf "$ROOT"`; the agents' sandbox refuses it, so builders and reviewers each improvised a fresh root by hand.
- **Lesson:** a shared snippet agents must follow is run once by an agent before it ships. Fixed in the TP-03 triage: the snippet picks a root that does not exist yet and only runs `mkdir -p`.
