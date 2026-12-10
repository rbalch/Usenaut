---
id: F-1209-test-fake-ignores-its-inputs
kind: finding
title: 'Test fake ignores its inputs'
date: '2026-12-09'
bin: '2'
---
### F-1209-test-fake-ignores-its-inputs — Test fake ignores its inputs
- **Date:** 2026-12-09 (G-09, PR #34)
- **Bin:** 2
- **Claim:** Every test's fake for an injected dependency ignores the arguments the code passes it, so swapping the real argument for a default (here `LlmConfig::default()` for the loaded `config.llm`) leaves every test green. Checkable: for each injected factory or trait in `Deps`-style structs, at least one test records what the fake received and asserts on it.
- **Action:** soft — fixed in review (a test records the `LlmConfig` the probe factory receives). No control yet.
- **Notes:** Split from F-1209-code-path-survives-its-own-removal: nothing was deleted here; a wired value was swapped, and it survived because the fakes never looked. cargo-mutants (G-12) does not generate this mutation.
