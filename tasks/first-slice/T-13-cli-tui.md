---
id: T-13
plan: first-slice
title: CLI adapter and ratatui TUI
status: todo
depends_on: [T-11, T-12]
files:
  - crates/usenaut-cli/Cargo.toml
  - crates/usenaut-cli/src/lib.rs
  - crates/usenaut-cli/src/args.rs
  - crates/usenaut-cli/src/tui/mod.rs
  - crates/usenaut-cli/src/tui/choice.rs
  - crates/usenaut-cli/src/tui/progress.rs
  - crates/usenaut-cli/tests/cli.rs
  - README.md
rules: []
---

## Goal

The `usenaut` command a human uses. Clap parses the arguments, and ratatui renders
core's choice and progress models. It translates and renders only; every decision lives
in core.

## Scope

1. Commands:
   - `usenaut get <text…>` [`--yes` for pre-authorized auto, `--no-llm`];
   - `usenaut why <path>`;
   - `usenaut prefs <text…>` (shows the diff, then asks to apply);
   - `usenaut prefs suggest` (shows the learning suggestion, if any);
   - `usenaut doctor [--live]`;
   - `usenaut mcp` (calls `usenaut_mcp::serve`, stubbed in T-01 and implemented by
     T-14; do not touch the mcp crate);
   - `usenaut --version`.
2. TUI for the choice model:
   - a table with #, resolution, codec, source, HDR, audio, size, group and score, with
     the preselected row highlighted;
   - a detail pane with the breakdown, LLM reason and suspicious flag;
   - the banner when the LLM or metadata is degraded;
   - for TV, the season-plan view with per-episode sources;
   - keys: ↑/↓ or j/k, Enter pick, 1–9 quick-pick, `m` more, `r` refine (inline text
     input), `x` explain, `s` or Esc skip, `q` quit;
   - the redownload warning is a confirm dialog.
3. Progress view: one bar per active file, plus overall rate and ETA. Ctrl-C leaves
   `.part` files and prints how to resume (run the same `get` again).
4. Final report: where the files landed; for TV, which episodes diverged or are missing.
5. Not a TTY (piped) → refuse interactive choice with a clear message, unless `--yes`
   is given and pre-authorization applies.
6. Shell completions via `usenaut completions <shell>`.
7. README: install via `nix build`, the config files, and a quick tour.

## Non-scope

- New behaviour in core. If the TUI needs data core doesn't expose, the builder reports
  it rather than computing it in the adapter.

## Acceptance

- `cargo test -p usenaut-cli --test cli` → exit 0, and covers:
  - **Key handling:** driving the TUI with ratatui's `TestBackend` and scripted key
    events over a fake core session renders the preselected row; `j`, `Enter` sends
    `Pick(1)`; `x` renders the breakdown; `r` plus text sends `Refine`.
  - **Banner:** the offline banner appears when the fake session reports `RulesOnly`.
  - **Non-TTY:** `get` exits non-zero with the message, and with `--yes` and no
    pre-authorization it still refuses.
  - **No secrets:** a run whose fakes are seeded with sentinel secrets never prints
    them (stdout and stderr captured).
- `cargo tree -p usenaut-core | grep -E 'clap|ratatui'` → no output.
- `make check` → exit 0.

## Context

- Choice model and actions: T-10, `crates/usenaut-core/src/get/choice.rs`; TV plans:
  T-11.
- Thin-adapter rule: AGENTS.md, "Architectural shape".

## Manual QA

The plan's done-demo, on the human's machine:
1. `usenaut get "dune part two"` → shortlist with reasons, Enter →
   `~/Downloads/movies/Dune Part Two (2024)/…mkv`.
2. `usenaut get "babylon 5 s05"` → a one-release season plan, which downloads.
3. Ctrl-C a download, then re-run it: it resumes.
4. Stop inkling, then `get` → banner, still works.
