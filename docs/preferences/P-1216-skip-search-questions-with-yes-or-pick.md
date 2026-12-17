---
id: P-1216-skip-search-questions-with-yes-or-pick
title: 'Skip search questions with yes or pick.'
date: '2026-12-16'
---
- **P-1216-skip-search-questions-with-yes-or-pick: Skip search questions with yes or pick.**
  Keep scripted runs predictable. On 2026-12-16 the user chose to skip title
  and extra search questions with either `--yes` or `--pick`, even on a terminal.
  Use the same title fallback as when nobody can answer. Keep the existing
  download checks. Choosing what to search or open grants no permission to download.
