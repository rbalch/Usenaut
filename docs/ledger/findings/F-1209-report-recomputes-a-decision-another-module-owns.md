---
id: F-1209-report-recomputes-a-decision-another-module-owns
kind: finding
title: 'Report recomputes a decision another module owns'
date: '2026-12-09'
bin: '3'
---
### F-1209-report-recomputes-a-decision-another-module-owns — Report recomputes a decision another module owns
- **Date:** 2026-12-09 (G-09, PR #34)
- **Bin:** 3 (re-binned 2026-12-10; was 2)
- **Claim:** A diagnostic or summary re-derives a decision another module makes (here: where credentials come from) with its own logic instead of asking that module, so the two disagree. Doctor said "mixed" when both env vars and a file were present, but the loader takes both values from the environment. Reviewer check (not machine-checkable, see Re-binned): the report's answer is produced by, or tested against, the deciding module's own function.
- **Action:** soft — fixed in review (doctor decides from the env count, matching the loader; a test pins both-env-plus-file). No control yet.
- **Notes:** Likely to recur where `why`, history or MCP summaries describe ranking or config decisions (G-06, `tui-and-mcp`).
- **Re-binned:** at the third sighting (G-06) control-author refused a control: no mechanical check tells a re-derived decision from legitimate use of the same inputs (the CLI's `preselected` marker, the `parse` command, and doctor's own accepted fix would all fire). It stays a reviewer prompt for any adapter, summary, `why` or MCP output, so later sightings do not re-dispatch control-author.
