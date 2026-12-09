---
id: T-08
plan: first-slice
title: Filter, scoring and candidate grouping
status: todo
depends_on: [T-02, T-03]
files:
  - crates/usenaut-core/src/rank/mod.rs
  - crates/usenaut-core/src/rank/candidate.rs
  - crates/usenaut-core/src/rank/filter.rs
  - crates/usenaut-core/src/rank/score.rs
  - crates/usenaut-core/tests/rank.rs
  - docs/examples/prefs/video.toml
rules: []
---

## Goal

Turn raw search rows into ranked `Candidate`s, each with a per-preference score
breakdown. First comes a deterministic filter of hard limits that nothing downstream
can override; then additive scoring driven entirely by `prefs/video.toml`. This is the
"why was this picked" engine (ADR-0001).

## Scope

1. **Grouping.**
   - Each eligible single video row becomes one `Candidate::Single`.
   - Archive rows (`fty[]=ARCHIVE` results) are grouped by release name (the `fn` minus
     the volume suffix) into a `Candidate::RarSet` with an ordered volume list, total
     size and a completeness check. Sets with gaps in their volume numbering are
     dropped.
   - Exact duplicates are removed by hash. Reposts are merged on lower-cased `fn` plus
     size rounded to the MiB, keeping the newest.
2. **Release facts** merge `ParsedName` (T-02) with row metadata:
   - resolution from `xres` (≥3200 → 2160p, ≥1800 → 1080p, ≥1200 → 720p, else SD),
     with the name as a tie-breaker;
   - codec from `vcodec`, falling back to the name;
   - languages from `alangs`, falling back to name tags;
   - runtime from `runtime`.
3. **Hard filter.** Every drop records a reason, which feeds `x explain`. Drop when:
   - `passwd` or `virus` is set;
   - `is_sample`, or the runtime is under 10 min (unless the request is for a sample);
   - the source is blocked;
   - the size is above `max_size_gb` or below `min_size_gb`;
   - English audio is required and the release is known to lack it (`alangs` present
     without `eng`, or a dub tag with no MULTI or DUAL);
   - the title doesn't match (`title_matches` from T-02, given the canonical title);
   - for TV, the season or episode doesn't match the request;
   - the runtime is more than ±25% off the metadata runtime, when that is known.
4. **Additive score.** Every component comes from prefs and appears in the breakdown:
   - resolution ladder;
   - codec order (with ties);
   - source ladder;
   - HDR policy (bonus for HDR10, HDR10+ and DV-with-fallback; penalty for DV-only,
     shown as "DV, no fallback", which in this slice means `DV` without
     `HDR`/`HDR10`/`HYBRID` in the name);
   - Atmos bonus;
   - dual-audio penalty;
   - size-band fit per source tier, in GB per hour from size and runtime;
   - PROPER and REPACK bonuses;
   - a small RAR-set penalty (unpacking costs time and disk).
5. `rank(rows, request, prefs) -> Ranking{candidates (sorted), dropped (with reasons), clear_winner: bool}`.
   `clear_winner` uses `clear_winner_margin`.
6. Write the default weights and bands into `docs/examples/prefs/video.toml`, with
   comments. Keep the T-01 parser in sync if new keys are needed (the files list allows
   the prefs model to grow; report it if it does).

## Non-scope

- The LLM (T-09). Sister-episode matching (T-11). Changing prefs (T-12).

## Acceptance

- `cargo test -p usenaut-core --test rank` → exit 0, over the T-03 fixtures, and covers:
  - **Dune:** the top candidate is the Kebab 2160p WEB-DL DV; samples, the
    Polish/Italian/German/French-only dubs, the HDTS and the off-title junk ("Maspalomas…",
    adult titles) are all in `dropped` with reasons.
  - **The Bear S02E01:** off-title shows are dropped by title anchoring.
  - **Severance archive rows:** they group into complete `RarSet`s, e.g.
    `severance.s02e01.2160p.web.h265-successfulcrab` with its volumes in order.
  - **Breakdown:** every candidate's points sum to its score.
  - **Prefs drive the result:** changing a weight in a test prefs file changes the
    order (proof that nothing is hard-coded).
  - **Hard limits hold:** a candidate above `max_size_gb` is never in `candidates`
    under any weights.
- `make check` → exit 0.

## Context

- Decisions on ranking, sizes, HDR, sources and dual audio:
  `docs/specs/first-slice.md`, section "Decisions", and
  `docs/adr/0001-use-additive-scoring-with-advisory-llm.md`.
- Data quirks: `docs/specs/easynews-api.md`, sections "Per-row fields" and "Findings
  that shape the client".

## Manual QA

The human reads the breakdown for Dune in a later TUI run and adjusts the weights in
their own prefs file. Starting weights are expected to need tuning.
