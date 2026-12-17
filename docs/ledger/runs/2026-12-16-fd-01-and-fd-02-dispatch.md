---
date: '2026-12-16'
title: 'FD-01 and FD-02 dispatch'
updates: []
sights:
  - F-1209-task-scope-states-a-rule-looser-than-the-code-must
  - H-1214-a-change-on-purpose-list-misses-an-assertion-scope-forces
  - H-1213-a-criterion-s-example-breaks-its-own-precondition
  - F-1213-a-fixed-column-is-narrower-than-the-longest-value-it-shows
  - H-1213-a-try-it-s-demo-data-cannot-show-the-behaviour
---
### FD-01 and FD-02 dispatch
- F-1209-task-scope-states-a-rule-looser-than-the-code-must. FD-01 promised unchanged film output even when the two commands disagreed. The user chose the corrected query and the old warning order. An empty search ends with no results and may still show warnings.
- H-1214-a-change-on-purpose-list-misses-an-assertion-scope-forces. Both the initial request and a later refinement check the same offline warning. The brief only named the first check.
- H-1213-a-criterion-s-example-breaks-its-own-precondition. The existing helper supplied a data path, used absolute destinations and filtered stderr. The new test must omit both home paths, use a tilde and check raw stderr. A shared movie path also cannot prove which row downloaded. Check its hash or unique size.
- F-1213-a-fixed-column-is-narrower-than-the-longest-value-it-shows. FD-02 allowed one digit for seconds. At 80 columns the final letter disappears at 10 seconds. Measure the full suffix and test the transition.
- H-1213-a-try-it-s-demo-data-cannot-show-the-behaviour. The FD-02 demo used a command from FD-01 and ran before the screen opened. Drawing a preset status also misses the live update. Pausing the local fixture during a refinement showed the old static message until the reply. Check movement and clearing there.
- **Preferences:** P-1214-codex-questions-use-the-native-picker. The user specified the blocking Codex CLI menu and used it to settle both briefs.
