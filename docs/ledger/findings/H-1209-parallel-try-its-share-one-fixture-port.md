---
id: H-1209-parallel-try-its-share-one-fixture-port
kind: harness
title: 'Parallel Try its share one fixture port'
date: '2026-12-09'
bin: null
---
### H-1209-parallel-try-its-share-one-fixture-port — Parallel Try its share one fixture port
- **Date:** 2026-12-09 (G-02 and G-09, built in parallel)
- **Claim:** Every Try it starts the fixture server on 127.0.0.1:8765 and `tryit/config` points there, so two builders or reviewers running Try its at once collide: the second server fails to bind and its Try it silently talks to the other task's older server (G-09 saw `warn llm answered HTTP 404` from G-02's build). Agents worked round it with a temp config on 8766.
- **Action:** soft — noted. A fix would let the port be chosen per run (the server already takes `--port`; only `tryit/config/usenaut/config.toml` pins 8765, so a per-run port needs a config the Try it can point elsewhere).
- **Notes:** Only bites when the orchestrator runs tasks in parallel, which the `get` plan does.
