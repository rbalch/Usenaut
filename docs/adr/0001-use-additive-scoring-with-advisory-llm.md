---
adr-id: ADR-0001
status: accepted
date: 2026-12-09
components: [usenaut-core/rank, usenaut-core/llm]
tags: [ranking, llm, preferences]
decision-makers: [Ryan Balch]
related-adrs: []
supersedes: []
superseded-by: []
---

# ADR-0001: Use additive scoring with an advisory LLM

## Summary (Y-Statement)

In the context of ranking Easynews releases against the user's stored preferences,
facing a local reasoning LLM that takes about 11 s per call and must never break hard
limits, we decided for deterministic additive (TRaSH-style) scoring, with the LLM only
advising on near-ties, and against strict lexicographic ordering or letting the LLM
rank everything, to achieve fast, repeatable and explainable picks that still work when
the LLM is offline, accepting that score weights need hand tuning and that the LLM's
judgement only shows at the margin.

## Context and Problem Statement

Usenaut picks one release out of dozens of candidates that vary in resolution, codec,
source, HDR, audio language, size and group. The user wants to see why a release was
picked so they can override it, wants hard limits that are never broken, and runs a
local reasoning model (inkling) that is slow and sometimes unreachable. How should the
ranking be built?

## Decision Drivers

* Hard limits (max size, English audio, blocked sources) must hold regardless of the
  LLM (see AGENTS.md).
* Every pick must come with a reason made of preferences that matched.
* The tool must still work, by rule-based ranking, when the LLM is down.
* LLM latency (about 11 s) rules out a call per candidate.
* Preferences are user-editable data, not code.

## Considered Options

1. **Additive scoring, advisory LLM**: every preference adds or subtracts points;
   the breakdown is the explanation; one batched LLM call re-orders only candidates
   within the clear-winner margin and adds a one-line reason.
2. **Strict lexicographic order**: resolution, then codec, then source, then size.
3. **LLM ranks everything inside hard limits**: deterministic code only removes
   junk; the LLM orders the rest.

## Decision Outcome

Chosen option: **"Additive scoring, advisory LLM"**. It is the only option that meets
every driver at once. The explanation comes for free, behaviour is repeatable and
testable without the LLM, the offline fallback is the same code path, and the LLM is
called once and only when the decision is close.

### Consequences

* Good, because each pick is explained as "+40 AV1, +30 2160p, −15 dual-audio dub".
* Good, because ranking is deterministic and covered by fixture tests.
* Good, because an LLM outage changes only the tie-breaks.
* Bad, because the weights and size bands need tuning by hand; this is mitigated by
  override learning, which suggests prefs edits.
* Bad, because strict ordering would be simpler to explain for a single axis.

## Implementation Guidance

* **Affected paths:** `crates/usenaut-core/src/rank/`, `crates/usenaut-core/src/llm/`,
  `~/.config/usenaut/prefs/video.toml` (weights live here).
* **Pattern:** filter → score → advise. The advisor receives only candidates already
  ranked and inside hard limits, and can only re-order within the near-tie set.
* **Anti-pattern:** score weights as Rust constants; the LLM adding or removing
  candidates; any path where LLM output bypasses the filter.

## More Information

* Spec: `docs/specs/first-slice.md`
* TRaSH guides on custom formats: https://trash-guides.info/
