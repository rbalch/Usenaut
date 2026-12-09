---
id: P-1209-nixos-boxes-build-usenaut-from-source
title: 'NixOS boxes build Usenaut from source.'
date: '2026-12-09'
---
- **P-1209-nixos-boxes-build-usenaut-from-source: NixOS boxes build Usenaut from source.** The
  human's NixOS machines consume Usenaut as a flake input and compile it on update; no binary
  cache (Cachix) and no prebuilt release assets until the compile time actually annoys. Setup
  work and secrets were judged not worth a few minutes per update, and a cache can be added
  later without redesign. Decided planning `release`, 2026-12-09.
