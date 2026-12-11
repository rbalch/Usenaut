---
id: F-1210-printable-lets-bidi-and-format-characters-through
kind: finding
title: 'printable lets bidi and format characters through'
date: '2026-12-10'
bin: '2'
---
### F-1210-printable-lets-bidi-and-format-characters-through — printable lets bidi and format characters through
- **Date:** 2026-12-10 (G-11, PR #65, boundary review)
- **Bin:** 2
- **Claim:** the CLI's `printable` replaces control characters only; Unicode format characters (category Cf: bidi overrides U+202A–U+202E, isolates U+2066–U+2069, zero-width U+200B–U+200D, U+FEFF) pass through, so an untrusted release or show name can make the terminal draw text reversed or hidden (`‮4pm.exe` shows as `exe.mp4`). Checkable: every helper that neutralises untrusted text for a terminal replaces Cf as well as Cc.
- **Action:** soft — fix approved by the human (2026-12-10) as task G-15 in this plan, before the landing. Predates G-11.
