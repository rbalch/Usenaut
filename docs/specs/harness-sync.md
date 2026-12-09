# harness-sync: bring Usenaut up to the current new-project template

## Goal

Usenaut's skills, agents, Makefile, CI, ledger and task tracking match the
`new-project` skill at commit `735d1cc` (`~/.claude/skills/new-project`). Usenaut's own
adaptations stay: a Rust workspace, Nix-only tooling, a tracked root `flake.nix` that CI
runs. When this plan is done:

- `make tasks` reports each plan's status from PR state. Task files are untracked and
  have no `status:` field.
- The ledger is one file per finding and one per triage run under `docs/ledger/`, with
  dated ids, `make ledger` and `make entries-check`. Working preferences live under
  `docs/preferences/`.
- The new orchestrate flow (epic branch per plan, stacked task PRs, Try it, task-critic,
  pr-feedback) is the flow agents follow.
- `docs/template-sync.md` records the template commit and every item that was skipped
  or adapted, so the next sync is a diff, not an excavation.

## Approach

The template is the reference. Every task reads template files **at the pinned
commit**, not the working tree, because the template keeps moving:

```bash
git -C ~/.claude/skills/new-project show 735d1cc:assets/<path>
```

Each file is either **adopted** (copied verbatim, with placeholders substituted:
`{project_name}` → `Usenaut`, `{package_name}` → `usenaut`), **adapted** (copied, then
changed for Rust/Nix: `cargo test --workspace` and `nix develop` in place of
`uv run pytest`, codegraph steps removed), or **skipped**. HS-04 writes the full list
down.

The plan runs under the **current, old** orchestrate, because the new one only lands
with HS-03. So the HS PRs target `develop` directly, with no epic branch, and the task
files carry the old `status:` field. HS-01 then strips it from every plan, this one
included. From HS-03 onward, new plans use the new flow.

| Area | Decision |
|---|---|
| Container layer (compose, Dockerfile, devcontainer, `.code-workspace`, `env.example`, `make build/init/shell/up/down`) | Skip |
| `.nix/flake.nix` personal layout and `.git/info/exclude` | Skip: keep the tracked root `flake.nix` that CI depends on |
| codegraph (`.mcp.json`, `mcp__codegraph__*` permission, builder `codegraph init`, `.codegraph/` ignore) | Skip for now |
| `src/{package_name}`, hatchling `[build-system]` | Skip: the app is Rust; `pyproject.toml` stays `package = false` |
| `scripts/task-status.py`, `tests/test_task_status.py`, `make tasks` | Adopt |
| `governance/scripts/log_entries.py`, its tests, `docs/ledger/`, `docs/preferences/`, ledger Make targets | Adopt |
| Skills and agents | Adapt (Rust/Nix commands, no codegraph) |
| CI | Adapt: keep the Nix steps, add `entries-check`, take the template's all-PR trigger comment for epics |
| `AGENTS.md` | Merge: the template's generic sections, Usenaut's project sections |

## Out of scope

- Any app code under `crates/` or `src/`.
- Containers and codegraph (see the table). Either can come back later as its own
  change.
- Re-planning first-slice. That is the next `/planner` session, under the new flow.
- Fixing the template upstream (H-1's `--workspace` lesson). That belongs in the
  new-project repo.

## Decisions

- The upgrade is a small orchestrated plan, not one hand-made PR: the new tooling ships
  with tests and two reviews.
- First-slice T-02..T-14 get **re-planned** as runnable slices with Try it and a critic
  pass once this plan lands. `docs/specs/first-slice.md` and ADR-0001 stay.
- First-slice continues on an **epic branch**, `epic-first-slice`, cut from `develop`
  after this plan lands. T-01 merged to `develop` before epics existed and stays there.
- **codegraph is skipped** until someone checks it indexes Rust usefully.
  `P-1209-codegraph-deferred-for-usenaut` (HS-02) records this.
- **Nix only, no containers.** `P-1209-nix-only-no-containers` (HS-02) records this.
- Template divergences are recorded in `docs/template-sync.md`.
  `P-1209-record-template-divergences` (HS-02) records this.
- The `pr-feedback` skill and `thread-judge` agent are adopted even though Copilot does
  not review this repo yet. They are cheap to carry, and leaving them out would be one
  more divergence.
- No ADR: no architectural alternatives were weighed.

## Tasks

| Id | Title | Depends on | What you can try after it merges |
|---|---|---|---|
| HS-01 | Derived task status and untracked task files | none | `make tasks PLAN=tasks/first-slice` shows T-01 done |
| HS-02 | Ledger and preferences, one file per entry | HS-01 | `make ledger` shows the migrated findings with their sightings |
| HS-03 | Skills and agents at the template version | HS-01, HS-02 | A new session lists `task-critic`, `thread-judge`, `pr-feedback` |
| HS-04 | AGENTS.md, README and the sync record | HS-01, HS-02 | `docs/template-sync.md` names `735d1cc` and every skip |

HS-01 and HS-02 both edit `Makefile` and `.gitignore`, so they run in order. HS-03 and
HS-04 touch disjoint files and can run side by side once HS-02 merges.

## Open questions

- **H-2: GitHub Actions has never run on this repo.** CI is still not enforced until
  the human fixes the account setting. This plan edits `ci.yml` without being able to
  watch it run. Owner: the human.
- Whether codegraph handles Rust well enough to adopt. Owner: the human, whenever they
  want to look.
