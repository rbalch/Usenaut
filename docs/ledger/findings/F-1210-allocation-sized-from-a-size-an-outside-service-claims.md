---
id: F-1210-allocation-sized-from-a-size-an-outside-service-claims
kind: finding
title: 'Allocation sized from a size an outside service claims'
date: '2026-12-10'
bin: '2'
---
### F-1210-allocation-sized-from-a-size-an-outside-service-claims — Allocation sized from a size an outside service claims
- **Date:** 2026-12-10 (G-05, PR #56)
- **Bin:** 2
- **Claim:** the segmented downloader built its whole chunk list, and preallocated the `.part`, from Easynews' `raw_size` before any byte arrived, so an absurd size cost about 17 GB of memory or a huge sparse file. Checkable: no memory or disk is reserved from a size, count or length an outside service claims (Easynews, the LLM, TVmaze, TMDB) before the bytes it describes have arrived; work is sized lazily or against a fixed ceiling.
- **Action:** soft — a lazy cursor hands out chunks on demand, and the `.part` grows as chunks land. A test uses a 2^50-byte claim.
- **Notes:** a cousin of F-1209-body-from-an-external-service-read-without-a-cap (that one is a body read without a cap while streaming). The earlier mutant OOM came from the same chunk list.
