---
id: H-1209-try-it-waits-a-fixed-second-for-a-server
kind: harness
title: 'Try it waits a fixed second for a server'
date: '2026-12-09'
bin: null
---
### H-1209-try-it-waits-a-fixed-second-for-a-server — Try it waits a fixed second for a server
- **Date:** 2026-12-09 (G-02 task file)
- **Claim:** The Try it starts the fixture server in the background and waits `sleep 1` before the first request. Both builds run before the server starts, so compiling is not in the race, but on a loaded machine (parallel agents, a cargo build elsewhere) the first `usenaut search` can reach the port before it listens.
- **Action:** soft — noted. G-03's Try it polls the port with a bash builtin (`until (exec 3<>/dev/tcp/127.0.0.1/8765) 2>/dev/null; do sleep 0.2; done`) instead of a fixed sleep; no new tool needed.
- **Notes:** Related to H-1209-parallel-try-its-share-one-fixture-port: the fixture server's Try it setup is copied between tasks, so a fix belongs in one shared snippet.
