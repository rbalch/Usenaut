---
date: '2026-12-16'
title: 'FD-10 core coverage'
updates: []
sights:
  - F-1209-code-path-survives-its-own-removal
  - F-1209-code-path-survives-its-own-removal
  - H-1216-a-mutation-filter-selects-extra-field-deletions
---
### FD-10 core coverage

- F-1209-code-path-survives-its-own-removal. At 7942a58 the core tests missed 176 changes. The reviewer proved 26 failed CLI tests and seven preserved behavior. PR #178 covers the other 143 with 42 focused tests across agent choices, search records, metadata, release dates, aliases, season planning and bulk checks. Two separate timeouts came from edits that kept the alias search at the same match.
- F-1209-code-path-survives-its-own-removal. Two runtime checks still passed after the first test changes because a short result looked like the expected release. Give the short result a distinct name. The reviewer confirmed all 143 failures on the final commit.
- H-1216-a-mutation-filter-selects-extra-field-deletions. The independent run also selected 12 field changes. Five failed and seven passed the filtered tests. Four of those seven failed the full epic tests, one failed a CLI test and two preserved behavior. The extra cases explain exit 2.
