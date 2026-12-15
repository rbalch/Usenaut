# Codex review policy

This policy applies only to Codex. Read the shared workflow and role first, then
apply this policy. It replaces their score target, cheap-nit fix rule, duplicate
full-suite runs, and repeat-review rules. The Codex paragraph in `AGENTS.md`
authorizes these differences. Claude keeps its own workflow unchanged.

Keep the shared requirements for acceptance tests first, independent red proof,
Try it, live rules, security, triage, branch handling, and human approval. Keep
mutation-testing policy and human holds as settled on the task's branch; this
policy neither lifts a hold nor changes when mutations or hand plants run.
Read pending preferences on other branches as context, not permission.

## What 5/5 means

5/5 means ready to ship within the agreed scope, with evidence for all five claims:

| Claim | Evidence needed |
|---|---|
| Works | The agent ran the promised behavior in the actual app through the task's Try it. For a screen change, save the required captures and check the specified text and interactions. |
| Correct | Tests cover requirements, likely failures, and relevant edge cases; new acceptance tests have the required red proof. |
| Secure | Review checked the risks this change creates: credentials, untrusted input, file writes, network requests, and download consent where relevant. Name the paths checked and focused tests; explain any category that does not apply. |
| Maintainable | Code fits the design, has clear responsibilities, and has no concrete maintainability defect requiring a fix. |
| Verified | Required checks pass on the reviewed code; reports link to real results and state their limits. |

The builder and reviewer run Try it before the human. The human confirms behavior
and judges appearance; their later run cannot stand in for missing agent evidence.
Use fakes for automated tests, never live Easynews or the live LLM. Label fixture
checks and any separately authorized live checks honestly. Do not claim a fixture
run proves live integration, or a text capture proves visual approval. If a required
check needs unavailable access, report the gap; do not award 5/5 or mark it ready.
Keep the shared draft-PR path for checks that cannot yet run.

Optional style advice cannot lower the score or start a fix round. A maintainer's
preferred spelling or structure alone is not a defect. A maintainability blocker
must name the current code problem, its concrete consequence, and a bounded fix.
Do not require a future bug reproduction to prove a present design or requirement
violation, but do not invent a future bug to turn taste into a blocker.

Every blocking finding names the trigger or unmet requirement, evidence (or the
focused check needed), consequence, and resolution condition. A credible security
or data-loss concern stays open until checked or explicitly decided by the human.
Missing evidence is `not_run` with the next check, never a pass or a low-risk guess.

For `local-build`, require APPROVE and 5/5 before opening a ready task PR or merging
it. Each reviewer scores their own remit; both must approve and the combined report
must cover all five claims. Below 5, name the unproved claim and action needed.
Keep scores 1–3 for substantive failures and incomplete verification; do not use
4/5 to seek polish. If optional advice is all that remains, award 5/5.

For `pr-feedback`, keep `AGENTS.md`'s likelihood × impact threshold, exceptions,
and approval floor of 4. An accepted limitation does not itself lower the score:
5/5 can include it when the required claims are proved within that accepted scope.
Never use the numeric threshold to bypass a requirement, failed required check,
live rule, credible security/data-loss concern, or outstanding human request.

## Evidence and check ownership

The builder supplies a verification record in its run's scratch directory, with
the actual logs. Each check records:

- Commit SHA, Git tree ID, absolute checkout, and clean tracked-file state.
- Exact command, scope/base if relevant, exit code, log path, and test summaries.
- Relevant Nix/toolchain and fixture setup, without secrets or personal endpoints.
- What it proves, what it does not prove, and any required check not run.

Run checks on a committed clean tree. Record `git rev-parse HEAD`,
`git rev-parse HEAD^{tree}`, and tracked status before and after checks. Account for
untracked inputs: test source, fixtures, configuration, and scripts must be tracked
or identified reproducible inputs. Ignored build output alone is not a source change.
Do not treat a clean tracked status as proof that hidden inputs cannot affect a run.

| Check | Owner and reuse |
|---|---|
| Full gate | Builder runs `make check`. Reviewer reads the actual log and confirms identity, scope, completion, and test summaries. Do not separately rerun `make controls`, `make governance`, `make test`, or the full green suite already covered by that run. |
| Red proof | Reviewer independently verifies required acceptance-test red proof and `make red-proof`; unchanged red-commit evidence can be reused in later rounds. Shared exceptions still apply. |
| Try it | Builder runs it; code reviewer independently reruns it from a clean state. Capture real commands/output and relevant screens. In fix rounds, rerun affected steps and any steps whose inputs or setup changed; retain evidence for the rest. |
| Focused checks | Reviewers run checks needed to establish or disprove findings, including relevant security paths. |
| Mutations and hand plants | Follow the existing applicable workflow and human holds; these are not waived by shared full-suite evidence. Revert plants before any final verification. |

Shared results count as verification only after inspection. Mark provenance as
`reused`, not `executed`. Missing, stale, incomplete, inaccessible, or suspect logs
require a new run by the builder or reviewer. A failed gate requires a full gate
rerun after the fix; a successful component run cannot replace it.

Any tracked edit invalidates full-gate evidence. Run `make check` on the final
committed tree after fixes, including docs or settings edits. On a squash, evidence
can transfer only when `git rev-parse <tested-sha>^{tree}` equals the final tree ID,
the relevant environment and inputs are unchanged, and the shared base/patch checks
pass. Record both SHAs and the equality check. A changed base invalidates checks
whose scope depends on that base, even if the tree matches. Merge or rebase results
that change the tree require a fresh gate and affected behavior checks.

## Review rounds

Dispatch code and boundary reviewers concurrently at the same commit, in separate
checkouts, with the builder idle. Respect the session's worker limit. Give each the
task, review stage, evidence paths, prior decisions, human holds, and this policy.
Neither edits source in the other's checkout. Use separate fixture ports/data.

Read both reports before sending one agreed fix list. Independently assess each
finding; do not send disproved claims to the builder. Include the behavior the fix
must preserve and the check that will show it works.

Later reviews inspect the fixes and possible regressions, with focused execution.
Retain the earlier whole-change review against its SHA. New real defects still
block; optional polish does not restart the review. Keep a decision record keyed
by failure condition, with evidence, action, and originating report/thread. Carry
it in every brief. Reopen a settled case only for new evidence about the failure or
its risk, or an explicit human override; another report of the same case is not new
evidence. Preserve the shared triage rules and record findings rather than dropping
them when fixed.

After two unsuccessful fix rounds on the same disputed finding, pause the builder
and assign one fresh reviewer to check that case. Give it the original task, current
code, both positions, prior evidence, and the resolution condition. It reproduces
the case or establishes the requirement violation and recommends fix, decline, or
needs-human. This replaces an automatic "reviewer wins" for an unresolved dispute;
normal model escalation still applies. If evidence remains insufficient, ask the
human. A round cap never grants approval. Do not repeat arbitration indefinitely:
if its proposed resolution fails to settle the same case, ask the human.

## Reports and PRs

Keep `review.md` and `review.json`, their existing fields, verdicts, and check result
values. Add these fields to each required-check record: `source` (`executed`,
`reused`, or `none`), `tested_sha`, `tree_id`, and `evidence` (log path or reference).
Use null identity fields when no run applies and state why in `notes`. Record scope
and reuse validation in `notes`. Add `claims`, an object keyed by `works`, `correct`,
`secure`, `maintainable`, and `verified`; each has `status` (`proved`, `unproved`, or
`outside_remit`) and an `evidence` list. Do not expose private reasoning; give only
check results and concise review findings. Both reviewers report these claims in
their own reports; the code reviewer owns the shared `review.md`/`review.json` files.
The orchestrator checks that none remains unproved or uncovered across the reports.

For a score below 5, add `score_reason` with the unproved claim and next action.
For 5, use null. Keep `prior_decisions`, including accepted limitations. Put the
resolution condition in each blocking finding's existing `concrete_fix` field.

PRs include the actual Try it results, relevant captures, verification summary,
accepted limitations, and Choices made. Keep evidence files accessible to reviewers
while the PR is open; put the needed excerpts/captures in the PR rather than relying
on an expiring scratch path. Never publish secrets. The PR says whether checks used
fixtures or live services and names any remaining human-only visual judgment.

For docs/settings changes, use suitable checks and instruction scenarios rather
than inventing app behavior or a failing Rust acceptance commit. Explain any
`not_applicable` checks. This does not exempt feature work from test-first checks.
