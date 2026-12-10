---
id: H-1210-mutation-run-exhausted-the-host-memory
kind: harness
title: 'Mutation run exhausted the host memory'
date: '2026-12-10'
bin: null
---
### H-1210-mutation-run-exhausted-the-host-memory — Mutation run exhausted the host memory
- **Date:** 2026-12-10 (G-05 build)
- **Claim:** during G-05's `make mutants`, a mutated `usenaut_core` test binary grew to 50–55 GB and the kernel OOM killer fired twice (11:51 and 12:08), taking down the human's terminal session and the agent session with it. A mutant turned a chunk bound in the segmented downloader into an unbounded list. Nothing capped the memory of a mutation run, so one runaway mutant could take the whole machine.
- **Action:** soft — `make mutants` and `make red-proof` now run in a user systemd scope capped at `MEMCAP` (default 12G, no swap); with `OOMPolicy=continue` (added in PR #55, after review found the host default `stop` killed every job in the scope on one OOM), a runaway is killed inside the scope (exit 137) and cargo-mutants records it. G-05 also bounds its chunk list by the file size, so even a mutated bound cannot allocate past it.
