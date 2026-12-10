---
id: F-1209-report-recomputes-a-decision-another-module-owns
kind: finding
title: 'Report recomputes a decision another module owns'
date: '2026-12-09'
bin: '2'
---
### F-1209-report-recomputes-a-decision-another-module-owns — Report recomputes a decision another module owns
- **Date:** 2026-12-09 (G-09, PR #34)
- **Bin:** 2
- **Claim:** A diagnostic or summary re-derives a decision another module makes (here: where credentials come from) with its own logic instead of asking that module, so the two disagree. Doctor said "mixed" when both env vars and a file were present, but the loader takes both values from the environment. Checkable: the report's answer is produced by, or tested against, the deciding module's own function.
- **Action:** soft — fixed in review (doctor decides from the env count, matching the loader; a test pins both-env-plus-file). No control yet.
- **Notes:** Likely to recur where `why`, history or MCP summaries describe ranking or config decisions (G-06, `tui-and-mcp`).
