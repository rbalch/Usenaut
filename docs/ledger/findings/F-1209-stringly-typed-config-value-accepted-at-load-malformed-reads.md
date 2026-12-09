---
id: F-1209-stringly-typed-config-value-accepted-at-load-malformed-reads
kind: finding
title: 'Stringly-typed config value accepted at load, malformed reads as unlimited'
date: '2026-12-09'
bin: '3'
---
### F-1209-stringly-typed-config-value-accepted-at-load-malformed-reads — Stringly-typed config value accepted at load, malformed reads as unlimited
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 3
- **Claim:** `bandwidth_limit = "banana"` loaded, and an accessor returned `None` (no limit) for a malformed value. Whether a field deserves a typed parse is a judgement call per field, and no machine check generalises it.
- **Action:** fixed in review (validated at load; the accessor returns `Result`). Taste, logged honestly.
