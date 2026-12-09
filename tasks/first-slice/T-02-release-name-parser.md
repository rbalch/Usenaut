---
id: T-02
plan: first-slice
title: Release-name parser
status: todo
depends_on: [T-01]
files:
  - crates/usenaut-core/src/release/mod.rs
  - crates/usenaut-core/src/release/parse.rs
  - crates/usenaut-core/tests/release_parse.rs
  - tests/fixtures/release-names.txt
rules: []
---

## Goal

A deterministic, guessit-style parser that turns a release filename (`fn`) into a
structured `ParsedName`. Scoring, sister matching and title anchoring all depend on it.
It must be fast and pure, because hundreds of names are parsed per search and the LLM
is only a rescue path.

## Scope

1. `parse(fn: &str) -> ParsedName` with optional fields:
   - title tokens, year;
   - season, episode (also multi-episode `S01E01E02` and `S01E01-E03`) or season pack;
   - resolution (`2160p/1080p/720p/576p/480p`);
   - codec (`AV1`, `x265/h265/HEVC`, `x264/h264/AVC`, `XviD/DivX`);
   - source (Remux, BluRay/BDRip/BRRip, WEB-DL, WEBRip, WEB, HDTV/PDTV, DVDRip, and the
     blocked set CAM/TS/TC/SCR);
   - HDR (`HDR`, `HDR10`, `HDR10+`, `DV`/`DoVi`, `DV HDR`/`HYBRID`);
   - audio (`Atmos`, `DDP5.1`, `TrueHD`, `AAC2.0`);
   - language tags (`MULTI`, `DUAL`, `FRENCH/TRUEFRENCH`, `iTALiAN`, `GERMAN`, `POLISH`,
     `PLDUB`, `LATIN SPANISH`, …);
   - edition flags (`PROPER`, `REPACK`, `REMASTERED`, `INTERNAL`);
   - release group (after the final `-`, ignoring a trailing `[tag]`);
   - `is_sample`.
2. A `confidence` / `unparsed` signal, so T-09 knows which names to send to the LLM
   (e.g. no title or no SxxEyy where one is expected).
3. `title_matches(fn, canonical_title, year: Option<u16>) -> bool`. The canonical title
   must sit at the **start** of `fn`, with `[ ._-]` separators, case-insensitive, an
   optional leading "The " handled both ways, and an optional year right after. So
   "The Bear" matches `The.Bear.S02E01…` but not `B.J. and the Bear - S02E01`,
   `the.yogi.bear.show.s02e01` or `the.island.with.bear.grylls.s02e01`. It also matches
   compact forms such as `BABYLON5 S03E01` for "Babylon 5".
4. `tests/fixtures/release-names.txt`: one name per line with its expected parse, at
   least 60 real names. Take them from the `fn` fields in
   `docs/specs/easynews-api/fixtures/*.json`, and include the junk and dub cases.

## Non-scope

- Any I/O, scoring or LLM calls. Resolution from `xres` (that is T-08, which merges
  the name and the metadata).

## Acceptance

- `cargo test -p usenaut-core --test release_parse` → exit 0. It is table-driven over
  `release-names.txt`, and must include:
  - `Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab` → 2160p, HEVC, WEB-DL,
    DV, Atmos, group `kebab`;
  - `severance.2022.s02e01.multi.dv.2160p.web.h265-higgsboson` → year 2022, S02E01,
    MULTI;
  - `Babylon.5.S03E01.1080p.BluRay.x264-BORDURE` → group `bordure`;
  - `dune.part.two.2024.dv.2160p.web.h265-ethel.sample` → `is_sample`;
  - `The.Expanse.S02E01.Safe` → S02E01, no group, marked as having no tags;
  - all the `title_matches` positive and negative cases in Scope item 3.
- `make check` → exit 0.

## Context

- Junk examples and why anchoring matters: `docs/specs/easynews-api.md`, section
  "Findings that shape the client" (items 1, 2, 4, 6).
- `fn` has no extension; the extension comes separately.

## Manual QA

None.
