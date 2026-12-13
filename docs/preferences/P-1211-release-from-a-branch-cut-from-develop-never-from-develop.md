---
id: P-1211-release-from-a-branch-cut-from-develop-never-from-develop
title: "Release from a branch cut from develop, never from develop."
date: '2026-12-11'
---
- **P-1211-release-from-a-branch-cut-from-develop-never-from-develop: Release from a branch cut from develop, never from develop.**
  A release PR into `main` comes from `release-<YYYY-MM-DD>`, cut from `develop`'s tip, never
  from `develop` itself, so `develop` keeps taking merges while the release waits. A fix for the
  release lands by a PR into the release branch, which runs CI because its base is not `main`.
  From the human on 2026-12-11, after a release PR opened straight from `develop` (#83, replaced by
  #86): "do not directly send develop to main. always cut a branch so that develop can keep going".
