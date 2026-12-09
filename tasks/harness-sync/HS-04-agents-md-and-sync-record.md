---
id: HS-04
plan: harness-sync
title: AGENTS.md, README and the sync record
status: todo
depends_on: [HS-01, HS-02]
files:
  - AGENTS.md
  - README.md
  - docs/governance-harness.md
  - docs/template-sync.md        # new
rules: [DEC-0]
---

## Goal

The hand-written contract and docs describe the flow the repo now runs, keep every
Usenaut-specific section, and drop the stale "Current work" paragraph. A new
`docs/template-sync.md` records which template commit Usenaut matches and every
deliberate divergence, so the next sync starts from a list instead of a diff of 300
lines.

## Scope

1. **`AGENTS.md`**: merge the template at `735d1cc` with the current file.
   - From the template, take the generic sections: the flow diagram (epics, stacked PRs,
     merge into the epic, landing PR), "Every task has a Try it", "Branches", the pieces
     table (with `pr-feedback`, `thread-judge`, `task-critic` added), "Working rules"
     (decide unless torn, report choices, distill preferences) and "Outside PR feedback:
     worth fixing now?" with its scoring table. Adapt commands for Rust/Nix and drop
     codegraph from the builder line.
   - Keep Usenaut's sections unchanged, except as noted: the opening paragraph,
     Architectural shape, Always, Never, Working context, Commands. Add `make tasks`,
     `make ledger`, `make preferences` and `make entries-check` to Commands.
   - Delete the **Current work (2026-12-09)** paragraph. It is stale (it says the
     Easynews API has not been researched). Replace it with the template's line:
     in-flight work comes from `make tasks`, decisions from `docs/specs/`.
   - Add one line under Working context: `docs/preferences/` holds how the user wants
     agents to work. The user's media taste lives in `~/.config/usenaut/prefs/` and is
     app data. The two are unrelated.
   - Do not restate any `DEC-N` rule (the contract's own rule).
2. **`README.md`**: update every reference to the old flow. That covers
   `docs/ledger-findings.md` → `docs/ledger/`, the stored task status → `make tasks`,
   and task PRs to `develop` → task PRs to an epic. Keep the README's Usenaut content.
3. **`docs/governance-harness.md`**: take the template's one-line change (the ledger is
   `docs/ledger/`, one file per entry).
4. **`docs/template-sync.md`** (new): the template repo, the commit `735d1cc`, the
   sync date 2026-12-09, and one table of every template path with its treatment:
   adopted, adapted (one line on what changed), or skipped (one line on why, citing the
   P-1209 preference where one applies). Then a short "How to sync next time" section:
   `git -C ~/.claude/skills/new-project diff 735d1cc..HEAD -- assets/`, then apply the
   table. Note H-1's upstream lesson (the template should ship `cargo … --workspace`) as
   an open upstream item.

## Non-scope

- Skills and agents (HS-03).
- New governance decisions, or any edit under `governance/`.
- Fixing the template upstream.

## Acceptance

- `grep -rn 'ledger-findings' --exclude-dir=target --exclude-dir=.claude/worktrees .` →
  matches only inside `docs/template-sync.md`, if it mentions the old path, and in
  `docs/specs/harness-sync.md` and `tasks/`.
- `grep -n 'Current work' AGENTS.md` → no output.
- `grep -nE 'make tasks|make ledger|make preferences|make entries-check' AGENTS.md` →
  all four present.
- `grep -nE 'epic-<slug>|Try it|Outside PR feedback|Decide unless torn' AGENTS.md` →
  all four present.
- `grep -n 'codegraph' AGENTS.md README.md` → no output.
- `grep -n '735d1cc' docs/template-sync.md` → present. Every path that
  `git -C ~/.claude/skills/new-project ls-tree -r --name-only 735d1cc assets/` lists has
  a row in the table. The reviewer checks this mechanically.
- `make check` → exit 0. The view-naming control (DEC-0) still passes.

## Context

- **Template source, pinned:** `git -C ~/.claude/skills/new-project show 735d1cc:assets/AGENTS.md`,
  and likewise `assets/README.md` and `assets/docs/governance-harness.md`.
- `AGENTS.md` is hand-written and must never be generated (DEC-0). It points at
  `governance/views/RULES.md` for rules and never copies one.
- Skipped and adapted items, with reasons: `docs/specs/harness-sync.md`, the
  "Approach" table. Preferences P-1209-* (HS-02).
- HS-03 may be running at the same time. Its files do not overlap with this task's.
  Describe the skills by their behaviour at `735d1cc`, not by reading HS-03's branch.
- Spec: `docs/specs/harness-sync.md`.

## Try it

    sed -n '/^## Working context/,/^## Commands/p' AGENTS.md   # → no "Current work"; the prefs-vs-preferences line
    grep -c '|' docs/template-sync.md                           # → one row per template path, plus the header
    make check                                                  # → exit 0
