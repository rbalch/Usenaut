# tui-and-mcp: RAR sets, the TUI, prefs learning and the MCP server

Status: outline. Its task files are written when `epic-get` lands, against the choice
model, download and history code that exist by then (decided in planning, 2026-12-09).

## Goal

The rest of the original first slice, on top of `docs/specs/get.md`:

- Releases that exist only as store-mode RAR sets download, unpack in pure Rust and land
  like single files.
- A ratatui TUI replaces the numbered prompt: shortlist table, detail pane with the score
  breakdown, season-plan view, refine and explain keys, progress bars.
- Prefs editing in natural language (`usenaut prefs "I've gone off 2160p"` shows a TOML
  diff and writes it only on confirm), and override learning (`usenaut prefs suggest`
  after three similar overrides).
- The LLM rescues names the parser cannot classify and flags suspicious releases, both
  advisory only.
- `usenaut mcp`: a stdio MCP server through which Claude searches, explains, refines and
  confirms downloads, with a background job queue and a status tool.

## Approach

Carried from `docs/specs/first-slice.md` (*Decisions*: Archives, UI, Extras, LLM jobs) and
its archived task briefs T-07, T-09 (items 4 and 5), T-12, T-13 and T-14, re-cut so each
task is something to run. Expected order: RAR first (it unblocks Severance S02), then the
TUI, then prefs editing and learning, then the LLM extras, then MCP, which needs a job
queue in core.

## Out of scope

Unchanged from `first-slice`: par2, compressed or encrypted RARs, NNTP or NZB, library
management, music, multiple users.

## Decisions

- RAR test fixtures need the `rar` tool, which is unfree in nixpkgs, or hand-written
  archives from the format notes. To decide when the tasks are written.

## Tasks

Not yet written.

## Open questions

- Whether `follow` (watch list plus timer) joins this epic or a later one. Owner: the human.

## Epic branch

`epic-tui-and-mcp`, cut from `develop` once this spec merges and `epic-get` has landed.
