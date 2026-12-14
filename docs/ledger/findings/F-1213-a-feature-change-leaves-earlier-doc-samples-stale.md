---
id: F-1213-a-feature-change-leaves-earlier-doc-samples-stale
kind: finding
title: 'A feature change leaves earlier doc samples stale'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-feature-change-leaves-earlier-doc-samples-stale — A feature change leaves earlier doc samples stale
- **Date:** 2026-12-13 (TP-11, #132)
- **Bin:** 2
- **Claim:** name rescue (TP-05) changed the output of the README's existing `get --pick` and `why` samples (a new `step r` line, row 1 scoring 55 not 37), and of `tryit/README.md`'s spam-flag demo, but neither was refreshed when it merged; the README still said its scores were real. Checkable: README samples marked as real output are re-run against the fixture server in CI (or by a script the gate runs) and diffed, with only declared renames allowed.
- **Action:** soft — the README samples were refreshed in TP-11; `tryit/README.md`'s stale spam-flag sentence is left for the human.
