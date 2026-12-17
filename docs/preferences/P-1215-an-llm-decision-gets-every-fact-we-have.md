---
id: P-1215-an-llm-decision-gets-every-fact-we-have
title: "An LLM decision gets every fact we have."
date: '2026-12-15'
---
- **P-1215-an-llm-decision-gets-every-fact-we-have: An LLM decision gets every fact we have.**
  When the local LLM decides something, its prompt is thorough: the request, every
  looked-up fact (TVmaze, TMDB, episode lists), every step tried with its counts and drop
  reasons, the human's preferences and bar, what history has, and the options. Context is
  cheap (the model takes 524288 tokens) and calls are slow (about 11 s), so make fewer
  calls and give each one everything. The human, 2026-12-15 planning `one-front-door`:
  "if there's a decision the prompt should be thorough and we should be adding context
  from wherever we can". Untrusted text still goes in quoted, as data, and
  credentials and account details never go in.
