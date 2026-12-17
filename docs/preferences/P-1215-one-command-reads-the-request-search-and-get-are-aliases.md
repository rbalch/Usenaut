---
id: P-1215-one-command-reads-the-request-search-and-get-are-aliases
title: "One command reads the request; search and get are aliases."
date: '2026-12-15'
---
- **P-1215-one-command-reads-the-request-search-and-get-are-aliases: One command reads the request; search and get are aliases.**
  Usenaut has one way in, `usenaut "<text>"`, which reads a request once, in core, opens
  the full-screen view, and downloads under the same confirmation rules as before (a pick,
  `--yes` or `on_clear_winner = "auto"` where they already apply, the plain prompt off a
  terminal); `--list` prints the same reading, and
  `search` and `get` stay as aliases. The human did not see why `search` and `get` were
  separate, and was annoyed when they read the same request differently ("This get verse
  search thing is kind of annoying me"). Asked 2026-12-15 planning `one-front-door`, they
  chose "One front door" over keeping `get` with `search` as its printed form, and over
  sharing internals behind two commands (ADR-0003). Inferred: the request is read in one
  core function for every front end; what each front end draws from that reading may differ.
