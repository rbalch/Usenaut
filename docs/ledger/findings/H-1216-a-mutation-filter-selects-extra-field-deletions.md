---
id: H-1216-a-mutation-filter-selects-extra-field-deletions
kind: harness
title: 'A mutation filter selects extra field deletions'
date: '2026-12-16'
bin: null
---
### H-1216-a-mutation-filter-selects-extra-field-deletions — A mutation filter selects extra field deletions
- **Date** 2026-12-16 (FD-10, #178)
- **Claim** A targeted run includes field changes beyond the requested list. A test filter can miss them and the command exits 2.
- **Action** Match each requested change to a failure and compare extra cases with the complete run.
