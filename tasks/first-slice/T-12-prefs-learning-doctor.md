---
id: T-12
plan: first-slice
title: Prefs editing, override learning, doctor
status: todo
depends_on: [T-05, T-09]
files:
  - crates/usenaut-core/src/prefs_edit.rs
  - crates/usenaut-core/src/learn.rs
  - crates/usenaut-core/src/doctor.rs
  - crates/usenaut-core/tests/prefs_edit.rs
  - crates/usenaut-core/tests/learn.rs
  - crates/usenaut-core/tests/doctor.rs
rules: []
---

## Goal

Three core use cases the adapters expose:

- Natural-language prefs edits: "I've gone off 2160p" becomes a TOML diff, which the
  user confirms before it is written.
- Override learning: after three similar overrides, Usenaut proposes a prefs diff.
- `doctor`: a health report on everything Usenaut depends on.

## Scope

1. **`propose_prefs_edit(text) -> PrefsProposal{diff, new_toml}`.**
   - The LLM (strict JSON) returns structured edit operations against the prefs schema
     (set key, reorder list, add or remove a list item). It never returns free TOML.
   - The operations are applied with `toml_edit`, keeping comments and formatting.
   - The result is validated by re-parsing with the T-01 loader. Invalid → rejected
     with the reason.
   - `apply(proposal)` writes atomically, keeping a `.bak`. Nothing is written without
     an explicit apply.
   - With the LLM down → `Error::LlmUnavailable` and a hint to edit the file by hand.
2. **`learn::suggest(history) -> Option<PrefsProposal>`.**
   - Looks at the recent overrides (T-05) and finds a consistent pattern across at least
     3 of them, e.g. the user picked x264 over a higher-ranked AV1 each time.
   - Turns that into the same structured operations, with an evidence list (dates, titles).
   - Deterministic; it doesn't need the LLM.
   - Once rejected, the same suggestion is not offered again (stored in history).
3. **`doctor() -> Report{checks: [Check{name, status: Ok|Warn|Fail, detail, fix_hint}]}`**,
   covering:
   - the secrets file exists with mode 0600, or env overrides are set;
   - config and prefs parse;
   - Easynews auth: one minimal search, **only when the caller passes `live: true`**;
   - the LLM endpoint is reachable and returns a valid strict-JSON answer to a tiny
     probe (with `live: true`);
   - the TMDB key is present (Warn if not);
   - each destination dir exists, is writable, and has at least N GB free (Warn);
   - history opens.

   Details never contain secret values or the LLM `base_url` host. It is a private LAN
   address, so print "configured" or "unreachable" instead.

## Non-scope

- The CLI or MCP surface (T-13, T-14). Learning over anything except prefs.

## Acceptance

- `cargo test -p usenaut-core --test prefs_edit --test learn --test doctor` → exit 0,
  with fakes, and covers:
  - **Prefs editing:**
    - "I've gone off 2160p" with a fake LLM returning a remove-op leaves 2160p out of
      the resolutions;
    - the comments in the file survive;
    - an invalid op (unknown key) is rejected;
    - nothing changes on disk before `apply`.
  - **Learning:**
    - three overrides that preferred x264 to AV1 produce a suggestion that demotes AV1,
      with 3 evidence items;
    - two overrides produce nothing;
    - a rejected suggestion is not offered again.
  - **Doctor:**
    - a 0644 secrets file → Fail with a `chmod 600` hint;
    - an unreachable LLM → Warn, not Fail;
    - no check's detail contains the sentinel password, or the sentinel host from the
      test config.
- `make check` → exit 0.

## Context

- AGENTS.md: prefs are data, editable by the user and by Usenaut itself, never
  constants.
- Spec: `docs/specs/first-slice.md`, section "Decisions" (Extras).

## Manual QA

`usenaut prefs "I've gone off 2160p"` shows a readable diff and writes it only on
confirm. `usenaut doctor --live` comes up all green on the human's machine.
