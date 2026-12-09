---
id: P-1209-no-copilot-review-on-this-repo
title: 'No Copilot review on this repo.'
date: '2026-12-09'
---
- **P-1209-no-copilot-review-on-this-repo: No Copilot review on this repo.** The owner's GitHub
  account has no Copilot, so no PR requests `@copilot`, and orchestrate section 8's two Copilot
  merge conditions (Copilot reviewed the head, Copilot's threads handled) do not apply. Every
  other section 8 condition still holds. Outside review threads, when a human leaves them, still
  go through `pr-feedback`. Decided by the human during the ci-checks run, 2026-12-09. HF-03
  (harness-fixes) removes Copilot from the skill text; delete this preference in that change.
