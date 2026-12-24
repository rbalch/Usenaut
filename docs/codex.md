# Codex in Usenaut

Read [AGENTS.md](../AGENTS.md), the [Seshat skill](../.agents/skills/seshat/SKILL.md)
and [Codex review policy](codex-review.md). Start a fresh session after updating
the skills. Use `$seshat` to plan, resume or review a feature. If the session
cannot find the skill, read the file from the checkout.

## Setup

The root flake supplies Seshat. Use `nix develop --command seshat progress`
or enter the shell with `nix develop`. On a new clone, fetch `origin/develop`
and set `git config --local seshat.base refs/remotes/origin/develop`.
Linked worktrees share this setting, tasks and review history. A fresh clone
discovers committed features from the last fetched base.

Run `seshat watch` to follow progress. Interactive Watch checks linked reviews
on GitHub and can close local tracking after a confirmed merge. Use
`seshat progress --json` for a local snapshot. Keep private details out of
briefs, prompts, records and reports.

For an upgrade, update the revision and source hash in `flake.nix`. Run
`seshat init` in a temporary Git repo with the new shell. Review changes
to both skill files before copying them here. The installer refuses to replace
a differing file. The Python tests check both clients against the pinned CLI.

## Access and worktrees

`.codex/config.toml` keeps the workspace sandbox, restricted network and
automatic approval review. Trust the project to load its settings. Managed
policy can restrict access to Git metadata, agent settings or skills.
Keep user approvals and follow P-1214-routine-agent-work-proceeds-without-prompts.

Use the interactive question picker when a decision needs the user. Put the
recommended choice first, label it `(Recommended)`, allow free text and wait
for the answer before dependent work. Group related choices.

Give each worker its absolute worktree path, branch, base, task, review
stage, prior decisions and holds. Have workers check the path and revision
before running any command. Never switch, reset or stash the main checkout
for a worker. Use a separate detached worktree at the reviewed commit for
the boundary review. The code reviewer can use the builder’s checkout
while it is idle. Queue work if slots are full.

Keep logs under a unique scratch directory per run. Wait for any command
that returns a session ID and check its exit status. Keep reviews independent
and follow the evidence rules in the review policy.
