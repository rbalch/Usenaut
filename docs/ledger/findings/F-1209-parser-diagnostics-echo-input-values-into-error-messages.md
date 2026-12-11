---
id: F-1209-parser-diagnostics-echo-input-values-into-error-messages
kind: finding
title: 'Parser diagnostics echo input values into error messages'
date: '2026-12-09'
bin: '2'
---
### F-1209-parser-diagnostics-echo-input-values-into-error-messages — Parser diagnostics echo input values into error messages
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 2
- **Claim:** An error built from a serde/toml/json diagnostic contains the offending input value. This is checkable by feeding a marker string into each parse path and asserting the marker is absent from the error's `Display` and `Debug`.
- **Action:** soft — fixed in review (`(value withheld)`; secrets report a line number only).
- **Notes:** This will recur wherever untrusted or secret-adjacent text is parsed: Easynews JSON (T-03), LLM output (T-09). The redaction string-matches serde wording, which is brittle; centralise it if it recurs.
