# Template sync record

Usenaut tracks the `new-project` skill template (`~/.claude/skills/new-project`).

- **Template commit:** `735d1cc`
- **Synced:** 2026-12-09
- **Plan:** `docs/specs/harness-sync.md`

Every deliberate divergence is written down here with its reason
(`P-1209-record-template-divergences`). Placeholders were substituted on adoption:
`{project_name}` is `Usenaut`, `{package_name}` is `usenaut`. "Adopted" means copied as
is (or identical after substitution); "adapted" means copied, then changed; "skipped"
means not taken. Paths are the template's, under `assets/`. The `.claude/**` rows are
carried out by HS-03, not by the task that wrote this file.

| Template path | Treatment | Notes |
|---|---|---|
| `assets/.claude/agents/boundary-reviewer.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph; Usenaut's architectural seams; HF-02 names the Rust secret-leak paths |
| `assets/.claude/agents/builder.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph (`nix develop` for `direnv exec`, no `codegraph init`; HF-02: the devShell description and one shell convention; `P-1209-codegraph-deferred-for-usenaut`); G-12 adds a step to run `make mutants` before returning, so survivors are killed or justified; G-13 adds a step to commit signature stubs with the acceptance tests and run `make red-proof` on that commit, so a test that already passes is strengthened or reported (`P-1209-record-template-divergences`); the TDD change (`P-1209-test-first-loop-fits-rust-interface-first-then-stubs`) moves the stub and `make red-proof` steps into the red proof, stubbing the task's Interface; tasks run no `make mutants` (hand plants, `make mutants: runs at landing`), and a landing-survivor fix re-runs only the named functions (`MUTANTS_ARGS='-F <fn>'`), its red being that targeted run (`P-1214-mutation-testing-runs-once-per-epic-before-it-lands`) |
| `assets/.claude/agents/control-author.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph; ledger paths become `docs/ledger/`; HF-01 adds where a Rust control lives and how it is named, and "parse rather than regex" for Rust |
| `assets/.claude/agents/reviewer.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph; HF-02 splits a Rust rubric from the Python one; G-12 adds `make mutants` to the required checks, so missed mutants become findings; G-13 adds `make red-proof` to the required checks, so an acceptance test that already passes at its test commit becomes a finding (`P-1209-record-template-divergences`); the TDD change makes a compile-error-only red without a stated reason an `important` finding (`P-1209-test-first-loop-fits-rust-interface-first-then-stubs`); tasks run no `make mutants` (hand plants, `make mutants: runs at landing`), and a landing-survivor fix re-runs only the named functions (`MUTANTS_ARGS='-F <fn>'`), its red being that targeted run, and a landing survivor may be called caught only from another crate, since `make mutants` runs each mutant's own crate's tests (`P-1214-mutation-testing-runs-once-per-epic-before-it-lands`) |
| `assets/.claude/agents/task-critic.md` | adapted | the TDD change adds check 5, Interface is complete, and renumbers Footprint to 6 (`P-1209-test-first-loop-fits-rust-interface-first-then-stubs`) |
| `assets/.claude/agents/thread-judge.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph; new agent; Copilot removed (the repo owner has no Copilot; HF-03), re-scoped to outside review threads; HF-02 uses `nix develop --command` |
| `assets/.claude/settings.json` | adapted | HS-03 adapts it: the `mcp__codegraph__*` permission is dropped (`P-1209-codegraph-deferred-for-usenaut`) |
| `assets/.claude/skills/finding-triage/SKILL.md` | adopted | identical to the template |
| `assets/.claude/skills/ledger-ops/SKILL.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph; HF-01 adds a section on Rust controls (`control_` tests run by `cargo test --workspace control_`) |
| `assets/.claude/skills/orchestrate/SKILL.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph; epic branch per plan, stacked PRs, Try it, task-critic; HF-02 uses `nix develop <wt> --command` and builds the epic worktree; HF-03 removes every Copilot step and merge condition (the repo owner has no Copilot); G-04's triage adds "the existing behaviour it changes" to the fix-list line (`H-1209-orchestrator-forwarded-a-fix-shape-without-its-knock-on`); the repo keeps GitHub's auto-delete of merged head branches on, so section 8's branch delete tolerates an already-deleted branch and section 9 recuts the epic from develop after an earlier landing (`P-1210-recut-the-epic-from-develop-after-each-landing`); the squash also checks the commit's patch-id against the reviewed range, since a tree check cannot see a stale base (`H-1210-squash-onto-a-moved-base-reverted-a-merged-pr`); section 9 runs `make mutants BASE=origin/develop` once in the epic worktree before the landing PR opens, real survivors become a task PR into the epic that merges first, and equivalent ones are listed in the landing body (`P-1214-mutation-testing-runs-once-per-epic-before-it-lands`) |
| `assets/.claude/skills/planner/SKILL.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph; the TDD change adds the Interface bullet (`P-1209-test-first-loop-fits-rust-interface-first-then-stubs`) |
| `assets/.claude/skills/pr-feedback/SKILL.md` | adapted | HS-03 adapts it: Rust/Nix commands, no codegraph; new skill; Copilot removed (the repo owner has no Copilot; HF-03), re-scoped to outside review threads, round cap counts our fix rounds; HF-02 uses `nix develop <wt> --command`; G-04's triage adds "the existing behaviour it changes" to the fix-list line, as in orchestrate; the squash also checks the commit's patch-id against the reviewed range, since a tree check cannot see a stale base (`H-1210-squash-onto-a-moved-base-reverted-a-merged-pr`) |
| `assets/.devcontainer/devcontainer.json` | skipped | container layer; `P-1209-nix-only-no-containers` |
| `assets/.editorconfig` | adopted | identical to the template |
| `assets/.github/workflows/ci.yml` | adapted | keeps the Nix steps (`nix develop --command`, `nix build`) in place of `setup-uv`; takes `entries-check`, the all-PR trigger and the template's epic trigger comment |
| `assets/.gitignore` | adapted | drops the Node ignores, the devcontainer lock and `.codegraph/` (`P-1209-nix-only-no-containers`, `P-1209-codegraph-deferred-for-usenaut`); adds Nix/direnv (`result`, `.direnv/`), keeps `.envrc` and `.env.example` tracked, ignores `build/` |
| `assets/.mcp.json` | skipped | codegraph MCP server; `P-1209-codegraph-deferred-for-usenaut` |
| `assets/.nix/flake.nix` | skipped | the template keeps a personal, git-excluded flake; Usenaut tracks a root `flake.nix` that CI runs, so there is nothing to exclude |
| `assets/AGENTS.md` | adapted | merged: the template's flow, Try it, branches, pieces, Working rules, outcome scoring and Standing preferences; Usenaut's project sections kept; codegraph dropped; the template's Dev environment section adapted (tracked root `flake.nix`, direnv or `nix develop`, no containers, no `.env` or compose; HF-02 adds the `direnv exec <dir>` equivalence line and names `docs/specs/easynews-api/fixtures/`; HF-03 drops Copilot from the flow diagram and the `pr-feedback` and `thread-judge` rows); G-12 adds the `make mutants` line to Commands, because the target exists only here; G-13 adds the `make red-proof` line for the same reason (`P-1209-record-template-divergences`) |
| `assets/Makefile` | adapted | container targets (`build`, `init`, `shell`, `up`, `down`) skipped (`P-1209-nix-only-no-containers`); `build`, `run`, `fmt` added for Rust; `lint` and `test` run cargo with `--workspace`; `tasks`, `ledger`, `preferences`, `entries-check` adopted; HF-01: `make controls` runs `cargo test --workspace control_` after the fitness scripts; G-12 adds `make mutants`, which runs cargo-mutants on the Rust a branch changed (not in `make check` or CI), so builders and reviewers find untested branches with one command; G-13 adds `make red-proof`, which lists the Rust tests a test commit adds that already pass there (not in `make check` or CI, since the squash removes the commit), so vacuous acceptance tests are caught mechanically; both use a user systemd scope with `MEMCAP` (12G for red proof and 24G for mutations), and `make mutants` checks `JOBS` (4) mutants at once and passes `MUTANTS_ARGS` through, so fix rounds re-run only changed functions, after a mutant's runaway allocation OOM-killed the desktop session (`H-1210-mutation-run-exhausted-the-host-memory`); tui-look makes `make mutants` gentle by default (nice 19, idle IO, a `MUTANTS_CPU` cap of 1200%, each mutant tested by its own crate's tests only) and leaves out `MUTANTS_EXCLUDE` (the drawing code under `crates/usenaut-cli/src/tui/`), the human's choice in `P-1214-mutation-testing-runs-once-per-epic-before-it-lands` (`P-1209-record-template-divergences`) |
| `assets/README.md` | adapted | Usenaut's own README kept; the template's devcontainer sections skipped (`P-1209-nix-only-no-containers`); the flow, governance and commands blocks updated from the template |
| `assets/compose.yaml` | skipped | container layer; `P-1209-nix-only-no-containers` |
| `assets/controls/fitness/view_naming.py` | adopted | identical to the template |
| `assets/controls/lint/.gitkeep` | adopted | placeholder kept |
| `assets/dev.Dockerfile` | skipped | container layer; `P-1209-nix-only-no-containers` |
| `assets/docs/adr/.gitkeep` | skipped | placeholder only; `docs/adr/` already holds ADRs |
| `assets/docs/governance-harness.md` | adapted | the template's one-line change (the ledger is `docs/ledger/`); HF-01 adds a paragraph on Rust controls and the git-listed tree walk |
| `assets/docs/ledger/README.md` | adopted | identical to the template |
| `assets/docs/ledger/TEMPLATES.md` | adopted | identical to the template |
| `assets/docs/ledger/findings/.gitkeep` | adopted | placeholder kept |
| `assets/docs/ledger/runs/.gitkeep` | adopted | placeholder kept |
| `assets/docs/preferences/.gitkeep` | adopted | placeholder kept |
| `assets/docs/preferences/TEMPLATES.md` | adopted | identical to the template |
| `assets/docs/specs/.gitkeep` | adopted | placeholder kept |
| `assets/env.example` | skipped | feeds `compose.yaml` and the devcontainer (`P-1209-nix-only-no-containers`); Usenaut's settings live in `~/.config/usenaut/` |
| `assets/governance/decisions/DEC-0-generated-view-is-not-agents-md.md` | adopted | the template's decision with placeholders substituted; governance is not edited by this plan |
| `assets/governance/registry.json` | adopted | generated by `make views`; identical to the template |
| `assets/governance/scripts/build_views.py` | adopted | identical to the template |
| `assets/governance/scripts/check_governance.py` | adapted | identical to the template `735d1cc` except HF-01: `scannable_files()` lists files from git (fallback walk skips `target`, `.direnv`, `.claude`); check 9 runs `cargo test --workspace control_` |
| `assets/governance/scripts/log_entries.py` | adopted | identical to the template; backs `make ledger`, `make preferences`, `make entries-check` |
| `assets/governance/views/RULES.md` | adopted | generated by `make views`; identical to the template |
| `assets/pyproject.toml` | adapted | `package = false`, no hatchling `[build-system]`, no `src` package: the app is Rust and Python only pins the harness's dev tools |
| `assets/scripts/task-status.py` | adopted | identical to the template; backs `make tasks` |
| `assets/src/{package_name}/__init__.py` | skipped | Python package skeleton; the app is Rust (`src/main.rs`, `crates/`) |
| `assets/tasks/README.md` | adapted | examples use Rust paths and `cargo` commands in place of Python ones; the TDD change adds the Interface section and per-test red (`P-1209-test-first-loop-fits-rust-interface-first-then-stubs`) |
| `assets/tests/__init__.py` | adopted | identical to the template |
| `assets/tests/governance/__init__.py` | adopted | identical to the template |
| `assets/tests/governance/conftest.py` | adopted | identical to the template |
| `assets/tests/governance/ledger.py` | adopted | identical to the template |
| `assets/tests/governance/test_build_views.py` | adopted | identical to the template |
| `assets/tests/governance/test_check_governance.py` | adapted | the template's tests plus HF-01: tests for the git tree walk, its fallback, and the Rust control command |
| `assets/tests/governance/test_log_entries.py` | adopted | identical to the template |
| `assets/tests/test_task_status.py` | adopted | identical to the template |
| `assets/{project_name}.code-workspace` | skipped | devcontainer workspace file; `P-1209-nix-only-no-containers` |

## Open upstream items

Codex review experiment (2026-12-14): `docs/codex-review.md` defines evidence for
5/5, shared full-suite results with an independent Try it, and focused fix reviews.
Codex roles and skills read it after the shared source. `AGENTS.md` names this
Codex-only exception; `.claude/` stays unchanged for comparison. The user chose
to keep the outside-feedback risk threshold and use one fresh reviewer after two
unsuccessful rounds on a disputed finding. No CI control or model change.

Codex support (2026-12-14): `.agents/skills/` and `.codex/agents/` read the shared
`.claude/` workflows through `docs/codex.md`. The guide maps tools, models, and
explicit Git worktrees; `.codex/config.toml` selects Auto-review with the workspace
sandbox. These are local additions so Claude and Codex can share the same flow
without two copies drifting. No template workflow text changed.

`H-1209-make-check-silently-stopped-testing-the-code-once-the-crate` (ledger entry): the
template's Makefile and CI should ship `cargo ... --workspace`, so `make check` keeps
testing the code once a crate becomes a workspace. Usenaut's Makefile already carries it.
The fix belongs in the new-project repo and is not made here.

Two more upstream defects, both in the template's `scripts/task-status.py`, which Usenaut
adopted unchanged. Neither is fixed here.

- `H-1209-task-status-script-upstream-defects`: `gh pr list --limit 200` truncates a long
  PR history, and quoted YAML titles print with their quotes.
- `F-1209-external-cli-failure-escapes-as-a-raw-traceback`: a `gh` failure in
  `task-status.py` gives a raw traceback and discards stderr.

Two deliberate fixes made in Usenaut's copies, to be offered upstream (HF-01):

- `check_governance.py`'s `scannable_files()` walked `target/` and `.claude/worktrees/`, so an
  agent's scratch control failed the root gate. It now lists files from git, with a fallback
  walk that skips `target`, `.direnv` and `.claude`.
- Check 9 never ran a control written as a Rust test. It now runs
  `cargo test --workspace control_`, and the Makefile's `controls` target does too.

## How to sync next time

1. See what the template changed since the pinned commit:

       git -C ~/.claude/skills/new-project diff 735d1cc..HEAD -- assets/

2. Walk the table above. For each changed path, apply its treatment: copy an adopted
   file, re-apply the adaptation to an adapted one, and read a skipped one only to see
   whether the reason still holds. Read template files at a pinned commit
   (`git -C ~/.claude/skills/new-project show <sha>:assets/<path>`), never the working tree.
3. Add a row for every new template path, and record the new commit and date at the top.
4. Run `make check`.
