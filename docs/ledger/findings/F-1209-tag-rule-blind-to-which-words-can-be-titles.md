---
id: F-1209-tag-rule-blind-to-which-words-can-be-titles
kind: finding
title: 'Tag rule blind to which words can be titles'
date: '2026-12-09'
bin: '3'
---
### F-1209-tag-rule-blind-to-which-words-can-be-titles — Tag rule blind to which words can be titles
- **Date:** 2026-12-09 (G-02, PR #42)
- **Bin:** 3
- **Claim:** The release-name parser applied one positional rule to its whole tag vocabulary, though some words also occur in titles (web, italian, proper) and some never do (bluray, cam, truefrench). Round 0: tag words cut titles short (`The.Italian.Job.2003`, `Charlottes.Web.2006`). Round 1: the fix made every word before a year a title word, so `Movie.CAM.2024` lost its blocked `cam` source and would pass G-03's block list.
- **Action:** soft — fixed in review by splitting the vocabulary into hard (scene-only) and soft (ordinary-word) tags. No control.
- **Notes:** Bin 3: whether a word can appear in a title is judgement, not something a machine can check. The failure direction is the lesson worth carrying: when a heuristic misreads a field that blocks (source), let it err toward blocking.
