---
id: F-1209-docs-cite-config-behaviour-the-adaptation-removed
kind: finding
title: 'Docs cite config behaviour the adaptation removed'
date: '2026-12-09'
bin: '3'
---
### F-1209-docs-cite-config-behaviour-the-adaptation-removed — Docs cite config behaviour the adaptation removed
- **Date:** 2026-12-09 (HS-04, PR #10)
- **Bin:** 3
- **Claim:** AGENTS.md, merged from the template, told the user to keep `GH_TOKEN` in `.envrc.local`; Usenaut's `.envrc` is only `use flake` and never loads it, so `gh` would silently stay unauthenticated. Whether prose truthfully describes a file's runtime behaviour is not machine-checkable in general.
- **Action:** fixed in review (reworded: export it in your shell or use `gh auth login`).
- **Notes:** The reviewer proposed Bin 2. Kept at 3: a path-exists check would not have caught it, since `.envrc.local` is a personal ignored file whose absence is normal.
