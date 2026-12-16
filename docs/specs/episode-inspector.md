# episode-inspector: move through a season's episodes and see each one

Status: planned 2026-12-15, spec only. It follows `docs/specs/tui-look.md`, whose season
screen drew a grid of episode tiles that cannot be selected and say little. It comes after
`docs/specs/one-front-door.md` (asked), and its task files (prefix `EI`) are written once
that plan has landed, so they build on the season screen as it then stands
(`P-1209-split-plans-past-ten-tasks-into-epics`).

## Goal

On the season-plan screen of `usenaut get "<show> sNN"`, the human moves a highlight
through the episode grid with the keys or the mouse. A panel under the grid always shows
the highlighted episode: its TVmaze title and air date, whether it comes from the plan's
release, was filled from the ranking, is missing or is already had, and why. It also shows
the file's name, dimensions, codec, source, group, size, audio, whether it meets the bar,
and where it will be saved. The header names the show and season. Each tile shows the
episode's size and a word for its status. When every episode found is one the human
already has, the screen says there is nothing new to get rather than offering a plan that
downloads nothing.

Seen live on 2026-12-15 with `get "rick and morty s09"`: the header read only
`season plan`, every tile read `have` or `missing`, and all four plans offered `enter get
it` for three episodes history already had. The file behind a tile was readable only by
pressing `w`, which shows the whole plan as text.

## The look

The sketches are real ratatui renders at 140×38 with Rick and Morty S09 episode titles
from TVmaze and invented plan data. `cat docs/specs/episode-inspector/<screen>.ansi` in a
terminal shows them in colour; the `.txt` beside each is plain text. `sketch.rs.txt` is
the throwaway program that drew them. The human chose layout A (the inspector under the
grid) over a right-hand column, whose narrower tiles cut their text at 140 columns.

| Screen | Sketch | Shown when |
|---|---|---|
| Plan with inspector | `plan` | a season has at least one plan with an episode to get |
| Nothing new | `nothing-new` | every episode some release can supply is already had |

What the sketches fix, and what they leave to the tasks:

- **Header.** ` ◢ USENAUT "<typed text>" · season plan` on the left; on the right
  `<Show> (<year>) · s<NN> · <n> episodes via TVmaze`. No year when TVmaze has none.
- **Focus.** `Tab` moves focus between the plan cards and the episode grid. The focused
  side draws its selection in green (the thick plan card or the thick tile); the other
  side's selection stays drawn, dimmer. The map title says `(tab: plans ⇄ episodes)`.
- **Tiles.** Line 1 `E<NN>` bold in the status colour, then the size dim (`0.9 GiB`) when
  there is a file. Line 2 one status word: `<group> <res>` for the plan's release
  (`flux 1080p`), `filled <res>`, `missing`, `have`. The highlighted tile has a thick
  border and its `E<NN>` on a filled background in the status colour.
- **Inspector.** A panel titled `E<NN> · <TVmaze episode title>` in the status colour,
  under the legend, one field per line, the label dim in 7 columns: `aired`, `status`,
  `file`, `video`, `size`, `audio`, `bar`, `saves`. Field rules are in EI-02 and EI-04.
- **Summary.** Gains `<n> to get · <size>` at the end, the count and size of what a pick
  would fetch.
- **Nothing new.** A `NOTHING NEW TO GET` panel in yellow at the top in place of the plan
  cards. It counts and names the episodes already had and those not found, and says that
  moving through the episodes shows what was found and that `--redownload` fetches them
  again. The grid and inspector work as above. `Enter` and digits do nothing.
- **Colours** stay the terminal's own named colours
  (`P-1214-the-tui-uses-the-terminal-s-own-colours`): release green, filled yellow, missing
  red, have blue in the sketch. The shipped screen draws `have` dark grey; the sketch's
  blue is taken, so `have` reads apart from the dim text around it.

## Approach

```
core (usenaut-core::get)                         cli (tui/season.rs, cmd/get.rs)
SeasonSession                                    SeasonModel::from_season
 ├─ show: name, year, season, episode count  ──▶  header
 ├─ episodes: TVmaze title, airdate, runtime ──▶  inspector title + aired
 ├─ plans[i].episodes[j].candidate (row)     ──▶  tile size + word, inspector file/video/size/audio/bar
 ├─ plans[i].saves(e): the episode's path    ──▶  inspector saves
 ├─ had: episode → PreviousDownload          ──▶  inspector for a `have` tile
 ├─ not_found: episode → dropped by reason   ──▶  inspector for a `missing` tile
 └─ nothing_new()                            ──▶  the nothing-new panel; Enter/digits ignored
```

Everything the inspector shows is a fact the core already holds or reads during planning
(the TVmaze list, history, the rows each search dropped). It is carried on
`SeasonSession` so that the CLI only lays it out, and so the MCP server can use the same
facts later (AGENTS.md: adapters translate and nothing else). The plain prompt
(`--plain`, pipes) gains the header line and the nothing-new message as text; the
inspector is the full-screen view's alone (`P-1213-the-tui-is-the-default-and-plain-stays`).

Mouse capture (crossterm `EnableMouseCapture`) is on only while the season-plan screen
shows and is released before the download view or any exit, so terminal text selection
works everywhere else as today.

## Out of scope

- The download (dock) screen's grid. The human chose the plan screen only.
- Anything about how a season is searched or ranked: no new searches, no TV ladder. That is
  `one-front-door`.
- The shortlist screen's rows. A single episode request keeps the shortlist as it is.
- The MCP server. The facts land in core; exposing them is a later plan's.

## Decisions

- Inspector layout A, under the grid, as sketched; the right-hand column was rejected
  (asked, from the sketches).
- Plan screen only, not the download screen (asked).
- Keys and mouse click (asked). Mouse capture only while the season screen shows (planner's
  choice: keeps text selection elsewhere).
- The nothing-new screen as sketched, rather than printing a line and exiting (asked).
  Follows `P-1210-skip-what-history-already-has-and-say-so`.
- The facts are carried by the core's `SeasonSession`, not looked up by the CLI (AGENTS.md
  seams).
- The look was agreed on real terminal renders
  (`P-1214-a-ui-plan-is-agreed-on-real-terminal-renders`).
- A grid of items is navigable with a panel for the highlighted one
  (`P-1215-a-grid-of-items-shows-the-highlighted-one-in-a-panel`, pending).
- This epic goes second, after `one-front-door` (asked). `one-front-door`'s FD-07 adds the
  desperate key `D` to today's season screen; this plan keeps it.

## Tasks

Written after `one-front-door` lands. The expected cut:

| Id | Title | Depends on | Once merged, the human can |
|---|---|---|---|
| EI-01 | The header names the show; tiles show size and status | — | see `Babylon 5 (1993) · s05 · 22 episodes via TVmaze` and tiles like `E03  0.4 GiB / grpn 720p` |
| EI-02 | The episode cursor and the inspector | EI-01 | `Tab` into the grid, move with arrows or `hjkl`, read the panel |
| EI-03 | Mouse click selects a tile or a plan | EI-02 | click a tile and the panel follows; click a plan card |
| EI-04 | `have` and `missing` explained | EI-02 | see when and from which release a had episode came, and the dropped rows of a missing one by reason |
| EI-05 | Nothing new to get, and the `to get` total | EI-04 | `get` a season already fetched and see the nothing-new panel |

EI-03 and EI-04 touch different files and can run at the same time once EI-02 merges.

## Open questions

- Whether `have` should be blue as sketched or stay dark grey as shipped is settled in
  EI-01 by the capture the human compares; the spec takes blue.
- Whether the facts should reach the MCP server is for the plan that next touches it.

## Epic branch

`epic-episode-inspector`, cut from `develop` once `one-front-door` has landed and this plan's
task files are agreed.
