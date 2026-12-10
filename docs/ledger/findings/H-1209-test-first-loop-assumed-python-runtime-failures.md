---
id: H-1209-test-first-loop-assumed-python-runtime-failures
kind: harness
title: 'Test-first loop assumed Python runtime failures'
date: '2026-12-09'
bin: null
---
### H-1209-test-first-loop-assumed-python-runtime-failures — Test-first loop assumed Python runtime failures
- **Date:** 2026-12-09 (G-13 critic; the get plan's builds)
- **Claim:** The builder and reviewer instructions, from a Python template, accepted "unresolved import of the module under test" as the normal red. In Rust a test file that calls a missing function does not compile, so every test in it fails together and a test that would already pass is hidden; `make red-proof` cannot check it. Task files also left the shapes tests call half-given, so builders guessed them (the G-03 critic's nit).
- **Action:** fixed in the harness: an Interface section in each task file, stubs in the test commit, a compile-only red needs a reason (`P-1209-test-first-loop-fits-rust-interface-first-then-stubs`). Applies from G-04; G-03 was already building.
- **Notes:** G-02's builder used stubs on its own, which is the only reason its vacuous test could be seen.
