# tui-and-prefs: the TUI, prefs editing and learning, and the LLM extras

Status: planned 2026-12-13. Split out of `docs/specs/tui-and-mcp.md`, which keeps the MCP
server and stays an outline until this epic has landed.

## Goal

`usenaut get` on a terminal opens a full-screen view. It shows the shortlist with #1
preselected, a detail pane with the score breakdown, refine and explain keys, the season
plan for TV, and per-file progress bars. `--plain` and anything that is not a terminal keep
today's numbered prompt.

`usenaut prefs` shows and edits the user's settings, by key or in plain English ("I've gone
off 2160p"). It always shows a diff and asks before it writes. It suggests a change once
three of the user's overrides agree, and says so in one line after a `get`.

The local LLM does two new advisory jobs:
- **Spam flag.** It flags suspicious releases within the call it already makes on near-ties.
- **Name rescue.** It reads release names the parser could not classify, and only when
  nothing meets the bar.

## Approach

Three lanes in one epic, each a chain of tasks:

```
TUI lane      TP-01 shortlist ─▶ TP-04 detail ─▶ TP-07 refine ─▶ TP-08 season ─▶ TP-10 progress
                                  ▲                                                     │
LLM lane      TP-02 spam flag ────┴──▶ TP-05 name rescue                                 │
                                                                                         ▼
Prefs lane    TP-03 show/set ─▶ TP-06 plain English ─▶ TP-09 learning ─────────────▶ TP-11 README
```

- **TUI (CLI adapter only).**
  - Core already has the choice model with no I/O in it: `get::Session`, `choice::Action`
    and `State`, `SeasonSession`, and `ProgressEvent`. The TUI renders that model and sends
    `Action`s. It decides nothing.
  - Ratatui 0.30 (already a CLI dependency, with its crossterm backend) draws it.
  - Tests drive it with ratatui's `TestBackend` and scripted key events, with no real
    terminal.
  - Only `src/main.rs` may hand the CLI a real screen, and it does so only when stdin and
    stdout are both terminals and `--plain` is not given. That keeps every in-process test
    on the plain path unless it asks for the TUI.
  - If the TUI needs something core does not expose, the builder adds a read-only accessor
    to core and reports it. The adapter never computes it.
- **Prefs (core `prefs_edit` and `learn`, plus a `prefs` command).**
  - An edit is a list of typed operations: set a key, remove a list item, insert a list
    item, move a list item.
  - The operations are applied with `toml_edit`, so the user's comments and layout survive.
    The result is checked by parsing it with the loader that will read it.
  - Usenaut shows a unified diff, asks y/N, then writes atomically with a `.bak` beside the
    file.
  - Writable: `prefs/video.toml`, `prefs/music.toml`, and `config.toml` `[behaviour]` only
    (`P-1213-usenaut-edits-taste-and-behaviour-never-plumbing`).
  - The LLM turns plain English into operations through a strict schema and never returns
    TOML. Learning turns three agreeing overrides from history into the same operations,
    with no LLM involved.
- **LLM extras (core ranking).**
  - **Spam flag.** The near-tie advice schema gains `suspicious: string|null` per id.
    - A flagged row gets a penalty, `[weights] suspicious` in the prefs, and moves below the
      unflagged near-ties. It is never dropped and never moved above anything.
  - **Name rescue.** It is a new ladder step between Variants (2a) and Phrases (2b).
    - It runs when nothing found so far meets the bar and some of the candidates have names
      the parser could not classify (`ParsedName.bare`).
    - One batched call reads those names. It fills only fields that are empty, it never
      changes whether a row passes the filters, and a rescued resolution must agree with
      the width Easynews reports when there is one.
    - The rows are then ranked again, and the step reports what it read.
  - Both follow `P-1213-llm-extras-add-no-wait-to-a-normal-get`,
    `P-1209-the-local-llm-never-supplies-facts` and ADR-0001: the LLM advises, never
    decides.

## Out of scope

- The MCP server and its job queue: `docs/specs/tui-and-mcp.md`, held until this epic is
  settled.
- `follow` (a watch list on a timer), which needs that job queue too.
- G-14 (learning when to download without asking): parked on `tasks/get/`.
- A TUI for `search`, `why`, `doctor` or `indexer`: those stay plain text.
- Unchanged from the earlier plans: par2, compressed or encrypted RARs, library
  management, music downloads, more than one user.

## Decisions

- The TUI is the default on a terminal, and `--plain` keeps the prompt (asked;
  `P-1213-the-tui-is-the-default-and-plain-stays`, pending).
- G-14 stays parked; it is not part of this plan (asked).
- The spam flag rides the near-tie call, and name rescue runs only when nothing meets the
  bar (asked; `P-1213-llm-extras-add-no-wait-to-a-normal-get`, pending).
- One epic with three parallel lanes, landed at spec end (asked;
  `P-1210-land-an-epic-at-spec-end-the-human-tests-the-whole-stack`).
- `prefs` writes `prefs/*.toml` and `config.toml` `[behaviour]` only (asked;
  `P-1213-usenaut-edits-taste-and-behaviour-never-plumbing`, pending).
- A learned suggestion is a one-line nudge after `get` plus `prefs suggest`, never applied
  inline (asked; `P-1213-learned-suggestions-nudge-never-apply`, pending).
- Demo order: the TUI shortlist for `dune part two` first (asked).
- Made alone:
  - Name rescue sits between 2a and 2b, because it searches nothing new.
  - `prefs set` comes before plain English, so editing works without the LLM and the LLM
    task reuses its write path.
  - The nudge travels through core's existing note sink, so the prefs lane does not edit
    `cmd/get.rs`.
  - `tmux` joins the devShell, so a TUI Try it can be run and captured by an agent.
  - The diff uses the `similar` crate (3.3).
- Taken from preferences:
  - Each task adds a real command or flag, and the CLI's shared files order TP-01 before
    TP-03 (`P-1209-slice-plans-through-real-cli-commands`).
  - The LLM provides no facts (`P-1209-the-local-llm-never-supplies-facts`).
  - Every write shows a diff and asks first
    (`P-1209-autonomy-is-earned-in-rounds-the-human-approves`).
  - Demos use titles the human knows (`P-1209-demo-with-titles-the-human-knows`).

## Tasks

| Id | Title | Waits on | What you can try once it merges |
|---|---|---|---|
| TP-01 | TUI shortlist | — | `get "dune part two"` on a terminal opens a table with #1 highlighted. j/k move, Enter or 1–9 picks, q quits. `--plain` keeps the prompt |
| TP-02 | Spam flag | — | `search "dune part two"` marks a flagged near-tie `⚠ suspicious: <reason>` and ranks it below the others. `why` shows the penalty |
| TP-03 | `prefs show` and `prefs set` | — (after TP-01, shared `lib.rs`) | `prefs set quality.resolutions '["1080p","720p"]'` shows a diff, asks, then writes with a `.bak` and keeps your comments |
| TP-04 | Detail pane and explain | TP-01, TP-02 | `x` opens the breakdown, the grade, the step lines, the LLM reason and the ⚠ flag. `m` shows more rows |
| TP-05 | Name rescue | TP-02 | `get "transformers revenge of the fallen in 4k"` adds a `step r` line saying how many names the LLM read |
| TP-06 | Prefs in plain English | TP-02, TP-03 | `prefs "I've gone off 2160p"` shows the diff for removing 2160p and writes it on your yes |
| TP-07 | Refine and the redownload dialog | TP-04 | `r` then `no 4k` narrows the table in place. Asking again for something already downloaded opens a y/N dialog |
| TP-08 | Season-plan view | TP-07 | `get "babylon 5 s05"` shows the plan, the source of each episode, and which episodes diverged |
| TP-09 | Learning from overrides | TP-06 | `prefs suggest` shows a change backed by three overrides, with their dates and titles. A `get` that completes a pattern ends with a one-line nudge |
| TP-10 | Progress view | TP-08 | the download shows a bar per file, with rate and ETA. Ctrl-C keeps the `.part` and says how to resume |
| TP-11 | README | TP-05, TP-09, TP-10 | the README's usage matches what shipped |

On day one TP-01 and TP-02 run side by side. TP-03 starts when TP-01 merges, because both
touch the CLI's `lib.rs`. After that the lanes stack independently and meet only at TP-04
(the flag) and TP-11.

No task is plumbing-only.

## Open questions

- Whether `follow` joins the MCP epic or comes later. Owner: the human, when MCP is
  planned.
- What G-14 becomes. Owner: the human.

## Epic branch

`epic-tui-and-prefs`, cut from `develop` once this spec's PR merges.
