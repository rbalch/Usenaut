---
id: F-1213-a-sanitiser-call-has-no-test-that-fails-without-it
kind: finding
title: 'A sanitiser call has no test that fails without it'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-sanitiser-call-has-no-test-that-fails-without-it — A sanitiser call has no test that fails without it
- **Date:** 2026-12-13 (TP-06, #123)
- **Bin:** 2
- **Claim:** `printable` on an LLM-named key in a CLI error was the stated defence against escape bytes, yet removing it passed every test. Checkable: each call that neutralises untrusted text before a terminal (`printable`, `clean`) has a test feeding ESC and a bidi override through that exact path.
- **Action:** soft — fixed in TP-06 with such a test.
- **Notes:** related to F-1212-an-error-path-prints-outside-text-without-printable, which is a path missing the call; this is the call present but unguarded.
