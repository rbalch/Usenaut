# tryit/

Offline setup for the Try it steps in `tasks/`: nothing here touches Easynews or the LLM.
`routes.toml` maps search queries to recorded fixtures for the fixture server.
`config/usenaut/config.toml` points the CLI at that server and downloads at `/tmp`.
There is no secrets file: pass `USENAUT_EASYNEWS_USER` and `USENAUT_EASYNEWS_PASS`.
Setup, from the repo root in the devShell:

    cargo build -q -p usenaut-core --example fixture_server && cargo build -q
    ./target/debug/examples/fixture_server --routes tryit/routes.toml --port 8765 &
    export XDG_CONFIG_HOME=$PWD/tryit/config XDG_DATA_HOME=/tmp/usenaut-tryit/data USENAUT_EASYNEWS_USER=tryit USENAUT_EASYNEWS_PASS=tryit
    # ... run the task's steps, then: kill $!

The server also answers `transformers revenge of the fallen` with the captured rows of a film that is
hard to find (`docs/specs/hard-to-find/fixtures/movie-transformers-rotf.json`): two 480p XviD rows
survive the filter, and the quality bar's report says nothing meets it.

A route may also name a `type` (`video` by default, `archive` or `audio`), matched against the
request's `fty[]`, and a `page`. The server answers `transformers 2` and `transformers 2 2009`
with `type = "archive"`, pages 1 to 3, from `docs/specs/hard-to-find/fixtures/archive-transformers-2-2009-p{1,2,3}.json`:
The 750 rows are 718 RAR volumes in 86 sets and 32 `.zip` or `.cbr` rows. Ranked `search --type archive` sends the first text (the year is dropped),
`--raw` the second.

`usenaut get` and `usenaut search` for a movie climb the whole title ladder against these routes: step 1 the title,
2a the variants, 2b the LLM's phrases (not with `--no-llm`), then step 3, one archive search for the step-1 text and for each
variant that found a row. Only `transformers 2` and `transformers 2 2009` have archive captures; any other archive query
answers the empty fixture, a valid "found nothing". `--no-dig` stops after step 1.

`routes.toml` also maps the video query `transformers 2 2009` to the captured rows of the film's other title
(`docs/specs/hard-to-find/fixtures/movie-transformers-2.json`), the one variant of the title
ladder that finds anything: `usenaut search` climbs to it from `transformers revenge of the
fallen`.

The server answers `tryit rar movie` with `type = "archive"` from `docs/specs/easynews-api/fixtures/archive-tryit-set.json`:
the three volumes of a RAR5 store-mode set (`tryit.rar.movie.part1.rar` ...), which `get --type archive` downloads and
unpacks. Which bytes a download serves is a `[[serve]]` table in `routes.toml`: `hash` to `file` (a committed volume
under `crates/usenaut-core/tests/fixtures/rar/`); a hash with no entry gets the fixed byte pattern, as below, and
`--scale` leaves a served file's `rawSize` alone.

The server also serves downloads: `/dl/...` (Basic auth) redirects to `/farm/...` on the same
server, which serves a fixed byte pattern as long as the row's `rawSize` and answers 401 if a
request carries an `Authorization` header. A real movie is far too big to serve, so add
`--scale N` (for example `--scale 1000`): it divides every `rawSize` by N, in the search
responses and in what is served. Scaled sizes fall outside the size bands, so the ranking under
`--scale` can differ from the unscaled one; use scaled runs to check naming and bytes, not which
row wins. Downloads land under `/tmp/usenaut-tryit/`; `rm -rf` it for a clean start.

For the season advice walkthrough, start the fixture server with `--scale 1000`. The
first two plans for `the bear s02` are close. The `[llm.plan_order]` reply puts Ivy before
Kontrast, and the listing shows a separate reason beneath each. Add
`--plan-order-delay-ms 1600` to see Inkling's progress before the season screen opens.
Quit the screen with `q` to skip the download.

For the search-loop walkthrough, use `[llm.next_move]` and the shipped
`max_agent_steps = 3`. The fixture responds in script order. Send
`POST /__reset` on the fixture port before each run. At 140×38, wait for an
INKLING panel with a completed move and active sonar before capturing it.
The sample-only Rick and Morty season 1 stops at the cap. No download is needed.

For the question walkthrough, add `--routes tryit/ask-routes.toml` after
`--routes tryit/routes.toml`. The extra file selects the question script. The
third reply uses `ask:q1` to load its question and option IDs from
`[llm.questions.q1]`. Answer 2 to open season 9 from the results already
found. Quit or skip the separate plan prompt to leave downloads untouched.
For the Fargo title choice, export `USENAUT_TMDB_API_KEY=tryit`. The
`show-32-episodes.json` fixture supplies the Fargo season count.

The server also stands in for TVmaze: `GET /search/shows?q=<text>` answers
`search-<slug>.json`. Episode lists and alternate names come from
`show-<id>-episodes.json` and `show-<id>-akas.json`, from
`docs/specs/get/fixtures/tvmaze/` (the slug is the text lower-cased, spaces turned to `-`). The
Try-it config points `[metadata] tvmaze_base_url` at it. A missing show search
returns an empty list. An unknown show ID returns 404. The Rick and Morty episode
capture contains the episodes aired by 2026-12-15.

The server also stands in for TMDB: `GET /3/search/movie?query=<text>` answers the captured
`search-dune-part-two.json` when the query, normalised (lower-case, punctuation to single spaces),
is `dune part two`, `search-transformers-revenge-of-the-fallen.json` when it is `transformers
revenge of the fallen`, synthetic film facts for `rick and morty` and `fargo`,
and an empty result list for any other; `GET /3/movie/<id>` answers
`movie-<id>.json` (with any `append_to_response`: `movie-8373.json` holds the alternative titles
and external ids) and `GET /3/collection/<id>` answers `collection-<id>.json`. All read
`crates/usenaut-core/tests/fixtures/tmdb/` and ignore the `api_key` value. The Try-it config points `[metadata] tmdb_base_url` at it, and has no key: pass
`USENAUT_TMDB_API_KEY=tryit` to look films up, or leave it unset to see the
`metadata unavailable` banner. Use that fixture key for the movie or TV
walkthrough. `rick and morty` opens the fixture's season 9 plans and `fargo`
shows the conflicting show and film matches before its empty file results.

The server also stands in for the LLM: `POST /v1/chat/completions` answers with the `[llm.request]`,
`[llm.advice]`, `[llm.did_you_mean]`, `[llm.poster_names]` or `[llm.title_phrases]` table of `routes.toml` (each is the
object returned as `message.content`), chosen by the schema name the request asks for (`request`,
`advice`, `did_you_mean`, `poster_names` or `title_phrases`; any other `[llm.<name>]` table answers the schema `<name>`). The canned title phrases are
`rotf 2009`. The Try-it config already
points `[llm] base_url` at `http://127.0.0.1:8765/v1`. The canned request is the Movie
`dune part two` without 2160p; the canned advice names Kebab first but flags it (see "The spam flag" below), written for the
one near-tie that exists under `--scale 1000` (ildragonero2 37, Kebab 31, the 720p avi 13 outside
the default margin of 10). Add `--llm off` to make the LLM path fail, so the offline banner shows;
`--no-llm` on `get` and `search` skips the LLM from the CLI's side.

The server also stands in for NZBGeek: `GET /api` answers from `crates/usenaut-core/tests/fixtures/nzbgeek/`.
`t=movie` with `imdbid=1055369` (any `limit`) answers `movie-tt1055369.xml`, and with a `q` that,
normalised, is `transformers revenge of the fallen` the captured `movie-q-...` search (any other
search finds nothing); `t=get` answers the PRoDJi NZB for guid `407f2e5e967424ddeb6491525b68a049`
and the PCOK NZB for any other guid; an `apikey` of `bad` answers `error-bad-key.xml`. The Try-it
config points `[indexer] base_url` at it, and has no key: pass `USENAUT_INDEXER_API_KEY=tryit` (or
`bad` for the refusal), or leave it unset to see `not configured`.

For `indexer search --on-easynews` the server answers two more video queries: the PCOK NZB's largest
file name, `hbnvlqjagdtsigjmyzze66emwyxjiy6i`, with a hand-made page
(`docs/specs/hard-to-find/fixtures/on-easynews/page.json`: 4 rows of a `results` total of 9, one whose
`fn` is that name in other case, three that only contain it), and the PRoDJi NZB's largest file stem
(`transformers revenge of the fallen 2009 bluray 1080p dts x264 prodji`: the search text turns every dot and dash into a space) with the 46 `dune part two`
rows, none of which match. Every sig and sid in them is scrubbed.

## The spam flag

The canned `[llm.advice]` pick for `c2` carries a `suspicious` reason (TOML has no null, so `c1`
omits the key, which reads as no flag). Under `--scale 1000` the near-tie is ildragonero2 (`c1`,
37) and Kebab (`c2`, 31), so the canned flag lands on Kebab: `usenaut search "dune part two"`
shows `⚠ suspicious: canned: DV-only release with no HDR10 fallback` under Kebab, which then
scores 16 and sits below ildragonero2. `--no-llm` asks nothing and shows no flag.

`--routes` may be given more than once; the files are merged (the later one's routes and
`[llm.<name>]` tables are added, and a table of the same name replaces), so a task can keep its
canned answers in a file of its own. Any `[llm.<name>]` table answers the schema called `<name>`.

`tryit/prefs-llm.toml` is a second routes file holding `[llm.prefs_edit]`, the LLM's answer to `usenaut prefs "I've gone off
2160p"`: one `remove` op for `"2160p"` in `quality.resolutions`, summarised as `stop preferring 2160p`. Start the server with
`--routes tryit/routes.toml --routes tryit/prefs-llm.toml`. Work on a copy of the config, since `prefs` writes the file.

## The series screen

With `USENAUT_TMDB_API_KEY=tryit` and the server running at `--scale 1000`,
run `usenaut --pick 1 --no-llm "rick and morty s09"` to seed the isolated
fixture history. Then run `usenaut --list --no-llm "rick and morty"`.
The first seven seasons show `samples only`, season 8 has one release, and
season 9 reports `you have all 3`. Open the bare show in a terminal and
press Enter on season 9 to see its plans. Press q to return to the series.

## Driving the full-screen UI (tmux)

`usenaut get` on a terminal opens a full-screen table, so a Try it for it needs a terminal. `tmux` is in the devShell:
start the command in a detached session, send keys, and read the screen with `capture-pane -p`.

    tmux -L tp new-session -d -s tp -x 160 -y 24 "./target/debug/usenaut get --no-llm 'dune part two'"
    sleep 3; tmux -L tp capture-pane -p -t tp
    tmux -L tp send-keys -t tp j          # a key; `Enter` and `Escape` are named keys
    tmux -L tp kill-server 2>/dev/null    # when done

Always use the private server (`-L tp`), started from the shell that has the setup exports above. A session
started on an already-running tmux server takes that server's environment, not this shell's `XDG_*` and
`USENAUT_*`, and would run against your real config. A fresh `-L tp` server inherits the shell that starts it, and
`kill-server` ends it. Add `--plain` to `get` for the numbered prompt on a terminal.

## Name rescue (step `r`)

When nothing found by steps 1 and 2a meets the bar and a ranked row has a bare name (no resolution, codec or
source the parser can read, such as `Transformers 2 - Die Rache.mp4`), the title ladder asks the LLM, in one call,
to read those names, and says so in a `step r rescue: read <n> names, <k> changed rank, ...` line. The canned
`[llm.name_rescue]` reads `n1` (the best-ranked bare row) as `web-dl` and `h264`; every field and id it leaves out
reads as null. With `--no-llm`, or when something
meets the bar, the step is silent; with `--llm off` it prints `step r skipped: LLM offline` and the climb goes on.

    export USENAUT_TMDB_API_KEY=tryit
    ./target/debug/usenaut get "transformers revenge of the fallen in 4k" </dev/null 2>&1 | grep '^step r'
    # → step r rescue: read 4 names, <k> changed rank, none meets 2160p
    ./target/debug/usenaut get --no-llm "transformers revenge of the fallen in 4k" </dev/null 2>&1 | grep -c '^step r'
    # → 0

### Inkling pick consent

Run `nix develop --command bash tryit/check-inkling-consent.sh` from the repo root.
The check starts its own fixture server on port 8765. Pass a different port when that port
is in use. It tests both season and episode picks, including keys sent during search and
Ctrl-C. It prints the scratch directory with terminal captures and the fixture downloads.

### Bulk TV confirmation

Use a fresh fixture root with the server at scale 1000. Seed the history with
`usenaut --pick 1 --no-llm "rick and morty s09"`. Open the series and press
`D`, then Enter for the 720p floor. At the confirmation one episode remains
in season 8. Escape goes back to the floor. Press Y on the confirmation to save it. A repeat run reports that there is nothing new to get.
