---
id: P-1214-codex-proves-quality-without-repeat-polish
title: 'Codex proves quality without repeat polish.'
date: '2026-12-14'
---
- **P-1214-codex-proves-quality-without-repeat-polish: Codex proves quality without repeat polish.**
  Codex earns 5/5 by proving the agreed behavior, correctness, security,
  maintainability, and required checks. Optional polish cannot lower that score.
  The agent runs the app before the human confirms behavior and appearance.
  Reviewers inspect full-suite evidence tied to the reviewed code, independently
  run Try it, and focus later rounds on fixes and regressions. Keep settled findings
  settled unless new evidence or the human changes the decision. After two failed
  rounds on one disputed finding, use a fresh reviewer; ask the human if evidence
  cannot settle it. Keep the outside-feedback threshold and its exceptions. From
  the 2026-12-14 harness discussion and picker answers: improve speed without
  lowering quality or security, implement in one PR to develop, and change Codex
  only so the human can compare it with Claude. Shared AGENTS.md may name the
  difference; leave Claude's files and branches alone. This preference applies to
  Codex only and changes neither mutation policy nor human holds.
