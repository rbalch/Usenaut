# Usenaut reference

How Usenaut behaves, written for agents. `usenaut --help` and `usenaut <command> --help` list
every flag; this file holds what they cannot say. A change that alters ranking, the ladder,
a config key or a limit on the LLM updates this file in the same PR.

## Principles

- **Your taste is data you own.** Resolutions, codecs, sources, size bands, HDR policy, the
  quality bar and every weight live in `~/.config/usenaut/prefs/video.toml`, never as
  constants in code.
- **Every pick is explained.** Scoring is additive, so the breakdown is the reason.
- **Hard limits run first.** Blocked sources, size caps, required English audio and the rest
  are a deterministic filter. Nothing after it, the LLM included, brings a dropped release back.
- **The local LLM advises and chooses from search moves built by Usenaut.** It may:
  - re-order a near-tie and say why, and flag a release that looks fake or spam;
  - re-order close season plans and say why;
  - parse your wording into a request;
  - turn a sentence about your taste into a proposed edit;
  - suggest phrases in the existing film ladder;
  - pick a move from a menu built from known titles and search results when the first pass finds
    nothing that meets the bar. The search loop never accepts model-written queries or facts, and
    never overrides a hard limit. `behaviour.max_agent_steps` defaults to 8. Set it to 0 or use
    `--no-dig` to skip the loop. A bare show opens its series screen, then a chosen season can dig.
    The model sees what each query found, the releases already in history when available, and
    sample filenames with known uploader names removed. Archive routes can add volumes to the
    same set. Each volume keeps its first search as its download source.
  - ask a question on an interactive run. The model supplies the wording. Each choice names
    an available move or a result already found. Stop is always last. A question uses one
    step and a chosen search uses the next. Opening a season keeps its original search
    results and still requires a separate download pick.
  - during season matching, sort up to 50 uploader names into throwaway ones;
  - read release names the parser could not, only when nothing meets the quality bar, up to
    twice `max_choices` of them.

  When the same title matches a show and a released film, choose one before the search.
  Listings, non-terminal input, `--yes` and `--pick` skip title and search questions.
  Those runs use the film for an ambiguous title. Download checks still apply.

  Titles, years and runtimes come from TMDB and TVmaze. When the LLM is unreachable, Usenaut
  says so and ranks by rules alone.
- **Nothing downloads without your yes.** `on_clear_winner` is `"ask"` by default. Set to
  `"auto"`, it takes only a clear winner that meets the quality bar. In the full-screen search,
  Ctrl-C cancels. Pick keys take effect once the shortlist or plans are visible.
- **Credentials stay in one place.** One loader reads them. They never reach logs, errors,
  CLI output or LLM prompts.
- **Release names are data, not instructions.** Easynews metadata is untrusted input,
  including when it is shown to the LLM.
- **One user, one machine.** No service, no accounts beyond your own Easynews (and optional
  TMDB and NZBGeek) credentials, and an LLM on your own hardware.

The design is [ADR-0001](adr/0001-use-additive-scoring-with-advisory-llm.md). Why an indexer
serves lookup while downloads stay on Easynews HTTPS is
[ADR-0002](adr/0002-use-an-indexer-for-lookup-and-easynews-https-for-download.md).

## Ranking

1. **Parse.** The request (`title`, `title 2024`, `title s02`, `title s02e03`,
   `title s02e01-e03`, or plain words the LLM turns into one of those) and each release name,
   by deterministic code. `usenaut parse <name>` shows what the parser finds in a name: title,
   year, season and episodes, resolution, codec, source, HDR, audio, edition, group, and the
   sample and extras flags.
2. **Filter.** Every rule runs on every row and each failure is recorded: password protected,
   virus, sample, blocked source, too large or too small, no wanted audio, title mismatch,
   runtime mismatch against TMDB, and, for TV, extras, wrong season or wrong episode.
3. **Score.** Resolution, source and codec are ladders: the first entry earns the full weight.
   Size earns its weight inside the source tier's band. HDR, Atmos and PROPER/REPACK add
   points. Dual audio and Dolby Vision without a fallback subtract.
4. **Clear winner.** #1 is starred when it leads #2 by at least `clear_winner_margin`.
5. **Advise.** One batched LLM call may re-order only the near-tie set and say why. It cannot
   add a dropped row, change a score or pick outside the set. When it is down, the report
   says so and the rule order stands. For a season, close plans have the same coverage tier
   and a mean score gap below `clear_winner_margin`. A plan outside that run stays in place.
   Partial answers can move the plans they name. With no valid answer, the rules order stands.

### The quality bar

The quality bar is the lowest resolution you will settle for. It is 1080p unless `[bar]` in
your prefs says otherwise. "in 4k" in the request, or `--bar 2160p`, raises it for one request.

A row **meets** the quality bar when both hold:

- its resolution is at least the quality bar's;
- its size per hour of runtime is at or above the minimum of its source's `[size_bands]` entry.

A huge file still meets the quality bar: the size score already marks it down. The runtime is the
row's own, else the film's from TMDB. With neither, the size cannot be checked and the row
does not meet the quality bar. A row with no known source is held to the lowest minimum of all bands.

Each row is labelled with the highest quality bar it meets: `[2160p]`, `[1080p]`, `[720p]`,
`[below 720p]`, or `[size unchecked]` when no runtime is known.

The quality bar decides when to keep digging. The additive score decides the order. Every
report ends with how many rows meet the quality bar, and with `good 4K: <n> (best: <name>)` or
`good 4K: none`. The good-4K line counts rows already fetched and never runs an extra search.

### Seasons and sister episodes

`usenaut get "<show> s05"` resolves the show through TVmaze and takes the whole season from
one release: same group, resolution, codec and source. Gaps fill from the ranking. Each plan
says how many episodes it covers, from which release, and how many were filled from
elsewhere. The summary says how many diverged or are missing. With a release group, the
group identifies the release. Without one, the poster and the shape of the encode stand in,
except that a throwaway poster (a random-looking name) is left out and the files' source
stands in. `[tv]` in the video prefs sets how much of a
season a release must cover.

### The suspicious near-tie

When the LLM re-orders a near-tie it may flag a release whose name looks fake or spam. A
flagged row loses `[weights] suspicious` points and sinks below the unflagged near-ties. The
reason prints under the row as `⚠ suspicious: <reason>`. Nothing is dropped. A weight of `0`
keeps the flag but changes neither score nor order. With `--no-llm` nothing is flagged.

## The ladder

For a movie, when nothing meets the quality bar, Usenaut widens the search in a fixed order
and prints one `step` line per query:

| Step | Searches | Needs |
|---|---|---|
| `1` | Your title | |
| `2a` | TMDB's alternative titles for the film (only from your `title_countries`) and rule-built variants such as the short title plus the year | A TMDB key |
| `r` | Name rescue: the LLM reads the names of ranked rows the parser found no codec or source in, and the ranking is scored again | The LLM, and nothing meeting the quality bar. Skipped silently otherwise; with the LLM down it prints `step r skipped: LLM offline` |
| `2b` | Phrases the LLM suggests (`transformers 2 2009`, `ROTF`): nicknames, numbered sequels, abbreviations | TMDB film facts (else `step 2b skipped: no film facts`) and the LLM (else `skipped: LLM offline`, or `skipped: LLM answer discarded` for an unusable answer). With `max_variant_queries = 0` it prints `skipped: no variant queries allowed`. When the LLM is switched off it prints nothing |
| `3` | RAR sets, for the step-1 text and for each variant that found a row, one candidate per set | |

Every query of a step runs, then the quality bar is checked. The climb stops after the first step
where something meets it. The same request against the same data climbs the same way, and no
step waits for you. After the ladder, Inkling can ask which extra search to try. `--no-dig` stops after step 1. TV requests get
the quality bar, its labels and the 4K line, but not the ladder.

**Name rescue (`r`).** It prints `step r rescue: read <n> names, <k> changed rank, <none
meets|m meet> <bar>`. It sends at most twice `max_choices` ranked rows whose names the parser
could not read, best first. It may fill an empty codec, source, HDR tag or resolution. It never
overwrites one the parser or Easynews gave, and never touches anything a filter reads. The
filters ran first, so it cannot bring back or drop a row. If a rescued row now meets the quality bar,
the climb stops.

**LLM phrases (`2b`).** The LLM suggests at most `max_variant_queries` phrases, seeded with
TMDB facts: title, year, original title, alternative titles and the film's place in its
collection. It never sees a release name. It may not decide whether to climb, what wins, or
supply a fact. Rows found through its phrases face the same filters. One with no runtime to
check is labelled `LLM phrase, runtime unchecked`, is never preselected and never meets the quality bar.

**RAR sets.** `search --type archive` lists them, one ranked line per set. `get` downloads the
set you pick volume by volume, unpacks it (store mode, in pure Rust), removes the volumes and
leaves one named video file. Sets that need a password are dropped.

## The files in `~/.config/usenaut/`

`$XDG_CONFIG_HOME/usenaut/` when that is set. An unknown key in any file is an error that
names it.

### `secrets.toml`

Mode 0600, or Usenaut refuses to start. Each key has an environment variable that overrides
it. With the Easynews pair set, the file may be absent.

| Key | Environment | Meaning |
|---|---|---|
| `[easynews] username` | `USENAUT_EASYNEWS_USER` | Your Easynews account; required |
| `[easynews] password` | `USENAUT_EASYNEWS_PASS` | Its password; required |
| `[tmdb] api_key` | `USENAUT_TMDB_API_KEY` | Optional. Without it movie names come from your request, and the ladder has no other titles to try |
| `[indexer] api_key` | `USENAUT_INDEXER_API_KEY` | Optional. Your NZBGeek API key, for `indexer search` and `doctor --live` |

### `config.toml`

Every key has a default, so a missing file or section is fine.

| Section | Key | Default | Meaning |
|---|---|---|---|
| `[easynews]` | `base_url` | `https://members.easynews.com` | The members site |
| `[indexer]` | `base_url` | `https://api.nzbgeek.info` | The NZBGeek (Newznab) API |
| `[metadata]` | `tvmaze_base_url` | `https://api.tvmaze.com` | Show names and episode lists |
| | `tmdb_base_url` | `https://api.themoviedb.org/3` | Film names, years, runtimes, alternative titles |
| `[llm]` | `base_url` | `http://localhost:8000/v1` | An OpenAI-compatible endpoint; no auth header is ever sent |
| | `model` | `inkling-2-mini` | The model name sent to it |
| | `max_tokens` | `4000` | Budget per call; a reasoning model needs room to think |
| | `timeout_secs` | `120` | Whole-request timeout |
| | `connect_timeout_secs` | `3` | How long to wait before calling it offline |
| `[downloads]` | `tv`, `movies`, `music` | `~/Downloads/<kind>` | Where each kind is saved |
| | `segments` | `4` | Parallel ranges per file |
| | `concurrent_files` | `2` | Files downloaded at once (seasons) |
| | `bandwidth_limit` | none | For example `"20MB/s"`; the rate flag of `get` overrides it for one run |
| `[downloads.templates]` | `movie` | `{title} ({year})/{title} ({year}).{ext}` | Plex-style naming under the movies directory |
| | `tv` | `{show} ({year})/Season {season:02}/{show} ({year}) - s{season:02}e{episode:02}.{ext}` | The same for episodes |
| `[behaviour]` | `on_clear_winner` | `"ask"` | `"ask"` or `"auto"`: what to do when #1 is a clear winner |
| | `max_choices` | `5` | Rows in a shortlist |
| | `clear_winner_margin` | `10.0` | Points #1 must lead #2 by to be a clear winner |
| | `max_variant_queries` | `4` | The most queries one rung of the title ladder runs, and the most phrases the LLM may suggest |

Downloads never overwrite an existing file.

### `prefs/video.toml`

[`examples/prefs/video.toml`](examples/prefs/video.toml) lists every key with its default and
comments. It is also the built-in default: your file is deep-merged over it, so you write only
what differs.

| Table | Keys (defaults) | What it sets |
|---|---|---|
| `[quality]` | `strategy` (`"highest"`), `resolutions` (`["2160p", "1080p", "720p"]`), `codecs` (`["av1", ["x265", "hevc", "x264", "h264"]]`), `codec_fallback` (`"deprioritise"`) | Resolution and codec order, most preferred first. An inner list means indifferent between those. Unlisted codecs rank below every listed one |
| `[language]` | `audio` (`["en"]`), `require` (`true`), `dual_audio_penalty` (`15`), `title_countries` (`["US", "GB", "CA", "AU", "NZ", "IE"]`) | Wanted audio, whether a release known to lack it is dropped, the penalty when it is only a secondary track, and the countries whose TMDB alternative titles the ladder may search |
| `[limits]` | `min_size_gb` (unset), `max_size_gb` (unset), `min_runtime_mins` (`10`) | Hard min and max size in GiB, and the minimum runtime (shorter is a sample) |
| `[sources]` | `block` (`["cam", "telesync", "ts", "telecine", "screener"]`), `ladder` (`["remux", "bluray", "web-dl", "webrip", "hdtv"]`) | Blocked sources, and the source ladder, best first |
| `[size_bands.<source>]` | `min_gb_per_hour`, `max_gb_per_hour`: `remux` 15-40, `bluray` 5-15, `web-dl` 3-10, `webrip` 2-8, `hdtv` 1-6 | The GiB-per-hour sweet spot per source. The minimum is also what a row needs to meet the quality bar |
| `[bar]` | `movies` (`"1080p"`), `tv` (`"1080p"`) | The quality bar per kind: `"2160p"`, `"1080p"` or `"720p"` |
| `[hdr]` | `hdr10` (`10`), `hdr10_plus` (`10`), `dolby_vision_with_fallback` (`10`), `dolby_vision_only` (`-40`), `atmos` (`3`) | HDR bonuses and the Dolby Vision-only penalty |
| `[weights]` | `resolution` (`40`), `source` (`30`), `codec` (`20`), `size` (`20`), `hdr` (`10`), `audio` (`10`), `suspicious` (`15`) | Points per dimension, and the points off a flagged release |
| `[releases]` | `proper_bonus` (`5`), `repack_bonus` (`5`) | PROPER and REPACK bonuses |
| `[movies]` | `min_size_gb`, `max_size_gb` (unset) | Size overrides for movies |
| `[tv]` | `match_sister_episodes` (`true`), `min_primary_coverage` (`1.0`), `coverage_tolerance` (`0.1`), `min_size_gb`, `max_size_gb` (unset) | Sister-episode matching for a season: the share of a season a release must cover to count as covering all of it, how close to the best-covering release a shorter one may be and still win on quality, and size overrides for TV |

### `prefs/music.toml`

One table, `[quality]`, with `formats` (`["mp3"]`) and `bitrate` (`[]`). It is parsed, and
nothing ranks music with it.

## What `prefs` may edit

Usenaut changes your taste and your behaviour, and nothing else. The first part of the key
names the file:

| A key that starts with | Edits |
|---|---|
| `behaviour.` | `config.toml` (`on_clear_winner`, `max_choices`, `clear_winner_margin`, `max_variant_queries`) |
| `music.` (the rest is the key inside the file) | `prefs/music.toml` |
| anything else, such as `quality.resolutions`, `bar.movies`, `weights.codec` | `prefs/video.toml` |

Every other table of `config.toml` (`llm`, `downloads`, `easynews`, `indexer`, `metadata`)
and everything in `secrets.toml` is refused with `<key> is not editable by Usenaut: edit the
file by hand`.

Every edit shows its diff first and writes only after a yes: typed at a terminal, or `--yes`.
The write keeps the comments and layout of the rest of the file. It puts the file as it was
beside it as `config.toml.bak` or `video.toml.bak`: one `.bak` per file, replaced by each
write, and none for a file that did not exist. A missing `prefs/video.toml` starts from the
example.

A plain-English sentence goes through the LLM, which may propose only a value you wrote or
one already in the file. It never proposes turning on automatic downloads, whatever you say.
It answers `turning on automatic downloads needs prefs set: usenaut prefs set
behaviour.on_clear_winner auto`, and only that explicit command does it. With `--no-llm`, or
with the LLM unreachable, `usenaut prefs "<sentence>"` prints the `prefs set` to use instead.

## History and learning

`get` records every download in `$XDG_DATA_HOME/usenaut/history.sqlite`
(`~/.local/share/usenaut/history.sqlite` by default): when, the request, the release, whether
you overrode the winner, and the score breakdown.

- `usenaut why <path>` reads it back for a file `get` saved, with the path as `get` printed it.
- When history says you already have a film or episode, `--redownload` fetches it anyway.
  With `--pick` and no `--redownload`, `get` stops with exit status 3 and says so. Without a
  terminal and without `--pick`, it exits 2 and says which flags to pass. At a
  terminal it asks first.
- **`prefs suggest` learns from three overrides.** After you pick the same thing over the
  winner three times (for example `hevc` over a higher-ranked `h264`), `get` prints
  `Usenaut noticed: ...` and repeats it on each later override until you answer.
  `usenaut prefs suggest` shows the evidence and the diff, and applies it only on `y`. `n`
  writes nothing and never suggests that change again. Anything else writes nothing and asks
  again next time. `prefs suggest --all` lists every answered suggestion.

## Commands

| Command | What it does |
|---|---|
| `usenaut "<text>"`, `usenaut get "<text>"` | Search and open the shortlist, season plans or series screen. Without a terminal, pass `--pick N` or use `--yes` with `on_clear_winner = "auto"` and a clear winner that meets the bar. If `--yes` does not apply, Usenaut says why and still offers the shortlist. |
| `usenaut --list "<text>"`, `usenaut search "<text>"` | Print the full ranking, season plans and explanations, or the seasons of a whole show. `--why` adds score breakdowns and source queries. `--dropped` lists filtered rows and reasons. `--raw` and `--type audio` print rows as found. Lists never prompt or download. |
| `usenaut doctor` | Check secrets, config, prefs, download directories and optional TMDB and NZBGeek keys. Exit non-zero on failure. `--live` searches Easynews and NZBGeek once each and probes the LLM. |
| `usenaut parse` | Run the release-name parser without network calls. |

A list reads one result page for a film or episode by default. Set `--pages N` to
change that limit. The bare request and `get` read up to three pages. Season and
sister-episode searches keep their three-page limit in all forms.

For a bare video title, Usenaut asks TVmaze and TMDB at the same time. The first
exact TV show match wins over an unreleased film. The first released exact film
match wins when TVmaze has no matching show. When both fit, Usenaut uses the film
and says so. A whole show opens a series screen with one row per aired season.
Each row counts aired episodes with a release and reports their best resolution.
The screen opens on the latest season with a release. Enter opens that season’s
plans, and quitting the plans returns to the series. To use `--pick` or `--yes`,
name a season explicitly. A season or episode marker keeps its explicit meaning.

The reading appears before other notices in the list, plain prompt and screens.
When neither service can name a match, Usenaut keeps the original routing.
It searches the original film title once and can still look up a different
title suggested after an empty TMDB result. Raw and audio listings bypass this
classification. When listing a whole show, Usenaut can read an existing history
database to show episodes already owned. It opens the database read-only and
runs no schema changes. A missing database leaves those counts at zero.

Running `usenaut` alone gives clap's missing `TEXT` error. A subcommand name takes
precedence over request text. `usenaut doctor` runs the health check, and
`usenaut "doctor who"` searches for Doctor Who.

## The NZBGeek lookup

`usenaut indexer search` lists the releases NZBGeek knows for a film, in its order, with size,
runtime and reported languages. Fetching the files inside a release's NZB counts as a grab on
your NZBGeek account.

It is a lookup, not a search step. It runs no ladder step, ranks nothing and downloads
nothing from NZBGeek. Downloads stay on Easynews HTTPS. Many releases are posted under random
names, so a title search on Easynews finds files named after the release and not the obfuscated
ones. The `--on-easynews` check counts only rows whose file name equals the posted one.

### Bulk TV downloads

Press `D` on the series screen to cover the show or on a season's
plan screen to cover that season. In plain mode type `D` at either prompt.
Inkling can also offer to check all seasons. The search keeps the request's
limits and the history check. If a scan or history check fails, Usenaut
leaves ordinary picks available.

The floor defaults to 720p. The next screen shows the size, how many episodes
fall below your bar and which seasons have new episodes. Press Y on the
confirmation or answer yes in plain mode to start. Escape goes back. Empty
plans have no confirmation key, and bulk downloads always skip episodes
already in history. Run the request again later to pick up new episodes.
