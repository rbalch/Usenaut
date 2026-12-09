---
id: F-1209-panic-used-to-sidestep-the-enabled-clippy-expect-used-lint
kind: finding
title: 'panic! used to sidestep the enabled clippy::expect_used lint'
date: '2026-12-09'
bin: '1'
---
### F-1209-panic-used-to-sidestep-the-enabled-clippy-expect-used-lint — panic! used to sidestep the enabled clippy::expect_used lint
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 1
- **Claim:** Non-test code calls `unwrap_or_else(|e| panic!(..))` (or similar) where `.expect()` would trip an enabled lint. `clippy::panic` catches it.
- **Action:** fixed in review (the panicking `Default` was removed). If it recurs, add `panic = "warn"` to `[workspace.lints.clippy]` rather than a ledger control.
- **Notes:** Both reviewers first rated it acceptable or taste, and the orchestrator overruled them. Reviewers rationalise a well-commented lint dodge, so it is worth adding to the reviewer brief.
