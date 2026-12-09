---
id: HS-02
plan: harness-sync
title: Ledger and preferences, one file per entry
status: todo
depends_on: [HS-01]
files:
  - governance/scripts/log_entries.py
  - tests/governance/test_log_entries.py
  - docs/ledger/README.md
  - docs/ledger/TEMPLATES.md
  - docs/ledger/findings/*.md
  - docs/ledger/runs/*.md
  - docs/ledger-findings.md            # deleted
  - docs/preferences/TEMPLATES.md
  - docs/preferences/*.md
  - Makefile
  - .gitignore
  - .github/workflows/ci.yml
rules: [DEC-0]
---

## Goal

Move the ledger from one append-only file to the template's one-file-per-entry layout,
so parallel PRs never conflict on it and sighting counts are computed, not
hand-maintained. Add the preferences store, seeded with this plan's decisions, so
agents read settled choices before asking.

## Scope

1. Adopt `governance/scripts/log_entries.py` and `tests/governance/test_log_entries.py`
   verbatim from the template at `735d1cc`.
2. Adopt `docs/ledger/README.md`, `docs/ledger/TEMPLATES.md`,
   `docs/preferences/TEMPLATES.md`, and the `.gitkeep` files under `docs/ledger/findings/`,
   `docs/ledger/runs/` and `docs/preferences/`.
3. Migrate every entry in `docs/ledger-findings.md` to its own file under
   `docs/ledger/findings/`. That is F-1..F-5 (`kind: finding`, `bin` as recorded) and
   H-1, H-2 (`kind: harness`, `bin: null`). All were first seen on 2026-12-09, so the ids
   are `F-1209-<slug>` / `H-1209-<slug>`. The slug is the slugified title, at most 60
   characters, so shorten a title where needed while keeping its meaning. Keep each
   entry's Claim / What happened, Action, Notes and Lesson text. Drop the `Sightings:`
   line: counts now come from runs.
4. Add one run file for the T-01 review, `docs/ledger/runs/2026-12-09-t-01-2-triage.md`,
   titled `T-01 (#2) triage`. List F-1..F-5 and H-1 in `sights:` once each. H-2 was not
   seen in a review, so add a second run, `2026-12-09-ci-never-runs.md` (title
   `CI never runs`), that sights it.
5. Delete `docs/ledger-findings.md`. Leave other files that mention it alone (they are
   HS-03 and HS-04's). Note them in the PR body.
6. Seed three preferences under `docs/preferences/`, in the template's format, dated
   2026-12-09, each citing `docs/specs/harness-sync.md` as its source:
   - `P-1209-nix-only-no-containers`: Usenaut uses Nix for every tool. The template's
     container layer is skipped; no Docker, compose or devcontainer.
   - `P-1209-codegraph-deferred-for-usenaut`: codegraph is not used until someone
     checks it indexes Rust usefully. Builders skip `codegraph init`.
   - `P-1209-record-template-divergences`: every deliberate divergence from the
     new-project template is written down in `docs/template-sync.md` with its reason.
   Preferences are about how agents work in this repo. They are **not** the user's
   media taste, which lives in `~/.config/usenaut/prefs/`.
7. `Makefile`: add the template's `REFS ?=`, `ledger`, `preferences` and `entries-check`
   targets (with the REFS guard), add them to `.PHONY`, and make `check` run
   `entries-check` between `governance` and `test`. Update `check`'s help text to match.
8. `.gitignore`: add `build/` (where `make ledger` / `make preferences` write) if it is
   not already ignored.
9. `.github/workflows/ci.yml`: add a `Ledger entries` step running
   `nix develop --command make entries-check` after the governance step. Update the
   header comment's stage list to include `entries`.

## Non-scope

- Editing skills, agents, `AGENTS.md`, `README.md` or `docs/governance-harness.md` to
  point at the new ledger location (HS-03, HS-04).
- Changing any finding's bin or wording beyond the title shortening in Scope item 3.
- Authoring controls or decisions. No finding here has reached three sightings.

## Acceptance

- `uv run pytest tests/governance/test_log_entries.py -q` → exit 0, with the template's
  tests passing unmodified.
- `make entries-check` → exit 0.
- `make ledger` → exit 0, and `build/ledger.md` lists 7 entries (5 F, 2 H), each with
  1 sighting.
- `make preferences` → exit 0, and `build/preferences.md` lists the three P-1209 ids.
- `test ! -e docs/ledger-findings.md` → exit 0.
- Break a file on purpose (rename a finding so its MMDD does not match `date`), then
  `make entries-check` → non-zero exit with a message naming the file. Revert.
- `make check` → exit 0, and its output shows the `entries-check` stage ran.

## Context

- **Template source, pinned:** `git -C ~/.claude/skills/new-project show 735d1cc:assets/<path>`
  for every adopted file (`governance/scripts/log_entries.py`,
  `tests/governance/test_log_entries.py`, `docs/ledger/*`, `docs/preferences/*`,
  `Makefile`, `.github/workflows/ci.yml`). Do not read the working tree.
- `docs/ledger/TEMPLATES.md` is the format authority: frontmatter fields, id and slug
  rules, quoted dates, and `bin` as a quoted string or `null`.
- Usenaut's CI runs every step under `nix develop --command`. Keep that; do not take the
  template's `astral-sh/setup-uv` steps. CI has never run on this repo (H-2), so local
  `make check` is the real gate.
- HS-01 has already added the `tasks` target and `.gitignore` lines; extend the files
  without disturbing them.
- Spec: `docs/specs/harness-sync.md`.

## Try it

    make entries-check     # → exit 0
    make ledger            # → build/ledger.md: 7 rows, F-1209-* and H-1209-*, sightings 1
    make preferences       # → build/preferences.md: P-1209-nix-only-no-containers and two more
    ls docs/ledger-findings.md   # → No such file or directory
