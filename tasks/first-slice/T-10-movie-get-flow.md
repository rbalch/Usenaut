---
id: T-10
plan: first-slice
title: Movie `get` use case and choice model
status: todo
depends_on: [T-04, T-05, T-06, T-07, T-09]
files:
  - crates/usenaut-core/src/get/mod.rs
  - crates/usenaut-core/src/get/choice.rs
  - crates/usenaut-core/src/get/naming.rs
  - crates/usenaut-core/src/get/jobs.rs
  - crates/usenaut-core/tests/get_movie.rs
  - crates/usenaut-core/tests/support/fakes.rs
rules: []
---

## Goal

The core use case that adapters call: request text in, a choice state model out, and
on confirmation a finished file at its Plex-style path. Both the CLI and MCP drive this
same API, so the code here *is* the product, and the adapters only render it.

## Scope

1. `Usenaut::new(config, secrets, prefs, deps)`, where `deps` holds the
   `SearchBackend`, `MetadataProvider`, `LlmClient`, `Transport`, `History` and
   `Clock`. All are traits or injectables, so tests use fakes from
   `tests/support/fakes.rs`.
2. `start_get(text) -> Session`. In order:
   - parse the request (T-09);
   - resolve the movie (T-04; degrade to the parsed title and year if TMDB is
     unavailable);
   - search video plus archive (T-03);
   - rank (T-08), then LLM advice (T-09);
   - check history for an earlier download (T-05).
3. The **choice state model** (`choice.rs`) is a pure state machine; the adapters render
   it.
   - State: the shortlist (≤ `max_choices`) with breakdown, LLM reason and suspicious
     flags; the preselected index (#1 when `clear_winner`); the banner (LLM offline,
     metadata degraded); `previous_download`.
   - Actions: `Pick(i)`, `More`, `Refine(text)` (re-runs with an added override),
     `Explain(i)` (full breakdown plus the drop reasons for near misses), `Skip`.
   - When `previous_download` is set, confirming needs an explicit `ConfirmRedownload`.
4. **On pick, for a RarSet:**
   - `fetch_head` volume 1 and `probe` it (T-07). If it is compressed or encrypted, mark
     the candidate rejected, tell the user why, and return to the choice state with the
     next best preselected;
   - otherwise download every volume, extract, verify, and delete the volumes.
5. **On pick, for a Single:** download (T-06).
6. **Stale sig.** `AuthOrStaleSig` triggers exactly one re-search for the same hash to
   get a fresh sig, then a retry. A second failure is reported as auth or expiry, never
   with the URL.
7. **Naming** (`naming.rs`): render the movie template from config
   (`{title} ({year})/{title} ({year}).{ext}`) and sanitise it for the filesystem.
   - Collisions get a ` (2)` suffix and are never overwritten.
   - The file lands under `[downloads] movies`.
8. **Jobs** (`jobs.rs`): every confirmed download becomes a `jobs` row (T-05) and runs
   in the foreground. An interrupted job resumes on the next `get` of the same item.
9. **Pre-authorization.** If `on_clear_winner = "auto"` and there is a clear winner with
   no previous download, the session can auto-confirm. This is off by default.
10. Record the choice (with override = pick ≠ #1) and the download in history,
    including the breakdown for `why`.
11. Progress events stream out of the session for adapters to render.

## Non-scope

- TV (T-11). Rendering (T-13 and T-14). Prefs edits and learning (T-12).

## Acceptance

- `cargo test -p usenaut-core --test get_movie` → exit 0, with fakes only, and covers:
  - `start_get("dune part two")` on the Dune fixture preselects the Kebab 2160p
    release and the breakdown is present;
  - `Pick(0)` on a fake transport produces `~/…/movies/Dune Part Two (2024)/Dune Part Two (2024).mkv`
    in a temp dir; the exact title comes from the TMDB fixture;
  - a history hit requires `ConfirmRedownload`;
  - `on_clear_winner = "ask"` never downloads without a `Pick`;
  - a compressed RarSet pick is rejected after `fetch_head` and the next candidate is
    preselected;
  - one stale-sig retry succeeds, and a second gives an auth error whose text contains
    no sentinel sig;
  - with the LLM fake down, the session banner reads `RulesOnly` and the flow completes;
  - `Refine("no 2160p")` re-ranks with 2160p excluded.
- `make check` → exit 0.

## Context

- Spec: `docs/specs/first-slice.md`, sections "Approach" and "Decisions" (clear winner,
  naming, history, archives).
- AGENTS.md "Never": no download the user has not confirmed or pre-authorized.

## Manual QA

Covered by T-13's manual QA.
