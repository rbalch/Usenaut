---
id: F-1209-external-cli-failure-escapes-as-a-raw-traceback
kind: finding
title: 'External CLI failure escapes as a raw traceback'
date: '2026-12-09'
bin: '2'
---
### F-1209-external-cli-failure-escapes-as-a-raw-traceback — External CLI failure escapes as a raw traceback
- **Date:** 2026-12-09 (HS-01, PR #6)
- **Bin:** 2
- **Claim:** A script that shells out to an external CLI (here `gh` in `scripts/task-status.py` `pr_index`, `check=True`) lets a non-zero exit escape as an uncaught `CalledProcessError` traceback and discards the tool's stderr, so the real cause (offline, unauthenticated) is hidden. Checkable: every `subprocess.run(..., check=True)` sits under a handler that exits with the tool's stderr.
- **Action:** soft — noted, no control yet. The code is verbatim template; the fix belongs upstream in new-project.
- **Notes:** Fails closed (non-zero, no false "ready" list), so not blocking. Both reviewers found it independently. Usenaut's own edges will shell out or call HTTP; watch for the same shape there.
