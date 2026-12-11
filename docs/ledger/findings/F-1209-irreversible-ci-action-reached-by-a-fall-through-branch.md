---
id: F-1209-irreversible-ci-action-reached-by-a-fall-through-branch
kind: finding
title: 'Irreversible CI action reached by a fall-through branch'
date: '2026-12-09'
bin: '2'
---
### F-1209-irreversible-ci-action-reached-by-a-fall-through-branch — Irreversible CI action reached by a fall-through branch
- **Date:** 2026-12-09 (RL-02, PR #35)
- **Bin:** 2
- **Claim:** A workflow `run:` step that publishes (`gh release create`, a push, a deploy) is reached by an `else` or default branch, not by an explicit positive match on the mode and the tool's output. Here, publish ran unless `DRY_RUN` was exactly `true`, and any script output other than `existing` fell through to publishing; the tag check also used line-wise `grep`, so multi-line output passed it.
- **Action:** fixed in review (77f533c, d834d29): a `case` with an erroring `*)` branch, publish only on `"${DRY_RUN:-}" = false`, and a whole-string `[[ =~ ]]` tag check. Soft, no control yet.
- **Notes:** Three findings from two reviewers (one boundary, two code), all on one gate, logged as one sighting. A control would need to parse shell inside YAML, so it likely stays a reviewer brief item.
