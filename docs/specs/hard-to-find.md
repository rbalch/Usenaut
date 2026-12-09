# hard-to-find: quality tiers, a deeper search, RAR sets and the indexer bridge

Status: outline. Its task files are written once `epic-get` has landed, against the
ranking, download and metadata code that exists by then
(`P-1209-split-plans-past-ten-tasks-into-epics`).

## Goal

You ask for a title, and Usenaut keeps widening its search, in a fixed order, until
it finds something in the sweet spot (the top tier of your quality preferences) or runs
out of places to look. It searches the literal title first. Then it tries other titles:
TMDB's alternatives and rule-built ones first, then phrases the local LLM suggests.
Then RAR sets. Then a Newznab indexer (NZBGeek) that maps obfuscated, hash-named posts
back to the films they hold. It stops at the first step that turns up a sweet-spot
release. It reports what each step found, then shows the shortlist, with anything below
the sweet spot labelled as such, or says plainly that nothing good exists. Downloads still go over Easynews HTTPS, and nothing downloads
without your confirmation.

The case that motivates the plan is *Transformers: Revenge of the Fallen* (2009). Every
readable single file is a DVD or CD rip of 1.6 GB or less. The 1080p and Blu-ray copies
exist only as RAR sets, and the obfuscated posts can only be identified through an
indexer. Probe data: `docs/specs/easynews-api.md`, findings 8 to 11.

## Approach

```
request ─▶ rung 1: video rows for the literal title (includes Easynews's AutoUnRAR rows)
             │ anything in the sweet spot? yes ─▶ stop climbing, go to report
             ▼ no
           rung 2a: deterministic title variants (TMDB alternative titles, short title + year)
             ▼ (same check after every rung)
           rung 2b: phrases the local LLM suggests (skipped, with the banner, when it is down)
             ▼
           rung 3: RAR sets (fty[]=ARCHIVE), grouped into one candidate per set
             ▼
           rung 4: indexer (Newznab t=movie by IMDb id) ─▶ NZB ─▶ obfuscated names
                   ─▶ Easynews search for each name ─▶ candidates vouched by the indexer
             ▼
           report: per rung, what was found and why it fell short ─▶ shortlist or "not found"
```

- **Quality tiers are prefs data.** `prefs/video.toml` gains named tiers, each a floor:
  minimum resolution plus a GB-per-hour band for each source tier. A candidate's tier is
  shown next to its score. The top tier is the sweet spot: after each rung, if any
  surviving candidate is in it, the climb stops. Otherwise the next rung runs, until the
  ladder is exhausted. Candidates accumulate across rungs. Tiers decide *when to keep
  digging*; the additive score (ADR-0001) still decides the order.
- **The ladder is deterministic.** Rungs always run in the same order with the same stop
  rule, so the same request against the same data climbs the same way. The LLM only
  supplies phrases at rung 2b; it never decides whether to climb or what wins.
- **The ladder runs on its own, then asks.** Search requests are cheap and downloads are
  not, so no rung waits for approval. The CLI shows progress for each rung. The final
  choice is the same confirmation `get` already has.
- **Facts come from TMDB, never from the LLM.** The LLM has no tools. G-08's TMDB client
  fetches the canonical title, year and runtime. This plan extends it to fetch the
  movie's alternative titles (`/movie/{id}/alternative_titles`), its IMDb id
  (`/movie/{id}/external_ids`; both can come in one call through `append_to_response`),
  its original title and language, and its collection (`belongs_to_collection`, then
  `/collection/{id}` for the films in it).
  These are *unverified* until a TMDB capture is recorded, like G-08's. The IMDb id is
  what the indexer is searched by. A typed year is a hint, never a filter: G-08 fixes a
  wrong one from TMDB and says so (`year fixed: …`), without asking.
- **Title variants come from TMDB, from rules and from the LLM.** TMDB's alternative
  titles and a short title plus year are built deterministically. The LLM adds the
  phrases people actually post under (`transformers 2 2009`, `ROTF`, `Die Rache`). This
  is the LLM's job here because those names cannot all be listed by rule: they are
  nicknames, numbered sequels, abbreviations and foreign titles. The probe's good RAR
  sets turned up only for `transformers 2 2009`. The prompt is seeded with facts so
  the model generates variants rather than recalling them: the canonical title, the
  year, the original title and language, TMDB's alternative titles, and the franchise
  (TMDB's collection) with this film's place in it by release date. It never holds a
  release name, so no Easynews text reaches the model. The answer is strict JSON whose schema
  holds only a list of phrase strings, capped at `behaviour.max_variant_queries`. There
  is no field for a year, title or id, so the model cannot supply a fact; a made-up
  phrase costs one wasted search. Each phrase is an accepted alias for the title check
  of the rows it found, and the TMDB runtime check still applies. A candidate matched
  only by an LLM phrase and without a runtime to check (RAR sets have none) is shown
  as `LLM phrase, runtime unchecked`, is never preselected, and never counts toward
  the sweet spot, so the climb continues past it. With
  the LLM down, rung 2b is skipped and the offline banner shows.
  `--why` names the phrase that found each row, so it is visible whether the LLM's
  phrases ever pay off. The LLM answers from its training alone, so for releases newer
  than the model it may suggest nothing useful. Its rung then finds nothing and the
  ladder moves on.
- **RAR sets** come from `tui-and-mcp`'s first task and move here, with
  `docs/specs/first-slice.md`'s *Archives* decision (store mode, unpacked in pure Rust). Archive rows group by volume name (`.rar`, `.rNN`, `.partNNN`) into
  one candidate per set, with its total size. Passworded sets are dropped. When Easynews
  has already unpacked a set (an `AutoUnRAR` video row exists), that row wins and the
  set is not downloaded.
- **The indexer is a new edge** behind an `Indexer` trait in core, with a Newznab client
  in the edge layer. `[indexer] base_url` lives in `config.toml`; the API key lives in
  `secrets.toml` and is held to the same rules as the Easynews password. The NZB is used
  only as a lookup: Usenaut reads the posted file names from it and never speaks NNTP
  (ADR-0002).
- **An indexer's word is not enough.** A bridged candidate skips the title-at-start-of-`fn`
  check, since its name is a hash, but it must pass the TMDB runtime check (G-08) and
  every hard filter. `--why` names the indexer and the release title it reported.
  Evidence: a hash-named 1080p row that matched "transformers 2" runs 97 minutes, while
  the film runs about 150.
- Secrets carried: the indexer API key and the NZB download URL, which embeds it, never
  reach logs, errors, CLI output, history or prompts.

## Out of scope

- NNTP, and downloading NZBs over Usenet (ADR-0002).
- par2 repair; compressed or encrypted RARs; passworded sets, including ones whose
  password an indexer publishes.
- More than one indexer, and indexer TV search (`t=tvsearch`). Movies come first; TV can
  follow once the bridge has proved itself.
- Indexers that need an invite (DrunkenSlug, NinjaCentral): the human has no account.

## Decisions

- The ladder of deeper searches is planned with the RAR work, and RAR moves here from
  `tui-and-mcp` (asked, 2026-12-09).
- This plan gets its own epic, after `get` and before `tui-and-mcp`
  (asked, 2026-12-09; `P-1209-split-plans-past-ten-tasks-into-epics`).
- Widen automatically, then ask (asked, 2026-12-09).
- The LLM suggests extra search phrases in rung 2b, after the deterministic variants, from the title alone, with each kept
  phrase becoming a title alias (asked, 2026-12-09).
- The stop rule is quality tiers in prefs: climb until a candidate reaches the top tier
  (the sweet spot) or the ladder runs out (asked, 2026-12-09; the human's words: "until
  it finds something in the sweet spot it continually expands its horizon").
- Obfuscated posts: an indexer is used for lookup, and downloads stay on Easynews HTTPS
  (asked, 2026-12-09; ADR-0002).
- The indexer is NZBGeek, open sign-up and paid, configured as plain Newznab
  (asked, 2026-12-09). Its API details are unverified until the human has an account
  and a capture is recorded.
- Transformers: Revenge of the Fallen is the live demo title
  (`P-1209-demo-with-titles-the-human-knows`; that preference's update is pending on the
  chore chain).

## Tasks (outline; files are written once `epic-get` lands)

| # | Title | What the human can run once it merges |
|---|---|---|
| 1 | Quality tiers and the "below your bar" report | `usenaut search "transformers revenge of the fallen"` labels each candidate's tier and says nothing reaches the top tier |
| 2 | Title variants | the same search also tries TMDB's alternative titles, `transformers 2 2009` and the LLM's phrases, and shows which phrase found each row |
| 3 | RAR sets in `search` | archive sets listed as candidates with size, volume count and tier; `--dropped` shows passworded sets |
| 4 | RAR download and unpack | `usenaut get` on a store-mode set leaves one named video file |
| 5 | Newznab client and `usenaut indexer search` | lists the indexer's releases for a title, with the obfuscated file names from each NZB |
| 6 | The hash bridge | indexer hash names become Easynews candidates, runtime-checked, with the indexer as provenance in `--why` |
| 7 | The full ladder in `get` | `usenaut get "transformers revenge of the fallen"` digs, reports each rung and offers the best; the live Try it |

Order: 1, then 2, 3 and 5 are independent, then 4 after 3 and 6 after 5, then 7 last.

**Task 5 is an experiment with a checkpoint.** Once it merges, the human runs
`usenaut indexer search` for the demo titles and some of their own hard cases. If the
indexer turns up no better releases than Easynews alone, task 6 is dropped, task 7 runs
the ladder without rung 4, and the spec records the result.

## Open questions

- The tier names and their default floors. The planner proposes `sweet_spot` (2160p, or
  1080p inside the source's size band), `fine` (1080p below the band, or 720p) and
  `garbage` (everything else). Only the top tier stops the climb; the others label the
  shortlist. Owner: the human, when task 1 is written.
- Why Easynews unpacked some RAR sets but not others (`Transformer2_1080_2009` and
  `bdr-transformers2` have no AutoUnRAR row). It decides how often rung 3 downloads
  volumes itself. To probe when task 3 is written.
- NZBGeek's API limits and its NZB contents (subjects or file names, and whether the
  hash names survive). To capture once the human has an account; tasks 5 and 6 are held
  until then.
- RAR test fixtures need the `rar` tool, which is unfree in nixpkgs, or hand-written
  archives from the format notes (carried from `tui-and-mcp`; the original brief is
  `tasks/first-slice/archive/T-07-rar-store-extractor.md`, local only). Owner: task 4.
- `Transformer2_1080_2009` was posted as `HD_esp`, probably with Spanish audio. Archive
  rows have no `alangs`, so rung 3 may need to read the language from the subject or from
  the set's first volume. Owner: task 3.

## Epic branch

`epic-hard-to-find`, cut from `develop` once this spec has merged and `epic-get` has
landed.
