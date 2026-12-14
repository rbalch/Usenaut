---
id: F-1213-an-enrichment-after-the-filters-fills-a-value-they-forbid
kind: finding
title: 'An enrichment after the filters fills a value they forbid'
date: '2026-12-13'
bin: '2'
---
### F-1213-an-enrichment-after-the-filters-fills-a-value-they-forbid — An enrichment after the filters fills a value they forbid
- **Date:** 2026-12-13 (TP-05, #120)
- **Bin:** 2
- **Claim:** the LLM name rescue applied after the hard filters, so a width-less row the filters kept could be rescued to `2160p` under a "not 4k" request, or to a blocked `cam` source, and scored as that. Checkable: any step that fills a field after the filters re-checks it with the same predicate the filter uses, tested with an excluded value.
- **Action:** soft — fixed in TP-05: `filter::allowed` discards such values through `resolution_excluded` and `source_blocked`, both shared with the filter.
- **Notes:** the LLM advises and never overrides a hard limit (AGENTS.md); this was that seam, reached by a new path.
