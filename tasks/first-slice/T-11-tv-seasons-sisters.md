---
id: T-11
plan: first-slice
title: TV seasons and sister-episode matching
status: todo
depends_on: [T-10]
files:
  - crates/usenaut-core/src/get/tv.rs
  - crates/usenaut-core/src/get/sisters.rs
  - crates/usenaut-core/src/get/mod.rs
  - crates/usenaut-core/src/get/naming.rs
  - crates/usenaut-core/tests/get_tv.rs
  - tests/fixtures/easynews/
rules: []
---

## Goal

`get "severance s02"`, `get "the bear s02e03"` and `get "the new season of X"` resolve
through TVmaze and assemble the episodes from **one release** where possible. Gaps are
filled from the ranking, and the result reports exactly which episodes diverged and
which are missing.

## Scope

1. **Resolve.** Canonical show and year (T-04), then the season or episodes requested.
   `latest_season` means the latest season with aired episodes, and only aired
   episodes are targeted.
2. **Hybrid search.**
   - Run one season query (`{title} s{NN}`, up to 3 pages, video plus archive).
   - Map the hits to episodes via T-02 and the anchored title match.
   - For each aired episode not yet covered, run a per-episode query
     (`{title} s{NN}e{MM}`).
   - Report the call count; searches are throttled at 1/s by T-03.
3. **Sister key** (`sisters.rs`):
   - normally (group, resolution, codec, source, plus edition flags that change the
     encode, e.g. REMASTERED);
   - for names without tags, (poster, xres bucket, vcodec, bitrate band ±20%).
4. **Season assembly.**
   - Score each release key by coverage first, then the mean per-episode score from
     T-08. A release that covers every episode beats a slightly better-scoring one that
     covers fewer. The weighting is a prefs knob.
   - Take the best key and fill the remaining episodes with each episode's top-ranked
     candidate.
   - The result is `SeasonPlan{primary_key, episodes: [{ep, candidate, from_primary: bool}], missing: [ep]}`.
5. **Choice model for TV.** The shortlist is a list of *season plans* (top N release
   keys), each showing coverage ("10/10 from BORDURE 1080p BluRay x264" or "8/10 + 2
   filled from KONTRAST"). `Explain(i)` lists each episode's source. Choosing a single
   episode stays on the T-10 flow.
6. **Download** the confirmed plan with `concurrent_files = 2`. A failed episode does
   not stop the rest. The final report lists done, diverged and missing episodes, and
   failures with reasons.
7. **Naming.** Render the TV template, e.g.
   `{show} ({year})/Season {season:02}/{show} ({year}) - s{season:02}e{episode:02}.{ext}`.
   Multi-episode files become `s02e01-e02`.
8. **Fixtures.** The fixtures already in `tests/fixtures/easynews/` (season Babylon 5
   S05, season The Bear S02, per-episode The Bear and Babylon 5, Severance) are enough.
   Add synthetic variants only for cases that are missing, such as a gap inside a
   release.

## Non-scope

- `follow` and auto-grabbing new episodes. Upgrade detection. Anime absolute numbering.

## Acceptance

- `cargo test -p usenaut-core --test get_tv` → exit 0, with fakes only, and covers:
  - **The Bear S02**, where the season query is junk: assembly falls back to
    per-episode queries and picks one release key across E01–E02, with off-title shows
    never appearing;
  - **Babylon 5 S05:** the season query alone covers every episode in the fixture, and
    no per-episode query is issued for covered episodes (counted on the fake);
  - **A gap in the primary release** is filled from the ranking, with `from_primary:
    false` and the report naming the episode;
  - **An episode found nowhere** appears in `missing`, and the flow still completes for
    the rest;
  - **Untagged names:** `BABYLON5 S03E01`-style names group by the fallback key;
  - **`latest_season`** with an injected date picks the latest season with aired
    episodes;
  - **Naming:** the TV template renders `Severance (2022)/Season 02/Severance (2022) - s02e01.mkv`.
- `make check` → exit 0.

## Context

- Live evidence for the hybrid strategy and the sister keys:
  `docs/specs/easynews-api.md`, findings 3, 4 and 7. Note that `setid` is per file and
  useless for grouping.
- AGENTS.md "TV sister episodes" defines the behaviour; this task is it.

## Manual QA

`usenaut get "babylon 5 s05"` offers a full-season plan from one release. `usenaut get
"severance s02"` honestly reports sparse coverage and the missing episodes.
