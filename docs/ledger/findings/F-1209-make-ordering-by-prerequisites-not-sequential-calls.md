---
id: F-1209-make-ordering-by-prerequisites-not-sequential-calls
kind: finding
title: 'Make ordering by prerequisites, not sequential calls'
date: '2026-12-09'
bin: '3'
---
### F-1209-make-ordering-by-prerequisites-not-sequential-calls — Make ordering by prerequisites, not sequential calls
- **Date:** 2026-12-09 (CI-01, PR #18)
- **Bin:** 3
- **Claim:** A target whose stages must run in order lists them as prerequisites, which `make -j` runs in parallel, instead of sequential `$(MAKE)` calls like `check`.
- **Action:** taste — fixed for `harness`, declined for `controls: lint fitness` (no stage depends on another; nothing uses `-j`).
- **Notes:** No control: nothing here runs `make -j`.
