---
id: P-1209-adapters-take-their-environment-as-a-parameter
title: 'Adapters take their environment as a parameter.'
date: '2026-12-09'
---
- **P-1209-adapters-take-their-environment-as-a-parameter: Adapters take their environment as a parameter.**
  An adapter's entry point (the CLI's `run`, later the MCP server's) receives its environment
  lookup and its I/O streams from `main`, so tests of a command call it in-process with a fake
  config dir and sentinel credentials, never with `set_var`. A subprocess test is kept for what
  only `main` does (passing the real environment, mapping the exit code), when a task asks for
  one. Chosen over subprocess CLI tests at the
  G-01 task-critic stop, 2026-12-09, matching `paths::config_dir`'s injected `EnvLookup`.
