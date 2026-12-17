---
date: '2026-12-16'
title: 'FD-09 terminal coverage'
updates: []
sights:
  - F-1209-code-path-survives-its-own-removal
  - F-1209-code-path-survives-its-own-removal
  - H-1216-a-cli-test-inherits-user-settings-for-a-valid-request
  - H-1216-a-test-reuses-a-live-download-url
  - H-1216-a-terminal-test-can-wait-forever
  - H-1216-a-test-fails-before-it-reaches-the-changed-code
  - H-1216-a-filtered-test-command-passes-with-zero-tests
---
### FD-09 terminal coverage

- F-1209-code-path-survives-its-own-removal. The epic run missed 58 changes in terminal handling. PR #176 covers stderr width, plain and screen questions, key handling, progress, bulk choices and confirmation. The private question receiver stays open during use, so always reporting it open had the same effect. Three other changes stalled while waiting for an answer.
- F-1209-code-path-survives-its-own-removal. In the first fix round a general history warning satisfied the check for a specific bulk warning. Require the actual reason.
- H-1216-a-cli-test-inherits-user-settings-for-a-valid-request. The width probe passed a synthetic credential and the shell setting to its child. Clear the environment and set the shell. The repeated probe saw no marker.
- H-1216-a-test-reuses-a-live-download-url. Review found the captured host on a replacement Dune page. Route the page to the local server. The ordinary path quit without fetching.
- H-1216-a-terminal-test-can-wait-forever. A stalled client outlasted the frame deadline. Bound each child and cleanup command.
- H-1216-a-test-fails-before-it-reaches-the-changed-code. Two apparent catches failed waiting for a question. The reviewer reproduced both misses. Test the plain answer and the repeated rows in memory. Wait for a resized frame before Escape and repeat only a visible quit action. Three stress runs passed. The reviewer confirmed all 58 failures, including 32 on the revised tests.
- H-1216-a-filtered-test-command-passes-with-zero-tests. The user chose to check both packages. Require at least one matching pass in each and propagate Cargo errors.
