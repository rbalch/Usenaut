---
id: F-1209-code-path-survives-its-own-removal
kind: finding
title: 'Code path survives its own removal'
date: '2026-12-09'
bin: '2'
---
### F-1209-code-path-survives-its-own-removal — Code path survives its own removal
- **Date:** 2026-12-09 (G-01, PR #30)
- **Bin:** 2
- **Claim:** A new branch or step of a function can be deleted with the whole suite still green, because its tests only reach early exits or the aggregate case. Checkable by mutation: replace the step with a no-op and expect a red test (cargo-mutants would find these mechanically).
- **Action:** soft — fixed in review with tests that the reviewer's plants turned red. No control yet.
- **Notes:** Round 1: `search_all`'s merge (`rows.extend`, page update) could be removed. Round 2: making any single required field optional again passed, because the negative bodies lacked several keys at once. If it reaches three, consider wiring cargo-mutants into a target before writing a bespoke control.
