---
id: F-1209-python-assert-used-for-type-narrowing-in-non-test-code
kind: finding
title: 'Python assert used for type narrowing in non-test code'
date: '2026-12-09'
bin: '1'
---
### F-1209-python-assert-used-for-type-narrowing-in-non-test-code — Python assert used for type narrowing in non-test code
- **Date:** 2026-12-09 (RL-02, PR #35)
- **Bin:** 1
- **Claim:** A non-test Python module uses `assert x is not None` to satisfy the type checker. Ruff's `S101` catches it.
- **Action:** fixed in review (a91c887, parse once and return `None`). If it recurs, enable `S101` for `scripts/` and `controls/` in ruff rather than a ledger control.
