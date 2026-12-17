---
id: DEC-2
title: Next-move prompts must report the initial query and row counts, each whole-show season count and the bulk episode totals once coverage is complete
status: accepted
kind: preserved
created: 2026-12-16
superseded_by: null
controls:
  - path: crates/usenaut-core/tests/get_movie.rs
    type: test
    enforcement: block
    pragma: supported
  - path: crates/usenaut-core/tests/get_season.rs
    type: test
    enforcement: block
    pragma: supported
---

## Rule

Each next-move prompt must reflect completed searches. Include the initial query,
rows found and rows kept. Report each season searched in a whole-show move,
including zero matches. When all season pages, episode lists and history are
available, give the bulk option's new and already owned episode counts.

## Context

F-1216-a-prompt-reports-defaults-in-place-of-search-facts recurred three times.
The initial record lost the query and row count. A whole-show search lost later
season counts after recording the requested season. The bulk option still offered
to scan after the last season arrived. The prompt renderer cannot recover facts
that these three paths omit.

## Consequences

Fake searches and a recording model check a film with two rows and one match,
an episode search that finds results in two seasons and none in a third, and a
season search that combines its first page with the remaining seasons. The bulk
option may offer to scan while coverage is incomplete. The checks use the data
fields in the outgoing prompts and run without live services.

## Rejected alternatives

- Full prompt snapshots would also fail on changes to unrelated instructions.
- A check of the renderer alone would miss all three losses upstream.
