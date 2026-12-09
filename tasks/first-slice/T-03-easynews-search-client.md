---
id: T-03
plan: first-slice
title: Easynews search client
status: todo
depends_on: [T-01]
files:
  - crates/usenaut-core/src/easynews/mod.rs
  - crates/usenaut-core/src/easynews/search.rs
  - crates/usenaut-core/src/easynews/model.rs
  - crates/usenaut-core/tests/easynews_search.rs
  - tests/fixtures/easynews/
rules: []
---

## Goal

A `SearchBackend` trait in core, plus an HTTPS implementation against the members-site
`solr-search` endpoint. It returns typed rows (video singles and archive volumes) with
every secret wrapped. Everything downstream consumes this type.

## Scope

1. `trait SearchBackend { async fn search(&self, q: &SearchQuery) -> Result<SearchPage> }`.
   `SearchQuery` holds the query string, a `FileType` (Video, Audio, Archive), the page
   and the page size.
2. `HttpsSearch` (reqwest with rustls) builds the parameter set in
   `docs/specs/easynews-api.md`, section "Search". It sends Basic auth from the T-01
   secrets and a fixed `User-Agent`, and uses a 30 s timeout.
3. Parse the JSON regardless of `Content-Type`.
   - A body starting with `<`, or a 401/403, becomes `Error::Auth`.
   - Other non-2xx statuses become `Error::Http(status)`.
   - Malformed JSON becomes `Error::Parse`, which **does not** echo the body.
4. `Row` holds the named fields: `hash`, `fn`, `extension`, `raw_size`, `runtime_secs`,
   `xres`, `yres`, `vcodec`, `acodec`, `alangs`, `slangs`, `passwd`, `virus`, `poster`,
   `groups`, `posted_at`, `kind` (the `type` field), and `sig: Secret`.
   - `dlPort` is accepted as a number or a string.
   - The page-level `sid` is a `Secret`.
   - `download_url(row, page)` builds the URL in "Download" and returns a `Secret`.
5. Throttle to at most one search per second through an injectable clock or sleeper,
   so tests don't sleep.
6. `search_all(q, max_pages)` paginates. It stops at `numPages`, at an empty page, or
   when a page repeats the first hash of page 1.
7. Copy the scrubbed fixtures from `docs/specs/easynews-api/fixtures/` to
   `tests/fixtures/easynews/`, and serve them from a local mock HTTP server in tests.

## Non-scope

- Filtering, junk removal and scoring (T-08). Downloads (T-06). Retrying on a stale
  sig (T-10). Any live call from tests.

## Acceptance

- `cargo test -p usenaut-core --test easynews_search` → exit 0, and the tests cover:
  - `movie-dune-part-two.json` parsing to 46 rows, with the Kebab row at
    `raw_size == 24700140865`, `xres == 3840`, `yres == 1606` and `alangs == ["eng"]`;
  - `search-empty.json` giving zero rows;
  - HTML bodies and 401 mapping to `Error::Auth`;
  - the request carrying `fty[]=VIDEO`, `gps`, `pby` and Basic auth (checked on the
    mock server);
  - pagination stopping on a repeated first hash;
  - `format!("{:?}", row)` and every error's `Display` never containing a sig, sid,
    username or password (tested with sentinel values).
- `make check` → exit 0.

## Context

- Ground truth for the API: `docs/specs/easynews-api.md`. Prior art in Rust:
  `leancode/easynews-nzb`, `app/src/easynews.rs` (read it; don't vendor it).
- The fixtures are already scrubbed. Do not capture new ones without the human's OK.

## Manual QA

None.
