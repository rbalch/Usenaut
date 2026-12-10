---
id: F-1209-adapter-reads-the-process-environment-it-was-given
kind: finding
title: 'Adapter reads the process environment it was given'
date: '2026-12-09'
bin: '2'
---
### F-1209-adapter-reads-the-process-environment-it-was-given — Adapter reads the process environment it was given
- **Date:** 2026-12-09 (G-04, PR #49)
- **Bin:** 2
- **Claim:** `cmd/get.rs` drew progress based on `std::io::stdout().is_terminal()` instead of the injected output, so get_cli failed whenever a person ran `make check` in a terminal, though CI and agent shells passed. Checkable: below `src/main.rs`, no adapter code calls `std::io::stdout()`/`stdin()`/`std::env::var`; they come in as parameters.
- **Action:** soft — `run_with_terminals` injects both TTY flags; main passes the real values.
- **Notes:** the code reviewer caught it by running the suite under `script`. Preference P-1209-adapters-take-their-environment-as-a-parameter already says this; the fix round that added it was sent without citing it. If it graduates, clippy's `disallowed-methods` in a `usenaut-cli` clippy.toml would enforce it almost for free.
