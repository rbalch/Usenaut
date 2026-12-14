---
id: H-1213-a-criterion-s-example-breaks-its-own-precondition
kind: harness
title: "A criterion's example breaks its own precondition"
date: '2026-12-13'
bin: null
---
### H-1213-a-criterion-s-example-breaks-its-own-precondition — A criterion's example breaks its own precondition
- **Date:** 2026-12-13 (TP-05)
- **What happened:** TP-05's injection criterion gave a literal release name containing `2160p` for a test that needs a bare name; the parser reads `2160p` from it, so that row never reaches the rescue. The builder used another literal in the ladder test and kept the task's literal in the llm data-block test. Neither the plan-time nor the dispatch-time task-critic flagged it.
- **Lesson:** the task-critic could run each example literal through the code that decides the criterion's precondition (here `usenaut parse`).
