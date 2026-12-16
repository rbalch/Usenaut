---
date: '2026-12-16'
title: 'FD-06 question review'
updates:
  - F-1209-task-scope-states-a-rule-looser-than-the-code-must
  - H-1213-a-criterion-s-example-breaks-its-own-precondition
sights:
  - F-1216-a-prompt-reports-defaults-in-place-of-search-facts
  - F-1216-an-unreadable-option-still-accepts-a-key
  - F-1216-an-episode-search-hides-its-own-season
  - F-1216-an-unanswered-question-advances-the-counter
  - F-1216-a-fixed-choice-loses-its-provider-label
  - F-1216-a-prompt-test-misses-a-disabled-action
  - H-1216-a-tool-runs-a-test-change-in-the-wrong-checkout
  - H-1214-a-stub-red-hides-a-wrong-acceptance-assertion
---
### FD-06 question review
- F-1216-an-unreadable-option-still-accepts-a-key. Bin 2. An unreadable option still accepts a key.
- F-1216-an-episode-search-hides-its-own-season. Bin 2. An episode search hides its own season.
- F-1216-an-unanswered-question-advances-the-counter. Bin 2. An unanswered question advances the counter.
- F-1216-a-fixed-choice-loses-its-provider-label. Bin 2. A fixed choice loses its provider label.
- F-1216-a-prompt-test-misses-a-disabled-action. Bin 2. A prompt test misses a disabled action.
- H-1216-a-tool-runs-a-test-change-in-the-wrong-checkout. Verify the working directory after uv changes it.
- H-1214-a-stub-red-hides-a-wrong-acceptance-assertion. The Fargo fixture lacked a movie lookup and the season assertion expected the wrong query case. Both corrected inputs still failed against the stubs.
- F-1209-task-scope-states-a-rule-looser-than-the-code-must. Same planning batch. FD-07 needs a way to handle missing history and incomplete season scans before showing a count or asking for confirmation. The plan also named a pick variant that does not exist.
- H-1213-a-criterion-s-example-breaks-its-own-precondition. The FD-07 walkthrough saves its only new fixture episode before capturing a positive confirmation. Capture the prompt before downloading and preserve the second run to test history.
- F-1216-an-unreadable-option-still-accepts-a-key. The first layout fix also refused a valid question at 240 columns because the prompt width stayed capped at 94 cells. Check long words after a resize as well as activation in narrow panes.
- F-1216-a-prompt-reports-defaults-in-place-of-search-facts. Second case. While preserving the requested season, the whole-show loop lost all later season counts. L2 × I2. A Fargo fixture searched seasons one through five but listed only season one in the next prompt. Check all the count entries after the first match.
