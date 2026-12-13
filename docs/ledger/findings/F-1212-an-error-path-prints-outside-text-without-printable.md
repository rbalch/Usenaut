---
id: F-1212-an-error-path-prints-outside-text-without-printable
kind: finding
title: 'An error path prints outside text without printable'
date: '2026-12-12'
bin: '2'
---
### F-1212-an-error-path-prints-outside-text-without-printable — An error path prints outside text without printable
- **Date:** 2026-12-12 (HTF-04 round 1, boundary review)
- **Bin:** 2
- **Claim:** `cannot unpack <set name>: …` carries an Easynews set name. `Stop::from_error` passed its text through `printable` but `Stop::failed` did not, so an escape or bidi sequence in a set name reached the terminal on that path. Checkable: every CLI exit path that prints an error message (`Stop::*`) passes it through `printable`, tested with an escape sequence.
- **Action:** soft — fixed in HTF-04: `Stop::failed` uses `printable`, tested with ESC and a bidi override.
- **Notes:** AGENTS.md treats Easynews names as untrusted. Related to F-1210-printable-lets-bidi-and-format-characters-through, which is about `printable` itself, not a path that skips it.
