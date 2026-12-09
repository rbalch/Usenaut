---
id: P-1209-fix-harness-gaps-before-the-next-epic
title: 'Fix harness gaps before the next epic.'
date: '2026-12-09'
---
- **P-1209-fix-harness-gaps-before-the-next-epic: Fix harness gaps before the next epic.** When an
  audit finds defects in the harness the build loop depends on (gates, reviewer agents, skills),
  they become a small plan of their own that lands before the next feature epic starts, so its
  builders and reviewers run on the fixed harness. Preferred over folding them into an unrelated
  plumbing task or logging them for later. Decided after the post-sync harness audit,
  2026-12-09.
