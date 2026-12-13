---
id: F-1212-a-guard-meant-for-every-pick-runs-on-one-path-only
kind: finding
title: 'A guard meant for every pick runs on one path only'
date: '2026-12-12'
bin: '2'
---
### F-1212-a-guard-meant-for-every-pick-runs-on-one-path-only — A guard meant for every pick runs on one path only
- **Date:** 2026-12-12 (HTF-08 round 1, code review)
- **Bin:** 2
- **Claim:** P-1211-yes-never-takes-a-pick-below-the-bar covers every `--yes`/`auto` download, but HTF-07 put the check behind the flag of the path it was building (`below_bar = ladder && would_fetch && !meets` in `get/mod.rs`, and `climb.is_none() ||` in `would_fetch_at_once`), so a single TV episode and a `--type archive` set still downloaded below the bar without asking. The README, written from the preference, stated the general rule, and running its own samples with `auto` exposed it. Checkable: a guard that enforces a preference or spec rule about a whole command is not conditioned on one request kind or file type unless the rule names that kind; each request kind the command accepts has a test of the guard.
- **Action:** soft, first sighting. Fixed by HTF-10 in the epic before it lands.
