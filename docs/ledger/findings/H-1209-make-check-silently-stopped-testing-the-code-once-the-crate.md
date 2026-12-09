---
id: H-1209-make-check-silently-stopped-testing-the-code-once-the-crate
kind: harness
title: 'make check silently stopped testing the code once the crate became a workspace'
date: '2026-12-09'
bin: null
---
### H-1209-make-check-silently-stopped-testing-the-code-once-the-crate — make check silently stopped testing the code once the crate became a workspace
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** — (harness finding)
- **What happened:** The scaffold's Makefile ran a bare `cargo test` / `cargo clippy` / `cargo fmt`, which cover only the root package. After T-01 made a workspace, `make check` went green with 0 Rust tests run, and the builder's "make check exit 0" evidence was true but empty. Only the reviewer, by reading test counts, caught it. Fixed in PR #2 (`--workspace` / `--all`).
- **Lesson:** "exit 0" is not evidence without the test-count lines. Orchestrator briefs now ask for `test result:` lines. The `new-project` scaffold template should ship `--workspace` from day one. That is an upstream fix, outside this repo.
