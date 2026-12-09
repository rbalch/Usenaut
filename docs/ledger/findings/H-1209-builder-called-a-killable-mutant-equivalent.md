---
id: H-1209-builder-called-a-killable-mutant-equivalent
kind: harness
title: 'Builder called a killable mutant equivalent'
date: '2026-12-09'
bin: null
---
### H-1209-builder-called-a-killable-mutant-equivalent — Builder called a killable mutant equivalent
- **Date:** 2026-12-09 (G-02, first `make mutants` run on a task)
- **Claim:** Of 8 missed mutants the builder justified as equivalent, one was not (`scan_one` `used +=` → `-=` underflows and panics on `Show S05 E05 E06 E07`) and one was already caught (stale after the builder's own new tests). The reviewer disproved both by planting them.
- **Action:** soft — noted. The reviewer's check worked as intended.
- **Notes:** Re-run `make mutants` after adding tests and before writing equivalence notes; give each note the input that cannot distinguish it, not just the reasoning.
