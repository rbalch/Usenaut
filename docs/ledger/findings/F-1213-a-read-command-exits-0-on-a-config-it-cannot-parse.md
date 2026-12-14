---
id: F-1213-a-read-command-exits-0-on-a-config-it-cannot-parse
kind: finding
title: 'A read command exits 0 on a config it cannot parse'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-read-command-exits-0-on-a-config-it-cannot-parse — A read command exits 0 on a config it cannot parse
- **Date:** 2026-12-13 (TP-03, #118)
- **Bin:** 2
- **Claim:** `prefs show behaviour` swallowed the parse error of a broken `config.toml` and printed nothing, exit 0, so a user checking their settings saw an empty but successful answer. Checkable: every command that reads a user file maps a parse failure to a non-zero exit, tested with a malformed file.
- **Action:** soft — fixed in TP-03: `show` fails with exit 2 and the path.
