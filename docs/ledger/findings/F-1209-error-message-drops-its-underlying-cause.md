---
id: F-1209-error-message-drops-its-underlying-cause
kind: finding
title: 'Error message drops its underlying cause'
date: '2026-12-09'
bin: '2'
---
### F-1209-error-message-drops-its-underlying-cause — Error message drops its underlying cause
- **Date:** 2026-12-09 (G-01, PR #30)
- **Bin:** 2
- **Claim:** A wrapped error's `Display` keeps only the outer message and drops the `source()` chain, so the user sees "error sending request" with no reason. Checkable across files: every core `Error` variant that wraps a source error renders that source's text in `Display`, or all such variants go through one helper that walks `source()`.
- **Action:** soft — fixed in review (cause chain appended after `without_url()`, a test proves it names "refused" and no URL). No control yet.
- **Notes:** Related to F-1209-external-cli-failure-escapes-as-a-raw-traceback (a hidden cause), but logged apart: that one is a Python subprocess handler discarding stderr, this one a Rust error's `Display` dropping its `source()` chain, and their checks differ. The redaction rules pull the other way: the chain must be built only from URL-free errors. The fix kept both.
