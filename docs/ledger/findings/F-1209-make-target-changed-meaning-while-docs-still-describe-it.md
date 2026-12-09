---
id: F-1209-make-target-changed-meaning-while-docs-still-describe-it
kind: finding
title: 'Make target changed meaning while docs still describe it'
date: '2026-12-09'
bin: '2'
---
### F-1209-make-target-changed-meaning-while-docs-still-describe-it — Make target changed meaning while docs still describe it
- **Date:** 2026-12-09 (CI-01, PR #18)
- **Bin:** 2
- **Claim:** A Makefile target keeps its name while the commands it runs change, and the hand-written docs that describe it (AGENTS.md, README.md, an agent file) are left stating the old commands. Checkable: compare `make -n <target>` before and after against each doc line that names the target.
- **Action:** soft — noted, no control yet. Fixed in round 1 by restoring `controls: lint fitness` and adding a `fitness` target.
- **Notes:** CI-01 dropped `lint` from `controls` so the `harness` job would not repeat Rust lint; `make controls` then passed on the fitness scripts alone while three docs said it ran fmt, clippy, ruff and ty. Risk to reviewers, who run `make controls`. Related in spirit to F-1209-docs-cite-config-behaviour-the-adaptation-removed (Bin 3), but this one is mechanically checkable.
