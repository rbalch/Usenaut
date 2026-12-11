---
id: F-1209-one-library-bound-under-two-names-in-one-nix-block
kind: finding
title: 'One library bound under two names in one Nix block'
date: '2026-12-09'
bin: '3'
---
### F-1209-one-library-bound-under-two-names-in-one-nix-block — One library bound under two names in one Nix block
- **Date:** 2026-12-09 (RL-01, PR #36)
- **Bin:** 3
- **Claim:** A new `lib = nixpkgs.lib;` binding sat beside existing `pkgs.lib.*` uses in the same `let` block. That is taste: both names are the same attribute set.
- **Action:** fixed in review (773f749). No control.
