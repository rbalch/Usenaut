---
id: P-1209-test-first-loop-fits-rust-interface-first-then-stubs
title: 'Test-first loop fits Rust: interface first, then stubs.'
date: '2026-12-09'
---
- **P-1209-test-first-loop-fits-rust-interface-first-then-stubs: Test-first loop fits Rust: interface first, then stubs.**
  The harness's test-first loop came from a Python template, where a missing function fails only
  the tests that call it. The human wants it adapted to Rust rather than kept as is: each task file
  names the public types and signatures its tests call (an Interface section), the builder's first
  commit stubs them with `todo!()` so every test compiles and fails on its own, and a red that is only
  a compile error needs a stated reason. Said 2026-12-09 ("i was a python guy we can update this to
  work better for rust"), approving the change after G-13. When a harness step assumes Python
  behaviour, propose the Rust-shaped version rather than work around it.
