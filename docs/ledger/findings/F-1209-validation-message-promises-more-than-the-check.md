---
id: F-1209-validation-message-promises-more-than-the-check
kind: finding
title: 'Validation message promises more than the check'
date: '2026-12-09'
bin: '3'
---
### F-1209-validation-message-promises-more-than-the-check — Validation message promises more than the check
- **Date:** 2026-12-09 (G-01, PR #30)
- **Bin:** 3
- **Claim:** An error said "valid http(s) URL" while the check only parsed the URL, so `ftp://` passed and failed later. A machine cannot compare an error's wording to its predicate, so this is taste.
- **Action:** soft — fixed in review (scheme and host checked in `Config::validate`).
- **Notes:** Both reviewers flagged it.
