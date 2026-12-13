---
id: P-1213-the-tui-is-the-default-and-plain-stays
title: 'The TUI is the default, and plain stays.'
date: '2026-12-13'
---
- **P-1213-the-tui-is-the-default-and-plain-stays: The TUI is the default, and plain stays.**
  On a terminal, an interactive command opens its full-screen view; `--plain` keeps the
  line-by-line prompt, and anything that is not a terminal (pipes, scripts, in-process tests)
  gets the plain path as before. The human chose "TUI default, --plain keeps prompt
  (Recommended)" over "TUI replaces the prompt" and "opt-in with --tui" planning
  `tui-and-prefs`, 2026-12-13, accepting two front-ends to keep in step.
