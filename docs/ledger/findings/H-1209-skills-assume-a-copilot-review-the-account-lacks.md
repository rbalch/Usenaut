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
- **Lesson:** Adopting a template step that depends on an outside service needs that service checked at adoption. Fix drafted as HF-03 (harness-fixes fixes/), stacked after HF-02; P-1209-no-copilot-review-on-this-repo records the decision, but it settles nothing until it reaches `develop`, and a preference cannot waive a section 8 merge condition, so until HF-03 lands the override has to be carried in each run's briefs and recap.
