---
id: P-1214-the-readme-is-a-short-tl-dr-and-detail-lives-in-agent-docs
title: 'The README is a short tl;dr, and detail lives in agent docs.'
date: '2026-12-14'
---
- **P-1214-the-readme-is-a-short-tl-dr-and-detail-lives-in-agent-docs: The README is a short tl;dr, and detail lives in agent docs.**
  The README is for a person reading it once. It covers what Usenaut is, how to install and
  set it up, and what using it looks like, in plain, tight language. It has no status or
  roadmap section and no flag tables: `--help` is the reference for flags. The detail
  agents need (how ranking and the ladder work, the config keys, the LLM's limits) lives in
  an agent-facing doc that AGENTS.md points to. The human said, planning `tui-look`,
  2026-12-14: "this readme is out of control. no human is going to read this. let's tl;dr
  a lot of it. remove roadmap, status. try to tighten up the language", then "details like
  that are more useful in agent files", then "nobody is going to read this thing for
  switch commands". (The 200-line target and the file name `docs/reference.md` were the
  planner's own choices, not asked.)
