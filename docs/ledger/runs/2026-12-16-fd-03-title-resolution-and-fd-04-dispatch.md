---
date: '2026-12-16'
title: 'FD-03 title resolution and FD-04 dispatch'
updates:
  - H-1214-a-change-on-purpose-list-misses-an-assertion-scope-forces
  - H-1213-a-criterion-s-example-breaks-its-own-precondition
  - F-1209-task-scope-states-a-rule-looser-than-the-code-must
sights:
  - F-1216-a-title-correction-picks-a-different-film-from-the-lookup
---
### FD-03 title resolution and FD-04 dispatch
- F-1216-a-title-correction-picks-a-different-film-from-the-lookup. Bin 2. Compare the film ID across caller and provider. Count the direct and correction paths once because they share the same first-hit assumption. Both regressions failed before the fix and after planting the old choice. They now require the released 2024 hit, the selected runtime and no extra title query.
- H-1214-a-change-on-purpose-list-misses-an-assertion-scope-forces. Same plan as the earlier dispatch. The movie test expected no TV lookup. It now checks one show search and no episode calls. FD-04 replaces both stand-in alias expectations. Preserve direct season tests.
- H-1213-a-criterion-s-example-breaks-its-own-precondition. The plain interaction needs terminal input even when the screen stays off. A long heading clips at 140 columns, so check full text with a shorter reason. Use an isolated history, the fixture TMDB key and bounded waits. A duplicate metadata table in the first FD-03 test setup failed before lookup. The corrected harness passed.
- F-1209-task-scope-states-a-rule-looser-than-the-code-must. The request explanation needs its own method because reason(index) already explains a candidate. FD-04 must keep the selected show, year, limits and ignored notices when opening a season. Count queries separately from pages. The user chose existing read-only history for series listings and all navigation checks. Live timing remains a human check.
- **Preferences**. P-1216-use-the-first-released-title-match and P-1216-listings-leave-history-unchanged.
