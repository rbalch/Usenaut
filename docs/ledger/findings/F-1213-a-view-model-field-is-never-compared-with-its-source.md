---
id: F-1213-a-view-model-field-is-never-compared-with-its-source
kind: finding
title: 'A view-model field is never compared with its source'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-view-model-field-is-never-compared-with-its-source — A view-model field is never compared with its source
- **Date:** 2026-12-13 (TP-04, #121)
- **Bin:** 2
- **Claim:** `shortlist_model` copied each row's `reason` and `suspicious` from the session, but no test compared the model with the session, so setting either to `None` passed every test. Checkable: every field a view model copies from a core accessor has a test asserting it equals that accessor for each row.
- **Action:** soft — fixed in TP-04 with a per-row mirror test.
