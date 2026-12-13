---
id: P-1213-usenaut-edits-taste-and-behaviour-never-plumbing
title: 'Usenaut edits taste and behaviour, never plumbing.'
date: '2026-12-13'
---
- **P-1213-usenaut-edits-taste-and-behaviour-never-plumbing: Usenaut edits taste and behaviour, never plumbing.**
  When Usenaut writes the user's settings (a stated preference, a learned suggestion), it
  may change the prefs files and `config.toml`'s `[behaviour]`, and nothing else: never the
  LLM endpoint, the download folders, the Easynews or indexer settings, or secrets. Writes are
  gated per P-1209-autonomy-is-earned-in-rounds-the-human-approves (today: a diff, then the user's
  yes). The human chose "prefs/*.toml and config.toml's [bar]/[behaviour]" over "prefs/*.toml only"
  and "Anything but secrets"
  planning `tui-and-prefs`, 2026-12-13 (`[bar]` lives in `prefs/video.toml`).
