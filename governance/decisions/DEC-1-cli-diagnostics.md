---
id: DEC-1
title: Keep outside text from controlling CLI diagnostics
status: accepted
kind: preserved
created: 2026-12-16
superseded_by: null
controls:
  - path: crates/usenaut-cli/src/cmd/get.rs
    type: test
    enforcement: block
    pragma: supported
  - path: crates/usenaut-cli/tests/search_cli.rs
    type: test
    enforcement: block
    pragma: supported
  - path: crates/usenaut-cli/tests/front_door_cli.rs
    type: test
    enforcement: block
    pragma: supported
---

## Rule

The CLI must keep control and Unicode format characters from set names, show names and model flags out of unpack errors, missing-episode errors and `--why` score details.

## Context

An Easynews set name, a TVmaze show name and a model's reason for flagging
a file each reached a separate writer that skipped `printable`. An escape
can change terminal state, a newline can add a false message and a bidi
override can reverse the text that follows.

## Consequences

Rust tests feed each path an escape and a bidi override. They check the
surrounding text and the safe replacements. Both listing commands also
check that a newline in a show name cannot start a second line. A writer
that prints the raw field fails its test. The tests cover these paths
only. Review new writers separately.

## Rejected alternatives

- Scanning write calls by name would miss indirect writes and flag text
  that a caller already cleaned. Check the output instead.
- Testing `printable` alone would miss each of these failures. Exercise
  the code that prepares the diagnostic or writes it to the stream.
