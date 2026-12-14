---
id: P-1214-the-tui-uses-the-terminal-s-own-colours
title: "The TUI uses the terminal's own colours."
date: '2026-12-14'
---
- **P-1214-the-tui-uses-the-terminal-s-own-colours: The TUI uses the terminal's own colours.**
  Full-screen views use the named ANSI colours, so the user's terminal theme decides the
  shades, and a colour keeps the same meanings on every screen. A design mock's fixed palette
  (the green-phosphor HTML boards) gives the spirit of the look, not its pixels. The human
  chose "spirit, not pixels" over a faithful truecolor palette while planning `tui-look`,
  2026-12-14. (That a colour keeps its meanings across screens was the planner's own
  addition, not asked.)
