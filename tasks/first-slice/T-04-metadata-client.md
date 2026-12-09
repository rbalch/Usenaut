---
id: T-04
plan: first-slice
title: "Metadata client: TVmaze and TMDB"
status: todo
depends_on: [T-01]
files:
  - crates/usenaut-core/src/metadata/mod.rs
  - crates/usenaut-core/src/metadata/tvmaze.rs
  - crates/usenaut-core/src/metadata/tmdb.rs
  - crates/usenaut-core/tests/metadata.rs
  - tests/fixtures/tvmaze/
  - tests/fixtures/tmdb/
rules: []
---

## Goal

A `MetadataProvider` trait that resolves a loose title into canonical facts: the
canonical title, year, episode list with air dates and runtimes, and the latest aired
season. Later tasks use this to anchor titles, find "the new season", know when a
season is complete, and catch fakes by runtime.

## Scope

1. `trait MetadataProvider`:
   - `find_show(title, year?) -> Vec<ShowMatch>`;
   - `season(show_id, season) -> Season{episodes: [Episode{number, title, airdate, runtime_mins}]}`;
   - `latest_aired_season(show_id, today)`;
   - `find_movie(title, year?) -> Vec<MovieMatch{title, year, runtime_mins, tmdb_id}>`.
2. TVmaze (`api.tvmaze.com`, no key) for shows; TMDB (v3, `api_key` from T-01 secrets)
   for movies.
   - Without a TMDB key, `find_movie` returns `Error::NotConfigured`; the caller
     degrades.
   - The TMDB key is a `Secret` and is never printed.
3. Aired versus announced: episodes with a future airdate are listed but marked
   `aired: false`. "Today" comes from an injectable clock.
4. Recorded JSON fixtures for "Severance", "The Bear", "Babylon 5" and "Dune: Part Two",
   served by a mock HTTP server in tests.
   - Fixtures are captured **once by the human** with a small documented `curl`
     recipe in the test module docs.
   - TVmaze needs no auth. A TMDB fixture must have the key stripped from any recorded
     URL.

## Non-scope

- Caching beyond process memory. Anime and absolute numbering. Any use of the results
  (T-10, T-11).

## Acceptance

- `cargo test -p usenaut-core --test metadata` → exit 0, and the tests cover:
  - "the bear" resolving to *The Bear* (2022) ahead of *B.J. and the Bear*;
  - Severance season 2 having 10 episodes with runtimes;
  - `latest_aired_season` respecting the injected date;
  - a missing TMDB key giving `NotConfigured`;
  - the TMDB key never appearing in error text (sentinel check).
- `make check` → exit 0.

## Context

- Why this exists: `docs/specs/first-slice.md`, section "Decisions" (Metadata, Seasons).
- TVmaze is rate-limited to about 20 calls per 10 s; one show plus one season is 2
  calls.

## Manual QA

The human runs the documented fixture-capture recipe once, before the builder starts
or when the builder asks.
