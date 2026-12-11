---
id: F-1211-blocking-disk-io-on-the-async-runtime-thread
kind: finding
title: 'blocking disk io on the async runtime thread'
date: '2026-12-11'
bin: '2'
---
### F-1211-blocking-disk-io-on-the-async-runtime-thread — blocking disk io on the async runtime thread
- **Date:** 2026-12-11 (live check on #69; fixed by G-19, PR #73)
- **Bin:** 2
- **Claim:** the segmented downloader called `std::fs` `write_all_at` and `sync_data` inside async code on the CLI's current-thread runtime, so every fsync stalled every connection (process sampled in disk wait 69% of the time, about 20 MiB/s on 8 connections). Checkable: no blocking `std::fs` call (write, sync, rename) runs directly inside an `async fn` in `usenaut-core`; it goes through `spawn_blocking`.
- **Action:** fixed in G-19. First sighting; a control would grep async bodies in core for `std::fs`/`File::sync_*`/`write_all_at` outside a blocking closure.
