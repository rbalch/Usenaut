---
id: F-1213-a-free-text-tail-swallows-subcommand-names
kind: finding
title: 'A free-text tail swallows subcommand names'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-free-text-tail-swallows-subcommand-names — A free-text tail swallows subcommand names
- **Date:** 2026-12-13 (TP-06, #123)
- **Bin:** 2
- **Claim:** `prefs` takes either a subcommand or free text (clap `args_conflicts_with_subcommands` with a trailing `Vec<String>`). Once a prefs-level flag came first, clap stopped parsing subcommands, so `prefs --yes set bar.movies 720p` sent "set bar.movies 720p" to the LLM, which wrote an unrelated change. Checkable: a command with both subcommands and a free-text tail refuses free text whose first word is a subcommand name, tested with a parent-level flag in front.
- **Action:** soft — fixed in TP-06: the first word is checked before any config load or LLM call, exit 2.
