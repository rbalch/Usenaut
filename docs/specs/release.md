# release: a CalVer release on every merge to main, consumable by a NixOS flake

## Goal

Every merge to `main` cuts a release with no manual step. CI builds the flake on
x86_64-linux and aarch64-linux, computes a CalVer tag from the merge commit's UTC date
(`v2026.12.9`, then `v2026.12.9.2` for a second release that day), and publishes a
GitHub release with generated notes. The flake exports an overlay and a NixOS module, so
the human's NixOS boxes add Usenaut as a flake input, set
`programs.usenaut.enable = true`, and update with `nix flake update usenaut`. A built
`usenaut --version` names the release it came from.

## Approach

```
develop ──PR──▶ main ──push──▶ release.yml
                                 ├─ build (x86_64-linux, ubuntu-latest)      nix build, nix flake check,
                                 ├─ build (aarch64-linux, ubuntu-24.04-arm)  ./result/bin/usenaut --version
                                 └─ release (needs both builds)
                                      scripts/release-tag.py → "new vX" | "existing vX"
                                      new: gh release create vX --target <sha> --generate-notes
                                      existing: no-op (a re-run never double-releases)

(one-off, RL-02 PR only) dry run proved the pipeline; release builds now run on main only
```

- **The version comes from the commit, not from a file.** Nothing commits back to `main`.
  The flake derives its package version from `self.lastModifiedDate` (the commit's UTC
  date, `YYYYMMDDhhmmss`), as `YYYY.M.D` without zero-padding, and passes
  `"<version> (<short rev>)"` to the build. The CLI prints that string for
  `--version`. A plain `cargo build` prints `<CARGO_PKG_VERSION>-dev`. The tag script
  reads the same commit date, so the tag and the binary agree on the day. Same-day
  releases differ in the tag's `.N` suffix and in the binary's rev.
- **No binary cache, no release assets.** The release is a tag, generated notes, and proof
  that both architectures build. The boxes build from source. That takes minutes:
  the former CI `nix-build` job took about 3.5 minutes on 2026-12-09. Cachix can be added later
  with one CI step, one secret and two lines of NixOS config, with no other changes.
- **The dry run was a one-off proof.** `workflow_dispatch` works only once the workflow is
  on the default branch, and `main` holds only the scaffold, so the RL-02 PR proved the
  pipeline with a dry run on `pull_request`. By the human's decision (2026-12-09) release
  builds now run only on `main`; the trigger and dry-run mode were removed.
- Two tasks with disjoint files, so they can run in parallel.

## Out of scope

- Cachix or any other binary cache. Static or musl tarballs, and any other release
  asset.
- A home-manager module, and any declarative `config.toml`. Config, secrets and prefs
  stay hand-managed in `~/.config/usenaut/`.
- Branch protection on `main`, changelog files, `cargo publish`.
- An aarch64 job in the regular CI (`ci.yml`). Only the release workflow builds ARM.
- The MCP server's reported version (it does not exist yet).

## Decisions

- Versions are CalVer per merge, derived from the merge commit's UTC date, with no bump
  commits (asked in planning, 2026-12-09;
  `P-1209-releases-are-calver-tags-cut-on-every-merge-to-main`, pending in a chore PR).
- The NixOS boxes build from source, and Cachix is deferred (asked in planning;
  `P-1209-nixos-boxes-build-usenaut-from-source`, pending).
- Releases build x86_64-linux and aarch64-linux (asked in planning).
- The flake exports `overlays.default` and `nixosModules.default`
  (`programs.usenaut.{enable,package}`). There is no home-manager module (asked in planning).
- A same-day release gets a `.N` suffix, starting at `.2` (planner's choice).
- Release notes come from GitHub's `--generate-notes` (PR titles), not git-cliff
  (planner's choice).
- The tag script is Python with a pytest suite, the same pattern as
  `scripts/task-status.py` (planner's choice: a bash script would have no test runner in
  the flake).
- No ADR: once the human picked CalVer, deriving the version from the commit date was the
  only approach that avoids bot commits.

## Tasks

| ID | Title | Depends on | After it merges |
|---|---|---|---|
| RL-01 | CalVer stamping, overlay and NixOS module | none | `nix build && ./result/bin/usenaut --version` → `usenaut 2026.12.9 (abc1234)`. `nix flake check` passes a check that the module puts the package on PATH. The README has a paste-able snippet for the boxes' flake. |
| RL-02 | Release workflow and tag script | none | `python scripts/release-tag.py` prints the next tag for HEAD. The RL-02 PR's one-off dry run passed the build and release jobs on both architectures (`dry run: would tag v…`); the workflow then runs only on `main`. |

RL-01 and RL-02 have disjoint `files` and can run in parallel. RL-02's build job runs
`nix flake check` and the version check, and these pass with or without RL-01: before
RL-01, the version line is `usenaut 0.1.0`, and the check only requires the `usenaut `
prefix.

**Overlap:** G-01 (`epic-get`) rewrites `crates/usenaut-cli/src/lib.rs`, the file where
`--version` lives today, and its brief keeps `--version`. RL-01 changes only the version
string. Whichever lands second rebases, and the version must come from the RL-01 helper.

## Open questions

- Add Cachix once a from-source compile on the boxes starts to annoy. Owner: the human.
- Branch protection on `main`, and whether the release builds become required. Owner:
  the human.

## Epic branch

`epic-release`, cut from `develop` once this spec merges. The first real release
happens when `develop` (with this epic landed) is merged to `main` by the human.
