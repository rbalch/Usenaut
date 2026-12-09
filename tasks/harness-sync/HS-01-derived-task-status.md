---
id: HS-01
plan: harness-sync
title: Derived task status and untracked task files
status: todo
depends_on: []
files:
  - scripts/task-status.py
  - tests/test_task_status.py
  - Makefile
  - .gitignore
  - tasks/README.md
  - tasks/first-slice/*.md          # untracked and stripped of status:, not otherwise edited
  - tasks/harness-sync/*.md         # untracked and stripped of status:, not otherwise edited
rules: [DEC-0]
---

## Goal

Task status is computed from GitHub PR state, never stored. `make tasks` replaces the
hand-maintained `status:` field, which is already stale: T-01 merged in PR #2 and its
file still says `in_review`. Task files become local working notes that git does not
track, as in the new-project template.

## Scope

1. Add `scripts/task-status.py` and `tests/test_task_status.py`, adopted verbatim from
   the template at `735d1cc` (see Context). Substitute only the `{project_name}` and
   `{package_name}` tokens if any appear. Leave literal `{`/`}` in f-strings alone.
2. Add a `tasks` target to `Makefile`, with `PLAN ?=` and the template's recipe, and add
   `tasks` to `.PHONY`. Without the `.PHONY` entry, the `tasks/` directory satisfies the
   target and Make prints "Nothing to be done".
3. `.gitignore`: add the template's three lines `tasks/*`, `!tasks/README.md`, and
   `.claude/worktrees/` (the last one, with its comment, from the template's agent-worktrees block).
4. `git rm --cached` every file under `tasks/first-slice/` and `tasks/harness-sync/`.
   The files stay on disk.
5. Delete the `status:` line from every task file on disk, in both plans. Change nothing
   else in them.
6. Replace `tasks/README.md` with the template's version. Adapt its examples for Rust:
   use `crates/usenaut-core/...` paths in `files:`, `cargo test -p usenaut-core --test <name>`
   in place of `uv run pytest`, `cargo run -- <cmd>` / `usenaut <cmd>` in Try it, and
   `Usenaut` / `usenaut` in place of the placeholders.
7. Confirm `make check` still covers the new test: `tests/test_task_status.py` must run
   under the existing `uv run pytest -q`. Check `pyproject.toml`'s pytest `pythonpath`
   and `testpaths` and adjust them only if the test is not collected.

## Non-scope

- The ledger, preferences and their Make targets (HS-02).
- Skills, agents and `AGENTS.md` (HS-03, HS-04), even though they still mention
  `status:`. HS-03 and HS-04 rewrite those files.
- Any edit to task bodies beyond removing `status:`.
- Container targets from the template Makefile (`build`, `init`, `shell`, `up`, `down`).
  Usenaut's `build` and `run` are cargo targets; keep them.

## Acceptance

- `uv run pytest tests/test_task_status.py -q` → exit 0, with the template's tests
  passing unmodified.
- `make tasks PLAN=tasks/first-slice` → exit 0. T-01 is listed `done` (PR #2, titled
  `T-01: …`, is merged). T-02 is `ready`. Every other task is `ready` or `blocked`
  according to its `depends_on`.
- `make tasks PLAN=tasks/nope` → non-zero exit, with a one-line message naming the
  available plans and no Python traceback.
- `make tasks` (no PLAN) → lists both `first-slice` and `harness-sync`.
- `git ls-files tasks` → exactly `tasks/README.md`.
- `grep -rn '^status:' tasks/` → no output.
- `make check` → exit 0, and its output includes the pytest summary line counting the
  new tests.

## Context

- **Template source, pinned:**
  `git -C ~/.claude/skills/new-project show 735d1cc:assets/scripts/task-status.py`, and
  likewise for `assets/tests/test_task_status.py`, `assets/Makefile`, `assets/.gitignore`,
  `assets/tasks/README.md`. Do not read the template's working tree; it may have moved
  past `735d1cc`.
- `task-status.py` calls `gh pr list --state all --json …` and matches PR titles with
  `^([A-Z]+-\d+):`. `gh` is already in the flake's devShell. The unit tests do not call
  `gh`. The Try it and acceptance checks above do, against `rbalch/Usenaut`; that is a
  read-only GitHub call and needs no extra OK.
- Existing PR titles: #1 `Plan: first slice …` and #3 `chore(T-01): …` must not match.
  #2 `T-01: Workspace layout and config, secrets, prefs loading` must match.
- `harness-sync` uses prefix `HS`, and `first-slice` uses `T`. That satisfies the
  one-prefix-per-plan rule.
- The orchestrator running this plan still uses the old flow and reads these task files
  from the root checkout by absolute path, so untracking them does not break the run.
- Spec: `docs/specs/harness-sync.md`.

## Try it

    make tasks PLAN=tasks/first-slice   # → T-01 ✅ done, T-02 🟢 ready, later tasks ⛔ blocked
    make tasks PLAN=tasks/nope          # → one-line error listing first-slice, harness-sync; exit 2-ish, no traceback
    git ls-files tasks                  # → tasks/README.md
