---
date: '2026-12-16'
title: 'FD-05 search review and FD-06 dispatch'
updates:
  - F-1209-task-scope-states-a-rule-looser-than-the-code-must
  - H-1213-a-criterion-s-example-breaks-its-own-precondition
sights:
  - F-1216-a-queued-key-confirms-a-hidden-choice
  - F-1216-a-known-first-volume-hides-new-archive-parts
  - F-1216-a-second-search-updates-only-the-visible-ranking
  - F-1216-a-prompt-reports-defaults-in-place-of-search-facts
  - F-1216-a-season-search-reuses-another-season-s-facts
  - F-1216-a-new-model-client-forgets-a-prior-outage
  - F-1216-the-transport-changes-a-generated-query
  - F-1216-a-wait-screen-hides-the-next-model-job
  - F-1216-a-move-label-hides-its-result
  - F-1216-an-advice-prompt-repeats-an-uploader-identifier
  - H-1210-fixture-changed-after-the-red-commit-went-unreported
---
### FD-05 search review and FD-06 dispatch
- F-1216-a-queued-key-confirms-a-hidden-choice. Bin 2. A queued key confirms a hidden choice.
- F-1216-a-known-first-volume-hides-new-archive-parts. Bin 2. A known first volume hides new archive parts.
- F-1216-a-second-search-updates-only-the-visible-ranking. Bin 2. A second search updates only the visible ranking.
- F-1216-a-prompt-reports-defaults-in-place-of-search-facts. Bin 2. A prompt reports defaults in place of search facts.
- F-1216-a-season-search-reuses-another-season-s-facts. Bin 2. A season search reuses another season’s facts.
- F-1216-a-new-model-client-forgets-a-prior-outage. Bin 2. A new model client forgets a prior outage.
- F-1216-the-transport-changes-a-generated-query. Bin 2. The transport changes a generated query.
- F-1216-a-wait-screen-hides-the-next-model-job. Bin 2. A wait screen hides the next model job.
- F-1216-a-move-label-hides-its-result. Bin 2. A move label hides its result.
- F-1216-an-advice-prompt-repeats-an-uploader-identifier. Second case. This time a filename contained another row’s uploader alias. Recheck earlier samples against all known aliases as results arrive. L2 × I2.
- H-1210-fixture-changed-after-the-red-commit-went-unreported. The above-bar guard used a different fixture at review. The exact test passed on the original stubs and caught a deliberate regression. The corrected outage assertion failed on the first implementation.
- F-1209-task-scope-states-a-rule-looser-than-the-code-must. Same plan. Keep the original pages when opening a season. Ask about ambiguity once. Define invalid choices, failed metadata lookups and terminal shutdown. The user chose to skip search questions for both explicit flags.
- H-1213-a-criterion-s-example-breaks-its-own-precondition. Same plan. Use an isolated terminal and check the child exit and download directories. Preserve separate scripts for the search and question runs.
- **Preferences**. P-1216-skip-search-questions-with-yes-or-pick.
- F-1216-a-second-search-updates-only-the-visible-ranking. Count the refined cap case in the same session change. The initial fix showed the newly eligible 1080p episode but retried the empty first query after its signature expired. L2 × I3. The fixture accepted the renewed signature from the actual source and returned one file. The film and archive tests also retain the first move after a cap change.
