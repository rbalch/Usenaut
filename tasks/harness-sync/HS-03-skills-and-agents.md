---
id: HS-03
plan: harness-sync
title: Skills and agents at the template version
status: todo
depends_on: [HS-01, HS-02]
files:
  - .claude/skills/orchestrate/SKILL.md
  - .claude/skills/planner/SKILL.md
  - .claude/skills/finding-triage/SKILL.md
  - .claude/skills/ledger-ops/SKILL.md
  - .claude/skills/pr-feedback/SKILL.md       # new
  - .claude/agents/builder.md
  - .claude/agents/reviewer.md
  - .claude/agents/boundary-reviewer.md
  - .claude/agents/control-author.md
  - .claude/agents/task-critic.md             # new
  - .claude/agents/thread-judge.md            # new
  - .claude/settings.json
rules: [DEC-0]
---

## Goal

The skills and agents that run work in this repo match the template at `735d1cc`,
adapted for a Rust workspace built under Nix. After this merges, the next plan runs
under the new flow: an epic branch per plan, stacked task PRs, a Try it contract,
task-critic at plan and dispatch time, the pr-feedback loop, the split ledger and
preferences.

## Scope

1. For each file in `files`, start from the template version at `735d1cc` and apply
   only these adaptations:
   - **Commands.** Python-project commands become Usenaut's: `uv run pytest …` for app
     tests becomes `cargo test --workspace …` (or `-p <crate> --test <name>`). `uv sync`
     as a setup step becomes `nix develop` (direnv). Harness-only commands (`make check`,
     `make views`, `make tasks`, `make ledger`, `make entries-check`) stay as written.
   - **Evidence.** Wherever a brief asks for proof that tests ran, ask for the
     `test result:` lines from cargo, not only an exit code. This is H-1's lesson
     (`docs/ledger/findings/H-1209-*.md`). Neither the template nor the current
     Usenaut skills say it yet (`grep -rn 'test result' .claude/` is empty today), so
     add it to the builder's report and to both reviewers' gate check. List it in the
     PR body as an addition.
   - **codegraph.** Remove every codegraph step, mention and permission, including
     `codegraph init` in the builder and `mcp__codegraph__*` in `settings.json`
     (`P-1209-codegraph-deferred-for-usenaut`). Where the template uses codegraph to
     index or explore, fall back to plain `grep`/`Glob`/`Read`.
   - **Containers.** Remove references to the dev container, `make shell` or
     `/.dockerenv` (`P-1209-nix-only-no-containers`).
   - **Placeholders.** `{project_name}` → `Usenaut`, `{package_name}` → `usenaut`.
     Python-package paths in examples (`src/{package_name}/…`) become
     `crates/usenaut-core/src/…`.
2. Carry over every Usenaut-specific addition from the *current* versions of these files
   that the template lacks: architectural seams, secrets handling, the
   no-live-Easynews/LLM-in-tests rule, and the reviewer brief's note on rationalised lint
   dodges (F-4). Before writing, diff old against template and list each carried-over
   item in the PR body.
3. `settings.json`: take the template's version minus the codegraph permission. Keep
   `respectGitignore: false`; agents in worktrees need to read the now-gitignored
   `tasks/` files.

## Non-scope

- `AGENTS.md`, `README.md`, `docs/governance-harness.md`, `docs/template-sync.md`
  (HS-04).
- `.mcp.json`: not added (codegraph skipped).
- Rewording the template's prose beyond the adaptations above. A behavioural change
  you think the template gets wrong is a harness finding for the PR body, not an edit.

## Acceptance

- `grep -rnE 'codegraph|\.dockerenv|make shell|ledger-findings' .claude/` → no output.
- `grep -rnE 'uv run pytest|src/\{package_name\}|\{project_name\}|\{package_name\}' .claude/` →
  no output.
- `grep -rn '^status:' .claude/` → no output. Any mention of a task `status` field
  describes it as derived (`make tasks`), never as something to edit.
- `ls .claude/agents/task-critic.md .claude/agents/thread-judge.md .claude/skills/pr-feedback/SKILL.md` →
  all three exist.
- For each file: `diff <(git -C ~/.claude/skills/new-project show 735d1cc:assets/<path>) <path>`
  shows only the adaptations in Scope items 1 and 3 and the carry-overs in item 2. The
  reviewer checks this file by file against the PR body's list.
- `grep -ln 'test result' .claude/agents/builder.md .claude/agents/reviewer.md .claude/agents/boundary-reviewer.md` →
  all three listed.
- `python -c 'import json; json.load(open(".claude/settings.json"))'` → exit 0.
- `make check` → exit 0.

## Context

- **Template source, pinned:** `git -C ~/.claude/skills/new-project show 735d1cc:assets/.claude/<path>`.
  The orchestrate skill alone grew from about 230 to about 850 lines; read it whole.
- The epic flow: each plan gets `epic-<slug>` cut from `develop`. Task PRs target it,
  or stack on an open dependency's branch, and the orchestrator merges them there. A
  landing PR takes the epic to `develop`, and a human approves it. Do not adapt this
  away. `develop` → `main` stays a human's PR.
- `make tasks` (HS-01) and the ledger/preferences targets (HS-02) exist on `develop`
  when this task starts. The skills call them.
- This plan itself still runs under the **old** orchestrate. Do not use the new skills
  to drive this task.
- Spec: `docs/specs/harness-sync.md`.

## Try it

    grep -rnE 'codegraph|ledger-findings|uv run pytest' .claude/   # → nothing
    ls .claude/agents/                    # → includes task-critic.md, thread-judge.md
    # In a new Claude Code session in the repo: /agents lists task-critic and thread-judge;
    # the skill list includes pr-feedback.
