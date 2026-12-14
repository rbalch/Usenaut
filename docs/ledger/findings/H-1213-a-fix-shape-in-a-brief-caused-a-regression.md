---
id: H-1213-a-fix-shape-in-a-brief-caused-a-regression
kind: harness
title: 'A fix shape in a brief caused a regression'
date: '2026-12-13'
bin: null
---
### H-1213-a-fix-shape-in-a-brief-caused-a-regression — A fix shape in a brief caused a regression
- **Date:** 2026-12-13 (TP-04, round 1)
- **What happened:** the orchestrator's fix list told the builder to cap PgDn at "the pane clamp", the fixed `EXPLAINED` height. The builder did exactly that; on a short terminal the pane is smaller, so the last lines became unreachable. The code reviewer caught it in round 2.
- **Lesson:** a fix shape the orchestrator writes is a design claim like any other; state the behaviour to reach (the last line reachable at any height) and let the builder choose the mechanism, or check the shape against the edge the finding names.
