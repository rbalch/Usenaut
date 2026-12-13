---
id: F-1211-a-core-wrapper-drops-the-banners-its-callee-wrote
kind: finding
title: 'A core wrapper drops the banners its callee wrote'
date: '2026-12-11'
bin: '2'
---
### F-1211-a-core-wrapper-drops-the-banners-its-callee-wrote — A core wrapper drops the banners its callee wrote
- **Date:** 2026-12-11 (HTF-02 round 1, code review)
- **Bin:** 2
- **Claim:** `ladder::lookup_film` wrapped `get::movie::resolve` and returned only the film facts, discarding the banners `resolve` writes ("using X for Y", "TMDB has no Y; using X", "also possible", "year fixed"). So `search` climbed another film's titles after a did-you-mean swap with no word of it, while `get` said so for the same lookup. Checkable: a core function that calls one returning banners or diagnostics returns them too (or documents why not), and each adapter that shows one path's banners shows the other's.
- **Action:** soft — fixed in HTF-02: `lookup_film_with` returns facts and banners, and the CLI prints them before the step lines.
- **Notes:** reproduced on the fixture server: `search --why "transformers revenge of the falen"` printed `step 2a "dune 2024"` unexplained.
