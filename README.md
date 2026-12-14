# Usenaut

<img src="docs/assets/usenaut.jpg" alt="Usenaut mascot: an astronaut reaching into a wall of glowing green data panels" align="right" width="240">

**Find the release you would have picked yourself, and see why.**

Ask for a film, an episode or a whole season, in plain words, confirm the pick, and it
downloads. When a title is hard to find, Usenaut keeps digging, in a fixed order, and tells
you each step it took.

Usenaut is a single-user [Easynews](https://www.easynews.com/) client that runs on your
own machine. It searches Easynews over HTTPS, throws out what breaks your hard limits,
ranks the rest against a taste you keep in plain TOML files, and shows exactly where every
point came from. It is written in Rust, as one core library behind a CLI today and, planned, an MCP
server, so the same engine will answer from Claude too.

<br clear="right">

## What it does for you

- **Searches and ranks by your taste.** `usenaut search "dune part two"` ranks every
  video row by resolution, source, codec, size per hour of runtime, HDR and audio,
  weighted as your prefs say, and stars a clear winner.
- **Shows why.** `--why` prints each release's score, part by part, and which query found
  it. `--dropped` lists what was thrown out, with every reason. `usenaut why <file>` says
  why a downloaded file was picked.
- **Holds every pick to a quality bar.** By default a release has to be 1080p at a sane size
  for its source. Each row says which bar it meets, every report says whether good 4K turned
  up (`good 4K: ...`), and when nothing meets the bar it says so plainly. "in 4k" in the
  request, or `--bar 2160p`, raises the bar for that request.
- **Digs when a film is hard to find.** If nothing meets the bar, it tries TMDB's other
  titles for the film, then phrases your local LLM suggests, then RAR sets, and unpacks the
  set you pick. Every step is printed as it runs.
- **Asks before it downloads.** `usenaut get` shows the shortlist with the winner
  preselected (a full-screen table on a terminal, a numbered prompt with `--plain` or when
  piped), waits for your pick, downloads over HTTPS and names the file the way Plex
  expects. Downloads are segmented and resumable, with an optional rate cap, and history
  warns you before you fetch something twice.
- **Keeps a season together.** `usenaut get "<show> s05"` resolves the show through TVmaze,
  takes the whole season from one release (same group, resolution, codec, source), fills
  gaps from the ranking, and tells you which episodes diverged and which are missing.
  Releases posted under throwaway names are matched by their poster. Single episodes work
  the same way (`s03e01`).
- **Understands plain words.** "dune part two without 2160p" is parsed by the local LLM into
  a request; with the LLM down, Usenaut says so and rules rank on their own. TMDB supplies
  the canonical title, year and runtime, never the model.
- **Edits your taste and behaviour settings, and nothing else.** `usenaut prefs "I've gone off 2160p"` turns a
  sentence into a change to your prefs, shows the diff and writes it only when you say yes.
  `prefs show` and `prefs set` do the same by hand. After you override its pick three times
  the same way, it offers the change those overrides point to (`prefs suggest`).
- **Flags a suspicious near-tie.** When the local LLM re-orders a near-tie it may also flag a
  release whose name looks fake or spam; a flagged row loses points and sinks below the
  others, and the reason is printed under it. Nothing is dropped.
- **Reads the names the parser cannot.** Only when nothing meets your bar, the LLM reads
  release names the parser got no codec or source from (`step r`), and the ranking is
  scored again with what it found.
- **Looks releases up on NZBGeek.** `usenaut indexer search` lists what NZBGeek knows for a
  film and the file names inside each release; `--on-easynews` counts how many of those
  names Easynews lists exactly. It is a lookup, not a search step: nothing downloads from it.

```
$ usenaut search "dune part two"
step 1 "dune part two": 3 candidates, 2 meets 1080p
  1 ★   51  Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA.mkv  2160p  hevc  web-dl  dv  -  grpa    23.0 GiB  3840×1608  HEVC  eng  [2160p]
  2     37  Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-GRPB.mkv  1080p  h264  -  -  english  grpb    3.0 GiB  1920×802  H264  eng  [1080p]
  3     13  Dune - Part two.avi  720p  -  -  -  -  -    4.2 GiB  1280×720  XVID  -  [720p]
meets your 1080p bar: 2 of 3
good 4K: 1 (best: Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA)
3 ranked, 43 dropped (page 1 of 1)
```

(Output from the offline fixture server; see [Try it without an account](#try-it-without-an-account).
Release and group names are changed; scores and sizes are real.)

## Principles

- **Your taste is data you own.** Resolutions, codecs, sources, size bands, HDR policy,
  the quality bar and every weight live in `~/.config/usenaut/prefs/video.toml`, never as
  constants in code. Edit it by hand, or tell Usenaut a new preference ("I've gone off 2160p"):
  it shows the diff and writes it only after your yes (see [Change your prefs](#change-your-prefs)).
- **Every pick is explained.** Scoring is additive, so the breakdown is the reason. If you
  disagree, you can see which preference to change.
- **Hard limits are never overridden.** Blocked sources, size caps, required English
  audio and the rest run first, as a deterministic filter. Nothing later, the LLM
  included, can bring a dropped release back.
- **The local LLM advises; it never decides or supplies facts.** It may re-order near-ties
  and say why (and flag a release that looks fake), parse your wording into a request, turn a
  sentence about your taste into a proposed edit, and suggest search phrases. Titles, years
  and runtimes come from TMDB and TVmaze, never from the model. It sees release names only to
  re-order a shortlist, and, during season matching, up to 50 uploader names it is asked to
  sort into throwaway ones, and, only when nothing meets your bar, up to twice `max_choices`
  names the parser could not read. When it is unreachable, Usenaut says so and ranks by
  rules alone.
- **Nothing downloads without your yes.** Auto-download is off by default, and even when
  you turn it on it takes only a clear winner that meets your bar. Autonomy is earned in
  rounds you approve; the learning that proposes those rounds (G-14) is drafted, not built,
  and its policy is not yet decided.
- **Credentials stay in one place.** They are read by one loader and never reach logs,
  errors, CLI output, MCP responses (when the MCP server exists) or LLM prompts.
- **Release names are data, not instructions.** Easynews metadata is untrusted input,
  including when it is shown to the LLM.
- **Single-user, on your machine.** No service, no accounts beyond your own Easynews (and
  optional TMDB and NZBGeek) credentials, and an LLM on your own hardware.

The design behind this is [ADR-0001](docs/adr/0001-use-additive-scoring-with-advisory-llm.md);
why an indexer is used for lookup while downloads stay on Easynews HTTPS is
[ADR-0002](docs/adr/0002-use-an-indexer-for-lookup-and-easynews-https-for-download.md).

## Status

Built from [`docs/specs/get.md`](docs/specs/get.md),
[`docs/specs/hard-to-find.md`](docs/specs/hard-to-find.md) and
[`docs/specs/tui-and-prefs.md`](docs/specs/tui-and-prefs.md), task by task.

**Works today** (`usenaut --help` and `usenaut <command> --help` list the same flags)

| Command | What it does |
|---|---|
| `usenaut search <text>...` | Searches, filters and ranks video rows. A movie search says what it tried, one `step ...` line per query, and stops at the first step where something meets your bar (see [How ranking works](#how-ranking-works)). Flags: `--why` score breakdowns and which query found each row, `--dropped` filtered rows with reasons, `--raw` unranked rows, `--pages N` more pages, `--type video\|audio\|archive` (audio is always raw; `archive` lists RAR sets, one ranked line per set), `--bar 2160p\|1080p\|720p` the bar for this request, `--no-llm` rank by rules alone, `--no-dig` the film's own title only. With the LLM's advice a row it flags prints `⚠ suspicious: <reason>` under it |
| `usenaut parse <name>...` | What the release-name parser finds: title, year, season and episodes, resolution, codec, source, HDR, audio, edition, group, sample and extras flags |
| `usenaut get <text>...` | Searches (movies climb the ladder), shows the shortlist with a clear winner preselected, asks, downloads in segments and saves at the Plex path; never overwrites, refuses without a terminal unless `--pick` is given. Movies, single episodes and whole seasons. On a terminal it opens a full-screen table (keys under [Pick in the full-screen table](#pick-in-the-full-screen-table)); `--plain` keeps the numbered prompt. Flags: `--pick N` download that row without asking, `--yes` take #1 without asking, only when `on_clear_winner = "auto"` and it is a clear winner that meets the bar, `--limit-rate 5MB/s` cap this run's rate (replaces `bandwidth_limit`), `--redownload` fetch again what history says you have, `--bar` as for `search`, `--no-llm`, `--no-dig`, `--plain` the numbered prompt even on a terminal, `--type video\|archive` (`archive` searches RAR sets, downloads and unpacks the one you pick; movies only) |
| `usenaut prefs show [video\|music\|behaviour]` | Prints the prefs files, with their comments (all three by default) |
| `usenaut prefs set <key> <value>` | Changes one key: shows the diff, asks, writes with a `.bak` beside the file. `--yes` writes without asking (needed when input is not a terminal). Keys it may and may not edit: [What `prefs` may edit](#what-prefs-may-edit) |
| `usenaut prefs <sentence>...` | Your own words ("I've gone off 2160p"): the local LLM proposes the edit, you get the diff and the same yes. `--yes`, and `--no-llm` to skip the LLM: it prints the `prefs set` to use instead |
| `usenaut prefs suggest [--all]` | The change your last overrides point to, with the evidence and the diff; applied only on a yes. `--all` lists every suggestion you answered |
| `usenaut why <path>` | Explains why a file `get` downloaded was picked: when, the request, whether you overrode the winner, and the score breakdown |
| `usenaut indexer search [text]...` | Asks NZBGeek what releases exist for a film, one line per release in NZBGeek's order. Flags: `--imdb tt1055369` an IMDb id instead of a title, `--files N` fetch the first N releases' NZBs and list their files, largest first (NZBGeek counts each NZB as a grab on your account), `--on-easynews` also search Easynews for each fetched release's largest file (needs `--files` of 1 or more) |
| `usenaut doctor [--live]` | Checks secrets, config, prefs, download directories and the optional TMDB and NZBGeek keys; `--live` also runs one Easynews search, one NZBGeek search and probes the LLM. Exits non-zero on any failure |

**In progress and planned**

| What | State |
|---|---|
| The MCP server and its job queue ([`tui-and-mcp`](docs/specs/tui-and-mcp.md); a stub today) | Held |
| `follow`, a watch list on a timer (needs that job queue) | Not started |
| G-14: learning when to download without asking, approved in rounds | Drafted, not built; policy not yet decided |

The NZBGeek hash bridge (turning NZBGeek's hashed file names into Easynews candidates) was
dropped at its checkpoint: Easynews' search did not list NZBGeek's posted files. The result
is recorded in [`docs/specs/hard-to-find.md`](docs/specs/hard-to-find.md).

## Setup

Build from the tracked Nix flake (no containers):

```bash
nix build                                   # ./result/bin/usenaut
nix develop --command cargo build           # or build in the devShell
```

Everything user-specific lives outside the repo, in `~/.config/usenaut/`
(`$XDG_CONFIG_HOME/usenaut/` when that is set):

```
~/.config/usenaut/
├── secrets.toml        # credentials; must be mode 0600 or Usenaut refuses to start
├── config.toml         # endpoints, download directories, behaviour
└── prefs/
    ├── video.toml      # your taste in video
    └── music.toml      # your taste in music
```

History (what you downloaded and why) is kept in `$XDG_DATA_HOME/usenaut/history.sqlite`
(`~/.local/share/usenaut/` by default).

### `secrets.toml`

Keep it `chmod 600`. An unknown key is an error. Each key has an environment variable that
overrides it; with the Easynews pair set, the file may be absent.

| Key | Environment | Meaning |
|---|---|---|
| `[easynews] username` | `USENAUT_EASYNEWS_USER` | Your Easynews account; required |
| `[easynews] password` | `USENAUT_EASYNEWS_PASS` | Its password; required |
| `[tmdb] api_key` | `USENAUT_TMDB_API_KEY` | Optional. Without it movie names come from your request, and the ladder has no other titles to try |
| `[indexer] api_key` | `USENAUT_INDEXER_API_KEY` | Optional. Your NZBGeek API key, for `indexer search` and `doctor --live` |

### `config.toml`

Every key has a default, so a missing file or section is fine; an unknown key is an error
that names it.

| Section | Key | Default | Meaning |
|---|---|---|---|
| `[easynews]` | `base_url` | `https://members.easynews.com` | The members site |
| `[indexer]` | `base_url` | `https://api.nzbgeek.info` | The NZBGeek (Newznab) API |
| `[metadata]` | `tvmaze_base_url` | `https://api.tvmaze.com` | Show names and episode lists |
| | `tmdb_base_url` | `https://api.themoviedb.org/3` | Film names, years, runtimes, alternative titles |
| `[llm]` | `base_url` | `http://localhost:8000/v1` | An OpenAI-compatible endpoint (for example `http://llm.local:8000/v1`); no auth header is ever sent |
| | `model` | `inkling-2-mini` | The model name sent to it |
| | `max_tokens` | `4000` | Budget per call; a reasoning model needs room to think |
| | `timeout_secs` | `120` | Whole-request timeout |
| | `connect_timeout_secs` | `3` | How long to wait before calling it offline |
| `[downloads]` | `tv`, `movies`, `music` | `~/Downloads/<kind>` | Where each kind is saved |
| | `segments` | `4` | Parallel ranges per file |
| | `concurrent_files` | `2` | Files downloaded at once (seasons) |
| | `bandwidth_limit` | none | For example `"20MB/s"`; `--limit-rate` overrides it for one run |
| `[downloads.templates]` | `movie` | `{title} ({year})/{title} ({year}).{ext}` | Plex-style naming under the movies directory |
| | `tv` | `{show} ({year})/Season {season:02}/{show} ({year}) - s{season:02}e{episode:02}.{ext}` | The same for episodes |
| `[behaviour]` | `on_clear_winner` | `"ask"` | `"ask"` or `"auto"`: what to do when #1 is a clear winner |
| | `max_choices` | `5` | Rows in a shortlist |
| | `clear_winner_margin` | `10.0` | Points #1 must lead #2 by to be a clear winner |
| | `max_variant_queries` | `4` | The most queries one rung of the title ladder runs, and the most phrases the LLM may suggest |

### `prefs/video.toml`

Start from [`docs/examples/prefs/video.toml`](docs/examples/prefs/video.toml), which lists every
key with its default and comments. It is also the built-in default: your file is deep-merged
over it, so you only write what differs.

```bash
mkdir -p ~/.config/usenaut/prefs
cp docs/examples/prefs/video.toml ~/.config/usenaut/prefs/video.toml
```

| Table | Keys (defaults) | What it sets |
|---|---|---|
| `[quality]` | `strategy` (`"highest"`), `resolutions` (`["2160p", "1080p", "720p"]`), `codecs` (`["av1", ["x265", "hevc", "x264", "h264"]]`), `codec_fallback` (`"deprioritise"`) | Resolution and codec order, most preferred first; an inner list means "indifferent between these"; unlisted codecs rank below every listed one |
| `[language]` | `audio` (`["en"]`), `require` (`true`), `dual_audio_penalty` (`15`), `title_countries` (`["US", "GB", "CA", "AU", "NZ", "IE"]`) | Wanted audio, whether a release known to lack it is dropped, the penalty when it is only a secondary track; the countries whose TMDB alternative titles the ladder may search |
| `[limits]` | `min_size_gb` (unset), `max_size_gb` (unset; the example suggests `80.0`), `min_runtime_mins` (`10`) | Hard min and max size in GiB, minimum runtime (shorter is a sample) |
| `[sources]` | `block` (`["cam", "telesync", "ts", "telecine", "screener"]`), `ladder` (`["remux", "bluray", "web-dl", "webrip", "hdtv"]`) | Blocked sources and the source ladder, best first |
| `[size_bands.<source>]` | `min_gb_per_hour`, `max_gb_per_hour`, for `remux` 15-40, `bluray` 5-15, `web-dl` 3-10, `webrip` 2-8, `hdtv` 1-6 | The GiB-per-hour sweet spot per source tier. The minimum is also what a row needs to meet the bar |
| `[bar]` | `movies` (`"1080p"`), `tv` (`"1080p"`) | The lowest resolution that counts as good enough, per kind: `"2160p"`, `"1080p"` or `"720p"` |
| `[hdr]` | `hdr10` (`10`), `hdr10_plus` (`10`), `dolby_vision_with_fallback` (`10`), `dolby_vision_only` (`-40`), `atmos` (`3`) | HDR bonuses and the Dolby Vision-only penalty |
| `[weights]` | `resolution` (`40`), `source` (`30`), `codec` (`20`), `size` (`20`), `hdr` (`10`), `audio` (`10`), `suspicious` (`15`) | Points per dimension, and the points off a release the LLM flags as fake or spam (`0` keeps the flag but changes neither score nor order) |
| `[releases]` | `proper_bonus` (`5`), `repack_bonus` (`5`) | PROPER and REPACK bonuses |
| `[movies]` | `min_size_gb`, `max_size_gb` (unset) | Size overrides for movies only |
| `[tv]` | `match_sister_episodes` (`true`), `min_primary_coverage` (`1.0`), `coverage_tolerance` (`0.1`), `min_size_gb`, `max_size_gb` (unset) | Sister-episode matching for a season; the share of a season a release must cover to count as covering all of it; how close to the best-covering release a shorter one may be and still win on quality; size overrides for TV |

`prefs/music.toml` has one table, `[quality]` with `formats` (`["mp3"]`) and `bitrate` (`[]`);
it is parsed but nothing ranks music with it yet.

### What `prefs` may edit

Usenaut can change your taste and your behaviour, and nothing else. The first part of the key
names the file:

| A key that starts with | Edits |
|---|---|
| `behaviour.` | `config.toml` (`on_clear_winner`, `max_choices`, `clear_winner_margin`, `max_variant_queries`) |
| `music.` (the rest is the key inside the file) | `prefs/music.toml` |
| anything else, such as `quality.resolutions`, `bar.movies`, `weights.codec` | `prefs/video.toml` |

Every other table of `config.toml` (`llm`, `downloads`, `easynews`, `indexer`, `metadata`) and
everything in `secrets.toml` is refused with `<key> is not editable by Usenaut: edit the file
by hand`. Every edit shows its diff first and writes only after a yes: typed at a terminal, or
`--yes`. The write keeps the comments and layout of the rest of the file, and puts the file as it
was beside it as `config.toml.bak` or `video.toml.bak` (one `.bak` per file, replaced by each
write; a file that did not exist before has none). A missing `prefs/video.toml` starts from the
example above.

A plain-English sentence goes through the LLM, which can only propose a value you wrote or one
already in the file, never one of its own. Turning on automatic downloads
(`behaviour.on_clear_winner = "auto"`) is not something it will propose whatever you say: it
answers `turning on automatic downloads needs prefs set: usenaut prefs set
behaviour.on_clear_winner auto`, and only that explicit command does it.

Then run `usenaut doctor` to see what is missing.

## How ranking works

1. **Parse.** The request (`title`, `title 2024`, `title s02`, `title s02e03`,
   `title s02e01-e03`, or plain words the LLM turns into one of those) and each release name,
   by plain deterministic code.
2. **Filter.** Every rule runs on every row and each failure is recorded: password
   protected, virus, sample, blocked source, too large or too small, no wanted audio,
   title mismatch, runtime mismatch against TMDB and, for TV requests, extras, wrong season
   or wrong episode.
3. **Score.** Resolution, source and codec are ladders (the first entry earns the full
   weight); size earns its weight inside the source tier's band; HDR, Atmos and
   PROPER/REPACK add points; dual audio and DV-only subtract.
4. **Clear winner.** #1 is starred when it leads #2 by at least `clear_winner_margin`.
5. **Advise.** One batched LLM call may re-order only the near-tie set and say why. It may also flag a near-tie row whose
   name looks fake or spam, which costs it `[weights] suspicious` points and sinks it below the
   unflagged near-ties. It cannot
   add a dropped row, change a score or pick outside the set. When it is down, the report
   says so and the rule order stands.

### The quality bar

The bar is the lowest resolution you will settle for: 1080p unless `[bar]` in your prefs says
otherwise, raised for one request by "in 4k" in the words or `--bar 2160p`. A row **meets**
the bar when its resolution is at least the bar's *and* its size per hour of runtime is at or
above the minimum of its source's `[size_bands]` entry. A huge file still meets it (that is a
bigger file, not a worse one; the size score already marks it down). The runtime is the row's
own, else the film's from TMDB; with neither, the size cannot be checked and the row does not
meet the bar (it is labelled `[size unchecked]`). A row with no known source is held to the lowest minimum of all the bands. Each
row is labelled with the highest bar it meets (`[2160p]`, `[1080p]`, `[720p]`, or
`[below 720p]`, or `[size unchecked]` when no runtime is known).

The bar decides *when to keep digging*. The additive score still decides the order. Every
report ends with how many rows meet the bar and a line that says `good 4K: <n> (best: <name>)`
or `good 4K: none`, counted from rows already fetched, never from an extra search.

### The ladder

For a movie, when nothing meets the bar, Usenaut widens the search in a fixed order and prints
a `step` line for each query:

| Step | Searches | Needs |
|---|---|---|
| `1` | Your title | |
| `2a` | TMDB's alternative titles for the film (only those from your `title_countries`) and rule-built variants such as the short title plus the year | A TMDB key |
| `r` | Name rescue: the LLM reads the names of the ranked rows the parser found no codec or source in, and the ranking is scored again with what it found | The LLM, and nothing meeting the bar yet. Skipped silently otherwise (and with `--no-llm`); when the LLM cannot answer it prints `step r skipped: LLM offline` |
| `2b` | Phrases the local LLM suggests (`transformers 2 2009`, `ROTF`): nicknames, numbered sequels, abbreviations | Film facts from TMDB (without them it prints `step 2b skipped: no film facts`) and the LLM (when it cannot answer: `skipped: LLM offline`; when its answer is unusable: `skipped: LLM answer discarded`). With `[behaviour] max_variant_queries = 0` it prints `skipped: no variant queries allowed`. With `--no-llm` the step does not run and prints nothing |
| `3` | RAR sets (`--type archive`), for the step-1 text and for each variant that found a row, one candidate per set | |

Every query of a step runs, then the bar is checked: the climb stops after the first step
where something meets it. The same request against the same data climbs the same way, and no
step waits for you; only the final choice asks. `--no-dig` stops after step 1. TV requests get
the bar, its labels and the 4K line, but not the ladder.

Step `r` prints `step r rescue: read <n> names, <k> changed rank, <none meets|m meet> <bar>`.
It sends at most twice `max_choices` of the ranked rows whose names the parser could not read,
best first. It may fill a codec, source, HDR tag or resolution that is empty, never one the
parser or Easynews already gave, and never anything a filter reads: the filters ran first, so
it cannot bring back or drop a row, and nothing changes its drop list. If a rescued row now
meets the bar, the climb stops there.

What the LLM may do at step 2b: suggest phrases, seeded with facts from TMDB (title, year,
original title, alternative titles, the film's place in its collection), at most
`max_variant_queries` of them. It never sees a release name. What it may not do: decide
whether to climb, decide what wins, or supply a fact. Rows found through its phrases face the
same filters, runtime check included; one with no runtime to check is labelled
`LLM phrase, runtime unchecked`, is never preselected and never meets the bar.

`get` follows the same ladder. A RAR set you pick is downloaded volume by volume, unpacked (store
mode, in pure Rust) and its volumes removed, leaving one named video file. Sets that need a
password are dropped.

## Usage

### Try it without an account

`tryit/` replays recorded Easynews, TVmaze, TMDB and NZBGeek responses, and a canned LLM, from
a local fixture server (the stand-ins are described in [`tryit/README.md`](tryit/README.md)),
so you can run every command in Usage with no account and no network. From the repo root, in
the devShell:

```bash
cargo build -q -p usenaut-core --example fixture_server && cargo build -q
./target/debug/examples/fixture_server --routes tryit/routes.toml --port 8765 &
SERVER=$!
until curl -s -o /dev/null http://127.0.0.1:8765/; do sleep 0.2; done   # wait for the server
export XDG_CONFIG_HOME=$PWD/tryit/config XDG_DATA_HOME=/tmp/usenaut-tryit/data \
  USENAUT_EASYNEWS_USER=tryit USENAUT_EASYNEWS_PASS=tryit \
  USENAUT_TMDB_API_KEY=tryit USENAUT_INDEXER_API_KEY=tryit
export PATH=$PWD/target/debug:$PATH   # so `usenaut` below runs the build
rm -rf /tmp/usenaut-tryit   # a clean start
mkdir -p /tmp/usenaut-tryit/{movies,tv,music,data}
```

The server answers the recorded queries listed in `tryit/routes.toml`; anything else
returns no results. `XDG_DATA_HOME` keeps `get`'s history out of your own data directory.
The samples in this README show those results with release and group names changed (the
`...` lines are cut for length); scores and sizes are real, except in the `get` samples,
which run against a server that shrinks files. When you are done, `kill $SERVER`. For the
live service, unset those variables and use your own files.

### Rank, and see what was dropped

```
$ usenaut search --why "dune part two"
step 1 "dune part two": 3 candidates, 2 meets 1080p
  1 ★   51  Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA.mkv  2160p  hevc  web-dl  dv  -  grpa    23.0 GiB  3840×1608  HEVC  eng  [2160p]
      +40 resolution 2160p
      +18 source web-dl
      +10 codec hevc
      +20 size 8.3 GiB/h, web-dl band 3-10
      -40 hdr DV, no fallback
      +3 audio Atmos
      = 51 total
      found by: "dune part two" (title)
  2     37  Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-GRPB.mkv  1080p  h264  -  -  english  grpb    3.0 GiB  1920×802  H264  eng  [1080p]
      +27 resolution 1080p
      +0 source none
      +10 codec h264
      = 37 total
      found by: "dune part two" (title)
  3     13  Dune - Part two.avi  720p  -  -  -  -  -    4.2 GiB  1280×720  XVID  -  [720p]
      +13 resolution 720p
      +0 source none
      +0 codec xvid, not listed
      = 13 total
      found by: "dune part two" (title)
meets your 1080p bar: 2 of 3
good 4K: 1 (best: Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA)
3 ranked, 43 dropped (page 1 of 1)
```

```
$ usenaut search --dropped "dune part two"
step 1 "dune part two": 3 candidates, 2 meets 1080p
...
dropped:
    Maspalomas - Two for wife in the dunes.flv  [sample, title mismatch, runtime mismatch]
    grpe-dune.part.two.2024.pldub.bdrip.x264-sample.mp4  [sample, title mismatch, runtime mismatch]
    nicola_dunes_.avi  [sample, title mismatch, runtime mismatch]
    Dune.Part.Two.English.HDTS.1080p-GRPC.mkv  [blocked source ts]
    dune.part.two.2024.bdrip.x264-grpd.sample.mkv  [sample, runtime mismatch]
...
3 ranked, 43 dropped (page 1 of 1)
```

Columns: rank, score, name, the parsed resolution, codec, source, HDR, language and
group, then size, Easynews's own resolution, codec and audio languages, and the highest bar
the row meets.

### The quality bar and the 4K line

`--bar` (or "in 4k" in the request) moves the bar for one request. The same rows, held to 2160p:

```
$ usenaut search --bar 2160p "dune part two"
step 1 "dune part two": 3 candidates, 1 meets 2160p
  1 ★   51  Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA.mkv  2160p  hevc  web-dl  dv  -  grpa    23.0 GiB  3840×1608  HEVC  eng  [2160p]
  2     37  Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-GRPB.mkv  1080p  h264  -  -  english  grpb    3.0 GiB  1920×802  H264  eng  [1080p]
  3     13  Dune - Part two.avi  720p  -  -  -  -  -    4.2 GiB  1280×720  XVID  -  [720p]
meets your 2160p bar: 1 of 3
good 4K: 1 (best: Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA)
3 ranked, 43 dropped (page 1 of 1)
```

### A film that is hard to find: the ladder

Nothing at step 1 here, so `search` climbs; `--why` says which query found each row:

```
$ usenaut search --why "transformers revenge of the fallen"
step 1 "transformers revenge of the fallen": 0 candidates, none meets 1080p
step 2a "transformers 2 2009": 4 new, 1 meets 1080p
step 2a "transformers 2 revenge of the fallen 2009": 0 new, none meets 1080p
step 2a "transformers ii revenge of the fallen 2009": 0 new, none meets 1080p
step 2a "transformers 2009": 0 new, none meets 1080p
  1 ★   37  Transformers 2 - Die Rache.mp4  1080p  -  -  -  -  -    4.2 GiB  2560×1440  H264  -  [1080p]
      +27 resolution 1080p
      +0 source none
      +10 codec h264
      = 37 total
      found by: "transformers 2 2009" (TMDB alternative title)
  2     23  Transformers 2 - Die Rache.mp4  720p  -  -  -  -  -    2.5 GiB  1280×720  H264  -  [720p]
      +13 resolution 720p
      +0 source none
      +10 codec h264
      = 23 total
      found by: "transformers 2 2009" (TMDB alternative title)
  3     10  Transformers 2.mp4  480p  -  -  -  -  -    1.7 GiB  720×336  AVC1  eng  [below 720p]
      +0 resolution 480p, not listed
      +0 source none
      +10 codec h264
      = 10 total
      found by: "transformers 2 2009" (TMDB alternative title)
  4     10  Transformers 2.mp4  480p  -  -  -  -  -    1.2 GiB  480×320  AVC1  -  [below 720p]
      +0 resolution 480p, not listed
      +0 source none
      +10 codec h264
      = 10 total
      found by: "transformers 2 2009" (TMDB alternative title)
meets your 1080p bar: 1 of 4
good 4K: none
4 ranked, 297 dropped (page 1 of 1)
```

The climb stopped after step 2a because a row met the bar. With `--no-dig` it stops at step 1:

```
$ usenaut search --no-dig "transformers revenge of the fallen"
step 1 "transformers revenge of the fallen": 0 candidates, none meets 1080p
no candidates passed the filter
nothing meets your 1080p bar
good 4K: none
0 ranked, 55 dropped (page 1 of 1)
```

Hold the same film to a 2160p bar and nothing meets it, so the climb goes on through step `r`
(here it read four names and none changed rank; the stand-in LLM's reading does not move
them):

```
$ usenaut search --bar 2160p "transformers revenge of the fallen" | grep '^step'
step 1 "transformers revenge of the fallen": 0 candidates, none meets 2160p
step 2a "transformers 2 2009": 4 new, none meets 2160p
step 2a "transformers 2 revenge of the fallen 2009": 0 new, none meets 2160p
step 2a "transformers ii revenge of the fallen 2009": 0 new, none meets 2160p
step 2a "transformers 2009": 0 new, none meets 2160p
step r rescue: read 4 names, 0 changed rank, none meets 2160p
step 2b "rotf 2009": 0 new, none meets 2160p
step 3 "transformers revenge of the fallen": 0 new, none meets 2160p
step 3 "transformers 2 2009": 69 new, none meets 2160p
```

### RAR sets

`--type archive` searches RAR sets (step 3 does this for you in `search` and `get`). Each set is one ranked line,
with its total size and volume count:

```
$ usenaut search --type archive "transformers 2 2009"
asking the LLM…
LLM advice discarded: rule-based ranking
  1      0  Transformers 2 (2009)  -  -  -  -  -  -    0.0 GiB  -  -  -  1 vols  [below 720p]
  2      0  Transformers 2009  -  -  -  -  -  -    0.0 GiB  -  -  -  1 vols  [below 720p]
...
 20      0  56348-Transformers 2 (2009)  -  -  -  -  -  -    1.4 GiB  -  -  -  30 vols  [below 720p]
...
 24      0  Transformers 2 (2009) GRPH  -  -  -  -  -  -    3.2 GiB  -  -  -  70 vols  [below 720p]
 25      0  TRANSFORMERS 2- LA REVANCHE - FR (2009-.divx  -  xvid  -  -  -  -    0.6 GiB  -  -  -  41 vols  [below 720p]
...
nothing meets your 1080p bar
good 4K: none
28 ranked, 58 dropped (page 1 of 21)
```

(The stand-in LLM's canned advice does not apply to these sets, so it is discarded and the
rule order stands. `--dropped` shows the sets that were dropped, passworded ones among them.)

### Ask NZBGeek what exists

`indexer search` lists NZBGeek's releases for a film, in its order, with size, runtime and the
languages it reports. It does not touch Easynews and downloads nothing.

```
$ usenaut indexer search "transformers revenge of the fallen"
1   Transformers.Revenge.of.the.Fallen.2009.UHD.BluRay.2160p.DDP.5.1.DV.HDR.x265-GRPA  19.2 GiB  149 min  English,Portuguese
2   Transformers.Revenge.of.the.Fallen.2009.UHD.BluRay.2160p.DDP.5.1.DV.HDR.x265-GRPA.DUAL-GRPB  20.3 GiB  149 min  English,Portuguese
3   Transformers Revenge of the Fallen [2009]  3.7 GiB  149 min  password=2
4   Transformers.Revenge.Of.The.Fallen-Transformers.Yenilenlerin.Intikami.2009.2160p.UHD.BluRay.HDR.X265.DUAL.TrueHD.7.1.CtrlHD.GRPC  69.7 GiB  149 min  Italian
...
```

`--files N` fetches the first N releases' NZBs and lists the files inside, largest first
(NZBGeek counts each NZB as a grab on your account). Many releases are posted under random
names; `--on-easynews` then searches Easynews for each release's largest file and says how
many rows carry exactly that name:

```
$ usenaut indexer search --files 1 --on-easynews "transformers revenge of the fallen"
1   Transformers.Revenge.of.the.Fallen.2009.UHD.BluRay.2160p.DDP.5.1.DV.HDR.x265-GRPA  19.2 GiB  149 min  English,Portuguese
      6.2 GiB  HBNvLQJagDTSiGjmYZzE66Emwyxjiy6I.mkv
     51.3 MiB  Transformers.Revenge.of.the.Fallen.2009.1080p.PCOK.WEB-DL.DDP.5.1.H.264-GRPG.vol-06.par2
...
     39.5 KiB  Transformers.Revenge.of.the.Fallen.2009.1080p.PCOK.WEB-DL.DDP.5.1.H.264-GRPG.vol-01.par2
    on Easynews: yes (1 exact in the first 4 of 9 rows)
          7.5 GiB  116 min  hbnvlqjagdtsigjmyzze66emwyxjiy6i.mkv
2   Transformers.Revenge.of.the.Fallen.2009.UHD.BluRay.2160p.DDP.5.1.DV.HDR.x265-GRPA.DUAL-GRPB  20.3 GiB  149 min  English,Portuguese
...
```

(The stand-in answers every release's NZB with the same recorded one, so the files listed do not
belong to release 1.) Only a row whose file name equals the posted one counts: a title search
for the same words finds files named after the release, not the obfuscated ones. It is a
lookup; nothing is downloaded from NZBGeek.

### Parse a release name

```
$ usenaut parse "Nosferatu.1922.2160p.UHD.BluRay.REMUX.DV.HDR.HEVC.TrueHD.Atmos.7.1-GRPE"
title: nosferatu
year: 1922
resolution: 2160p
codec: hevc
source: remux
hdr: dv,hdr
audio: truehd,atmos
group: grpe
```

### Check the setup

```
$ usenaut doctor --live
ok   secrets  credentials from the environment
ok   config  config.toml is valid
ok   prefs  no prefs files: using defaults
ok   downloads tv  /tmp/usenaut-tryit/tv, ... GB free
...
ok   tmdb key  present
ok   nzbgeek  ok
ok   easynews  search answered
ok   llm  configured, answers
```

Without the keys you see `warn tmdb key  not set: movie names come from the request` and
`warn nzbgeek  not configured`, each with a hint: the TMDB one names the file to edit, the NZBGeek one the file and the variable.

### Pick in the full-screen table

On a terminal, `usenaut get` opens the shortlist as a full-screen table with the winner
preselected. `--plain` and a pipe keep the numbered prompt, and `--pick N` (or a `--yes` that
applies) skips the choice and downloads; a `--yes` that does not apply says so and still opens the
table. Keys:

| Key | What it does |
|---|---|
| `j` / `k`, arrows | Move the highlight |
| `Enter` | Pick the highlighted row and download it |
| `1`-`9` | Pick that row |
| `x` | Explain the highlighted row: its score part by part and the nearest dropped releases; `x` again closes it |
| `PgUp` / `PgDn` | Scroll a long explanation |
| `m` | More: the next page of results |
| `t` | Show or hide the steps the ladder took |
| `r` | Refine: type what to change (`no 4k`), Enter applies it, `Esc` cancels |
| `q`, `s`, `Esc` | Quit without downloading (`Esc` first closes an open explanation or steps panel) |

While a download runs the screen shows one gauge per file, an overall gauge with the rate and
the time left, and `Ctrl-C stop (resume later by running the same get)`. The first `Ctrl-C`
stops the download and says `stopping…`; run the same `get` again to resume from the `.part`
file. A second leaves at once. A season shows its plans the same way (`j`/`k`, `Enter`,
`1`-`9`, `x`, `PgUp`/`PgDn`, `q` to skip). If history says you already have the film, the screen
opens by asking whether to fetch it again.

A screen cannot be pasted, so this is a text capture of `get "dune part two"` run in a detached
tmux session on a private server (see [`tryit/README.md`](tryit/README.md), *Driving the full-screen
UI*), taken from the unscaled server and before pressing anything:

```
$ usenaut get "dune part two"
  #  Score Name                                                                                        Res   Codec Source  Group        Size      Grade
▶ 1  51    Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA.mkv                               2160p hevc  web-dl  grpa         23.0 GiB  2160p
  2  13    Dune - Part two.avi                                                                         720p  -     -       -            4.2 GiB   720p
  3  -963  Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-GRPB.mkv                                  1080p h264  -       grpb         3.0 GiB   1080p

2160p

meets your 1080p bar: 2 of 3
good 4K: 1 (best: Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA)
j/k move · Enter pick · 1-9 pick · x explain · m more · t steps · r refine · q quit
```

(The file in row 3 is marked down 1000 points: its name says 2025 and TMDB says the film is 2024.
The row names are changed and the columns re-aligned; scores and sizes are real.) `q` leaves
without downloading.

### Download

The stand-in shrinks files for downloads: start the server again with `--scale 1000`, which
divides every file's size by 1000, so `get` has little to fetch. The second `--routes` file holds
the stand-in LLM's answer for the `prefs` samples below. Sizes and scores in the `get`
samples therefore differ from `search`'s above.

```bash
kill $SERVER
./target/debug/examples/fixture_server --routes tryit/routes.toml --routes tryit/prefs-llm.toml \
  --port 8765 --scale 1000 &
SERVER=$!
until curl -s -o /dev/null http://127.0.0.1:8765/; do sleep 0.2; done   # wait for the server
```

`get` shows the shortlist, and `--pick 1` takes row 1 without asking. This film climbs the whole
ladder and nothing meets the bar, so it says so before it downloads your pick. Progress goes to
stderr, and the report repeats the `step` lines. The `step r` line is name rescue: it read four
names and changed no rank, but it filled in the source and codec of row 1, which is why its
score is higher than in the `search` sample above. (Where `asking the LLM…` falls among the
`step` lines can differ from run to run, since notes and progress go to stderr.)

```
$ usenaut get --pick 1 "transformers revenge of the fallen"
step 1 "transformers revenge of the fallen": 0 candidates, none meets 1080p
step 2a "transformers 2 2009": 4 new, none meets 1080p
step 2a "transformers 2 revenge of the fallen 2009": 0 new, none meets 1080p
step 2a "transformers ii revenge of the fallen 2009": 0 new, none meets 1080p
asking the LLM…
step 2a "transformers 2009": 0 new, none meets 1080p
asking the LLM…
step r rescue: read 4 names, 0 changed rank, none meets 1080p
step 2b "rotf 2009": 0 new, none meets 1080p
step 3 "transformers revenge of the fallen": 0 new, none meets 1080p
step 3 "transformers 2 2009": 69 new, none meets 1080p
step 1 "transformers revenge of the fallen": 0 candidates, none meets 1080p
step 2a "transformers 2 2009": 4 new, none meets 1080p
step 2a "transformers 2 revenge of the fallen 2009": 0 new, none meets 1080p
step 2a "transformers ii revenge of the fallen 2009": 0 new, none meets 1080p
step 2a "transformers 2009": 0 new, none meets 1080p
step r rescue: read 4 names, 0 changed rank, none meets 1080p
step 2b "rotf 2009": 0 new, none meets 1080p
step 3 "transformers revenge of the fallen": 0 new, none meets 1080p
step 3 "transformers 2 2009": 69 new, none meets 1080p
  1 ▶   55  Transformers 2 - Die Rache.mp4  1080p  -  -  -  -  -    0.0 GiB  2560×1440  H264  -  [below 720p]
  2     23  Transformers 2 - Die Rache.mp4  720p  -  -  -  -  -    0.0 GiB  1280×720  H264  -  [below 720p]
  3     10  Transformers 2.mp4  480p  -  -  -  -  -    0.0 GiB  720×336  AVC1  eng  [below 720p]
  4     10  Transformers 2.mp4  480p  -  -  -  -  -    0.0 GiB  480×320  AVC1  -  [below 720p]
  5      9  Transformers.2.2009.DL.BDRiP.AC3.XViD-GRPI  -  xvid  bluray  -  dl  grpi    0.0 GiB  -  -  -  1 vols  [below 720p]
nothing meets your 1080p bar
good 4K: none
4.3 MiB / 4.3 MiB (100%)  139.8 MiB/s
saved /tmp/usenaut-tryit/movies/Transformers - Revenge of the Fallen (2009)/Transformers - Revenge of the Fallen (2009).mp4 (4466096 bytes)
```

Run it again and history stops you (exit status 3); `--redownload` fetches it anyway:

```
$ usenaut get --pick 1 "transformers revenge of the fallen"
step 1 "transformers revenge of the fallen": 0 candidates, none meets 1080p
step 2a "transformers 2 2009": 4 new, none meets 1080p
step 2a "transformers 2 revenge of the fallen 2009": 0 new, none meets 1080p
step 2a "transformers ii revenge of the fallen 2009": 0 new, none meets 1080p
asking the LLM…
step 2a "transformers 2009": 0 new, none meets 1080p
step r rescue: read 4 names, 0 changed rank, none meets 1080p
asking the LLM…
step 2b "rotf 2009": 0 new, none meets 1080p
step 3 "transformers revenge of the fallen": 0 new, none meets 1080p
step 3 "transformers 2 2009": 69 new, none meets 1080p
already downloaded on 2026-12-14: /tmp/usenaut-tryit/movies/Transformers - Revenge of the Fallen (2009)/Transformers - Revenge of the Fallen (2009).mp4 (Transformers 2 - Die Rache.mp4); pass --redownload to fetch again
```

### Why was this file picked?

`why` reads history for a file `get` saved, with the path as `get` printed it:

```
$ usenaut why "/tmp/usenaut-tryit/movies/Transformers - Revenge of the Fallen (2009)/Transformers - Revenge of the Fallen (2009).mp4"
Transformers 2 - Die Rache.mp4
when: 2026-12-14 01:55
request: transformers revenge of the fallen
override: no
breakdown:
  +27 resolution 1080p
  +18 source web-dl
  +10 codec h264
  +0 size 0.0 GiB/h, web-dl band 3-10
  = 55 total
```

### A RAR set, and a season

`get --type archive` downloads every volume of the set you pick, unpacks it and removes the volumes
(`--no-llm` keeps the stand-in LLM from rewriting this made-up title):

```
$ usenaut get --pick 1 --no-llm --type archive "tryit rar movie"
not found on TMDB: names from the request
  1 ▶    0  tryit.rar.movie  -  -  -  -  -  -    0.0 GiB  -  -  -  3 vols  [below 720p]
nothing meets your 1080p bar
good 4K: none
volume 1 of 3
volume 2 of 3
volume 3 of 3
unpacking
256.5 KiB / 256.5 KiB (100%)  17.0 MiB/s
saved /tmp/usenaut-tryit/movies/Tryit Rar Movie/Tryit Rar Movie.mkv (262144 bytes)
```

A season comes from one release where it can: each numbered line is a plan (how many of the
season's episodes it covers, from which release, and how many were filled from elsewhere), and the
summary says how many diverged or are missing.

```
$ usenaut get --no-llm --pick 1 "babylon 5 s05" </dev/null
  1  22/22 from grpm DVD h264
  2  18/22 from grpn + 4 filled
  3  4/22 from uploader GRPO 1080p hevc ~0.0 Mb/s + 18 filled
  4  1/22 from uploader GRPO 1080p hevc ~0.0 Mb/s + 21 filled
15.7 MiB / 15.7 MiB (100%)  0 B/s
E01 saved /tmp/usenaut-tryit/tv/Babylon 5 (1993)/Season 05/Babylon 5 (1993) - s05e01.mkv
...
E22 saved /tmp/usenaut-tryit/tv/Babylon 5 (1993)/Season 05/Babylon 5 (1993) - s05e22.mkv
22 saved, 0 diverged, 0 missing, 0 failed
```

### A suspicious near-tie

When the LLM re-orders a near-tie it can flag a release whose name looks fake. `search` prints
the flag under the row, and `--why` adds a `-15 suspicious` part (the `[weights] suspicious`
points). The stand-in LLM flags the 2160p row in this near-tie (scaled files, so the sizes are
tiny and the scores differ from the first samples). `--no-dig` matters here: without it the climb
reaches step `r`, which re-scores the avi to 31, so the near-tie changes, the LLM's canned advice
no longer fits it and is discarded, and nothing is flagged.

```
$ usenaut search --no-dig "dune part two"
step 1 "dune part two": 3 candidates, none meets 1080p
asking the LLM…
  1     37  Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-GRPB.mkv  1080p  h264  -  -  english  grpb    0.0 GiB  1920×802  H264  eng  [below 720p]
      LLM: canned: 1080p x264
  2     16  Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA.mkv  2160p  hevc  web-dl  dv  -  grpa    0.0 GiB  3840×1608  HEVC  eng  [below 720p]
      LLM: canned: 2160p WEB-DL beats 1080p
      ⚠ suspicious: canned: DV-only release with no HDR10 fallback
  3     13  Dune - Part two.avi  720p  -  -  -  -  -    0.0 GiB  1280×720  XVID  -  [below 720p]
nothing meets your 1080p bar
good 4K: none
3 ranked, 42 dropped (page 1 of 1)
```

The flagged row went from 31 to 16 and sits below the other near-tie. It is not dropped, and
with `--no-llm` nothing is asked and nothing is flagged.

### Change your prefs

`prefs` edits files, so work on a copy of the Try it config:

```bash
mkdir -p /tmp/usenaut-tryit/config && cp -r tryit/config/. /tmp/usenaut-tryit/config
export XDG_CONFIG_HOME=/tmp/usenaut-tryit/config
```

`prefs set` shows the diff and asks. This one starts a `[behaviour]` table in `config.toml`; the
`.bak` appears beside it (a line in square brackets such as `[exit status 2]` is the shell's, added here, not Usenaut's output):

```
$ usenaut prefs set behaviour.max_choices 3
--- /tmp/usenaut-tryit/config/usenaut/config.toml
+++ /tmp/usenaut-tryit/config/usenaut/config.toml
@@ -0,0 +22,2 @@
+[behaviour]
+max_choices = 3
Write /tmp/usenaut-tryit/config/usenaut/config.toml? [y/N] y
wrote /tmp/usenaut-tryit/config/usenaut/config.toml
```

```
$ usenaut prefs show behaviour
# /tmp/usenaut-tryit/config/usenaut/config.toml
[behaviour]
max_choices = 3
```

```
$ ls /tmp/usenaut-tryit/config/usenaut
config.toml
config.toml.bak
```

A key Usenaut may not edit is refused before any file is read:

```
$ usenaut prefs set --yes llm.base_url http://example.invalid
llm.base_url is not editable by Usenaut: edit the file by hand
[exit status 2]
```

**Learning from overrides.** Pick the same thing over the winner three times and Usenaut offers the
change. To see it, rank h264 ahead of hevc, then pick the hevc row (row 2) of the same shortlist
three times, without the TMDB key so the 2025 file keeps its place at #1:

```bash
usenaut prefs set --yes quality.codecs '["av1","h264","hevc"]'
for i in 1 2 3; do env -u USENAUT_TMDB_API_KEY usenaut get --plain --no-llm --redownload --pick 2 "dune part two" </dev/null 2>&1 | grep 'Usenaut noticed'; done
```

```
Usenaut noticed: 3 times you picked hevc over a higher-ranked h264. See: usenaut prefs suggest
```

Only the third run prints it, since three agreeing overrides is the threshold, and it repeats on
each later override until you answer. `usenaut prefs suggest` shows the evidence and the diff
(on a terminal; without one it prints and asks nothing):

```
$ usenaut prefs suggest
3 times you picked hevc over a higher-ranked h264
  2026-12-14 01:46  dune part two: picked Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA over Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-GRPB
  2026-12-14 01:46  dune part two: picked Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA over Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-GRPB
  2026-12-14 01:46  dune part two: picked Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA over Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-GRPB
--- /tmp/usenaut-tryit/config/usenaut/prefs/video.toml
+++ /tmp/usenaut-tryit/config/usenaut/prefs/video.toml
@@ -9,7 +9,7 @@
 resolutions = ["2160p", "1080p", "720p"]
 # AV1 first; x265/HEVC and x264/H.264 roughly tied (inner list = indifferent between them).
 # Known risk: older iPads make the Plex server transcode AV1.
-codecs = ["av1", "h264", "hevc"]
+codecs = ["av1", "hevc", "h264"]
 codec_fallback = "deprioritise"      # unlisted codecs rank below every listed one

 [language]
Apply this? [y/N] y
wrote /tmp/usenaut-tryit/config/usenaut/prefs/video.toml
```

Dates are those of the run. `y` applies the change and remembers it; `n` writes nothing and says
`will not suggest this again`; anything else, Enter included, writes nothing and asks again next
time. Answered suggestions are never offered twice:

```
$ usenaut prefs suggest
nothing to suggest yet
```

```
$ usenaut prefs suggest --all
codec:hevc>h264  accepted  2026-12-14
```

Say it in your own words and the LLM proposes the edit (the stand-in always answers with this
one); you still get the diff, and the same yes:

```
$ usenaut prefs --yes "I've gone off 2160p"
asking the LLM…
stop preferring 2160p
--- /tmp/usenaut-tryit/config/usenaut/prefs/video.toml
+++ /tmp/usenaut-tryit/config/usenaut/prefs/video.toml
@@ -6,7 +6,7 @@

 [quality]
 strategy = "highest"                 # prefer the best available resolution
-resolutions = ["2160p", "1080p", "720p"]
+resolutions = ["1080p", "720p"]
 # AV1 first; x265/HEVC and x264/H.264 roughly tied (inner list = indifferent between them).
 # Known risk: older iPads make the Plex server transcode AV1.
 codecs = ["av1", "hevc", "h264"]
wrote /tmp/usenaut-tryit/config/usenaut/prefs/video.toml
[exit status 0]
```

With `--no-llm`, or with the LLM unreachable, it says how to do the same with `prefs set`:

```
$ usenaut prefs --no-llm --yes "I've gone off 2160p"
LLM unavailable: say it with prefs set, for example: usenaut prefs set quality.resolutions '["1080p", "720p"]'
[exit status 1]
```

When you are done: `kill $SERVER`.

## Install on NixOS

Add Usenaut as a flake input and enable the module:

```nix
# flake.nix
{
  inputs.usenaut.url = "github:rbalch/Usenaut";   # tracks main, which moves only on releases

  outputs = { nixpkgs, usenaut, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      modules = [
        usenaut.nixosModules.default
        { programs.usenaut.enable = true; }
      ];
    };
  };
}
```

Update with `nix flake update usenaut`. Once releases exist, pin one with
`github:rbalch/Usenaut/v2026.12.9`. There is no binary cache, so the box compiles Usenaut
on update. Config, secrets and prefs still live in `~/.config/usenaut/`.

## Development

Tools come from the tracked `flake.nix`: `direnv allow` once, or prefix commands with
`nix develop --command`. `make check` is the single gate (lint, governance, tests) and CI
runs the same flake. The fixture server above is how every change is tried offline; tests
never touch the live Easynews or LLM. `make help` lists the other targets.

How work gets done here (the planner and orchestrate skills, task files, review agents,
the ledger and the governance rules CI enforces) is in [AGENTS.md](AGENTS.md).

## Licence

Apache License 2.0. See [LICENSE](LICENSE).
