---
id: F-1209-lockfile-not-re-resolved-after-raising-rust-version
kind: finding
title: 'Lockfile not re-resolved after raising rust-version'
date: '2026-12-09'
bin: '3'
---
### F-1209-lockfile-not-re-resolved-after-raising-rust-version — Lockfile not re-resolved after raising rust-version
- **Date:** 2026-12-09 (CI-01, PR #18)
- **Bin:** 3
- **Claim:** `rust-version` was raised (1.85 to 1.89) after `cargo update` had run under the old floor, so the MSRV-aware resolver held 21 packages back. A one-off sequencing slip; no existing linter covers it, and `cargo update --dry-run` is not a clean detector (it also reports any upstream release and needs the network).
- **Action:** taste — noted, no control.
