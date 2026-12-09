---
id: F-1209-toolchain-probing-ci-action-runs-outside-the-devshell
kind: finding
title: 'Toolchain-probing CI action runs outside the devShell'
date: '2026-12-09'
bin: '2'
---
### F-1209-toolchain-probing-ci-action-runs-outside-the-devshell — Toolchain-probing CI action runs outside the devShell
- **Date:** 2026-12-09 (CI-01, PR #18)
- **Bin:** 2
- **Claim:** A GitHub Action step that inspects the toolchain (here `Swatinem/rust-cache@v2`, which keys on `rustc -vV`) runs on the runner's preinstalled tools instead of the flake's. Checkable: every such action in `.github/workflows/` sets `cmd-format: nix develop --command {0}` or an equivalent.
- **Action:** soft — noted, no control yet. Fixed in round 1 with `cmd-format`.
- **Notes:** Effect is a stale cache key after a flake.lock bump (slower CI), never a false pass. Same family as P-1209-nix-only-no-containers: every tool comes from the flake.
