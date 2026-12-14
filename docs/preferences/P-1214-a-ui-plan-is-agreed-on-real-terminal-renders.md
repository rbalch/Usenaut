---
id: P-1214-a-ui-plan-is-agreed-on-real-terminal-renders
title: 'A UI plan is agreed on real terminal renders.'
date: '2026-12-14'
---
- **P-1214-a-ui-plan-is-agreed-on-real-terminal-renders: A UI plan is agreed on real terminal renders.**
  Before a plan that changes how a full-screen (TUI) view looks is written up, the human
  picks the look from real renders in their own terminal. These come from a throwaway
  ratatui program built outside the repo, captured with `tmux capture-pane -e`, which the
  human `cat`s. The spec keeps the chosen captures as its reference. The human chose "Real
  terminal sketches" over iterating the HTML boards and over planning straight from the
  picked elements, while planning `tui-look` on 2026-12-14. They then settled the layout,
  the full-row highlight and the file-size column over three rounds of captures, ending
  with "yep this looks great". Why: `tui-and-prefs` specified behaviour only and shipped a
  TUI that the human said "doesn't really" look different, because no task said what it
  should look like. The rest is the planner's own inference, not asked:
  - each task's Try it saves a colour capture, which the human compares with the sketch by
    eye; no byte-for-byte match is expected, and agents check only the stable text the Try
    it names;
  - its tests assert layout and colours on cells.
