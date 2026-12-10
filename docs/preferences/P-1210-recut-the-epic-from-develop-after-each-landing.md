---
id: P-1210-recut-the-epic-from-develop-after-each-landing
title: "Recut the epic from develop after each landing."
date: '2026-12-10'
---
- **P-1210-recut-the-epic-from-develop-after-each-landing: Recut the epic from develop after each landing.**
  The human keeps GitHub's "automatically delete head branches" on, because they do not like
  merged branches hanging around, so merging a landing PR deletes the epic branch. That is
  expected: when work goes on, cut the epic again from the new `develop`, without asking or
  reporting it as a problem. From 2026-12-10, after the setting deleted `epic-get` at landing
  PR #52: "I just don't like branches hanging out ... you always cut the branch again from the
  new develop after I do a merge. Just know that that's what's going to happen and it's fine".
