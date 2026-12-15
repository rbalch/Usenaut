# tui-look: a TUI that shows its reasons

Status: planned 2026-12-14. It follows `docs/specs/tui-and-prefs.md`. That spec built a
working TUI and said nothing about how it should look, so it shipped looking like the plain
prompt moved into a full screen.

## Goal

`usenaut get` on a terminal shows four screens, each laid out like the approved sketches
in `docs/specs/tui-look/`: the shortlist, the dig, the season plan and the download.

The point is diagnosis. Every score is drawn as coloured parts, the reasons for the selected
release are always on screen, and the dropped rows are counted by reason. A glance shows when
a pick is wrong, or when a release outside the user's preferences is worth taking anyway
(`P-1214-the-tui-shows-its-reasons-so-the-human-can-overrule`, pending).

What Usenaut does is unchanged. This plan changes how it looks. It also cuts the README
to a tl;dr a person will read, and moves the detail agents need to `docs/reference.md`
(`P-1214-the-readme-is-a-short-tl-dr-and-detail-lives-in-agent-docs`, pending).

## The look

The sketches are real ratatui renders at 140×38 with fixture-shaped data. They show the
layout, not finished code. `cat docs/specs/tui-look/<screen>.ansi` in a terminal shows them in
colour; the `.txt` beside each is the same screen as plain text. `sketch.rs.txt` is the
throwaway program that drew them.

| Screen | Sketch | Shown when |
|---|---|---|
| Shortlist | `shortlist` | a `get` with a choice to make |
| Dig | `dig` | `t` from the shortlist |
| Season | `season` | a TV season `get` |
| Dock | `dock` | while a download runs |

These hold on every screen:

- **Colours are the terminal's own.** Only the named ANSI colours are used, never RGB or
  256-colour indices, so the theme the user already has decides the shades
  (`P-1214-the-tui-uses-the-terminal-s-own-colours`, pending). Each colour means one thing:

  | Colour | Means |
  |---|---|
  | green | resolution, "meets", "matched", selected |
  | cyan | source |
  | blue | codec |
  | magenta | size |
  | yellow | audio, filled episodes, warnings, the preselected ★ |
  | red | a penalty, dropped, missing |
  | dark grey | labels, borders, anything secondary |

- **Chrome.**
  - Panels have rounded dark-grey borders and a dim title in capitals.
  - A header line says `◢ USENAUT`, the command, and the stats on the right.
  - A footer key bar shows each key in bold green and its action dim.
- **The selected row** has a black background across the full inner width of its panel,
  not only behind the text.
- **Untrusted text** (release names, LLM text) is still cleaned of control and format
  characters before drawing, as it is today.

### Shortlist (layout "a")

- **At 120 columns or wider:**
  - On the left (58%), a `SHORTLIST` panel: a legend line, then one card per row.
  - On the right (42%), the `WHY` panel for the selected row, with the `DROPPED` panel
    (6 lines) under it.
- **Under 120 columns**, the same panels stack: the list, then WHY, then DROPPED.
- **A card is three lines**, with a blank line after it:
  1. The marker `▌` (selected row only), the number, `★` on the preselected row, the score,
     and the **score bar**.
     - Penalties are drawn as red `░` left of a `│` zero axis, in a 10-cell zone.
     - The positive parts are drawn as `█` in their component's colour, 4 points per cell,
       rounded, with at least one cell for a part that is not zero.
     - Right-aligned at the end of the line is the **file size**: a 12-cell `▬` bar,
       magenta in proportion to the largest file on the page and dark grey for the rest,
       then the size in bold magenta.
  2. The release name, bold when selected, cut with `…` to fit.
  3. The resolution (green when the row's grade meets the bar, else dim), then the codec,
     source and group, dim, joined by ` · `.
- **The WHY panel is always on.**
  - Its lines: each score part (points right-aligned, `−N` red, `0` dim, then a `■` in the
    component's colour, then the detail), and `=N total` in bold green.
  - Then the facts: how the row was found, its grade against the bar, the LLM's reason, and
    `⚠ suspicious: …` in yellow.
  - `x` or `w` swaps those lines for the core's full explanation, which can scroll.
- **The DROPPED panel** is titled `N DROPPED · top reasons`. It shows the four most common
  reasons as red `▆` bars scaled to the largest, each with its count. `d` swaps the WHY
  panel for the dropped rows, each with its reasons.

### Dig

The ladder is drawn as a descent: a rail with one node per rung (`1`, `2a`, `r`, `2b`, `3`).
A rung that ran is green and one that did not is dim. Beside the rail, each step is a card:
the text it searched, what it added and how many met the bar, or why it was skipped. The card
of the step that found the pick is green.

A `TELEMETRY` panel shows:
- queries fired;
- rows ranked;
- rows dropped;
- how many meet the bar;
- good 4K.

A `SURFACED` card shows the top row.

### Season

On the left, one card per plan: its summary, and a bar of how many episodes came from the
plan's own release (green) and how many were filled from the ranking (yellow). The selected
plan has a thick green border.

On the right is the selected plan's episode map, one tile per episode:
- green: from its own release;
- yellow: filled;
- red: missing;
- dark grey: already had.

Under the map are a legend and a summary line: matched, diverged and missing.

### Dock

The header line says the segments and the rate cap from `config.toml`. Under it:
- the release's name and facts;
- one overall gauge, plus a gauge per file in flight when there is more than one;
- four tiles: `FETCHED`, `RATE`, `ETA` and `FILES`;
- a `LANDING ZONE` panel with the folder the files go to.

## Approach

- **CLI adapter, nearly all of it.**
  - A new `tui/theme.rs` holds the palette by meaning, the panel and header helpers, and
    the key bar. Every screen draws with it.
  - The screens keep their view models (`ShortlistModel`, `SeasonModel`, `ProgressModel`).
    The models gain fields; the renderers are redrawn.
- **Core gains only read-only accessors**, which `docs/specs/tui-and-prefs.md` already
  allows:
  - the dropped rows and a count by reason (`Session`);
  - the folder a pick or a season plan lands in (`Usenaut`, which holds the templates and
    roots).

  Neither changes a ranking, a filter or a download.
- **Keys.** The sketches' keys and the shipped keys both work:

  | Action | Keys |
  |---|---|
  | move | `↑↓` and `j/k` |
  | explain | `w` and `x` |
  | refine | `/` and `r` |
  | quit | `q`, `Esc` |
  | dropped list | `d` (new) |

  The footer shows the sketches' keys.
- **Testing the look.**
  - `TestBackend` tests check cells: border glyphs, the colour of a bar's cells, the
    background of the selected card, which panel sits where at 140 and at 100 columns, and
    that no cell uses an RGB or indexed colour.
  - Every Try it saves a colour capture (`tmux capture-pane -e`) under `/tmp/usenaut-tryit/`
    for the human to `cat`, and compares it with the sketch.
  - This is how a look gets reviewed (`P-1214-a-ui-plan-is-agreed-on-real-terminal-renders`,
    pending).
- `--plain` and every non-terminal path are untouched.

## Out of scope

- **Behaviour the sketches show but Usenaut does not have.** Each needs its own plan:
  - per-segment lanes in the download (core reports per file);
  - `p` pause and a live `+ −` rate cap;
  - interactive "keep digging";
  - `e` to swap one episode of a plan;
  - retries counted on the download.
- A live dig screen while the search runs. The steps still print as lines during the search;
  the dig screen draws them afterwards, from `Session::steps()`.
- A TUI for `search`, `why`, `doctor` or `prefs`.
- Changing `--help` text or any flag.
- Mouse support, theming options and `NO_COLOR`.
- The MCP server (`docs/specs/tui-and-mcp.md`, still held).

## Decisions

- Layout "a" for the shortlist, with a full-row black highlight and a file-size column with a
  bar (asked, from the sketches).
- The terminal's ANSI colours rather than the HTML boards' fixed palette (asked: "spirit, not
  pixels"; `P-1214-the-tui-uses-the-terminal-s-own-colours`, pending).
- All four screens are in (asked).
- The look only: behaviour that needs new core events waits (asked).
- Both key sets work (asked).
- Below 120 columns the shortlist stacks (asked).
- The dropped histogram needs a read-only count in core (asked).
- Demo order: shortlist, dig, season, dock (asked).
- The README becomes a tl;dr of 200 lines or fewer. The status and roadmap sections are
  removed, and the language is tightened (asked).
- Flag lists live only in `--help`, and the other detail moves to `docs/reference.md` for
  agents (asked; `P-1214-the-readme-is-a-short-tl-dr-and-detail-lives-in-agent-docs`,
  pending).
- The look is settled on real terminal renders before tasks are written (asked). Try its
  save colour captures for the human to compare by eye
  (`P-1214-a-ui-plan-is-agreed-on-real-terminal-renders`, pending).
- Made alone:
  - Every reason of a dropped row counts in the histogram, so the bars can add up to more
    than the dropped total. The title's number is rows.
  - Components with no colour of their own (`hdr`, `proper`, `repack`) draw in the default
    foreground. Any negative part draws red.
  - Dig is the `t` view, not a live screen during the search: the steps are only typed
    data (`StepReport`) once the search has finished.
  - TL-01 moves the season and progress tests into their own files, so the season task shares
    no file with the shortlist chain.
  - The season screen shows no folder: the season model does not carry one, and adding it
    would make TL-04 edit `cmd/get.rs`.
  - The README is its own task (TL-06), because a rewrite of this size is too much to fold
    into the dock task's review.
  - The roadmap is not moved anywhere: the specs and `make tasks` already track open work.
  - The dock's cap is the limit that applies: `--limit-rate` over `bandwidth_limit`.
  - A RAR pick's landing zone is the final folder, not the `.partial` folder the volumes
    download to.
  - A season episode has one status, by precedence: already have, then from the release,
    then filled, then missing.
  - The dig model is a pure builder over core's public ladder types, so it can be tested
    without a live session.
  - The `x`/`w` explanation and the `d` dropped list share the WHY panel. Esc closes the
    top-most of them.
- Taken from preferences:
  - Each task adds something the human can run (`P-1209-slice-plans-through-real-cli-commands`).
  - Demos use titles the human knows: Dune: Part Two, Transformers: Revenge of the Fallen,
    Babylon 5 (`P-1209-demo-with-titles-the-human-knows`).
  - One epic, landed at spec end
    (`P-1210-land-an-epic-at-spec-end-the-human-tests-the-whole-stack`).

## Tasks

| Id | Title | Waits on | What you can try once it merges |
|---|---|---|---|
| TL-01 | The look and the shortlist | — | `get "dune part two"` shows cards with score and size bars, the WHY panel beside them, and the key bar. Below 120 columns it stacks |
| TL-02 | Dropped panel and list | TL-01 | the DROPPED panel counts reasons, the header says `N dropped`, and `d` lists the dropped rows |
| TL-03 | Dig screen | TL-02 | `get "transformers revenge of the fallen"`, then `t`, shows the rail, the step cards, telemetry and the surfaced row |
| TL-04 | Season screen | TL-01 | `get "babylon 5 s05"` shows plan cards with bars and the episode map |
| TL-05 | Dock screen | TL-03, TL-04 | the download shows tiles, gauges and the landing zone |
| TL-06 | A README a person will read | TL-05 | `wc -l README.md` is 200 or fewer, with no status or roadmap; `docs/reference.md` holds the detail, and AGENTS.md points to it |

- TL-01 comes first, because it builds `theme.rs`.
- TL-02 and TL-03 chain, because they share `shortlist.rs` and `cmd/get.rs`.
- TL-04 touches only `season.rs` and its own tests, so it runs beside TL-02 and TL-03.
- TL-05 shares `cmd/get.rs` and core's `get/mod.rs` with TL-02 and TL-03.
- TL-06 runs last, because the README describes every screen.

No task is plumbing-only.

## Open questions

- Which of the out-of-scope behaviours gets a plan next: lanes, pause and the rate cap, or
  live digging. Owner: the human, after this epic lands.
- Whether the MCP server comes before that. Owner: the human.

## Epic branch

`epic-tui-look`, cut from `develop` once this spec's PR merges.
