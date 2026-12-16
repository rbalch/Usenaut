# one-front-door: one command, and inkling digs when the rules come up short

Status: planned 2026-12-15. Task files are under `tasks/one-front-door/` (prefix `FD`). The
design choice is ADR-0003. `docs/specs/episode-inspector.md` comes next; its task files are
written once this plan has landed.

## Goal

`usenaut "<anything>"` is the way in. Usenaut works out whether the request is a film, a
show, a season or an episode, and searches. When the rules come up short (nothing meets
the bar, or the request is ambiguous), inkling, the local LLM, takes over. It picks the next
move from a menu Usenaut builds out of facts it has looked up: search this phrasing, look up
the show's other names, check another season, ask the human, or stop. It shows each move
and why, and keeps going until something is found, it has to ask, or it runs out of
moves. Then the full-screen view opens. `q` leaves having only looked, and a pick
downloads. `usenaut --list "<anything>"` prints the same result for pipes, scripts and the
MCP server. `search` and `get` stay as aliases, so one request is never read two ways.

A bare show name opens a series screen with one row per season. From there the human
opens a season's plan, or goes desperate and gets every episode available.

Whenever inkling is working, the screen says so with a moon (`◜◉`) and a short label of
what it was asked (`checking show vs movie`).

Seen live on 2026-12-15:
- A bare `rick and morty` was read as TMDB's unreleased "Untitled Rick and Morty Film".
- `search "rick and morty s01"` ranked files while `get` planned seasons.
- A TV request got none of the deeper search a film gets.
- Every hit for seasons 1 to 7 was a sample, and nothing said so in words.

## The look

Real ratatui renders at 140×38, with Rick and Morty data that is partly invented.
`cat docs/specs/one-front-door/<screen>.ansi` shows each in colour, and the `.txt` beside it
is plain text. `sketch.rs.txt` is the throwaway program; `sketch spins4` plays the
thinking animation live.

| Screen | Sketch | Shown when |
|---|---|---|
| Inkling digging | `agent` | the rules came up short and inkling is making moves |
| Inkling asks | `ask` | inkling chose to ask the human |
| Thinking | `thinking`, the TIGHTEST row | any inkling call is in flight |
| Series | `series` | the request is a whole show |
| Go desperate: floor | `desperate` | the desperate key, first step |
| Go desperate: confirm | `confirm` | after the floor is chosen |

What the sketches fix:

- **Thinking, full screen.** Two lines. On the first, the names of facts inkling has turned
  up pop above the places they sit. On the second, the moon `◜◝◞◟` turns around `◉`, then
  a sonar line `◖ )) · ◆ )) ◇` sends a ping each second, the rings fading from cyan to
  blue to dark grey. A fact lights `◆` yellow as a ring passes it, its name shows above,
  then it settles to `◇`. Then `inkling · <label> · <n> s`. The facts are real: the ones
  the current run has found, no more than four. The human chose this over the orbit, the
  wave and the stream, in four rounds of live sketches.
- **Thinking, one line.** `◜◉ inkling · <label> · <n> s`, the moon turning. Used in the
  header, and on stderr in place of today's `asking the LLM…` on the plain path.
- **Labels.** Every LLM call names its job in a few words: `checking show vs movie`,
  `picking the next search`, `ranking 6 close releases`, `reading odd release names`,
  `writing a question`.
- **Digging.** A `RULES · first pass` panel (the TVmaze or TMDB match, the search, rows
  kept against rows dropped by reason, and `nothing meets your bar: handing over to
  inkling`), then an `INKLING` panel. It has one line per move: number, the move in cyan,
  its argument, and its result, red when it found nothing and yellow when it found
  something partial. Under the line comes `why: <inkling's reason>`, dim. Then the
  thinking lines. The header reads `step <n> of at most <cap>`.
- **Asking.** A yellow `INKLING ASKS` panel over the dig, holding inkling's question and up
  to 5 numbered options. Each option is dimly marked with what backs it (`from step 5`,
  `TVmaze · 9 seasons`, `not tried yet`). The last option is always `Stop`. Keys `1-5`,
  `↑↓ enter`, `esc`.
- **Series.** The header says how the request was read (`read as TV: TVmaze has the
  show, TMDB's film is unreleased`). Then one row per season: season, episodes, found
  against aired, the best resolution, a ten-cell bar, and a note (`samples only`,
  `you have all 3`, the size and languages). Under the rows, what was searched. Keys
  `↑↓`, `enter` opens the season's plan, `D` goes desperate, `q`.
- **Desperate.** A floor picker with one row per resolution, each with how many *new*
  episodes it would add. 720p is preselected, and the human's bar is marked. The line
  under it states the hard limits that still hold. Then a confirm: `<n> episode(s)
  across <m> season(s) · <size> · <k> below your bar`, each season's line, the skipped
  ones, and `Run the same request again later: it gets only what is new.` Enter starts,
  Esc goes back.

## Approach

```
"<text>" ─▶ core::resolve ─▶ rules: parse markers; TVmaze show? TMDB film (released)?
             │  one kind fits ─────────────────────────────────▶ that path (film ladder,
             │                                                     season plan, episode)
             │  a show, no season ─────────────────────────────▶ series screen
             │  both or neither fit, or the path finds nothing that meets the bar
             ▼
           inkling's loop (at most `max_agent_steps`, default 8):
             context ─▶ inkling picks one move from the menu ─▶ Usenaut runs it ─▶ result
               ▲                                                                   │
               └──────────── the result joins the context ◀────────────────────────┘
             ends when a move finds something that meets the bar, inkling asks and the
             human answers, inkling stops, or the cap is reached
```

### What inkling may and may not do

Small models are poor at names and facts and good at choosing among options with
context. Inkling never types a title, a show name, a group or a query. It picks a move
by id from a menu Usenaut builds, and writes only its short reason and, when it asks,
its question (`P-1209-the-local-llm-never-supplies-facts`).

The menu holds only moves Usenaut can run and fill from facts it has:

| Move | Built from |
|---|---|
| `search <query>` | templates over the TVmaze/TMDB names: `<name> s<NN>`, `<name> season <N>`, `<name>.s<NN>e<NN>`, `<name>` alone, `<name> <year>`, each other name TVmaze lists, the film's TMDB alternatives |
| `other_names` | TVmaze's other names for the show (new lookup, `/shows/<id>/akas`) |
| `season <N>` | a season TVmaze lists that is not yet searched |
| `whole_show` | one search per season, as the series screen does |
| `rar_sets` | the existing RAR-set step, films only |
| `ask` | inkling writes the question; each option is a move or a result already in the context, plus `Stop` |
| `stop` | always offered |

A move already made is not offered again. Usenaut runs the move, never inkling.

### What inkling is told

When inkling decides, the prompt is thorough (asked). Context costs nothing that
matters here (the model takes 524288 tokens), while each call costs about 11 s, so the
loop makes few calls and gives each everything known:

- the request as typed, and how the rules read it;
- the TVmaze show (name, year, status, seasons, the episode list with air dates) and the
  TMDB films (title, year, released or not), whichever were looked up;
- every move made so far, with its result: rows found, rows kept, rows dropped counted by
  reason (`129 sample`, `3 wrong season`), the best row kept and whether it meets the bar;
- the human's bar, the hard limits, and the preference order (resolution, codec);
- what history says is already had for this title;
- the menu, each move with its id and what it would do;
- how many moves are left.

Release names in the context are untrusted text: they go in as quoted data, never as
instructions (AGENTS.md *Always*). The answer is JSON under a strict schema: `{move,
reason}`, or `{move: "ask", question, options: [move ids]}`. An answer naming a move that
is not on the menu is dropped and counts as a step.

### When inkling runs

Only when the rules come up short: the kind is ambiguous, or the path found nothing that
meets the bar. A request the rules satisfy pays nothing
(`P-1213-llm-extras-add-no-wait-to-a-normal-get`). With `--no-llm`, or when inkling is
unreachable, Usenaut says so and shows what the rules found (AGENTS.md: degrade to rules).

### Going desperate

- `D` on the series screen gets every episode available across every season. On a
  season's plan screen it does the same for that season (the key is added once
  `episode-inspector` reworks that screen; this plan adds it to today's).
- The floor prompt comes first, 720p preselected (asked). Above the floor, each episode
  takes its best-ranked file even when it is below the bar, and the screen marks those.
  The hard limits still hold: no samples, the wanted audio, blocked sources stay blocked.
- Then the confirm. Nothing starts without it
  (`P-1210-many-downloads-never-start-on-one-flag`), and there is no flag for it.
- History skips what is had (`P-1210-skip-what-history-already-has-and-say-so`). Checking
  again in months means running the same request again (asked).

### Where it lives

Resolution, the menu, the loop, the context and the desperate plan all live in core
(`usenaut-core::resolve`, `usenaut-core::agent`). They reach the human through a
`Questions` trait the adapter implements: the TUI's ask panel, the plain prompt's
numbered question, or, from MCP, a returned question. The CLI only draws.

## Out of scope

- NZBGeek as a move (asked: not chosen). RAR sets stay films only.
- A wanted list or a scheduled re-check (asked: run it again).
- Learning from the human's answers. Each run starts fresh (asked: ask, then act).
- Any NNTP or NZB download (ADR-0002).
- The season screen's inspector (`episode-inspector`).

## Decisions

- One front door: `usenaut "<text>"`, `--list` to print, `search`/`get` as aliases (asked;
  ADR-0003; `P-1215-one-command-reads-the-request-search-and-get-are-aliases`, pending).
- Inkling drives when the rules come up short, as a capped loop of moves (asked:
  "agent when it's not obvious"; `P-1215-inkling-picks-moves-from-facts-it-never-names-them`,
  pending).
- Inkling picks from a menu built from facts, and never names a title, show or query
  (the human: "not asking it for names … providing context and good prompts").
- Every decision prompt carries all the context there is (the human: "the prompt should
  be thorough and we should be adding context from wherever we can";
  `P-1215-an-llm-decision-gets-every-fact-we-have`, pending).
- Inkling writes its questions, and each option is backed by a move or a found result
  (asked).
- Movie or TV comes from TVmaze and TMDB facts first. Inkling settles only a tie, by asking
  if it must (asked).
- A bare show name opens the series screen (asked; sketch agreed).
- Each LLM call carries a label, and is shown by the moon-and-sonar animation in the TUI
  and the one-line moon elsewhere (asked, four sketch rounds;
  `P-1215-the-llm-says-what-it-is-doing-while-it-thinks`, pending).
- Inkling orders season plans the rules cannot separate, as `advised` already does for a
  film's or an episode's near-ties; only when the top plans are within
  `clear_winner_margin` (asked: "LLM sorts the leftovers";
  `P-1213-llm-extras-add-no-wait-to-a-normal-get`).
- Going desperate: `D`, a floor prompt with 720p preselected, a confirm, history skips
  (asked; `P-1215-going-desperate-asks-for-a-floor-then-takes-what-there-is`, pending).
- This plan comes before `episode-inspector` (asked).
- The look was agreed on real terminal renders
  (`P-1214-a-ui-plan-is-agreed-on-real-terminal-renders`).

## Tasks

| Id | Title | Depends on | Once merged, the human can |
|---|---|---|---|
| FD-01 | One front door, with `--list`, and `search` and `get` as aliases | — | run `usenaut "dune part two"` and get the TUI; `usenaut --list` prints what `search` printed |
| FD-02 | Inkling says what it is doing | — | see `inkling · <label>` on every LLM call on `--plain`, and the moon in the TUI's refine line |
| FD-03 | Movie or TV from facts | FD-01 | see `rick and morty` read as TV, with the reason on screen |
| FD-04 | The series screen | FD-03 | open `usenaut "rick and morty"` and see one row per season |
| FD-05 | Inkling picks moves from a menu built from facts | FD-02, FD-03, FD-04 | watch inkling dig for `rick and morty s01`, one move per line with its reason |
| FD-06 | Inkling asks | FD-05 | answer inkling's pick-list question, and see it act on the answer |
| FD-07 | Going desperate | FD-04, FD-06 | press `D`, pick a floor, confirm, and get every available episode |
| FD-08 | Inkling orders close season plans | FD-01, FD-02 | see `ranking <n> close plans` and the plan cards reordered with inkling's reason |

FD-01 and FD-02 can run at once. FD-08 can start once both merge, and runs beside FD-03 to
FD-07. FD-03 follows FD-01, FD-04 follows FD-03, and FD-05 needs FD-02 and FD-04. FD-06
follows FD-05, and FD-07 needs FD-04 and FD-06.

## Open questions

- How many season searches the series screen runs at once against Easynews: FD-04's
  builder measures it, starting from 3.
- Whether TMDB's search response carries a release date for unreleased films, or only an
  empty `release_date`: both read as unreleased, so FD-03 hand-makes the fixture and the
  human confirms with one live `usenaut "rick and morty"`.

## Epic branch

`epic-one-front-door`, cut from `develop` once this spec's PR merges.
