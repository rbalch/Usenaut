---
id: P-1209-slice-plans-through-real-cli-commands
title: 'Slice plans through real CLI commands.'
date: '2026-12-09'
---
- **P-1209-slice-plans-through-real-cli-commands: Slice plans through real CLI commands.** Each task
  in a plan adds a real `usenaut` command or flag the human can run, cutting through core layers to
  get there, rather than building layers first or demoing through `cargo run --example`. The cost
  (less parallelism, since tasks share the CLI's command registry) is accepted. Examples are for
  tooling such as the fixture server, not for features. Chosen over layer-order tasks with
  example-based Try its when re-planning `first-slice` into `get`, 2026-12-09.
