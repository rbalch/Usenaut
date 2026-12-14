---
id: H-1213-a-builder-s-claim-about-cli-behaviour-was-never-run
kind: harness
title: "A builder's claim about CLI behaviour was never run"
date: '2026-12-13'
bin: null
---
### H-1213-a-builder-s-claim-about-cli-behaviour-was-never-run — A builder's claim about CLI behaviour was never run
- **Date:** 2026-12-13 (TP-06)
- **What happened:** the builder's return listed as a choice that `prefs --yes show` "is a clap conflict". Running it showed the opposite: the words went to the LLM and a file was written. The code reviewer caught it by running the command.
- **Lesson:** a builder's "Choices made" are claims like any other; the reviewer brief already asks to verify by execution, and that is what caught it. A builder could run each CLI claim it reports.
