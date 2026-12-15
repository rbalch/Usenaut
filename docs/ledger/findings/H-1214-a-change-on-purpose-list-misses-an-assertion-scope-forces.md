---
id: H-1214-a-change-on-purpose-list-misses-an-assertion-scope-forces
kind: harness
title: 'A change-on-purpose list misses an assertion scope forces'
date: '2026-12-14'
bin: null
---
### H-1214-a-change-on-purpose-list-misses-an-assertion-scope-forces — A change-on-purpose list misses an assertion scope forces
- **Date:** 2026-12-14 (TL-01)
- **Claim:** a task that lists the existing test assertions it changes on purpose leaves out one that its own scope forces to change, so the builder must edit an unlisted assertion at the red commit.
- **Action:** soft — noted. The reviewer accepted the edit as forced; a task-critic check ("does any new key, field or layout break an existing assertion not on the list?") would catch it at plan time.
- **Notes:** TL-01 made `w` a key; `any_other_key_is_ignored` asserted `w` was ignored and was not on the list. Not H-1211-existing-assertions-edited-after-the-red-commit: the edit was in the acceptance commit, where it belongs.
