---
date: '2026-12-09'
title: 'harness-fixes develop sync triage'
updates: []
sights: [F-1209-make-target-changed-meaning-while-docs-still-describe-it]
---
### harness-fixes develop sync triage
- F-1209-make-target-changed-meaning-while-docs-still-describe-it: merging develop (CI-01) into epic-harness-fixes put HF-01's `cargo test --workspace control_` inside `fitness`, so the `harness` target's comment ("none of the Rust lint or tests") went false. Comment fixed in this check-in. An independent sighting: a different target, and a different change made it false (a merge of two epics, not one task).
- Follow-up, not fixed: the CI `harness` job now compiles the Rust workspace with no Rust cache step (CI time only, L4 × I1 = 4). Named in the landing PR.
- **Preferences:** none
