# ci-checks: named, parallel CI checks with working caches

## Goal

Every pull request shows separate, named checks: Rust lint, Rust build and test, the
governance harness, and the Nix package build. A failure in one does not hide the others.
Cargo and the Nix store are cached, so a run that changes one crate does not compile the
world from scratch, and the workspace dependencies are current, so every builder of the
`get` plan (docs/specs/get.md) writes against today's crate APIs.

## Approach

Today `.github/workflows/ci.yml` is one job, `make check`, run as sequential steps. It
already builds and tests (clippy compiles, `make test` runs `cargo test --workspace`,
`nix build` builds the package), but:

- `DeterminateSystems/magic-nix-cache-action@main` fails every run ("Unable to
  authenticate to FlakeHub"), so nothing Nix is cached, and nothing caches `target/`.
- Rust compiles three times: once for clippy, once for `cargo test`, and again inside
  `nix build`, whose `buildRustPackage` check phase reruns the test suite.
- The job stops at the first red step, so a clippy failure hides whether tests pass, and
  the PR shows one check.
- Actions are pinned to `@main` or to `checkout@v4`, which raises the Node 20
  deprecation warning.

The new workflow has four jobs that run side by side, each in the flake's devShell:

```
rust-lint     cargo fmt --check, cargo clippy -D warnings          (rust-cache)
rust-test     cargo build --workspace --all-targets, cargo test    (rust-cache)
harness       uv sync --locked, fitness controls, ruff, ty,
              views-check, governance, entries-check, pytest
nix-build     nix build   (doCheck = false: rust-test owns tests)
```

`make check` stays the single local gate, unchanged in meaning. The Makefile grows only
the targets the jobs need, so CI and a developer run the same commands.

In the same task, the workspace dependencies move to current releases. The ones the plan
declared are well behind: rmcp 0.8 (3.x current), reqwest 0.12 (0.13), rusqlite 0.37
(0.43), toml 0.9 (1.x), toml_edit 0.23 (0.25), ratatui 0.29 (0.30). T-01's code and
tests stay green on the new versions.

## Out of scope

- Branch protection and required-check settings on GitHub. Those are the human's to set
  once the new check names exist.
- `cargo deny`, `cargo audit`, coverage, release builds and publishing.
- Any change to what `make check` enforces.

## Decisions

- Parallel named jobs, not one fail-fast job (asked in planning, 2026-12-09;
  `P-1209-ci-runs-separate-named-jobs`, pending in a chore PR).
- CI ships as its own one-task plan ahead of `get`, so it reaches `develop` without
  waiting on a feature epic, and the dependency bump rides with it (planner's choice).
- Nix store caching moves off the FlakeHub-backed magic-nix-cache to a plain
  GitHub-cache action; the builder picks it and records why in the PR.
- Actions are pinned to release tags (checkout v7, nix-installer-action v23,
  rust-cache v2), not `@main`.

## Tasks

| ID | Title | Depends on | After it merges |
|---|---|---|---|
| CI-01 | Parallel CI jobs, caching, current dependencies | none | Plumbing. `gh pr checks <n>` on any PR lists four named checks; a second push of a one-line change finishes faster than the first. |

## Open questions

- Which of the four checks become required on `develop` and `main`. Owner: the human,
  in GitHub settings, after CI-01 lands.

## Epic branch

`epic-ci-checks`, cut from `develop` once this spec merges.
