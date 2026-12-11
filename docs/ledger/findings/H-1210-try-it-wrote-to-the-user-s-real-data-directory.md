---
id: H-1210-try-it-wrote-to-the-user-s-real-data-directory
kind: harness
title: "Try it wrote to the user's real data directory"
date: '2026-12-10'
bin: null
---
### H-1210-try-it-wrote-to-the-user-s-real-data-directory — Try it wrote to the user's real data directory
- **Date:** 2026-12-10 (G-10, PR #63)
- **Claim:** the Try it recipe set `XDG_CONFIG_HOME` to the repo's `tryit/config` but left `XDG_DATA_HOME` alone, so once G-06 added history, a Try it pick wrote download records into the user's real `~/.local/share/usenaut/history.sqlite`, and a repeat run stopped at "already downloaded". `rm -rf /tmp/usenaut-tryit` did not reset it. Found only because the G-10 builder noticed the exit 3.
- **Action:** soft — `tryit/README.md` and the unbuilt tasks' recipes now export `XDG_DATA_HOME=/tmp/usenaut-tryit/data`; the user's file (test records only) was deleted with their OK. When a task adds a new XDG directory or other per-user state, its Try it points it at the scratch tree in the same change.
