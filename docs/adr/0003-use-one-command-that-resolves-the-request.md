---
adr-id: ADR-0003
status: proposed
date: 2026-12-15
components: [usenaut-cli, usenaut-core/request, usenaut-core/get]
tags: [cli, request, tv]
decision-makers: [Ryan Balch]
related-adrs: [ADR-0001]
supersedes: []
superseded-by: []
---

# ADR-0003: Use one command that resolves the request

## Summary (Y-Statement)

In the context of a CLI with separate `search` and `get` commands that read the same
request differently, facing a user who could not tell which to run and got different
answers from each (2026-12-15), we decided to make `usenaut "<text>"` the one way in,
with core resolving the request (film, show, season or episode) once, the full-screen
view by default, `--list` to print, and `search`/`get` kept as aliases, and against
keeping two verbs over one shared pipeline or keeping the commands as they are, to
achieve one reading of every request, accepting a CLI change and aliases kept for the
old verbs.

## Context and Problem Statement

`usenaut search "rick and morty s01"` ranked single files; `usenaut get "rick and morty
s01"` built season plans from TVmaze. A bare `rick and morty` went down the film path in
both and resolved to TMDB's unreleased "Untitled Rick and Morty Film". The human asked
why the two commands exist and whether they could be one.

## Decision Drivers

* The same request must mean the same thing wherever it is typed (AGENTS.md: nothing
  interesting may live only in one adapter).
* `get` never downloads without a pick (AGENTS.md *Never*), so looking and getting can
  share a screen: `q` is "just looking".
* The TUI is the default and the plain path stays
  (`P-1213-the-tui-is-the-default-and-plain-stays`).
* Scripts and the MCP server need a non-interactive form.

## Considered Options

1. **One front door**: `usenaut "<text>"`, `--list` prints, `search` and `get` are
   aliases.
2. **Keep `get`, make `search` its printed form** (`get --list` under another name).
3. **Keep both, share the internals**: no CLI change; `search` gains season plans and
   TV detection.

## Decision Outcome

Chosen option: **"One front door"**, chosen by the human while planning
`one-front-door`. It removes the choice that confused them, and the aliases keep old
habits and the documented examples working.

### Consequences

* Good, because a request is resolved once, in core, and every adapter shows that one
  result.
* Good, because "just looking" and "getting" are the same screen, and the confirmation
  rules are unchanged.
* Bad, because the CLI surface changes, and two alias verbs stay to be documented and
  tested.
* Neutral, because `--list` replaces `search`'s printed output and keeps its flags.

### Confirmation

`docs/specs/one-front-door.md`'s first task: `usenaut search`, `usenaut get` and
`usenaut "<text>"` give the same resolution of the same request.

## Pros and Cons of the Options

### Keep `get`, `search` is its printed form

* Good, because the change is small and the two verbs read naturally.
* Bad, because the human still picks a verb for no gain.

### Keep both, share the internals

* Good, because nothing the human types changes.
* Bad, because the confusion that started this stays.

## More Information

* Plan: `docs/specs/one-front-door.md`.
