# Usenaut — agent contract

Usenaut is a single-user, preference-aware Easynews client written in Rust. A request
like "get me the new season of X" becomes an Easynews search, a ranked shortlist scored
against the user's stored preferences with help from a local LLM, an optional
multiple-choice question back to the user, and an HTTPS download. One core library is
fronted by two thin adapters, a CLI and an MCP server, so the same behaviour is
reachable from a terminal or from Claude; nothing interesting may live only in one
adapter.

## Work with Seshat

Use the project’s Seshat skill for features and PR feedback. Codex reads
`.agents/skills/seshat/SKILL.md` and [docs/codex.md](docs/codex.md). Claude Code
reads `.claude/skills/seshat/SKILL.md`. Both use the CLI in the Nix dev shell.
In a new clone, fetch `origin/develop` and run
`git config --local seshat.base refs/remotes/origin/develop`. The remote default
is the release branch. Check the configured base before starting work.

1. Read `seshat progress --json`, `seshat tasks --json` and `seshat next --json`.
   Keep the main checkout in place. Use linked worktrees and respect existing
   owners. Run commands from the root of the worktree you intend to change.
2. Agree on the outcome with the user. Put the spec, runnable examples and
   starting results together in `features/NAME/`. Review the spec PR against
   `develop` with the user before implementation. Keep the approved baseline
   intact. Earlier plans in `docs/specs/` provide context.
3. Track briefs, ownership and progress through Seshat. Include the interface,
   observable checks and a **Try it** with expected output in the brief.
   For Rust behavior, commit acceptance tests and stubs first. Watch each
   test fail on its own and run `make red-proof SHA=<test-commit>`. Explain
   any compile-only failure. Run Try it before and after the change.
4. Get independent code and boundary reviews at the same commit. Check the
   architecture below, the actual Try it output, security and test evidence.
   Record the review and integrate approved tasks on the local epic. Run the
   feature comparison and `make check`. Update [docs/reference.md](docs/reference.md)
   with any change to ranking, search, config or the LLM’s limits.
5. Before the implementation PR, run `make mutants BASE=origin/develop` once
   for the epic and review survivors (P-1214-mutation-testing-runs-once-per-epic-before-it-lands).
   Use focused test breaks on individual tasks. Commit `features/NAME/result.md`,
   run `seshat feature report NAME` on the clean epic and resolve blockers.
   Share the comparison, Try it results, choices and manual checks in one
   implementation PR to `develop`. Record the PR and head with Seshat. Keep
   feedback on that feature. The human approves the landing.
6. A human opens release PRs to `main` from a release branch cut from `develop`
   (P-1211-release-from-a-branch-cut-from-develop-never-from-develop).

For small fixes, docs and settings, run the checks that exercise the change
and `make check`. A question alone needs no branch or build.

### Findings and controls

Look up prior findings with `seshat findings --json`. Follow the skill to record
a finding with `seshat finding record --brief -`. Commit the record from
`ledger/findings/` with the change. Use one occurrence per distinct mistake.
Keep advice, proposed policy and gaps in existing checks separate. Only a written
rule or approved spec can support a checkable finding. Keep private data out.

Follow `seshat next` for warnings, promotion and investigation. For a promoted
rule, commit the decision under `ledger/controls/`, the real check and its
good and bad examples together. Run `seshat control verify RULE` and include the
check in CI. Never weaken a check to pass. Bring changes to rules, security or
approval requirements to the human for review.

### Product rules covered by Rust tests

- Keep control and Unicode format characters from set names, show names and
  model flags out of CLI unpack errors, missing-episode errors and `--why`
  score details.
- Each next-move prompt must describe completed searches. Include the initial
  query and counts of rows found and kept. Report each season searched in a
  whole-show move, including zero matches. When all season pages, episode lists
  and history are available, give the bulk option’s counts of new and owned episodes.

`make controls` runs the Rust `control_` tests for these rules. The full suite
also runs them. Keep them active even when Seshat has no findings.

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

- Never edit a control to make a failing change pass.
- Never hit live Easynews or the live LLM from tests; use recorded fixtures or fakes.
- Never start a download the user has not confirmed or pre-authorized by preference.
- Never write user config, secrets, or preferences into the repo.

## Working context (keep this current)

- **Audience:** one user (the repo owner), on NixOS, with an Easynews account. Not a
  multi-tenant service.
- **Stack:** Rust (edition 2024), toolchain from `flake.nix`; no containers. Python is
  used for development and checks. Licensed Apache-2.0.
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
  `docs/specs/easynews-api.md`; captured response fixtures, with credentials and account
  details scrubbed, live in `docs/specs/easynews-api/fixtures/`.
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
- **In flight** — use `seshat progress` for local work and fetched specs.
- **Two kinds of preference, unrelated.** `docs/preferences/` holds how the user wants agents
  to work. The user's media taste lives in `~/.config/usenaut/prefs/` and is app data.

## Working rules

- **Decide unless torn.** Check the preferences first (`make preferences`, then read `build/preferences.md`); if one settles a choice,
  take it and cite it. Ask the human only when two options are close and no preference
  decides, or when the choice spends money, reaches people outside the team, or cannot be undone. Ask
  as multiple choice: one question per fork, two to four options, each with a one-line
  tradeoff, the recommended one first and labelled "(Recommended)", and say what makes it
  close. In Claude Code that is the `AskUserQuestion` tool; batch every open fork in one
  call.
- **Report every choice made alone.** The recap and the PR body each carry a *Choices
  made* list, one line per choice, citing the preference it followed if any. A preference
  that keeps producing choices the human reverses is wrong; rewrite it.
- **Distill as you go.** After the human settles a fork, overrides a choice, or rejects
  output, add or rewrite a preference file under `docs/preferences/` in the same change, whenever
  the answer reaches past the case at hand. Use the list to propose, not only to answer:
  when planning, suggest what it implies that the human has not asked for.

### Outside PR feedback: worth fixing now?

Use `local-build` for work before outside review, with a target of 5/5.
Use `pr-feedback` for outside feedback on a PR targeting `develop` or `main`
and every review of the resulting fixes, including work on a task branch.

All reviewers assess bug findings with likelihood and impact, using the scales below.
The numbers describe the current supported use, not hypothetical future requirements.
For `pr-feedback`, their product decides whether to change the PR:

- **Below 8: accept the limitation.** Reply with the evidence and score; leave the code
  alone. Do not add a comment, test, follow-up task, or issue by default.
- **8 or above: fix.** Use the existing build and review flow.
- **Incorrect claim: decline**, with evidence. Do not score a disproved bug.
- **Missing evidence:** do a focused check. If the decision still depends on unknown
  facts, report `needs-human`; do not invent a number or treat uncertainty as low risk.

| Score | Likelihood in current supported use | Impact in that scenario |
|---|---|---|
| 1 | Several unusual conditions together, unsupported use, or a hypothetical future change | Cosmetic or negligible |
| 2 | Concrete supported scenario, but no evidence users encounter it | Small inconvenience; easy recovery |
| 3 | Expected to occur in supported use; name when and why | Task fails; easy workaround |
| 4 | Routine input or operating conditions | Major function fails; hard recovery |
| 5 | The relevant normal path consistently fails | Data loss, security breach, or broad outage |

Name the trigger, evidence, and a short reason for each score. A forced reproduction
proves possibility, not likelihood. Impact means the actual consequence, not a chain
of imagined worse outcomes. Style-only feedback has impact 1; do not invent a future
bug to raise it. The product is separate from the reviewer's 1–5 readiness score.

**Exceptions:** explicit requirement failures, failed required checks, and violations of
project rules remain blocking regardless of score. Credible security or data-loss
findings require a fix or an explicit human decision even below 8. Show a reachable
failure; a label alone does not establish an exception. An explicit human request to
change something before approval remains unsettled until that human accepts the
limitation or the change lands. Never use the score to bypass required approval.

In `pr-feedback`, this policy takes precedence over generic severity floors, automatic
blockers such as false success "no matter how unlikely", and the local 5/5 target,
except for the exceptions above. An accepted limitation cannot block approval or lower
readiness below 4. Do not edit code just to improve the readiness score. Review fixes
and their regressions; do not restart the local polish loop.

Carry prior decisions in each review brief. Match them by failure condition, not just
wording or reviewer. Reopen only for new evidence about likelihood or impact, or an
explicit human override. Another report or reproduction of the same case is not new
evidence. Preserve the decision and cite its thread or ledger entry.

Examples (with no exception): a forced combination causing a recoverable task failure
is L1 × I3 = 3, accept; an uncommon small inconvenience is L2 × I2 = 4, accept; an
expected task failure is L3 × I3 = 9, fix; an uncommon major failure is L2 × I4 = 8, fix.
For example: `Accept limitation — L1 × I3 = 3, below 8. Requires <conditions>;
<evidence>. Failure has <workaround>. No change planned.`

## Standing preferences

These preferences guide choices. For workflow steps, follow the current Seshat skill
and this contract where older preferences describe retired tools.
They grow as the human settles forks.
They live in `docs/preferences/`, one file per preference, never in this file. Before deciding a
fork, run `make preferences` and read `build/preferences.md`. With `REFS=origin`, a preference under
*On other branches, not settled* is context only: it never settles a fork. A new one is a new file with a date +
slug id (`P-MMDD-<slug>.md`); the format is in `docs/preferences/TEMPLATES.md`.

## Dev environment

**Every tool comes from the root `flake.nix`, which is tracked.** CI runs it too, so a
developer and CI use the same toolchain. There are no containers (`P-1209-nix-only-no-containers`).
With direnv, `direnv allow` once and `.envrc` loads the flake's devShell on `cd`; otherwise run
`nix develop`. An agent's shell does not run the direnv hook, so `cargo: command not found` or
`uv: No such file or directory` means you are outside the devShell: run commands as
`nix develop --command make check`.
Where direnv is allowed on a worktree, `direnv exec <dir> <cmd>` is equivalent to
`nix develop <dir> --command <cmd>`; the skills use the second form, which needs no allow.

**The flake is kept current.** Whenever the Makefile, CI, `Cargo.toml` or `pyproject.toml`
starts calling a tool, add it to `flake.nix` in the same change. Never install a tool any
other way: the shell sets `UV_PYTHON` and `UV_PYTHON_DOWNLOADS=never` so uv uses Nix's
interpreter, and Rust comes from the flake's toolchain. Because `flake.nix` is tracked, a
worktree has it too. This is the one statement of the rule; the skills and agents point here.

**Where settings and secrets go.** Usenaut's user settings and credentials live outside
the repo, in `~/.config/usenaut/` (see Working context). Never put a real value in a
committed file, and never print one in a log or a response. `.envrc` only loads the flake, so a personal
token such as `GH_TOKEN` is exported in your own shell or comes from `gh auth login`; never
commit it.

## Commands

```bash
make check          # lint, Rust checks, preferences, Seshat and tests
make controls       # run Rust control_ tests
make seshat-check   # validate findings and run all Seshat control proofs
make test           # Rust and Python tests
make entries-check  # check preference files
make preferences    # write build/preferences.md (REFS=origin includes fetched branches)
make tasks          # seshat tasks
make mutants        # mutation-test changed Rust code since BASE (default origin/develop)
make red-proof SHA=<test-commit>  # list new Rust tests that already pass
```

Run `make check` before calling a change done. It stops at the first failure.
After a fix, run it again.
