---
id: F-1210-time-budget-starts-at-construction-not-at-first-use
kind: finding
title: 'Time budget starts at construction, not at first use'
date: '2026-12-10'
bin: '2'
---
### F-1210-time-budget-starts-at-construction-not-at-first-use — Time budget starts at construction, not at first use
- **Date:** 2026-12-10 (G-05, PR #56)
- **Bin:** 2
- **Claim:** the bandwidth token bucket took its clock when `Deps::production` built the transport, before search and the prompt, so the first second of a capped download carried up to twice the cap. The acceptance test built the transport right before fetching and missed it. Checkable: a rate limiter, timeout window or circuit breaker resets its clock at the start of the operation it limits, and a test idles the clock between construction and use.
- **Action:** soft — `Throttle::reset()` at the start of each fetch; a test idles the sim clock 10 s first.
- **Notes:** G-07 adds `llm::Tripping` (a breaker with a time window); G-11 will share one transport across files, where a per-fetch reset empties the bucket of fetches already running.
