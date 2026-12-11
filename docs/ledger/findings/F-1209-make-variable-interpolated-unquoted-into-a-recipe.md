---
id: F-1209-make-variable-interpolated-unquoted-into-a-recipe
kind: finding
title: 'Make variable interpolated unquoted into a recipe'
date: '2026-12-09'
bin: '2'
---
### F-1209-make-variable-interpolated-unquoted-into-a-recipe — Make variable interpolated unquoted into a recipe
- **Date:** 2026-12-09 (G-12, PR #40)
- **Bin:** 2
- **Claim:** A caller-supplied make variable (`BASE`) was written straight into a recipe's shell line (`git diff $(BASE)...HEAD`), so `BASE='x; touch f'` ran `touch`. Checkable: in `Makefile`, a variable documented as caller input (`?=` defaults) appears in a recipe only as a quoted shell variable (`"$$NAME"` via an exported target variable).
- **Action:** soft — fixed in review (exported `MUTANTS_BASE`, quoted). No control yet.
- **Notes:** L1 × I2 = 2 for a single-user repo; logged for the pattern. A make function passed on the command line (`BASE=$(shell …)`) still expands: make's own behaviour, accepted at L1 × I1.
