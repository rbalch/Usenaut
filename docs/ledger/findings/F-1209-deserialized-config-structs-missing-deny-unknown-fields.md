---
id: F-1209-deserialized-config-structs-missing-deny-unknown-fields
kind: finding
title: 'Deserialized config structs missing deny_unknown_fields'
date: '2026-12-09'
bin: '2'
---
### F-1209-deserialized-config-structs-missing-deny-unknown-fields — Deserialized config structs missing deny_unknown_fields
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 2
- **Claim:** A `#[derive(Deserialize)]` struct that models a user-edited file (`config.toml`, `secrets.toml`, `prefs/*.toml`) lacks `#[serde(deny_unknown_fields)]`. This is greppable.
- **Action:** soft — fixed in review (the secrets structs had it missing while config and prefs had it).
