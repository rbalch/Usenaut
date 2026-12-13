---
id: F-1213-a-config-diff-prints-keys-outside-the-table-it-edits
kind: finding
title: 'A config diff prints keys outside the table it edits'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-config-diff-prints-keys-outside-the-table-it-edits — A config diff prints keys outside the table it edits
- **Date:** 2026-12-13 (TP-03, #118)
- **Bin:** 2
- **Claim:** `prefs set behaviour.*` diffed the whole `config.toml`, so the three lines of context around a `[behaviour]` change printed neighbouring plumbing keys; with `[llm]` right after `[behaviour]`, the LLM's private `base_url` reached the terminal. A TOML parse error quoted the offending source line the same way. Checkable: every output built from `config.toml` (diff, error, show) is cut to the editable table first, tested with a marker value in the next table.
- **Action:** soft — fixed in TP-03: the diff covers only `[behaviour]`, and parse errors give path, line and column only.
- **Notes:** AGENTS.md keeps the base_url out of the repo and out of outputs; the leak came from context lines, not from the edited key.
