---
id: P-1215-inkling-picks-moves-from-facts-it-never-names-them
title: "Inkling picks moves from facts; it never names them."
date: '2026-12-15'
---
- **P-1215-inkling-picks-moves-from-facts-it-never-names-them: Inkling picks moves from facts; it never names them.**
  In the dig loop that runs when the rules come up short, the local LLM drives: it picks the next move from a menu
  Usenaut builds out of looked-up facts (search templates over TVmaze and TMDB names,
  other names, another season, ask, stop), writes only its reason and its questions, and
  never types a title, show name or query. Asked 2026-12-15 planning `one-front-door`: the
  human wants Usenaut to "get smart … use the LLM, use searches, … proactively try to make
  it happen", chose "agent when it's not obvious" (rules first, then a capped loop, about 8
  moves) over an agent on every request and over rules with LLM tie-breaks, and added
  "small LLMs are dumb for lots of stuff, but probably good for this as long as we're not
  asking it for names and things, but instead providing context and good prompts". The cap of
  about 8 is the planner's number, configurable as `[behaviour] max_agent_steps` (added by
  `one-front-door` FD-05). Scope: the loop's menu only; the film ladder's phrase rung, where
  the LLM suggests posting names that a real search then checks, is unchanged (P-1209 allows
  it). Widens `P-1210-rules-first-the-small-model-when-they-fail`; keeps
  `P-1209-the-local-llm-never-supplies-facts`.
