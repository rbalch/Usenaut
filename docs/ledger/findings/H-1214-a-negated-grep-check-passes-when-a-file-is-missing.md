---
id: H-1214-a-negated-grep-check-passes-when-a-file-is-missing
kind: harness
title: 'A negated grep check passes when a file is missing'
date: '2026-12-14'
bin: null
---
### H-1214-a-negated-grep-check-passes-when-a-file-is-missing — A negated grep check passes when a file is missing
- **Date:** 2026-12-14 (TL-06 task file)
- **Claim:** an acceptance check written as `! grep -nE '<bad>' fileA fileB && echo ok-…` prints its `ok-` line whenever one of the files does not exist yet, because grep exits 2 and `!` turns that into success; the offending lines still print above it, so the check is red only to a reader, not to its exit status.
- **Action:** soft — noted. TL-06's checks 2 and 4 were claimed red on the old tree; they printed every bad line and then `ok-`. The reviewer caught it. A check that greps files a task creates should test that each exists first (`test -e`), or use `grep -s` and check for exit 1 alone.
- **Notes:** in the same task file, check 5's link regex stopped at a colon, so every `https:` link read as broken; the human chose to fix the check to skip URLs. Both checks were written by the planner and never run; see H-1212-a-task-states-a-tool-or-format-fact-nobody-ran.
