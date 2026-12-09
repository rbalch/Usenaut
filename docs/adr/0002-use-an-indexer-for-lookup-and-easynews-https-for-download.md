---
adr-id: ADR-0002
status: accepted
date: 2026-12-09
components: [usenaut-core/indexer, usenaut-core/search]
tags: [transport, indexer, obfuscation]
decision-makers: [Ryan Balch]
related-adrs: []
supersedes: []
superseded-by: []
---

# ADR-0002: Use an indexer for lookup and Easynews HTTPS for download

## Summary (Y-Statement)

In the context of finding releases that are posted under obfuscated, hash-like names,
facing a transport decision (2026-12-09) that keeps Usenaut on Easynews HTTPS with no
NNTP, we decided to use a Newznab indexer only as a lookup from title to obfuscated
names, then search and download those names over Easynews HTTPS, and against
downloading the indexer's NZB over NNTP or ignoring obfuscated posts, to achieve
access to releases a title search cannot find without a second transport, accepting
that only posts Easynews has indexed (and ideally unpacked) are reachable, and that an
indexer account costs money.

## Context and Problem Statement

Popular films are often posted under random names so that takedown bots, which match
on titles, miss them. Easynews search matches on names, so these posts are invisible to
a title query. For *Transformers: Revenge of the Fallen* the readable single files are
all 1.6 GB or less (`docs/specs/easynews-api.md`, findings 8 to 11). Indexers decode
obfuscated posts and expose them through the Newznab API as NZBs, which are lists of
Usenet message IDs and file subjects. How should Usenaut reach these posts?

## Decision Drivers

* Transport stays Easynews HTTPS (AGENTS.md, decided 2026-12-09); the download path is
  already behind a trait for a later NNTP option.
* No par2 repair or unpacking beyond store-mode RAR is in scope.
* Identity must be checkable: a hash name says nothing about its content.
* The human has no invite to the closed indexers; NZBGeek is open sign-up.
* It is unknown whether an indexer helps at all, so the first step must be cheap to
  try and cheap to abandon.

## Considered Options

1. **Indexer lookup plus Easynews HTTPS**: query the indexer by IMDb id, read the file
   names out of the NZB, search Easynews for each name, and download the matching rows
   over HTTPS, checked against the TMDB runtime.
2. **NZB over NNTP**: fetch the NZB's articles from Easynews's NNTP servers, decode
   yEnc and reassemble.
3. **No indexer**: stop at RAR sets and title variants, and report "not found".

## Decision Outcome

Chosen option: **"Indexer lookup plus Easynews HTTPS"**. A live probe showed Easynews
finds an obfuscated name by exact search, and that it serves sets it has unpacked as
ordinary video rows. The download, naming and history code is reused as is, and no
second transport is added.

### Consequences

* Good, because obfuscated posts become reachable without NNTP, yEnc or a new download
  path.
* Good, because `usenaut indexer search` lets the human test whether the indexer helps
  before the bridge is built, and drop it if not.
* Bad, because a post Easynews has not indexed, or one only reachable as a passworded
  set, stays out of reach. NNTP would reach more.
* Bad, because a new secret (the API key, also embedded in NZB URLs) and a paid
  account join the system.
* Neutral, because the bridged candidate cannot use the title check and relies on the
  indexer's identification plus the runtime check.

### Confirmation

Task 5's checkpoint in `docs/specs/hard-to-find.md`: if the indexer finds nothing
better for the human's test titles, the bridge is dropped and this ADR is revisited.

## Pros and Cons of the Options

### NZB over NNTP

* Good, because it reaches every post the indexer knows, including those Easynews's
  HTTPS search does not surface.
* Bad, because it reverses the HTTPS-only transport decision and adds NNTP, yEnc and
  connection handling.
* Bad, because obfuscated sets often need par2, which is out of scope.

### No indexer

* Good, because it costs nothing and adds no secret.
* Bad, because the probe suggests the best copies of popular films are often obfuscated
  and stay unreachable.

## More Information

* Probe data: `docs/specs/easynews-api.md`, findings 8 to 11, and
  `docs/specs/hard-to-find/fixtures/`.
* Plan: `docs/specs/hard-to-find.md`.
