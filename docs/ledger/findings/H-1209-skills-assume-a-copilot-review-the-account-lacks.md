---
id: H-1209-skills-assume-a-copilot-review-the-account-lacks
kind: harness
title: 'Skills assume a Copilot review the account lacks'
date: '2026-12-09'
bin: null
---
### H-1209-skills-assume-a-copilot-review-the-account-lacks — Skills assume a Copilot review the account lacks
- **Date:** 2026-12-09 (ci-checks run, PR #18)
- **What happened:** orchestrate and pr-feedback make a completed Copilot review a merge condition for every PR into an epic, and request `@copilot` on every PR. The human's GitHub account has no Copilot, so every merge would wait forever. harness-sync already noted Copilot did not review this repo, but kept the conditions.
- **Lesson:** Adopting a template step that depends on an outside service needs that service checked at adoption. Fix drafted as HF-03 (harness-fixes), stacked after HF-02; a preference recording the decision was drafted and then withdrawn before it reached `develop` at the human's request, since HF-03 carries it and a preference cannot waive a section 8 merge condition anyway. Until HF-03 lands, the override is carried in each run's briefs and recap.
