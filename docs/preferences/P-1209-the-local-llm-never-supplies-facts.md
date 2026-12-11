---
id: P-1209-the-local-llm-never-supplies-facts
title: 'The local LLM never supplies facts.'
date: '2026-12-09'
---
- **P-1209-the-local-llm-never-supplies-facts: The local LLM never supplies facts.** Inkling is a
  small model, and the human does not want it "hallucinating up years and things". Facts (years,
  titles, seasons, ids, runtimes) come from deterministic sources: TMDB, TVmaze, Easynews metadata,
  or the user's own words. The LLM may extract fields from what the user typed, rephrase, suggest
  or order. A schema field that holds a fact is filled only from the user's text, and a value the
  user did not type is dropped or checked against those sources before it can matter. A field the
  model could fill only from its own knowledge does not exist. It is used where rules cannot keep
  up, such as suggesting the names a film is posted under, and the prompt is seeded with the facts
  it needs. From planning `hard-to-find`'s LLM search phrases, 2026-12-09.
