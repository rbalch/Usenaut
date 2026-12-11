---
id: H-1211-existing-assertions-edited-after-the-red-commit
kind: harness
title: 'existing assertions edited after the red commit'
date: '2026-12-11'
bin: null
---
### H-1211-existing-assertions-edited-after-the-red-commit — existing assertions edited after the red commit
- **Date:** 2026-12-11 (G-08 rounds 1 and 2, code review)
- **Claim:** when a human decision changes existing behaviour, the builder edited the existing tests that encoded the old behaviour in the implementation commit, not in the acceptance commit, so the red proof never showed them failing first (`tests/rank.rs` in round 1; `tests/history.rs` and `get_movie.rs` in round 2). The edits were faithful, and the reviewer diffed them by hand. Checkable: `make red-proof` lists only added tests; it does not flag a test modified after the acceptance commit.
- **Action:** brief builders to put edits of existing assertions in the acceptance commit when a round changes behaviour.
