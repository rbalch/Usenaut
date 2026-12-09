---
id: T-14
plan: first-slice
title: MCP adapter
status: todo
depends_on: [T-11, T-12]
files:
  - crates/usenaut-mcp/src/lib.rs
  - crates/usenaut-mcp/src/tools.rs
  - crates/usenaut-mcp/tests/mcp.rs
rules: []
---

## Goal

`usenaut mcp` runs a stdio MCP server, so Claude can find and download things through
the same core use cases as the CLI. The choice model becomes a tool result with
numbered options, and a download only starts on an explicit confirm-tool call.

## Scope

1. Tools (names indicative):
   - `usenaut_search(request) -> {session_id, banner?, previous_download?, choices: [{index, summary, score, why, suspicious?}]|season_plans}`;
   - `usenaut_explain(session_id, index)`;
   - `usenaut_refine(session_id, text)`;
   - `usenaut_confirm(session_id, index, redownload?: bool)`, which starts the job and
     returns a `job_id`;
   - `usenaut_status(job_id?)`, which reports progress, done, failed or missing;
   - `usenaut_prefs_propose(text)` and `usenaut_prefs_apply(proposal_id)`;
   - `usenaut_doctor(live?)`.
2. Sessions are in-memory with a TTL. Jobs run in the server process using core's job
   queue, so a confirm returns quickly and `status` polls.
3. Release names in tool output are labelled as untrusted data from Easynews, so the
   calling model doesn't follow instructions inside filenames.
4. Never return secrets, sigs, URLs, the LLM host, or absolute paths outside the
   configured download dirs.
5. Implement `usenaut_mcp::serve` (stubbed in T-01). The CLI already routes
   `usenaut mcp` to it, so this task never touches `src/main.rs` or the CLI crate.

## Non-scope

- New behaviour in core. HTTP or SSE transport (stdio only). Auth (single local user).

## Acceptance

- `cargo test -p usenaut-mcp --test mcp` → exit 0, driving the server over in-memory
  stdio with fake core deps, and covers:
  - **Search:** `search` returns choices whose `why` matches the core breakdown;
  - **Confirm gate:** `confirm` is the only path that starts a download (the fake
    transport sees no fetch before it);
  - **Redownload:** a `previous_download` without `redownload: true` is refused;
  - **Status:** `status` shows completion and the final path;
  - **No secrets:** a sentinel sig, password or LLM host never appears in any tool
    output;
  - **Untrusted names:** a release name containing an instruction is returned inside
    the untrusted-data field.
- `make check` → exit 0.

## Context

- AGENTS.md: "nothing interesting may live only in one adapter". Secrets never cross
  into MCP responses.
- Choice and job models: T-10, T-11.

## Manual QA

Register `usenaut mcp` in Claude Code, ask "get me Dune Part Two", and confirm that
Claude shows the choices and asks before calling confirm.
