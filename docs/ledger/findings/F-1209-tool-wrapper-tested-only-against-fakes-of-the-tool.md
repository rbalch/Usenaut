---
id: F-1209-tool-wrapper-tested-only-against-fakes-of-the-tool
kind: finding
title: 'Tool wrapper tested only against fakes of the tool'
date: '2026-12-09'
bin: '2'
---
### F-1209-tool-wrapper-tested-only-against-fakes-of-the-tool — Tool wrapper tested only against fakes of the tool
- **Date:** 2026-12-09 (G-13, PR #44)
- **Bin:** 2
- **Claim:** A script whose job is driving an external tool (`scripts/red_proof.py` driving cargo and git) had every test replace the tool's build and run steps with fakes, so its central bug (cargo reusing the parent's build output, giving false "all fail") passed every test. Checkable: a script under `scripts/` that runs a subprocess has at least one test that runs the real tool on a small fixture.
- **Action:** soft — fixed in review with real-cargo tests on a tiny offline workspace. No control yet.
- **Notes:** The fakes were fine for parsing; the bug lived in the interaction with the tool's caching.
