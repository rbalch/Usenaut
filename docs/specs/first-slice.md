# first-slice: `usenaut get` for movies and TV seasons, CLI and MCP

> **Re-planned 2026-12-09.** T-01 shipped (PR #2). T-02 to T-14 were layer tasks with
> nothing to run until T-13, so they were re-cut into runnable slices:
> [`get.md`](get.md) (search, rank, movie and season `get`, history, LLM advice, doctor)
> and [`tui-and-mcp.md`](tui-and-mcp.md) (RAR sets, the TUI, prefs learning, MCP). The
> *Decisions* below still stand unless those specs say otherwise. The original task briefs
> are kept locally under `tasks/first-slice/archive/`.

## Goal

`usenaut get "dune part two"` shows a ratatui shortlist with the winner preselected
and a per-preference score breakdown. You press Enter. A Plex-named file lands in
`~/Downloads/movies`, downloaded in segments and resumable.

`usenaut get "severance s02"` resolves the season through TVmaze. It assembles the
season from one release where it can, fills gaps from the ranking, and reports which
episodes diverged and which are missing.

Claude can do both through `usenaut mcp`. Inkling advises when it is up; when it is
down, Usenaut says so and carries on with rule-based ranking.

## Approach

```
crates/
  usenaut-core   (lib; no clap/ratatui/MCP deps)
  usenaut-cli    (lib; clap + ratatui; renders core's choice model)
  usenaut-mcp    (lib; MCP server over the same core use-cases)
src/main.rs      (the single `usenaut` binary; `usenaut mcp` runs the server)

core pipeline
  request ──LLM parse (regex fast path)──▶ Request{kind,title,year,season,episodes,overrides}
     │
     ├─▶ metadata (TVmaze for TV, TMDB for movies) ─▶ canonical title, year, episode list, runtimes
     ├─▶ search (Easynews trait) ─▶ raw rows (video singles + archive sets)
     ├─▶ parse names (deterministic; LLM rescue for unparsed) ─▶ Release
     ├─▶ filter (hard limits, never overridable) ─▶ eligible
     ├─▶ score (additive, explainable) ─▶ ranked + "why"
     ├─▶ LLM advice on near-ties + spam check (advisory; falls back to rules when down)
     ├─▶ choice state model (CLI renders it in a TUI; MCP returns it as a tool result)
     ├─▶ history (sqlite): dedupe warning, record choice and overrides
     └─▶ download (Transport trait) ─▶ unpack store-mode RAR ─▶ rename to template
```

Edges are traits in core, so tests use fakes: `SearchBackend`, `Transport`,
`MetadataProvider`, `LlmClient`, and a `Clock` where time matters. Credentials,
download `sig`s and farm URLs are secrets. They never reach logs, errors, MCP output
or LLM prompts.

The API ground truth is [easynews-api.md](easynews-api.md).

## Decisions

- Pipeline order: deterministic filter first, then additive TRaSH-style scoring, then
  LLM advice on near-ties only. The LLM never overrides a hard limit. See
  [ADR-0001](../adr/0001-use-additive-scoring-with-advisory-llm.md).
- Size: a GB-per-hour sweet-spot band **per source tier**, so Remux competes inside its
  own band. `max_size_gb` stays a hard cap.
- Sources: Remux > BluRay > WEB-DL > WEBRip > HDTV. CAM, TS and screeners are blocked.
- HDR (Plex on every client): bonus for HDR10, HDR10+, and Dolby Vision that has an
  HDR10 fallback layer. Penalty for DV-only releases (profile 5). Small bonus for Atmos.
- Codec order unchanged: AV1 > x265 ≈ x264 > others. Known risk: older iPads make the
  Plex server transcode AV1.
- English audio: required. Releases with English as a secondary track (MULTI or a dub
  plus eng) are allowed but penalised. `alangs` is the signal, with name heuristics
  when it is null.
- Clear winner: TUI opens with #1 preselected. "Clear" means #1 beats #2 by a
  configurable margin. `auto` mode exists but is off by default.
- Run model: foreground, built on an internal job queue so a later `follow` can reuse it.
- UI: ratatui TUI that renders a core choice state model. The model is tested without
  a terminal.
- Archives: single video files, plus RAR sets in **store mode**, unpacked in-process
  in pure Rust. Compressed or encrypted sets are rejected; there is no par2 repair.
- Downloads: 4 Range segments per file, 2 files at a time, resume from `.part`,
  optional bandwidth cap, size check against `rawSize`.
- Naming: Plex-style templates in config, e.g.
  `{title} ({year})/{title} ({year}).{ext}` and
  `{show} ({year})/Season {season:02}/{show} ({year}) - s{season:02}e{episode:02}.{ext}`.
  Once the file has landed, Usenaut is done with it.
- History: sqlite in `$XDG_DATA_HOME/usenaut/`. Asking for something already downloaded
  shows the earlier pick and asks before downloading again.
- Metadata: TVmaze (no key) and TMDB (key in `secrets.toml` under `[tmdb] api_key`).
- LLM jobs: parse the request, advise on near-ties and explain, rescue names the parser
  can't classify, and act as a second opinion on fakes and spam. Every call uses a
  strict `json_schema`, frames release names as data, and has a short connect timeout.
  When inkling is unreachable, a banner says "LLM offline: rule-based ranking".
- Extras in this plan: `usenaut doctor`, learning from overrides (suggests a prefs diff
  after 3 similar overrides), and natural-language prefs editing (LLM proposes a TOML
  diff, you confirm).
- Seasons: a hybrid search. One season query (up to 3 pages), compared against the
  TVmaze episode list, then per-episode queries for the missing episodes. Sister key:
  (group, resolution, codec, source); for names with no tags, fall back to (poster,
  xres, vcodec, bitrate band). Title matching is anchored at the start of `fn`.
- Layout: a cargo workspace with one binary.

## Tasks

| ID | Title | Depends on |
|---|---|---|
| T-01 | Workspace layout and config, secrets, prefs loading | none |
| T-02 | Release-name parser | T-01 |
| T-03 | Easynews search client | T-01 |
| T-04 | Metadata client: TVmaze and TMDB | T-01 |
| T-05 | History store (sqlite) | T-01 |
| T-06 | Segmented, resumable downloader | T-01 |
| T-07 | RAR store-mode extractor | T-01 |
| T-08 | Filter, scoring and candidate grouping | T-02, T-03 |
| T-09 | LLM advisor | T-08 |
| T-10 | Movie `get` use case and choice model | T-04, T-05, T-06, T-07, T-09 |
| T-11 | TV seasons and sister-episode matching | T-10 |
| T-12 | Prefs editing, override learning, doctor | T-05, T-09 |
| T-13 | CLI adapter and ratatui TUI | T-11, T-12 |
| T-14 | MCP adapter | T-11, T-12 |

What can run in parallel:

- T-02 through T-07 all start once T-01 merges.
- T-12 can run beside T-10 and T-11.
- T-13 and T-14 run side by side at the end.

## Out of scope

- par2 repair; compressed or encrypted RARs; NNTP or NZB.
- Library management after the file lands, including Plex scans.
- Music. The `prefs/music.toml` schema stays, but nothing is built on it.
- Multiple users or accounts.

## Future (noted, not planned)

- Post-download hook or a built-in Plex partial scan.
- `usenaut follow`: a watch list plus a systemd timer that auto-grabs new episodes
  within the limits you pre-authorized.
- Upgrade detection ("you have 1080p x264; 2160p AV1 is available").
- Music: album grouping and "sister tracks".
- ntfy or libnotify notifications; fzf picker; `--json` everywhere.

## Open questions

- What `u`, `gx`, `sb`, `spamf` and `sS` mean. Owner: whoever next touches T-03. They
  are low priority while the copied values keep working.
- Starting values for the size bands and score weights. Owner: the human, tuned after
  real use. T-08 ships them as defaults in `prefs/video.toml`, never as code constants.
