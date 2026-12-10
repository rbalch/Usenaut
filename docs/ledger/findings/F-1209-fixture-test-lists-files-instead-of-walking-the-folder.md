---
id: F-1209-fixture-test-lists-files-instead-of-walking-the-folder
kind: finding
title: 'Fixture test lists files instead of walking the folder'
date: '2026-12-09'
bin: '3'
---
### F-1209-fixture-test-lists-files-instead-of-walking-the-folder — Fixture test lists files instead of walking the folder
- **Date:** 2026-12-09 (G-01, PR #30)
- **Bin:** 3
- **Claim:** A test meant to cover every recorded fixture named 5 of 12 by hand, so a new or stricter schema could break the other 7 unnoticed. Taste in general (a hand list is sometimes the point).
- **Action:** soft — fixed in review (reads the folder, asserts at least 12 files).
