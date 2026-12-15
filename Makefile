.PHONY: help sync build run fmt views views-check governance ledger preferences entries-check controls fitness lint lint-rust lint-py harness test test-rust test-py check tasks mutants red-proof

.DEFAULT_GOAL := help

# Every target assumes the flake's devShell: `nix develop`, or direnv with `.envrc`.

help: ## Show this help message
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-20s\033[0m %s\n", $$1, $$2}'

sync: ## Sync the governance harness's Python tools (fails on a stale uv.lock)
	uv sync --locked

build: ## cargo build
	cargo build

run: ## cargo run -- $(ARGS)
	cargo run -- $(ARGS)

fmt: ## Format Rust and Python
	cargo fmt --all
	uv run ruff format .

# --- Governance --------------------------------------------------------------

views: ## Regenerate governance/views/RULES.md + registry.json
	uv run python governance/scripts/build_views.py

views-check: ## Fail if the generated files are stale or hand-edited
	uv run python governance/scripts/build_views.py --check

governance: ## Integrity + drift check (the linchpin)
	uv run python governance/scripts/check_governance.py

# The ledger and the preferences are one file per entry (docs/ledger, docs/preferences); log_entries.py builds the views.
# REFS=origin also counts the entries on every fetched origin branch (fetch first); the views are never a gate.
REFS ?=

ledger: ## Build build/ledger.md from docs/ledger (REFS=origin counts every fetched branch)
	@case "$$REFS" in *[!A-Za-z0-9._/-]*) echo "REFS must be a remote name" >&2; exit 1;; esac
	uv run python governance/scripts/log_entries.py view $(if $(REFS),--refs $(REFS))

preferences: ## Build build/preferences.md from docs/preferences (REFS=origin adds every fetched branch); read it before deciding a fork
	@case "$$REFS" in *[!A-Za-z0-9._/-]*) echo "REFS must be a remote name" >&2; exit 1;; esac
	uv run python governance/scripts/log_entries.py view --kind preferences $(if $(REFS),--refs $(REFS))

entries-check: ## Validate docs/ledger and docs/preferences (file names, fields, no duplicate id, every id named has its file)
	uv run python governance/scripts/log_entries.py check
	uv run python governance/scripts/log_entries.py check --kind preferences

controls: lint fitness ## Lint (rustfmt, clippy, ruff, ty), then every fitness control

fitness: ## Run every fitness control script
	@for c in controls/fitness/*.py; do \
		echo "control: $$c"; \
		uv run python "$$c" || exit 1; \
	done
	cargo test --workspace control_

lint-rust: ## rustfmt + clippy (warnings are errors)
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings

lint-py: ## ruff + ty over the harness
	uv run ruff check .
	uv run ruff format --check .
	uv run ty check

lint: lint-rust lint-py ## All lint: Rust, then Python

# What the CI `harness` job runs: everything that needs the Python harness, plus the Rust
# `control_` tests (through `fitness` and governance check 9); no Rust lint and not the full
# Rust suite (the `rust-lint` and `rust-test` jobs own those).
harness: ## The CI harness job's work, in order
	$(MAKE) sync
	$(MAKE) fitness
	$(MAKE) lint-py
	$(MAKE) views-check
	$(MAKE) governance
	$(MAKE) entries-check
	$(MAKE) test-py

test-rust: ## cargo build --all-targets, then cargo test
	cargo build --workspace --all-targets
	cargo test --workspace

test-py: ## The harness's own pytest suite
	uv run pytest -q

test: ## cargo test, then the harness's own pytest suite
	cargo test --workspace
	$(MAKE) test-py

check: ## The single gate: controls -> views --check -> governance -> ledger entries -> tests
	$(MAKE) controls
	$(MAKE) views-check
	$(MAKE) governance
	$(MAKE) entries-check
	$(MAKE) test

PLAN ?=
tasks: ## Task status derived from PR state (make tasks PLAN=tasks/<slug>; every plan if unset)
	@uv run python scripts/task-status.py $(PLAN)

# Not part of `make check` and not run in CI: builders and reviewers run it on the code a branch changed.
BASE ?= origin/develop
# Mutants and old test commits can allocate without bound. Run them in a systemd scope capped
# at MEMCAP, so a runaway is killed inside it, not the desktop session (the OOM kills of
# 2026-12-10). OOMPolicy=continue kills only the runaway process (exit 137), not the whole
# scope, so the other mutants carry on. Without a user systemd it warns and runs uncapped.
MEMCAP ?= 12G
# Mutants checked at once; each builds in its own copy of the tree, all under the one MEMCAP.
# MUTANTS_ARGS goes to cargo-mutants as written: -F is an unanchored regex over the mutant name
# and file path (`-F prompt_loop`; a method by its bare name, `-F timed`), so it may select
# extra mutants but never drops a function's own; a literal $ must be written $$.
# Mutants run gently by default (the human, 2026-12-14): 2 at once, CPU capped at MUTANTS_CPU,
# lowest CPU and IO priority, and each mutant runs only its own crate's tests, so a test that
# kills a mutant must live in the mutated crate (core code tested only from the CLI reads as missed).
# The screen-drawing code (tui/) is left out: hand plants and the screen tests cover it, and it
# was ~85% of the mutants of a TUI epic. Set MUTANTS_EXCLUDE= to include it.
JOBS ?= 2
MUTANTS_CPU ?= 800%
MUTANTS_EXCLUDE ?= crates/usenaut-cli/src/tui/**
MEMCAP_RUN = $(shell systemd-run --user --scope -q true >/dev/null 2>&1 && echo systemd-run --user --scope -q -p MemoryMax=$(MEMCAP) -p MemorySwapMax=0 -p OOMPolicy=continue --)

mutants: export MUTANTS_BASE = $(BASE)
mutants: ## Mutation-test Rust code changed since BASE (default origin/develop)
	@if [ -n "$$(git status --porcelain -- '*.rs')" ]; then \
		echo "mutants: uncommitted Rust changes; commit them first" >&2; exit 1; \
	fi
	@mkdir -p build
	@git diff "$$MUTANTS_BASE...HEAD" -- '*.rs' > build/mutants.diff || exit 1
	@if [ ! -s build/mutants.diff ]; then \
		printf 'mutants: nothing to mutate (no Rust change since %s)\n' "$$MUTANTS_BASE"; \
	else \
		$(if $(MEMCAP_RUN),,echo 'mutants: no user systemd; running without a memory cap' >&2;) \
		$(if $(MEMCAP_RUN),$(MEMCAP_RUN:--=-p CPUQuota=$(MUTANTS_CPU) --),) nice -n 19 ionice -c3 cargo mutants --workspace --test-workspace=false $(if $(MUTANTS_EXCLUDE),--exclude '$(MUTANTS_EXCLUDE)') --jobs $(JOBS) --in-diff build/mutants.diff --output build/ $(MUTANTS_ARGS); rc=$$?; \
		if [ $$rc -ne 0 ]; then echo "mutants: cargo-mutants exited $$rc (2 missed, 3 timeout, 4 baseline failed)" >&2; fi; \
		exit $$rc; \
	fi

# Not part of `make check` and not run in CI: the squash removes the test commit it inspects.
# SHA reaches the script only as an exported, quoted shell variable, never inside the recipe text.
red-proof: export RED_PROOF_SHA = $(SHA)
red-proof: ## List Rust tests a commit adds that already pass there (SHA=<test commit>)
	@$(if $(MEMCAP_RUN),,echo 'red-proof: no user systemd; running without a memory cap' >&2;) \
	$(MEMCAP_RUN) uv run python scripts/red_proof.py "$$RED_PROOF_SHA"
