---
id: F-1213-a-toml-error-reaches-the-user-without-describe-toml-error
kind: finding
title: 'A toml error reaches the user without describe_toml_error'
date: '2026-12-13'
bin: '2'
---
### F-1213-a-toml-error-reaches-the-user-without-describe-toml-error — A toml error reaches the user without describe_toml_error
- **Date:** 2026-12-13 (TP-03, #118)
- **Bin:** 2
- **Claim:** the music prefs validation path formatted the raw `toml` error, which quotes the rejected value, instead of going through `describe_toml_error`, which withholds it. Checkable: no `toml::de::Error` is shown to the user except through `describe_toml_error`.
- **Action:** soft — fixed in TP-03.
