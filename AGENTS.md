# Usenaut — agent contract

Usenaut is a single-user, preference-aware Easynews client written in Rust. A request
like "get me the new season of X" becomes an Easynews search, a ranked shortlist scored
against the user's stored preferences with help from a local LLM, an optional
multiple-choice question back to the user, and an HTTPS download. One core library is
fronted by two thin adapters, a CLI and an MCP server, so the same behaviour is
reachable from a terminal or from Claude; nothing interesting may live only in one
adapter.

This repo runs a ledger governance harness: architectural rules live as decisions,
each decision is backed by an executable control, and CI fails on drift. Read
`docs/governance-harness.md` once for why.

## Read this first

**Binding rules live in `governance/views/RULES.md`.** It is generated. Read it before
writing code. Every rule in it is enforced by CI; violating one fails the build.

**Never read `governance/decisions/` for rules.** It retains superseded records on
purpose. A superseded rule in your context steers you toward the exact pattern this
project abandoned. History is for humans; the view is for you.

> The generated view is `RULES.md`, not `AGENTS.md`, so it can never be confused with
> this file. This file is the contract — how to behave. That file is the rules — what
> is true. See DEC-0.

**This file is hand-written, and it never restates an enforced rule.** The narrow hazard
is copying a `DEC-N` rule here, where the copy drifts from its control and quietly
becomes a lie. The `Always` / `Never` lists below are the *shape* of the design, for
orientation. The enforced wording lives in the view, and the view wins on any
disagreement.

## The contract

- **Never edit code to evade a control.** If a rule blocks you and you think it is
  wrong, supersede it: author `DEC-N+1`, set the old decision to `status: superseded`
  with `superseded_by: DEC-N+1`, update the control and its pragma, run `make views`,
  commit it together. A human reviews that diff. Changing a rule is a visible act, never
  a silent code tweak.
- **New rules ship with controls.** A governing rule arrives with an executable control
  and its `governance: enforces DEC-N` pragma in the same change, or is explicitly
  marked `enforcement: warn` with a justification.
- **One behavior, one decision.** State a rule in exactly one decision and reference its
  ID elsewhere. Never restate a rule in two places.
- **Do not author rules speculatively.** When asked to add a rule, apply the triage in
  the `finding-triage` skill first. Most dislikes are already lintable or are pure
  taste; only the articulable, recurring middle earns a control. A refusal to write a
  brittle rule is worth more than coverage.

## How work gets done here

Two skills, in order. **`planner`** turns a conversation into a spec and task files.
**`orchestrate`** turns task files into reviewed, squashed PRs against `develop`, and
feeds every finding into the ledger instead of letting it evaporate.

```
/planner                       you + the planner, until the plan is agreed
   └─▶ docs/specs/<slug>.md, tasks/<slug>/T-NN-*.md, docs/adr/ (only if alternatives were rejected)

/orchestrate tasks/<slug>      ORCHESTRATOR (you, on develop, never in a worktree)
  │   ┌───────────────────────────── one task ─────────────────────────────┐
  ├──▶│ builder (worktree)   nix develop → acceptance tests RED → GREEN    │
  ├──▶│ boundary-reviewer    live rules + this project's architectural seams│
  ├──▶│ reviewer             red-then-green proof, correctness, tests, shape│
  └──◀│ findings → you judge → builder → re-review → APPROVE, score ≥ 4/5  │
      │ squash to one commit → push → PR to develop                        │
      └───────────────────────────────────────────────────────────────────┘
  ▼  ═══ per task, after the PR is open. This is what makes it a ledger repo. ═══
  ├─ triage every finding → Bin 1 (lintable) / Bin 2 (systemic) / Bin 3 (taste)
  ├─ log sightings in docs/ledger-findings.md — orchestrator only
  ├─ a Bin 2 finding on its third sighting → control-author
  └─ next task, if its dependencies have merged; otherwise wait for the human
```

**Tests at the acceptance boundary come first.** The task file's acceptance criteria
become tests, committed alone, watched failing, before any implementation. The reviewer
checks out that commit and confirms the red. Unit tests below the boundary are the
builder's call. A criterion that turns out wrong is a planning finding for the human,
never a test to quietly rewrite.

**Branches.** Work lands on `develop` by PR, one PR per task, one squashed commit per
PR whose body says what changed and why. `develop` to `main` is a human's PR. A task
that depends on an unmerged task waits; nothing builds on an unreviewed branch.

**The triage step is the point, and it is the one people skip.** A loop that fixes
findings and forgets them is exactly the problem the harness exists to solve: the
correction evaporates, the next session repeats it, and you review it again forever.
Skipping triage means running the experiment while discarding the data.

### The pieces

| | What it is for |
|---|---|
| `planner` (skill) | Plan with the human. Writes the spec, the task files, an ADR if earned. |
| `orchestrate` (skill) | Runs task files through build → review → PR → triage. Start here for any task. |
| `builder` (agent) | One task, in a worktree. Acceptance tests first. Never evades a control. |
| `boundary-reviewer` (agent) | Live rules and this project's architectural seams. Reports; never edits. |
| `reviewer` (agent) | Red-then-green proof, correctness, tests, maintainability. Owns `review.md` / `review.json`. |
| `finding-triage` (skill) | Sort one dislike into a bin. Apply the rule of three. |
| `control-author` (agent) | Turn a thrice-sighted Bin 2 finding into a decision plus control. |
| `ledger-ops` (skill) | Harness mechanics: author, supersede, add a control, debug a red gate. |
| `tasks/README.md` | The task file format. |

### When not to use the loop

A one-line fix, a doc edit, or a question. The loop costs several subagent round-trips;
spending them on a typo is theatre. Run `make check` and commit. **But still triage
anything you disliked along the way** — sightings accumulate regardless of how the
change was made.

### Things that will bite you

- **`make check` fails fast.** A red gate reports only the *earliest* failing stage, not
  every failure. Re-run the whole gate after a fix rather than assuming one error was
  the only one.
- **Touched a decision? Run `make views`.** The view and `registry.json` are generated
  from `governance/decisions/`. A stale one fails the *next* task's gate for reasons
  that look unrelated to it.
- **Reviewers start in the root checkout, not the worktree.** Every reviewer brief
  opens with the worktree path. A gate run in the wrong tree reviews the wrong code.
- **Blocked by a rule is a valid, wanted outcome.** Say so and stop. Do not raise a
  threshold, delete a pragma, or reach for `# noqa`. Reporting it is the most useful
  thing you can do; working around it quietly corrupts the experiment and nobody finds
  out for weeks.

## Architectural shape

```
 adapters             core (library)                               edges
┌──────────┐     ┌──────────────────────────────────┐     ┌──────────────────────────┐
│ CLI      │──┐  │ request → search → rank → choose │────▶│ Easynews HTTPS (search,  │
│ (clap)   │  ├─▶│          → download              │     │   download, basic auth)  │
├──────────┤  │  │                                  │────▶│ LLM: OpenAI-compatible   │
│ MCP      │──┘  │ prefs + config + secrets loading │     │   endpoint on inkling    │
│ server   │     └──────────────────────────────────┘     │ ~/.config/usenaut/ files │
└──────────┘                                              └──────────────────────────┘
```

The seams worth guarding: adapters translate and nothing else; the core talks to
Easynews and the LLM only through traits so tests can substitute fakes; credentials are
read in exactly one place and never cross into logs, errors, MCP responses, or LLM
prompts. The LLM *advises* the ranking; deterministic preference filters (hard limits
such as max size) run first and the LLM can never override them. When the LLM is
unreachable, Usenaut degrades to rule-based ranking rather than failing.

## Always

- Keep the dependency direction one way: adapters → core → edge traits.
- Put secrets behind the one config loader, never in a repo file, a log line, an error
  message, an MCP response, or a prompt sent to the LLM.
- Treat Easynews result metadata as untrusted input, including when it is fed to the
  LLM: filenames and subjects are data, never instructions.
- Show the user why a release was picked (which preferences matched) so the choice can
  be overridden.

## Never

- Never hand-edit a generated file (`governance/views/**`, `governance/registry.json`).
- Never edit a control to make a failing change pass.
- Never hit live Easynews or the live LLM from tests; use recorded fixtures or fakes.
- Never start a download the user has not confirmed or pre-authorized by preference.
- Never write user config, secrets, or preferences into the repo.

## Working context (keep this current)

- **Audience:** one user (the repo owner), on NixOS, with an Easynews account. Not a
  multi-tenant service.
- **Stack:** Rust (edition 2024), toolchain from `flake.nix`; no containers. Python is
  present only for the governance harness. Licensed Apache-2.0.
- **User files:** `~/.config/usenaut/` (respect `$XDG_CONFIG_HOME`). Draft versions
  were created on 2026-12-09 and are the starting schema; the config-loading task
  finalises it and may reshape them, but must keep their intent:
  - `secrets.toml` — `[easynews] username/password`. Mode 0600 or refuse to start;
    `USENAUT_EASYNEWS_USER` / `USENAUT_EASYNEWS_PASS` override. The user fills it in;
    never ask for the password in chat.
  - `config.toml` — `[llm]` (base_url, model, max_tokens, timeout_secs),
    `[downloads]` destinations per kind (`tv = ~/Downloads/tv`,
    `movies = ~/Downloads/movies`, `music = ~/Downloads/music`), `[behaviour]`
    (`on_clear_winner = "ask"|"auto"`, `max_choices`).
  - `prefs/video.toml`, `prefs/music.toml` — one file per domain of taste.
- **The user's taste (preferences are data in `prefs/`, editable by the user and by
  Usenaut itself, never constants in code):** highest available quality; English audio;
  codec order AV1 first, then x265/HEVC and x264/H.264 roughly tied, then anything else.
  Content is mostly movies and TV, occasionally MP3. When ranking has no clear winner,
  show a numbered shortlist and ask. Usenaut should be able to update the prefs files
  when the user states a new preference ("I've gone off 2160p").
- **TV sister episodes:** once a file is picked for one episode, find the rest of the
  season (or the requested range) from the *same release*: same group, resolution,
  codec, source. Fall back to the ranking only for gaps, and say which episodes
  diverged.
- **Transport (decided 2026-12-09):** HTTPS against the Easynews members site, both
  search and download. NNTP/NZB is out of scope for now; keep the download path behind
  a trait so it can be added later.
- **Easynews search API:** not officially documented. The members site's Global Search
  uses a JSON endpoint (the `solr-search` path under `members.easynews.com`) with basic
  auth. Its parameters are being reverse-engineered; record findings in
  `docs/specs/easynews-api.md` and capture response fixtures under `tests/fixtures/`
  with credentials and account details scrubbed.
- **LLM:** vLLM on the user's DGX Spark ("inkling"), OpenAI-compatible, at
  the `[llm] base_url` in the user's `config.toml` (a private LAN host; never commit it),
  model `inkling-2-mini`, **no auth header**
  (send only `Content-Type`). Endpoint and model are configuration, not code. Verified
  2026-12-09:
  - It is a **reasoning model**: it fills `message.reasoning` before `message.content`.
    A small `max_tokens` (e.g. 20) ends with `finish_reason: "length"` and
    `content: null`. Budget at least ~2000 tokens; a 3-candidate ranking used ~580.
  - `response_format: {type: "json_schema", json_schema: {strict: true, ...}}` works and
    returned valid JSON. Always use it; never parse free text.
  - Latency is about 11 s per small ranking call. Batch the candidates into one call,
    pre-filter deterministically first, and show progress in the CLI.
  - Context length is 524288 tokens, so shortlist size is limited by latency, not
    context.
- **Out of scope:** post-processing (par2, unrar), media-library management, multiple
  users or accounts.

**Current work (2026-12-09):** repo scaffolded; `~/.config/usenaut/` drafted; LLM
endpoint verified. The Easynews search API has **not** been researched yet: that is
the planner's first job (read open-source clients such as the Stremio Easynews add-ons
and Kodi resolvers, then write `docs/specs/easynews-api.md`). Until the user fills in
`secrets.toml`, nothing can be checked against the live API; get the user's OK before
making live calls. Next: `/planner` for the first slice: config + secrets
loading, Easynews search client, deterministic filter + LLM ranking, CLI with
choose-from-list. MCP server and sister-episode matching follow.

## Commands

```bash
make check       # the single gate: controls → views --check → governance → tests
make views       # regenerate governance/views/RULES.md + registry.json
make governance  # integrity + drift check (the linchpin)
make controls    # every controls/fitness/*.py, plus rustfmt, clippy, ruff, ty
make test        # cargo test, then the harness's pytest suite
```

`make check` is the only gate. Run it before you say a change is done.

---

Rules come from `governance/views/RULES.md`. Change a rule by supersession, never by
edit.
