---
id: H-1210-a-human-hold-reaches-agents-only-through-briefs
kind: harness
title: 'A human hold reaches agents only through briefs'
date: '2026-12-10'
bin: null
---
### H-1210-a-human-hold-reaches-agents-only-through-briefs — A human hold reaches agents only through briefs
- **Date:** 2026-12-10 (G-05 fix rounds)
- **Claim:** `builder.md` says to run `make mutants` before returning, unconditionally, and its return requires a mutants summary line; neither builder nor reviewer reads `docs/preferences/`. When the human held mutation runs, the hold reached agents only through text the orchestrator added to each brief. A brief that forgets it restarts the held run.
- **Action:** soft — every G-05 brief after the hold carried it. Candidate fix: `orchestrate` section 1 carries any human hold in the brief, and `builder.md` and `reviewer.md` each say "unless held; report it as held by the human".
