---
date: '2026-12-16'
title: 'FD-07 bulk review'
updates: []
sights:
  - F-1216-a-repeated-key-approves-two-steps
  - F-1216-a-partial-scan-becomes-complete-when-a-result-opens
  - F-1216-the-floor-screen-omits-the-audio-preference
  - F-1216-a-prompt-reports-defaults-in-place-of-search-facts
  - F-1216-a-second-search-updates-only-the-visible-ranking
  - F-1216-a-queued-key-confirms-a-hidden-choice
  - F-1209-code-path-survives-its-own-removal
  - H-1214-a-stub-red-hides-a-wrong-acceptance-assertion
---
### FD-07 bulk review
- F-1216-a-repeated-key-approves-two-steps. Bin 2. A repeated key approves two steps.
- F-1216-a-partial-scan-becomes-complete-when-a-result-opens. Bin 2. A partial scan becomes complete when a result opens.
- F-1216-the-floor-screen-omits-the-audio-preference. Bin 2. The floor screen omits the audio preference.
- F-1216-a-prompt-reports-defaults-in-place-of-search-facts. Third case. The question still offered a scan after the first season and a whole-show search had supplied full coverage. The initial results reached the record after the question. L3 × I2. The missing facts in the three cases come from different stages. The prompt renderer cannot recover a missing rule query, a lost per-season count or a late coverage record. Ask the control author to assess a behavioral check.
- F-1216-a-second-search-updates-only-the-visible-ranking. Second case. The extra query found two episodes but the all-season plan lost them. Starting from an episode also lost rows when the corresponding season search was empty. L3 × I3. Preserve first sources through the handoff and check the actual picks.
- F-1216-a-queued-key-confirms-a-hidden-choice. Second case. A blocked D command passed Enter to the ordinary plan and downloaded three fixture files. Guard the return path on history failure and with --yes.
- F-1209-code-path-survives-its-own-removal. Choosing the lowest score passed the initial suite because the candidates tied. Check an actual score difference as well as the separate shared-release tie.
- H-1214-a-stub-red-hides-a-wrong-acceptance-assertion. A coverage test failed during setup and the download fake lacked a local route. Repeat the revised tests on stubs and keep real sizes separate from scaled fixture downloads.
- **Preferences**. P-1216-verify-bulk-downloads-before-confirmation. Updated P-1214-mutation-testing-runs-once-per-epic-before-it-lands to use four jobs going forward.
- F-1216-a-partial-scan-becomes-complete-when-a-result-opens. The follow-up checked page traversal but missed short nonempty responses. A real CLI fixture reported six rows, supplied four and omitted E10. Inspect raw row counts before filtering or grouping.
