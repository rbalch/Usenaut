# get: `usenaut search` and `usenaut get` for movies, episodes and seasons

## Goal

From a terminal, `usenaut get "dune part two"` shows a numbered shortlist with the winner
preselected and the reasons for each score. You confirm, and a Plex-named file lands in
the movies directory, downloaded in resumable segments. `usenaut get "babylon 5 s05"`
resolves the season through TVmaze, takes one release for the whole season where one
exists, fills gaps from the ranking, and reports which episodes diverged and which are
missing. Inkling advises on near-ties when it is up; when it is down, a banner says so and
ranking stays rule-based. Every step of the way there is a command to run: the CLI grows
one feature per task.

This plan replaces T-02 to T-14 of `docs/specs/first-slice.md`. Every product decision
in that spec's *Decisions* section still stands unless this spec says otherwise; this
plan re-cuts the work so each PR is something to run. The parts not built here (RAR sets, now in `docs/specs/hard-to-find.md`;
the ratatui TUI, prefs editing and learning, LLM name rescue and spam checks, MCP) are
`docs/specs/tui-and-mcp.md`.

## Approach

```
usenaut (bin) ─▶ usenaut-cli: clap; one module per command under src/cmd/
                   search · parse · get · why · doctor
                      │ (translates and prints; no decisions)
                      ▼
usenaut-core
  request ─▶ metadata (TMDB movies, TVmaze shows) ─▶ search (SearchBackend)
     ─▶ parse names ─▶ filter (hard limits) ─▶ score (additive, explainable)
     ─▶ LLM advice on near-ties (LlmClient; rules-only fallback)
     ─▶ choice model (pure state machine) ─▶ download (Transport) ─▶ name ─▶ history
```

- **The CLI grows one command or flag per task.** Each command lives in its own
  `crates/usenaut-cli/src/cmd/<name>.rs`, registered in `lib.rs`. Interactive choice is a
  plain numbered prompt on stdin in this plan; `--pick N` is the non-interactive explicit
  confirmation. The ratatui TUI replaces the prompt in `tui-and-mcp`, rendering the same
  core choice model.
- **Edges are traits in core**: `SearchBackend`, `Transport`, `MetadataProvider`,
  `LlmClient`, plus an injectable clock. Tests use fakes; nothing hits a live service.
- **Offline Try it.** `[easynews] base_url` (and the TVmaze, TMDB and LLM base URLs) are
  config keys with the real defaults. A cargo example,
  `cargo run -p usenaut-core --example fixture_server`, serves the recorded fixtures,
  synthetic downloads and canned LLM answers on localhost, so every Try it runs without
  credentials: `tryit/config/usenaut/` is a config dir pointing at it, and the Easynews
  credentials come from `USENAUT_EASYNEWS_USER` / `USENAUT_EASYNEWS_PASS`. The human's
  last step in each Try it is the same command against the live service with their own
  config.
- **Fixtures are read in place.** Rust tests read the Easynews captures straight from
  `docs/specs/easynews-api/fixtures/` and the TVmaze captures from
  `docs/specs/get/fixtures/tvmaze/`; synthetic fixtures go under
  `crates/usenaut-core/tests/fixtures/`.
- Credentials, download `sig`s, farm URLs and the LLM host are secrets. They never reach
  logs, errors, CLI output, history or prompts.

## Out of scope

- RAR sets (`fty[]=ARCHIVE`): archive rows are not searched in this plan. Severance S02's
  English 2160p E01 exists only as RARs, so expect it to be missing until `hard-to-find`.
- The ratatui TUI, prefs editing and override learning, LLM name rescue and spam checks,
  MCP, and the job queue a background `follow` or MCP would need.
- par2, NNTP or NZB, library management after the file lands, music, multiple users.

## Decisions

- Slice by what the human can run: the CLI grows each task, rather than building core
  layers first (asked in planning, 2026-12-09; `P-1209-slice-plans-through-real-cli-commands`,
  pending in a chore PR).
- The old first slice splits into two epics: this one, then `tui-and-mcp` (asked, 2026-12-09;
  `P-1209-split-plans-past-ten-tasks-into-epics`, pending).
- Whole-season `get` is in this epic, because the human's own test is a Babylon 5 season
  they picked by hand (asked, 2026-12-09). They will eyeball Usenaut's picks against
  theirs on the live Try it; their pick is not encoded as a test
  (`P-1209-demo-with-titles-the-human-knows`, pending).
- CI and the dependency bump ship first as `docs/specs/ci-checks.md`, and the harness
  audit's fixes as `docs/specs/harness-fixes.md` (asked, 2026-12-09;
  `P-1209-fix-harness-gaps-before-the-next-epic`, pending); `epic-get` is cut from
  `develop` only after both have landed.
- First `get` downloads in one stream; segments, resume and the bandwidth cap follow in
  the next task (planner's choice, to get a file on disk one task sooner).
- Interactive choice is a numbered stdin prompt plus `--pick N`; with no TTY and no
  `--pick`, `get` refuses (AGENTS.md: no unconfirmed downloads). `on_clear_winner = "auto"`
  is honoured only with `--yes`.
- Offline Try it through config base URLs and a fixture-server example (planner's
  choice). `--scale N` on the fixture server divides every `rawSize` by N in search
  responses and serves that many bytes, so download Try its fetch megabytes, not the
  real 24 GB.
- Resume state lives in a `.part.state` sidecar; there is no `jobs` table in this plan.
  The history store records downloads and choices only (planner's choice; the queue is
  for `tui-and-mcp`'s MCP jobs).
- The sister key normalises codec aliases (`H264` = `AVC1` = `x264`) and does not include
  the uploader when a group is known. Real data: Babylon 5 S05's
  `… NTSC DVD DD5.1 x264 MMI` set covers all 22 episodes but was posted by two uploaders
  with `vcodec` `H264` on some episodes and `AVC1` on others; the first-slice fallback key
  (poster, xres, vcodec, bitrate) would split it in two.
- TVmaze show resolution breaks score ties toward a show that has premiered and has
  episodes. Real data: `search/shows?q=babylon 5` returns the 1993 series (id 475) and an
  in-development reboot (id 57926, no episodes) at the same score.
- Carried from `first-slice` unchanged: ranking order and ADR-0001
  (`docs/adr/0001-use-additive-scoring-with-advisory-llm.md`), size bands per source
  tier, source ladder and blocks, HDR policy, codec order, English audio, clear-winner
  margin, Plex naming templates, history in `$XDG_DATA_HOME/usenaut/`, TMDB for movies and
  TVmaze for shows, the hybrid season search, title anchoring at the start of `fn`.

## Tasks

| ID | Title | Depends on | What the human can run once it merges |
|---|---|---|---|
| G-01 | `usenaut search`: Easynews client and raw rows | – | `usenaut search "dune part two"` prints a table of raw rows |
| G-02 | Release-name parser and `usenaut parse` | G-01 | `usenaut parse "<name>"`; `search` gains parsed columns |
| G-03 | Filter, score and explain in `search` | G-02 | `search` ranks; `--why` shows each score's parts, `--dropped` the filtered rows and reasons |
| G-04 | `usenaut get` for a movie: prompt, download, Plex name | G-03 | `usenaut get "dune part two"` → pick → a named file on disk |
| G-05 | Segmented, resumable downloads with a bandwidth cap | G-04 | Interrupt a `get`, re-run it, watch it resume; `--limit-rate` |
| G-06 | History: re-download warning and `usenaut why` | G-04 | `usenaut why <file>`; a second `get` of the same film warns first |
| G-07 | LLM advice, natural-language requests, offline banner | G-04 | `get "dune part two but not 4k"`; near-tie reasons; the banner when inkling is down |
| G-08 | TMDB: canonical movie title and runtime check | G-10, G-07 | `get` names files with TMDB's title and year; wrong-length fakes are dropped. **Held** for the TMDB fixture |
| G-09 | `usenaut doctor` | G-01 | `usenaut doctor [--live]` lists every dependency's health |
| G-10 | Single TV episodes through TVmaze | G-04 | `usenaut get "babylon 5 s03e01"` → `Babylon 5 (1993)/Season 03/…s03e01.mkv` |
| G-11 | Whole seasons from one release, with gaps reported | G-10 | `usenaut get "babylon 5 s05"` offers season plans and downloads one |

- G-09 runs beside G-02 onward (disjoint files apart from the CLI's command registry).
- G-08 builds on G-10's metadata trait and config section, so it follows G-10. It also
  follows G-07: when TMDB has no match, the LLM suggests what the user meant and TMDB
  confirms it. A typed year is a hint that G-08 corrects from TMDB, with a note
  (decided planning `hard-to-find`, 2026-12-09).
- After G-04, G-05, G-06, G-07 and G-10 are independent features, but all touch the `get` flow
  and its CLI command, so they run in order unless their `files` turn out disjoint.
- A mid-epic landing PR after G-06 merges keeps each landing within the 4–10 PR guide.

## Open questions

- Starting weights and size bands: the human tunes them after real use (carried from
  `first-slice`).
- The meaning of `u`, `gx`, `sb`, `spamf`, `sS` (carried; low priority).
- **Smart search (the next plan, raised 2026-12-10).** When the rules come back thin or in
  the wrong shape (no seasons, overall episode numbers, alternate titles, date-numbered
  shows), the local model reads what came back and proposes the next search or numbering
  mapping; code checks each proposal against a search, TVmaze/TMDB or the parsed release;
  at most ~3 extra searches; it says what it worked out (the human chose this shape,
  2026-12-10; details settle at planning). First case: *Transformers: Rescue
  Bots Academy* (TVmaze: 2 seasons of 52). Fixtures come from the human's live tests after
  this epic lands (P-1210-rules-first-the-small-model-when-they-fail).
- Multi-episode files (`S05E01E02`) and season packs are not mapped to episodes (G-11).
- The 1 MiB TVmaze body cap degrades shows past ~1200 episodes; a long-running MCP server
  will need a TTL on the per-client episode cache (G-10 review).

## Epic branch

`epic-get`, cut from `develop` once this spec and the `ci-checks` and `harness-fixes`
landings have all merged there.
