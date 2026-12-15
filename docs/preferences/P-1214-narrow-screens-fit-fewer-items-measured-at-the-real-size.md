---
id: P-1214-narrow-screens-fit-fewer-items-measured-at-the-real-size
title: "Narrow screens fit fewer items, measured at the real size."
date: '2026-12-14'
---
- **P-1214-narrow-screens-fit-fewer-items-measured-at-the-real-size: Narrow screens fit fewer items, measured at the real size.**
  On a terminal narrower than its design, the season screen's episode map keeps its layout and
  fits fewer tiles a row, scrolling for the rest, rather than stacking the cards above it or
  requiring a minimum width. The shortlist is the exception the human chose earlier: its panels
  stack under 120 columns (planning `tui-look`). Anything that depends on the layout, such as a
  scroll limit, takes the real drawn size; when a task's Interface leaves the size out, widening
  it is the recommended answer, and the task-file edit still goes to the human. From 2026-12-14,
  TL-04: offered fewer tiles a row, stacking, or requiring 120 columns, the human chose "Fewer
  tiles per row"; told the scroll limit under-counted at 80 columns, chose "Pass the width in"
  over assuming the narrowest grid or accepting it. The cards' 20-column floor was the
  orchestrator's detail, not asked. Whether another screen should shrink or stack is not
  settled by this: ask, or show both in renders (P-1214-a-ui-plan-is-agreed-on-real-terminal-renders).
