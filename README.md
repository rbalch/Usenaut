# Usenaut

<img src="docs/assets/usenaut.jpg" alt="Usenaut mascot: an astronaut reaching into a wall of glowing green data panels" align="right" width="240">

**Find the release you would have picked yourself, and see why.**

Ask for a film, confirm the pick, and it downloads. Coming next: whole seasons and
requests in plain words.

Usenaut is a single-user [Easynews](https://www.easynews.com/) client that runs on your
own machine. It searches Easynews over HTTPS, throws out what breaks your hard limits,
ranks the rest against a taste you keep in plain TOML files, and shows exactly where every
point came from. It is written in Rust, as one core library behind a CLI today and, planned, an MCP
server, so the same engine will answer from Claude too.

<br clear="right">

## What it does for you

- **Searches and ranks by your taste.** `usenaut search "nosferatu"` ranks every
  video row by resolution, source, codec, size per hour of runtime, HDR and audio,
  weighted as your prefs say, and stars a clear winner.
- **Shows why.** `--why` prints each release's score, part by part. `--dropped` lists
  what was thrown out, with every reason.
- **Asks before it downloads.** `usenaut get` shows a numbered
  shortlist with the winner preselected, waits for your pick, downloads over HTTPS and
  names the file the way Plex expects.
- **Keeps a season together.** *(planned, G-10, G-11)* `usenaut get "<show> s05"`
  resolves the show through TVmaze, takes the whole season from one release (same group,
  resolution, codec, source), fills gaps from the ranking, and tells you which episodes
  diverged and which are missing.

```
$ usenaut search --why "nosferatu"
step 1 "nosferatu": 3 candidates, 2 meets 1080p
  1 ★   51  Nosferatu.1922.2160p.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA.mkv  2160p  hevc  web-dl  dv  ...  23.0 GiB
      +40 resolution 2160p
      +18 source web-dl
      +10 codec hevc
      +20 size 8.3 GiB/h, web-dl band 3-10
      -40 hdr DV, no fallback
      +3 audio Atmos
      = 51 total
      found by: "nosferatu" (title)
  2     37  Nosferatu_1922-1080p_x264_eng_sub_ita_eng_ac3-grpb.mkv  1080p  h264  ...  3.0 GiB
      +27 resolution 1080p
      +0 source none
      +10 codec h264
      = 37 total
      found by: "nosferatu" (title)
  ...
meets your 1080p bar: 2 of 3
good 4K: 1 (best: Nosferatu.1922.2160p.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA)
3 ranked, 43 dropped (page 1 of 1)
```

(Output from the offline fixture server; see [Try it without an account](#try-it-without-an-account).
Lines are shortened here.)

## Principles

- **Your taste is data you own.** Resolutions, codecs, sources, size bands, HDR policy and
  every weight live in `~/.config/usenaut/prefs/video.toml`, never as constants in code.
  Edit it by hand; Usenaut updating it when you state a new preference ("I've gone off
  2160p") is planned in [`tui-and-mcp`](docs/specs/tui-and-mcp.md).
- **Every pick is explained.** Scoring is additive, so the breakdown is the reason. If you
  disagree, you can see which preference to change.
- **Hard limits are never overridden.** Blocked sources, size caps, required English
  audio and the rest run first, as a deterministic filter. Nothing later, the LLM
  included, can bring a dropped release back.
- **The local LLM advises; it never decides or supplies facts.** *(planned, G-07)* It may
  re-order near-ties and say why. Titles, years and runtimes will come from TMDB and TVmaze
  *(planned, G-08, G-10)*, never from the model. When it is unreachable, Usenaut says so and ranks by rules alone.
- **Nothing downloads without your yes.** Auto-download is off by default. Autonomy is
  earned in rounds you approve, and controls are dialled back only once you are
  convinced. The learning that proposes those rounds is planned; its policy is not yet
  decided.
- **Credentials stay in one place.** They are read by one loader and never reach logs,
  errors, CLI output, MCP responses or LLM prompts.
- **Release names are data, not instructions.** Easynews metadata is untrusted input,
  including when it is shown to the LLM.
- **Single-user, on your machine.** No service, no accounts beyond your own Easynews (and
  optional TMDB) credentials, and an LLM on your own hardware.

The design behind this is [ADR-0001](docs/adr/0001-use-additive-scoring-with-advisory-llm.md).

## Status

The current plan is [`docs/specs/get.md`](docs/specs/get.md), built task by task.

**Works today**

| Command | What it does |
|---|---|
| `usenaut search <text>` | Searches, filters and ranks video rows. A movie search says what it tried, one `step ...` line per query (`step 1` is your title; when nothing meets your quality bar it goes on to TMDB's other titles, `step 2a`, and the local LLM's phrases, `step 2b`) and stops at the first step where something does. `--why` score breakdowns and which phrase found each row (`found by:`), `--dropped` filtered rows with reasons, `--raw` unranked rows, `--pages N` more pages, `--type audio` audio rows (always raw) |
| `usenaut parse <name>...` | What the release-name parser finds: title, year, season and episodes, resolution, codec, source, HDR, audio, edition, group, sample and extras flags |
| `usenaut get <text> [--pick N] [--yes]` | Searches, shows the shortlist with a clear winner preselected, asks, downloads in one stream and saves the movie at its Plex path; never overwrites, refuses without a terminal unless `--pick` is given. Movies only for now |
| `usenaut doctor [--live]` | Checks secrets, config, prefs, download directories and the optional TMDB key; `--live` also runs one Easynews search and probes the LLM. Exits non-zero on any failure |

**In progress and planned** (task ids refer to the get plan; the last row is not yet in the spec)

| Task | What it adds |
|---|---|
| G-05 | Segmented, resumable downloads with a bandwidth cap |
| G-06 | History: a warning before re-downloading, and `usenaut why <file>` |
| G-07 | LLM advice on near-ties, natural-language requests, an "LLM offline" banner |
| G-08 | TMDB: canonical movie title and year, runtime check against fakes |
| G-10 | Single TV episodes through TVmaze |
| G-11 | Whole seasons from one release, with gaps reported |
| (planned) | Learning when to download without asking, approved in rounds; policy not yet decided |

After that, two outlined plans: [`hard-to-find`](docs/specs/hard-to-find.md) (a widening
search, RAR sets, an indexer for obfuscated posts; see
[ADR-0002](docs/adr/0002-use-an-indexer-for-lookup-and-easynews-https-for-download.md))
and [`tui-and-mcp`](docs/specs/tui-and-mcp.md) (a ratatui TUI, prefs editing and override
learning, the MCP server, which is a stub today).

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

### `secrets.toml`

`[easynews] username` and `password`, and optionally `[tmdb] api_key`. Keep it
`chmod 600`. `USENAUT_EASYNEWS_USER` and `USENAUT_EASYNEWS_PASS` override the file; with
both set, the file may be absent.

### `config.toml`

Every key has a default, so a missing file or section is fine; an unknown key is an error
that names it.

| Section | Keys | Purpose |
|---|---|---|
| `[easynews]` | `base_url` | The members site |
| `[llm]` | `base_url`, `model`, `max_tokens`, `timeout_secs`, `connect_timeout_secs` | An OpenAI-compatible endpoint; no auth header is ever sent |
| `[downloads]` | `tv`, `movies`, `music`, `segments`, `concurrent_files`, `bandwidth_limit` | Destinations per kind (default `~/Downloads/<kind>`) and downloader tuning |
| `[downloads.templates]` | `movie`, `tv` | Plex-style naming templates |
| `[behaviour]` | `on_clear_winner` (`"ask"` or `"auto"`), `max_choices`, `clear_winner_margin`, `max_variant_queries` | How far #1 must lead #2 to be a clear winner, and what to do then; how many title variants (and LLM phrases) a hard-to-find movie search tries per step |

`get` uses the templates, `on_clear_winner` and `max_choices`. The downloader keys
(`segments`, `concurrent_files`, `bandwidth_limit`) are accepted and validated today; they
take effect with segmented downloads (planned, G-05).

### `prefs/video.toml`

Start from [`docs/examples/prefs/video.toml`](docs/examples/prefs/video.toml). It is also
the built-in default: your file is deep-merged over it, so you only write what differs.

```bash
mkdir -p ~/.config/usenaut/prefs
cp docs/examples/prefs/video.toml ~/.config/usenaut/prefs/video.toml
```

| Table | What it sets |
|---|---|
| `[quality]` | Resolution and codec order, most preferred first; an inner list means "indifferent between these" |
| `[language]` | Wanted audio, whether it is required, the dual-audio penalty |
| `[limits]` | Hard min and max size in GiB, minimum runtime (shorter is a sample) |
| `[sources]` | Blocked sources and the source ladder |
| `[size_bands.<source>]` | The GiB-per-hour sweet spot per source tier |
| `[hdr]` | HDR bonuses and the Dolby Vision-only penalty |
| `[weights]` | Points per dimension: resolution, source, codec, size, hdr, audio |
| `[releases]` | PROPER and REPACK bonuses |
| `[movies]`, `[tv]` | Per-kind size overrides; sister-episode matching for TV |

Then run `usenaut doctor` to see what is missing.

## How ranking works

1. **Parse.** The request (`title`, `title 2024`, `title s02`, `title s02e03`,
   `title s02e01-e03`) and each release name, by plain deterministic code.
2. **Filter.** Every rule runs on every row and each failure is recorded: password
   protected, virus, sample, blocked source, too large or too small, no wanted audio,
   title mismatch, and, for TV requests, extras, wrong season or wrong episode.
3. **Score.** Resolution, source and codec are ladders (the first entry earns the full
   weight); size earns its weight inside the source tier's band; HDR, Atmos and
   PROPER/REPACK add points; dual audio and DV-only subtract.
4. **Clear winner.** #1 is starred when it leads #2 by at least `clear_winner_margin`.
5. **Advise** *(planned, G-07)*. One batched LLM call may re-order only the near-tie set.

## Usage

### Try it without an account

`tryit/` replays recorded Easynews responses from a local fixture server, so you can run
every command in Usage with no account and no network. From the repo root, in the devShell:

```bash
cargo build -q -p usenaut-core --example fixture_server && cargo build -q
./target/debug/examples/fixture_server --routes tryit/routes.toml --port 8765 &
export XDG_CONFIG_HOME=$PWD/tryit/config USENAUT_EASYNEWS_USER=tryit USENAUT_EASYNEWS_PASS=tryit
mkdir -p /tmp/usenaut-tryit/{movies,tv,music}
```

The server answers the recorded queries listed in `tryit/routes.toml`; anything else
returns no results. The samples in this README show those results with the title and
group names changed; the scores and sizes are real. Stop the server
with `kill $!`. For the live service, unset those variables and use your own files.

### Rank, and see what was dropped

```
$ usenaut search "nosferatu"
step 1 "nosferatu": 3 candidates, 2 meets 1080p
  1 ★   51  Nosferatu.1922.2160p.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA.mkv  2160p  hevc  web-dl  dv  -  grpa    23.0 GiB  3840×1608  HEVC  eng
  2     37  Nosferatu_1922-1080p_x264_eng_sub_ita_eng_ac3-grpb.mkv  1080p  h264  -  -  english  grpb    3.0 GiB  1920×802  H264  eng
  3     13  Nosferatu.avi  720p  -  -  -  -  -    4.2 GiB  1280×720  XVID  -
meets your 1080p bar: 2 of 3
good 4K: 1 (best: Nosferatu.1922.2160p.WEB-DL.DDP5.1.Atmos.DV.H.265-GRPA)
3 ranked, 43 dropped (page 1 of 1)

$ usenaut search --dropped "nosferatu"
...
dropped:
    Holiday - Nosferatu party clip.flv  [sample, title mismatch]
    Nosferatu.English.HDTS.1080p-GRPC.mkv  [blocked source ts]
    nosferatu.1922.italian.1080p.web.h264-grpd-sample.mkv  [sample, no English audio]
    ...
```

A film that is hard to find climbs further, and `--why` says which query found each row:

```
$ usenaut search --why "transformers revenge of the fallen"
step 1 "transformers revenge of the fallen": 0 candidates, none meets 1080p
step 2a "transformers 2 2009": 4 new, 1 meets 1080p
step 2a "transformers 2 revenge of the fallen 2009": 0 new, none meets 1080p
...
  1 ★   37  Transformers 2 - Die Rache.mp4  1080p  ...
      = 37 total
      found by: "transformers 2 2009" (TMDB alternative title)
```

Columns: rank, score, name, the parsed resolution, codec, source, HDR, language and
group, then size and Easynews's own resolution, codec and audio languages.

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
warn tmdb key  not set: movie names come from the request
    hint: add [tmdb] api_key to .../secrets.toml
ok   easynews  search answered
ok   llm  configured, answers
```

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
