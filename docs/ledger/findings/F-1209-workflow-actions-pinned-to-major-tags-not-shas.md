---
id: F-1209-workflow-actions-pinned-to-major-tags-not-shas
kind: finding
title: 'Workflow actions pinned to major tags, not SHAs'
date: '2026-12-09'
bin: '1'
---
### F-1209-workflow-actions-pinned-to-major-tags-not-shas — Workflow actions pinned to major tags, not SHAs
- **Date:** 2026-12-09 (RL-02, PR #35)
- **Bin:** 1
- **Claim:** A job holding `contents: write` uses third-party actions pinned by major tag (`@v7`, `@v23`). A workflow linter such as zizmor flags it.
- **Action:** accepted; it matches `ci.yml`'s house style (L1 × I2 = 2). If it matters, add zizmor to the flake and the gate, not a ledger control.
