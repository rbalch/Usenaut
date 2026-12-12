---
id: P-1211-fixtures-from-unfree-tools-are-made-once-and-committed
title: 'Fixtures from unfree tools are made once and committed.'
date: '2026-12-11'
---
- **P-1211-fixtures-from-unfree-tools-are-made-once-and-committed: Fixtures from unfree tools are made once and committed.**
  When tests need files only an unfree or awkward tool can make (RAR archives from `rar`), the
  files are made once with that tool through a throwaway `nix shell`, committed small, beside
  the script that made them, so the flake and CI carry no unfree package and the fixtures are
  still real-tool output rather than bytes the code under test's author wrote from a spec.
  The human first picked unfree `rar` in the devShell, then, shown the trade-offs ("i'm not
  sure the ups/downs"), chose made-once-and-committed. From planning `hard-to-find`, 2026-12-11.
