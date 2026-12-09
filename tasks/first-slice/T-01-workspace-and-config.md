---
id: T-01
plan: first-slice
title: Workspace layout and config, secrets, prefs loading
status: in_review
depends_on: []
files:
  - Cargo.toml
  - Cargo.lock
  - src/main.rs
  - crates/usenaut-core/Cargo.toml
  - crates/usenaut-core/src/lib.rs
  - crates/usenaut-core/src/config.rs
  - crates/usenaut-core/src/secrets.rs
  - crates/usenaut-core/src/prefs.rs
  - crates/usenaut-core/src/paths.rs
  - crates/usenaut-core/src/error.rs
  - crates/usenaut-core/src/{release,easynews,metadata,history,download,unrar,rank,llm,get}/mod.rs  # stubs
  - crates/usenaut-core/src/{request,prefs_edit,learn,doctor}.rs  # stubs
  - crates/usenaut-core/tests/config.rs
  - crates/usenaut-cli/Cargo.toml
  - crates/usenaut-cli/src/lib.rs
  - crates/usenaut-mcp/Cargo.toml
  - crates/usenaut-mcp/src/lib.rs
  - flake.nix
rules: [DEC-0]
---

## Goal

Turn the single crate into a cargo workspace (`usenaut-core`, `usenaut-cli`,
`usenaut-mcp`, plus the root `usenaut` binary). Give core the one and only loader for
config, secrets and prefs. Every later task builds on these types.

## Scope

1. Workspace: `crates/usenaut-core` (lib), `crates/usenaut-cli` (lib), `crates/usenaut-mcp`
   (lib); the root package builds the `usenaut` binary, which depends on cli and mcp.
   `usenaut-core` must not depend on clap, ratatui or any MCP crate. The workspace
   inherits the existing `[lints]` (`unsafe_code = "forbid"`, clippy settings).
2. `paths`: resolve the config dir (`$XDG_CONFIG_HOME/usenaut`, else
   `~/.config/usenaut`) and the data dir (`$XDG_DATA_HOME/usenaut`, else
   `~/.local/share/usenaut`). Expand `~` in configured paths.
3. `secrets`: load `secrets.toml` with `[easynews] username/password` and an optional
   `[tmdb] api_key`.
   - Refuse to load unless the file mode is exactly 0600 (no group or other bits).
   - `USENAUT_EASYNEWS_USER` / `USENAUT_EASYNEWS_PASS` override the file. When both are
     set, a missing file is fine.
   - Secret values are held in a wrapper type whose `Debug` and `Display` print
     `[redacted]`.
4. `config`: load `config.toml` (`[llm]`, `[downloads]`, `[behaviour]`) and add:
   - `[downloads] segments = 4`, `concurrent_files = 2`, `bandwidth_limit` (optional,
     e.g. `"20MB/s"`), `templates.movie`, `templates.tv`;
   - `[behaviour] clear_winner_margin`.
   Every field gets a sensible default; unknown keys are an error naming the key.
5. `prefs`: load `prefs/video.toml` into a typed model covering the draft schema plus:
   - per-source size bands (GB per hour, as min/max for each source tier);
   - source ladder;
   - HDR policy;
   - dual-audio penalty;
   - score weights.

   Ship the defaults from the spec's Decisions section as a documented example file in
   the repo (`docs/examples/prefs/video.toml`), never as hard-coded rankings.
   `prefs/music.toml` parses but is unused.
6. **Pre-declare the plan's shape, so T-02 to T-12 never touch `lib.rs` or
   `Cargo.toml` and can run in parallel.**
   - `lib.rs` declares every planned module: `release`, `easynews`, `metadata`,
     `history`, `download`, `unrar`, `rank`, `llm`, `get`, `request`, `prefs_edit`,
     `learn`, `doctor`. Each is a stub file containing only a `//!` doc line naming its
     owning task.
   - Root `[workspace.dependencies]` plus the core crate's dependencies add everything
     those tasks need: `tokio`, `reqwest` (rustls, no default TLS), `serde`,
     `serde_json`, `toml`, `toml_edit`, `thiserror`, `regex`, `url`, `rusqlite`
     (bundled), `crc32fast`, `blake2`, `tracing`, `async-trait` if needed, and the
     dev-deps `tempfile` and `wiremock` (or an equivalent mock HTTP server).
   - The CLI crate gets `clap` and `ratatui`, and the MCP crate an MCP server crate
     (e.g. `rmcp`).
   - `usenaut-mcp` exposes `pub async fn serve(...)`, stubbed to return a "not yet
     available" error. `usenaut-cli` exposes `pub fn run(...)`. `src/main.rs` calls
     only these.
   - A later task that needs another dependency reports it rather than editing
     `Cargo.toml`.
7. One `core::Error` type for load failures. It names the file and key, never a secret
   value.

## Non-scope

- Writing or editing prefs (T-12). Any HTTP client. Any CLI subcommands beyond a
  `usenaut --version` that proves the binary links.

## Acceptance

- `cargo test -p usenaut-core --test config` → exit 0, and the tests cover:
  - loading from a temp `XDG_CONFIG_HOME`;
  - a secrets file at mode 0644 returning a permission error that names the path;
  - env vars overriding the file;
  - `format!("{:?}", secrets)` not containing the password;
  - an unknown config key erroring and naming the key;
  - missing optional sections getting defaults;
  - the user's draft `config.toml` and `prefs/video.toml` shapes (copied into test
    data with the `base_url` replaced) parsing.
- `cargo tree -p usenaut-core | grep -E 'clap|ratatui|rmcp'` → no output.
- `cargo run -- --version` → prints the version.
- `make check` → exit 0.

## Context

- Draft schema and intent: AGENTS.md, "Working context". The draft files live in the
  user's `~/.config/usenaut/`. Never copy the real `base_url` (a private LAN host) or
  secrets into the repo.
- The prefs defaults come from `docs/specs/first-slice.md`, section "Decisions".
- `flake.nix` may need `sqlite` or `pkg-config` for later tasks. Add only what this task
  needs.

## Manual QA

`chmod 644 ~/.config/usenaut/secrets.toml && cargo run -- --version` still works, since
`--version` doesn't load secrets. A later `doctor` (T-12) surfaces the permission error.
None beyond that.
