---
id: P-1214-the-readme-is-a-short-tl-dr-and-detail-lives-in-agent-docs
title: 'The README is a short tl;dr, and detail lives in agent docs.'
date: '2026-12-14'
---
- **P-1214-the-readme-is-a-short-tl-dr-and-detail-lives-in-agent-docs: The README is a short tl;dr, and detail lives in agent docs.**
  The README is for a person reading it once. It covers what Usenaut is, how to install it,
  the minimum files and keys needed to set it up, and what using it looks like, in plain,
  tight language. It has no status or roadmap section and no flag tables: `--help` is the
  reference for flags. The full detail agents need (how ranking and the ladder work, the
  full config key reference, the LLM's limits) lives in an agent-facing doc that AGENTS.md
  points to. The human said, planning `tui-look` on 2026-12-14: "this readme is out of
  control. no human is going to read this. let's tl;dr a lot of it. remove roadmap,
  status. try to tighten up the language", then "details like that are more useful in
  agent files", then "nobody is going to read this thing for switch commands". (That a
  plan's closing docs task updates the agent doc and keeps the README to the tl;dr, the
  length target and the doc's file name were the planner's own reading, not asked.)
