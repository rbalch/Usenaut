---
id: P-1209-releases-are-calver-tags-cut-on-every-merge-to-main
title: 'Releases are CalVer tags cut on every merge to main.'
date: '2026-12-09'
---
- **P-1209-releases-are-calver-tags-cut-on-every-merge-to-main: Releases are CalVer tags cut on every merge to main.**
  A merge to `main` releases automatically, tagged by the merge commit's UTC date
  (`v2026.12.9`, `.N` for a second that day), with no manual version bump and no bot commit
  back to `main`. Chosen over a `Cargo.toml` semver bump checked in the develop→main PR and
  over auto-bumping from conventional commits. The version a release build reports comes from the
  commit, not a file. Decided planning `release`, 2026-12-09.
