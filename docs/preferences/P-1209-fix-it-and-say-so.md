---
id: P-1209-fix-it-and-say-so
title: 'Fix it and say so.'
date: '2026-12-09'
---
- **P-1209-fix-it-and-say-so: Fix it and say so.** When Usenaut can correct the human's input
  from a trusted source (a mistyped year that TMDB knows, a misremembered title TMDB confirms),
  it applies the correction without asking and shows a plain one-line note saying what it
  changed and why ("year fixed: you typed 2023, TMDB has Dune: Part Two as 2024"). The human
  wants the job done without hand-holding, and wants to see what the tool did. A correction never
  authorizes a download by itself: the usual confirmation (AGENTS.md) still applies, and an LLM guess alone never counts as a
  trusted source (`P-1209-the-local-llm-never-supplies-facts`). From planning `hard-to-find`,
  2026-12-09.
