---
id: F-1213-test-finds-an-output-line-by-substring-a-temp-path-can-hold
kind: finding
title: 'Test finds an output line by substring a temp path can hold'
date: '2026-12-13'
bin: '2'
---
### F-1213-test-finds-an-output-line-by-substring-a-temp-path-can-hold — Test finds an output line by substring a temp path can hold
- **Date:** 2026-12-13 (TP-02 triage check-in gate, `crates/usenaut-cli/tests/doctor_cli.rs`)
- **Bin:** 2
- **Claim:** `live_with_nothing_listening_fails_easynews_and_warns_llm` takes the first output line containing `llm` as the LLM check's line. The downloads lines print the test's random temp dir, and one run's dir was `/tmp/nix-shell.SBRllm/…`, so the test read a downloads line and failed on correct output. Checkable: a test that picks an output line should match its leading status and check name (`^(ok|warn|FAIL) +llm `), never a bare substring, when other lines print random paths.
- **Action:** soft — noted; the gate passed on re-run. Rare (a 3-letter name inside a random suffix), so no fix task yet.
- **Notes:** A red gate from this looks like the change under test broke `doctor`; it had nothing to do with it.
