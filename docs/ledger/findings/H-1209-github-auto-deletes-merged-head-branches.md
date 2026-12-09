---
id: H-1209-github-auto-deletes-merged-head-branches
kind: harness
title: 'GitHub auto-deletes merged head branches'
date: '2026-12-09'
bin: null
---
### H-1209-github-auto-deletes-merged-head-branches — GitHub auto-deletes merged head branches
- **Date:** 2026-12-09 (HF-01, #16 merged into the epic)
- **What happened:** after `gh pr merge 16 --merge`, GitHub deleted `hf-01-governance-walk-rust-teeth` itself and retargeted the stacked #19 to the epic. orchestrate section 8 says GitHub does not auto-delete there and scripts `gh pr edit --base` then `git push --delete`; both then failed harmlessly ("already exists", "remote ref does not exist").
- **Lesson:** the repo has "automatically delete head branches" on. The skill's steps are still safe (idempotent in effect), but its claim is false here; worth a line in the skill or the template-sync record.
