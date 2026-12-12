---
id: F-1212-an-adapter-renders-a-set-with-the-video-row-helper
kind: finding
title: 'An adapter renders a set with the video row helper'
date: '2026-12-12'
bin: '2'
---
### F-1212-an-adapter-renders-a-set-with-the-video-row-helper — An adapter renders a set with the video row helper
- **Date:** 2026-12-12 (HTF-04 round 1, code review)
- **Bin:** 2
- **Claim:** `get`'s shortlist drew every candidate with `format_row` on `candidate.row`, which for a RAR set is its first volume (`tryit.rar.movie.part1.rar … NONE`, no volume count), while `search` already had the set-aware `candidate_row`. So the screen named one thing and history (`why`) another. Checkable: every place the CLI prints a `Candidate` goes through the one variant-aware renderer; nothing prints `candidate.row` directly.
- **Action:** soft — fixed in HTF-04: `candidate_row` shared by both commands, dropped sets named by the set in core `get/choice.rs`.
- **Notes:** the builder reported the row as "HTF-03's rendering"; it was the video one. Related to F-1211-domain-logic-placed-in-the-cli-adapter (the renderer lives in one command module and the other did not find it).
