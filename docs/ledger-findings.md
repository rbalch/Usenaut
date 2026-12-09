# Ledger findings

The experiment log. Every dislike of agent output gets sorted into a bin and recorded
here, whether or not it becomes a control. An unlogged finding is a lost data point.

- **Bin 1** — already covered by a linter or type-checker. The harness adds nothing.
- **Bin 2** — a concrete, checkable, systemic pattern. **This is the value.**
- **Bin 3** — genuine subjective taste. No control will ever catch it.

Rule of three: a Bin 2 finding stays in the soft layer (a note, a nudge, a one-off
correction) until its **third** sighting. Only then does it earn a decision and a
CI-enforced control.

**The falsifiable test:** if Bin 2 stays fat and review burden measurably shrinks, the
harness earns its keep. If nearly everything lands in Bin 1 or Bin 3, this is
complicated linters plus a wiki and we should say so and drop it. Do not judge it by
"does CI go red."

See the `finding-triage` skill for the procedure and the entry template.

Findings about the **harness itself** — something it got wrong, friction that felt like
ceremony, a control that fired on correct code — are worth logging here too. Mark them
as harness findings and leave them unbinned; the bins sort dislikes of *agent output*,
and forcing a harness observation into one loses what makes it interesting.

---

## Findings

### F-1 — Ranking defaults hard-coded in Rust alongside the shipped example prefs file
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 2
- **Claim:** Default preference values (orders, bands, weights, penalties) appear as literals in `crates/usenaut-core/src/**` instead of being derived from the shipped `docs/examples/prefs/*.toml`; nothing asserts the two agree.
- **Sightings:** 1
- **Action:** soft — fixed in review (defaults now `include_str!` the example file). No control yet.
- **Notes:** Both reviewers flagged it independently. Likely to recur in T-08 (score weights) and T-09 (prompt defaults). A candidate control is a test that each `docs/examples/prefs/*.toml` is the sole source of its type's defaults.

### F-2 — Parser diagnostics echo input values into error messages
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 2
- **Claim:** An error built from a serde/toml/json diagnostic contains the offending input value. This is checkable by feeding a marker string into each parse path and asserting the marker is absent from the error's `Display` and `Debug`.
- **Sightings:** 1
- **Action:** soft — fixed in review (`(value withheld)`; secrets report a line number only).
- **Notes:** This will recur wherever untrusted or secret-adjacent text is parsed: Easynews JSON (T-03), LLM output (T-09). The redaction string-matches serde wording, which is brittle; centralise it if it recurs.

### F-3 — Deserialized config structs missing `deny_unknown_fields`
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 2
- **Claim:** A `#[derive(Deserialize)]` struct that models a user-edited file (`config.toml`, `secrets.toml`, `prefs/*.toml`) lacks `#[serde(deny_unknown_fields)]`. This is greppable.
- **Sightings:** 1
- **Action:** soft — fixed in review (the secrets structs had it missing while config and prefs had it).

### F-4 — `panic!` used to sidestep the enabled `clippy::expect_used` lint
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 1
- **Claim:** Non-test code calls `unwrap_or_else(|e| panic!(..))` (or similar) where `.expect()` would trip an enabled lint. `clippy::panic` catches it.
- **Sightings:** 1
- **Action:** fixed in review (the panicking `Default` was removed). If it recurs, add `panic = "warn"` to `[workspace.lints.clippy]` rather than a ledger control.
- **Notes:** Both reviewers first rated it acceptable or taste, and the orchestrator overruled them. Reviewers rationalise a well-commented lint dodge, so it is worth adding to the reviewer brief.

### F-5 — Stringly-typed config value accepted at load, malformed reads as "unlimited"
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** 3
- **Claim:** `bandwidth_limit = "banana"` loaded, and an accessor returned `None` (no limit) for a malformed value. Whether a field deserves a typed parse is a judgement call per field, and no machine check generalises it.
- **Sightings:** 1
- **Action:** fixed in review (validated at load; the accessor returns `Result`). Taste, logged honestly.

### H-1 (harness) — `make check` silently stopped testing the code once the crate became a workspace
- **Date:** 2026-12-09 (T-01, PR #2)
- **Bin:** — (harness finding)
- **What happened:** The scaffold's Makefile ran a bare `cargo test` / `cargo clippy` / `cargo fmt`, which cover only the root package. After T-01 made a workspace, `make check` went green with 0 Rust tests run, and the builder's "make check exit 0" evidence was true but empty. Only the reviewer, by reading test counts, caught it. Fixed in PR #2 (`--workspace` / `--all`).
- **Lesson:** "exit 0" is not evidence without the test-count lines. Orchestrator briefs now ask for `test result:` lines. The `new-project` scaffold template should ship `--workspace` from day one. That is an upstream fix, outside this repo.

### H-2 (harness) — GitHub Actions never runs
- **Date:** 2026-12-09
- **What happened:** `ci.yml` is registered and active and Actions is enabled, but the repo has 0 runs ever: none for the scaffold push to `develop`, and none for PR #1 even after a close/reopen. CI enforcement is currently fiction; only local `make check` gates. Likely an account-level setting or billing problem. Waiting on the human.

<!--
### F-1 — <one-line description>
- **Date:** YYYY-MM-DD
- **Bin:** 2
- **Claim:** <the dislike, stated so a machine could check it>
- **Sightings:** 1
- **Action:** soft — noted, no control yet
- **Notes:** <anything surprising about the harness itself>
-->
