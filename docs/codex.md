# Codex in Usenaut

Codex reads `AGENTS.md` for the project contract. Project skills live in
`.agents/skills/`; agent roles and settings live in `.codex/`. The skill and role
entry points read the existing `.claude/` files as their base. Codex then applies
[its review policy](codex-review.md); Claude keeps its own process. Keep those
source files when using Codex; do not edit them to tune Codex.

Start a new Codex session after installing these files. Trust this repo to load
its project settings. Invoke `$planner`, `$orchestrate tasks/<slug>`,
`$pr-feedback`, `$finding-triage`, or `$ledger-ops`. If a running session has not
loaded a skill, read its `.agents/skills/<name>/SKILL.md` by path.

## Settings and access

`.codex/config.toml` keeps the workspace sandbox and selects Auto-review
(`approval_policy = "on-request"`, `approvals_reviewer = "auto_review"`).
Routine work inside the sandbox runs without a prompt. A separate reviewer
handles eligible requests for more access. Network access stays restricted.
Auto-review can deny a request; it does not grant full access or guarantee safety.

In the desktop app, select **Approve for me** below the message box for the
current chat. Project settings do not change an already running session or
override managed policy. `.git`, `.codex`, and `.agents` remain protected paths;
editing them may still need approval. Keep existing review and landing approvals.
Follow `P-1214-routine-agent-work-proceeds-without-prompts` for when to ask.

## Tool and model mappings

Read the shared role or skill, then `docs/codex-review.md`. Its named replacements
take precedence over the shared scoring, check repetition, and fix-loop wording,
including older instructions to preserve every source check. Other requirements,
including test-first checks, review stages, triage, and human decisions, still
apply. Reading a workflow to maintain it does not start that workflow.

| Claude instruction | Codex action |
|---|---|
| `Agent`, `subagent_type: <role>` | Spawn the matching role in `.codex/agents/<role>.toml`. |
| `SendMessage` | Send a message to a running worker; use the follow-up/resume tool to start an idle worker again. |
| `AskUserQuestion` | In Plan mode, prefer the native `request_user_input` picker when available. Otherwise use the available question tool, preferably `request_user_input_async`. Put the recommended choice first and label it `(Recommended)`; keep the client's free-text answer available. Wait for an answer before dependent work. |
| `Read`, `Grep`, `Glob`, `Bash`, `Edit`, `Write` | Use file reads, `rg`, shell commands, and patch tools available in this session. |
| `isolation: "worktree"`, `EnterWorktree` | Create and name a Git worktree before dispatch; see below. |
| Session scratchpad | Make a unique directory under `/tmp` for the run; give each worker its own subfolder. |
| Sonnet | `gpt-6.2-sol`, `medium` effort. |
| Opus | `gpt-6.3-astra`, `high` effort. |

Builder, task-critic, thread-judge, and boundary-reviewer use Sol. Reviewer and
control-author use Astra. The main session keeps the user's chosen model.
Keep the source workflow's escalation triggers; an escalated Sol role uses Astra.

Some hosts expose `collaboration.spawn_agent` without a role selector. In that
case, read the role TOML and pass its `developer_instructions`, model, and effort
in the worker brief and spawn fields. Use `fork_turns="none"` when setting a
model or effort on this host. Pass all task context, source paths, review stage,
prior decisions, and holds explicitly. For escalation, use a fresh generic worker
with the same role instructions and Astra settings: a native role's pinned model
can take precedence over a spawn override. Never send Claude model names.

Respect the session's worker limit. Queue work when slots are full; do not drop
reviewers. A role's read-only wording is a work constraint, not a separate OS
sandbox: workers inherit the parent's permissions.

The app controls keyboard navigation and the question widget. Do not claim the
fallback has the native picker's arrow-key interface. Repo files cannot switch a
running chat's mode. Do not send repeated test questions once the user has picked
their preferred interface.

## Worktrees

Codex workers may share the parent's directory. Spawning alone does not isolate
files. The orchestrator stays in the root checkout on `develop`.

Before a builder starts, fetch and verify the base as the source workflow says,
then create a fresh branch and worktree from that exact base:

```sh
git worktree add -b <new-task-branch> .worktrees/<unique-task-name> <base>
```

Pass its absolute path in the brief. The builder checks its branch and base there,
then runs the Nix setup. This replaces Claude's automatic worktree creation and
initial `git reset --hard <base>`; never reset the shared root checkout.
If a source step explicitly resets an epic after a failed sync, that is a separate
operation and keeps its original scope and checks.

For new checkouts, map `.claude/worktrees/` examples to `.worktrees/`. For an
existing branch, find its real path with `git worktree list --porcelain`; keep that
path even if Claude created it. Never take over another session's checkout.
Give the boundary reviewer its own detached checkout at the reviewed SHA, as the
workflow requires. Give the code reviewer the builder's checkout only while the
builder is idle. Use an explicit working directory on every command.

The Claude setting `worktree.baseRef: head` needs no copied setting: the command
above supplies the agreed base. `respectGitignore: false` maps to targeted reads
of ignored task files, or `rg --hidden --no-ignore` with an explicit task path.
Do not scan secrets or all ignored output just to find a task.

The source roles ask for foreground commands. Codex may return a session ID for
a long foreground command: poll that session until it ends and collect its exit
code. Do not start detached jobs or claim success before collecting the result.

## Where things live

| Item | Project | Personal |
|---|---|---|
| Instructions | `AGENTS.md` | `~/.codex/AGENTS.md` |
| Skills | `.agents/skills/<name>/SKILL.md` | `~/.agents/skills/` |
| Agent roles | `.codex/agents/*.toml` | `~/.codex/agents/` |
| Settings and MCP servers | `.codex/config.toml` | `~/.codex/config.toml` |

Plugins bundle skills and tools; use the app's plugin manager to install and
update them. This repo adds no plugin or MCP server: `.claude/` has none to port.
MCP server definitions go under `[mcp_servers.<name>]` in config; keep tokens and
personal endpoints outside the repo. Do not hand-edit installed plugin caches.

Sources: [skills](https://learn.chatgpt.com/docs/build-skills),
[config](https://learn.chatgpt.com/docs/config-file/config-basic),
[Auto-review](https://learn.chatgpt.com/docs/sandboxing/auto-review).
