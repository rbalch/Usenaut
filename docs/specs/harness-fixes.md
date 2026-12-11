# harness-fixes: finish adapting the synced harness to a Rust/Nix repo

## Goal

The governance harness synced from the `new-project` template (docs/specs/harness-sync.md)
works for this repo's layout and language, not only for the template's Python one. A
builder's worktree can no longer turn the root gate red. A control written in Rust is
executed by the "teeth" check like a Python one. The reviewer agents judge Rust code with
Rust guidance. Every skill enters the dev shell the same documented way, and the sync
record and AGENTS.md state facts that are true. This lands before `epic-get`, so its
builders and reviewers start on the fixed harness.

## Approach

Three read-only audits on 2026-12-09 (governance core and gates; ledger, preferences and
task tooling; skills, agents and AGENTS.md) found the sync sound: every gate green, the
governance core and ledger tooling byte-identical to template `735d1cc`, all 57 template
paths recorded, the migrated ledger intact. What they found is a half-finished
translation, cut into two tasks:

- **HF-01, scripts.** `check_governance.py` walks the whole tree, including `target/` and
  the agent worktrees under `.claude/worktrees/`; a control a builder adds there for a
  decision not yet on `develop` makes the root gate fail (reproduced). Check 9 ("teeth")
  and `make controls` only run Python. Both get fixed with tests, and the divergence from
  the template is recorded.
- **HF-02, text.** The reviewer's Rust rules sit under a Python-scoped rubric; the
  boundary-reviewer's secrets check names `repr`/`str` instead of `Debug`/`Display`;
  the worktree steps in four skill and agent files use `direnv exec <wt>` while AGENTS.md says `nix develop --command`;
  `docs/template-sync.md` calls unchanged files "adapted"; `control-author` advises
  Python's `ast` for every control; AGENTS.md points fixtures at a `tests/fixtures/` that
  does not exist.

## Out of scope

- Upstreaming the fixes to the template (the human's, through the template repo; HF-01
  and HF-02 list what to send).
- The ledger's stale CI entry (`H-1209-github-actions-never-runs`): an `updates:` run file
  on the chore chain, not a task.
- The quoted-title display in `make tasks` (already an open upstream item).
- New rules or controls.

## Decisions

- A small plan ahead of `get`, rather than folding into CI-01 or logging and deferring
  (asked, 2026-12-09).
- Rust controls are Rust tests named `control_<dec_id>_…` with their pragma in a comment;
  check 9 runs them by name filter. Chosen over teaching every check to parse Rust
  (planner's choice; HF-01 records it in `ledger-ops` and `control-author`).
- Worktree commands use `nix develop <dir> --command …`, matching AGENTS.md; `direnv
  exec` stays only as a note that it is equivalent where direnv is allowed (planner's
  choice).

## Tasks

| ID | Title | Depends on | After it merges |
|---|---|---|---|
| HF-01 | Governance tree walk and teeth for a Rust repo | – | A control file in an agent worktree no longer reds `make governance`; a `control_*` Rust test is run by check 9 |
| HF-02 | Rust-aware reviewers, one shell convention, true records | HF-01 | Plumbing (text). `grep -rn "direnv exec" .claude/agents .claude/skills` shows only the equivalence note; the reviewers name `Debug` derives |

HF-02 depends on HF-01 only because both edit `docs/template-sync.md`; it stacks on HF-01's
branch.

## Open questions

- Whether to send both fixes upstream now or after `get` lands. Owner: the human.

## Epic branch

`epic-harness-fixes`, cut from `develop` once this spec merges.
