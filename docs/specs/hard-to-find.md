# hard-to-find: a quality bar, a deeper search, RAR sets and the NZBGeek bridge

Status: planned, 2026-12-11. Task files are under `tasks/hard-to-find/` (prefix `HTF`; `HF`
belongs to `harness-fixes`).

## Goal

You ask for a title, and Usenaut keeps widening its search, in a fixed order, until it
finds a release that meets your quality bar or runs out of places to look. The bar is a
dial you set per request: 1080p by default, raised with "in 4k" or `--bar 2160p`. Each
step of the search is reported, the shortlist marks which rows meet the bar, every report
says whether good 4K turned up, and when nothing meets the bar Usenaut says so plainly.
It searches the literal title first. Then it tries other titles: TMDB's alternatives and
rule-built ones first, then phrases the local LLM suggests. Then RAR sets. Then NZBGeek,
which names releases (and the hashed file names they were posted under) that an Easynews
title search cannot find. Downloads still go over Easynews HTTPS, and nothing downloads
without your confirmation.

The case that motivates the plan is *Transformers: Revenge of the Fallen* (2009). Every
readable single file on Easynews is a DVD or CD rip of 1.6 GB or less. The 1080p and
Blu-ray copies exist on Easynews only as RAR sets. NZBGeek lists 131 releases, many of
them good 1080p and 2160p, but in the 2026-12-11 probe Easynews served neither of the two
it was asked about. Probe data: `docs/specs/easynews-api.md`, findings 8 to 15.

## Approach

```
request ─▶ the bar: prefs default per kind, raised by "in 4k", set by --bar
        ─▶ step 1: video rows for the title (includes Easynews's AutoUnRAR rows)
             │ any row meets the bar? yes ─▶ stop, go to report
             ▼ no
           step 2a: deterministic title variants (TMDB alternative titles, short title + year)
             ▼ (same check after every step)
           step 2b: phrases the local LLM suggests (skipped, with the banner, when it is down)
             ▼
           step 3: RAR sets (fty[]=ARCHIVE), grouped into one candidate per set
             ▼
           step 4: NZBGeek (t=movie by IMDb id) ─▶ NZB ─▶ posted file names
                   ─▶ Easynews search for each name ─▶ candidates vouched by NZBGeek
             ▼
           report: per step, what was found and why it fell short; "good 4K: …";
                   then the shortlist, or "nothing meets your <bar> bar"
```

- **The bar is a per-request dial** (`P-1211-the-quality-bar-is-a-per-request-dial`).
  `prefs/video.toml` gains `[bar] movies = "1080p"` and `tv = "1080p"`. A request's words
  raise it ("in 4k", "4k", "uhd", "2160p" as a positive ask; "no 4k" stays G-07's
  exclusion); `--bar 2160p|1080p|720p` on `search` and `get` sets it outright. A row
  **meets** a bar when its resolution is at least the bar's and its size per hour of
  runtime is at or above its source's `size_bands` minimum. Above the band's maximum
  still meets the bar: that is a bigger file, not a worse one, and the size score already
  marks it down. A row's runtime is its own, else the film's TMDB runtime; with neither,
  the size cannot be checked and the row does not meet the bar (labelled
  `size unchecked`). A row with no known source is measured against the smallest
  `min_gb_per_hour` of all the bands. The bar decides *when to keep digging*; the
  additive score (ADR-0001) still decides the order.
- **Good 4K is reported from rows already fetched.** Every `search` and `get` report says
  `good 4K: <n> (best: <name>)` or `good 4K: none`, from the rows every step that ran has
  already returned, never from an extra search. "Good" is the 2160p bar.
- **The ladder is deterministic.** Steps always run in the same order with the same stop
  rule, so the same request against the same data climbs the same way. The LLM only
  supplies phrases at step 2b; it never decides whether to climb or what wins.
- **The ladder runs on its own, then asks.** Searches are cheap and downloads are not, so
  no step waits for approval. The CLI shows progress for each step. The final choice is
  the same confirmation `get` already has.
- **The ladder is for movies.** TV gets the bar, its labels and the 4K line, but no
  ladder: TMDB alternative titles and NZBGeek's movie search do not apply, and G-11
  already handles TV naming quirks.
- **Facts come from TMDB, never from the LLM** (`P-1209-the-local-llm-never-supplies-facts`).
  G-08's TMDB client gains the movie's alternative titles, IMDb id, original title and
  language, and its collection, in one `movie/{id}` call with
  `append_to_response=alternative_titles,external_ids`, plus `/collection/{id}` for the
  films in the collection. The IMDb id is what NZBGeek is searched by. The fields are
  *unverified* until task 2 records a TMDB capture with them (the G-08 fixture
  `movie-693134.json` already shows `imdb_id`, `original_title`, `original_language` and
  `belongs_to_collection`).
- **Title variants come from TMDB, from rules and from the LLM.** TMDB's alternative
  titles and a short title plus year are built deterministically. The LLM adds the phrases
  people actually post under (`transformers 2 2009`, `ROTF`, `Die Rache`): nicknames,
  numbered sequels, abbreviations and foreign titles that no rule can list. The probe's
  good RAR sets turned up only for `transformers 2 2009`. The prompt is seeded with facts
  so the model generates variants rather than recalling them: the canonical title, the
  year, the original title and language, TMDB's alternative titles, and the collection
  with this film's place in it by release date. It never holds a release name, so no
  Easynews text reaches the model. The answer is strict JSON whose schema holds only a
  list of phrase strings, capped at `behaviour.max_variant_queries`. Each phrase is an
  accepted alias for the title check of the rows it found, and the TMDB runtime check
  still applies. A candidate matched only by an LLM phrase and without a runtime to check
  is shown as `LLM phrase, runtime unchecked`, is never preselected, and never meets the
  bar, so the climb continues past it. With the LLM down, step 2b is skipped and the
  offline banner shows. `--why` names the phrase that found each row.
- **RAR sets** follow `docs/specs/first-slice.md`'s *Archives* decision (store mode,
  unpacked in pure Rust; `crates/usenaut-core/src/unrar/` is a placeholder today). Archive
  rows group by volume name (`.rar`, `.rNN`, `.partNNN`) into one candidate per set, with
  its total size. Passworded sets are dropped. The title check is looser for sets: the
  title, squeezed of punctuation and spaces, may appear anywhere in the set name. When Easynews has already unpacked a set
  (an `AutoUnRAR` video row exists), that row wins and the set is not offered. Test
  archives are made once with the real `rar` through a throwaway `nix shell`, committed
  small with the script that made them; the flake gains no unfree package
  (`P-1211-fixtures-from-unfree-tools-are-made-once-and-committed`).
- **NZBGeek is a new edge** behind an `Indexer` trait in core, with a Newznab client in
  the edge layer. `[indexer] base_url` (default `https://api.nzbgeek.info`) lives in
  `config.toml`; `[indexer] api_key` lives in `secrets.toml`, held to the same rules as
  the Easynews password, with a `USENAUT_INDEXER_API_KEY` override. The NZB is used only
  as a lookup: Usenaut reads the posted file names from it and never speaks NNTP
  (ADR-0002). Facts from the probe (findings 12 to 14): the IMDb id is sent without `tt`;
  `extended=1` gives `runtime`, `language` and `password`; a bad id answers HTTP 200 with
  an `<error>` body.
- **NZBGeek's word is not enough.** A bridged candidate skips the title-at-start-of-`fn`
  check, since its name may be random, but it must pass the TMDB runtime check (G-08) and
  every hard filter. `--why` names NZBGeek and the release title it reported.
- Secrets carried: the NZBGeek API key, and every URL that embeds it (each item's `link`
  and `enclosure`), never reach logs, errors, CLI output, history or prompts.

## Out of scope

- NNTP, and downloading NZBs over Usenet (ADR-0002).
- par2 repair; compressed or encrypted RARs; passworded sets, including ones whose
  password an indexer publishes.
- More than one indexer, and indexer TV search (`t=tvsearch`).
- The ladder for TV (the bar and the 4K line do apply to TV).
- Remembering "titles I love" at a higher bar; that would need G-14-style approval rounds.
- Indexers that need an invite (DrunkenSlug, NinjaCentral).

## Decisions

- The ladder of deeper searches is planned with the RAR work, and RAR moves here from
  `tui-and-mcp` (asked, 2026-12-09).
- This plan gets its own epic, after `get` and before `tui-and-mcp`
  (asked, 2026-12-09; `P-1209-split-plans-past-ten-tasks-into-epics`).
- Widen automatically, then ask (asked, 2026-12-09).
- The LLM suggests extra search phrases in step 2b, after the deterministic variants, from
  the title's facts alone, with each kept phrase becoming a title alias (asked, 2026-12-09).
- The stop rule is a per-request quality bar, default 1080p, raised by "in 4k" or `--bar`;
  the 4K line comes from rows already fetched (asked, 2026-12-11;
  `P-1211-the-quality-bar-is-a-per-request-dial`, pending on the chore chain).
- Obfuscated posts: an indexer is used for lookup, and downloads stay on Easynews HTTPS
  (asked, 2026-12-09; ADR-0002).
- The indexer is NZBGeek, configured as plain Newznab; the human has an account and the
  API was probed on 2026-12-11 (findings 12 to 15).
- RAR test archives are made once with real `rar` and committed with their script (asked,
  2026-12-11; `P-1211-fixtures-from-unfree-tools-are-made-once-and-committed`, pending).
- Tiers first in the demo order (asked, 2026-12-11).
- Transformers: Revenge of the Fallen is the live demo title
  (`P-1209-demo-with-titles-the-human-knows`).
- `--yes` and `auto` take a clear winner only when it meets the bar; otherwise they ask
  (asked, 2026-12-11; `P-1211-yes-never-takes-a-pick-below-the-bar`, pending).
- RAR set names pass the title check when the title appears anywhere in them (asked,
  2026-12-11; `P-1211-rar-set-names-are-matched-loosely`, pending).
- The README is brought up to date as the epic's last task, HTF-08 (asked, 2026-12-11).
- Made alone: the ladder is for movies only; a row whose size cannot be checked never
  meets the bar; above a band's maximum still meets it; an unknown source uses the most
  lenient band.

## Tasks

| Id | Title | Depends on | What the human can run once it merges |
|---|---|---|---|
| HTF-01 | The quality bar and the 4K line | — | `usenaut search "transformers revenge of the fallen"` labels each row with the highest bar it meets, ends `nothing meets your 1080p bar` and `good 4K: none`; `--bar 720p` and "in 4k" move the bar |
| HTF-02 | Title variants | HTF-01 | `usenaut search` for a movie also tries TMDB's alternative titles, `<short title> <year>` and the LLM's phrases until a row meets the bar, printing each step and, with `--why`, which phrase found each row |
| HTF-03 | RAR sets in `search` | HTF-01 | `usenaut search --type archive "transformers 2 2009"` lists each set once with size, volume count and bar label; `--dropped` shows passworded sets |
| HTF-04 | RAR download and unpack | HTF-03 | `usenaut get` on a store-mode set leaves one named video file and no volumes |
| HTF-05 | NZBGeek client and `usenaut indexer search` | — | `usenaut indexer search "transformers revenge of the fallen"` lists NZBGeek's releases with size and the file names in each NZB; `doctor` checks the key; a `secrets.toml` with `[indexer]` loads again |
| HTF-06 | The hash bridge | HTF-05, HTF-02 | NZBGeek's file names become Easynews candidates, runtime-checked, with NZBGeek in `--why`. **Dropped** at HTF-05's checkpoint, 2026-12-12 (below) |
| HTF-07 | The full ladder in `get` | HTF-02, HTF-04, HTF-05 (HTF-06 if built) | `usenaut get "transformers revenge of the fallen in 4k"` climbs, reports each step and the 4K line, and offers the best |
| HTF-08 | README brought up to date | HTF-07 | `README.md` matches the branch: every Usage command runs offline as shown; the bar, the ladder, RAR sets and NZBGeek are explained; nothing merged is still "planned" |
| HTF-09 | `--on-easynews` counts exact name matches | HTF-05 | `usenaut indexer search --files 5 --on-easynews …` says `yes (1 exact of 3 rows)` only when a row's file name equals the posted one. Added mid-run so the checkpoint could be settled |

Order: HTF-01 first. Then HTF-02, HTF-03 and HTF-05 can run side by side (HTF-05 does not
need HTF-01 at all and may start at once). HTF-04 after HTF-03, HTF-06 after HTF-05 and HTF-02, HTF-07 after those, HTF-08 (the
README, asked for by the human while planning) last.

**HTF-05 is an experiment with a checkpoint.** Once it merges, the human runs
`usenaut indexer search` for the demo titles and some of their own hard cases, and
searches Easynews for the file names it prints. If Easynews serves none of them (the
2026-12-11 probe found neither of two), HTF-06 is dropped, HTF-07 runs the ladder
without step 4, and this spec records the result. HTF-06 carries a hold line until then.

**Result (2026-12-12): HTF-06 is dropped; HTF-07 runs the ladder without step 4.** The human
ran `usenaut indexer search --files 5 --on-easynews "transformers revenge of the fallen"` (0
of 5), then the orchestrator, with the human's config and at their request, ran `--files 39`
after HTF-09 made the check count exact `fn` matches only. Of NZBGeek's first 39 releases of
the film:
- 18 have a random 20- to 30-character main file name (`HBNvLQJagDTSiGjmYZzE66Emwyxjiy…`),
  and two more a random 12-character one (`ArqZujx3JG1w.mkv`, an ISO `pd6uAySIsDwT.iso`):
  none on Easynews. This is the case the bridge exists for.
- 15 are named after the release: none on Easynews (and a title search would find them anyway).
- Release 13 is a Blu-ray folder whose main file is `00003.m2ts`; its one exact row is an
  unrelated 52 MiB `00003.mp4`.
- Releases 29, 38 and 39 have 4-character names (`MwRV.mkv`, `p1Fi.mkv`, `nUzA.mkv`): 29 has
  0 exact of 228 rows; 38 and 39 have 0 exact in the first 250 of 14677 and 2478 rows, which
  HTF-06 as planned (page 1 only) could not have searched past either.

The human set the bar: a file listed in Easynews' search index counts, no download needed,
and if none is, axe HTF-06. NZBGeek knows these posts but Easynews' search does not list
them, so a name-for-name bridge finds nothing for the film it was planned around.

## Open questions

- Why Easynews unpacked some RAR sets but not others (`Transformer2_1080_2009` and
  `bdr-transformers2` have no AutoUnRAR row). It decides how often step 3 downloads
  volumes itself. Owner: HTF-03, which records what the fixtures show.
- `Transformer2_1080_2009` was posted as `HD_esp`, probably with Spanish audio. Archive
  rows have no `alangs`; HTF-03 reads the language from the set's name and subject only,
  and a set with none is treated as unknown audio, as video rows without `alangs` are.
  Reading the first volume's header for the inner file's tracks is not planned.
- ~~Whether NZBGeek's file names are on Easynews often enough to be worth HTF-06.~~ Settled
  2026-12-12: no (the checkpoint result above).
- Whether an NZB's posts can be fetched over NNTP from the Easynews account when its web
  search does not list them. That reaches the files HTF-06 could not, but NNTP is out of
  scope (`AGENTS.md`, *Transport*); a new plan, owner: the human.
- Follow-ups the live checks turned up, not yet tasks (owner: the human): a release with no
  audio language (a German dub, "Transformers 2 - Die Rache") ranked first for a user who
  wants English; `search` printed `page 0 of 0`; `--on-easynews` looks up `.rar` and `.iso`
  main files as video; NZBGeek's `password=-1` is shown as is; an unknown field in
  `secrets.toml` is reported by line only, withholding its (non-secret) name.
- More follow-ups from HTF-07's review (owner: the human): HTF-03 keeps single-volume
  `.rar` files with no video in them (game cracks, keygens, soundtracks) as sets, and step 3
  now lists them under every movie `get` (69 for `transformers 2 2009`); a filter on size
  against the film's band, or on the inner file, would drop them. Whether
  `P-1211-yes-never-takes-a-pick-below-the-bar` covers TV and `get --type archive` too:
  HTF-07 applies it to the movie ladder only.
- Whether `follow` (watch list plus timer) joins `tui-and-mcp` or a later epic. Owner: the
  human (carried from `docs/specs/tui-and-mcp.md`).

## Epic branch

`epic-hard-to-find`, cut from `develop` once this spec's PR has merged.
