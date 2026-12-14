---
id: F-1213-a-schema-parser-skips-a-section-it-cannot-read
kind: finding
title: 'A schema parser skips a section it cannot read'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-schema-parser-skips-a-section-it-cannot-read — A schema parser skips a section it cannot read
- **Date:** 2026-12-13 (TP-09, #128)
- **Bin:** 2
- **Claim:** history's migration split `schema.sql` at `-- @@ version N` markers and skipped a part whose marker did not parse, yet still set `user_version` to the new version, so a database could claim v2 without its tables and never be repaired. Checkable: a parser of versioned or sectioned input that the program writes state from errors on an unreadable section, tested with a malformed marker the other checks would not catch.
- **Action:** soft — fixed in TP-09 (`schema_parts` errors on a bad, out-of-order or missing part).
