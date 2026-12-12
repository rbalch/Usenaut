---
id: F-1211-domain-logic-placed-in-the-cli-adapter
kind: finding
title: 'Domain logic placed in the CLI adapter'
date: '2026-12-11'
bin: '2'
---
### F-1211-domain-logic-placed-in-the-cli-adapter — Domain logic placed in the CLI adapter
- **Date:** 2026-12-11 (HTF-05 round 1, boundary review; HTF-01 round 1 noted the same shape)
- **Bin:** 2
- **Claim:** `cmd/indexer.rs` held the Easynews cross-check (`on_easynews`, which builds a `SearchQuery` from an NZB's largest file and counts rows, and `without_extension`, a filename rule), so the MCP adapter and HTF-06 would have had to repeat it. AGENTS.md: nothing interesting may live only in one adapter. Checkable: a CLI command module calls core functions and formats their results; it builds no `SearchQuery` and holds no parsing rule of its own.
- **Action:** soft — moved to core as `indexer::easynews_rows` in HTF-05.
- **Notes:** In HTF-01 the CLI `search` composes `effective_bar`, `bar_report` and `grade` itself. That is composition of core functions, not a rule of its own, so it is noted here, not counted.
