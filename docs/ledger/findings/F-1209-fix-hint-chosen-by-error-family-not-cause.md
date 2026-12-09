---
id: F-1209-fix-hint-chosen-by-error-family-not-cause
kind: finding
title: 'Fix hint chosen by error family, not cause'
date: '2026-12-09'
bin: '3'
---
### F-1209-fix-hint-chosen-by-error-family-not-cause — Fix hint chosen by error family, not cause
- **Date:** 2026-12-09 (G-09, PR #34)
- **Bin:** 3
- **Claim:** A secrets file that failed to parse, or could not be read, got the "add username and password" hint meant for a missing file. Which hint fits is a judgement; taste.
- **Action:** soft — fixed in review (hint by cause: missing, parse, unreadable).
