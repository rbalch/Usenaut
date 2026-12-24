.PHONY: help sync build run fmt preferences entries-check seshat-check controls lint lint-rust lint-py harness test test-rust test-py check tasks mutants red-proof

.DEFAULT_GOAL := help

# Every target assumes the flake's devShell: `nix develop`, or direnv with `.envrc`.

help: ## Show this help message
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-20s\033[0m %s\n", $$1, $$2}'

sync: ## Sync Python tools (fails on a stale uv.lock)
	uv sync --locked

build: ## cargo build
	cargo build

run: ## cargo run -- $(ARGS)
	cargo run -- $(ARGS)

fmt: ## Format Rust and Python
	cargo fmt --all
	uv run ruff format .

# REFS=origin adds preferences from fetched branches for context.
REFS ?=

preferences: ## Build build/preferences.md from docs/preferences (REFS=origin adds every fetched branch); read it before deciding a fork
	@case "$$REFS" in *[!A-Za-z0-9._/-]*) echo "REFS must be a remote name" >&2; exit 1;; esac
	uv run python scripts/preferences.py view $(if $(REFS),--refs $(REFS))

entries-check: ## Validate the standing preferences
	uv run python scripts/preferences.py check

seshat-check: ## Validate findings and run each Seshat control proof
	seshat findings >/dev/null
	@for file in ledger/controls/*.json; do \
		[ -e "$$file" ] || [ -L "$$file" ] || continue; \
		rule=$${file##*/}; \
		seshat control verify "$${rule%.json}" || exit 1; \
	done

controls: ## Run the Rust regression checks
	cargo test --workspace control_

lint-rust: ## rustfmt + clippy (warnings are errors)
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings

lint-py: ## ruff + ty over Python tools and checks
	uv run ruff check .
	uv run ruff format --check .
	uv run ty check

lint: lint-rust lint-py ## All lint: Rust, then Python

harness: ## Run the project checks from the CI harness job
	$(MAKE) sync
	$(MAKE) controls
	$(MAKE) lint-py
	$(MAKE) entries-check
	$(MAKE) seshat-check
	$(MAKE) test-py

test-rust: ## cargo build --all-targets, then cargo test
	cargo build --workspace --all-targets
	cargo test --workspace

test-py: ## Run the Python tools’ tests
	uv run pytest -q

test: ## cargo test, then the Python tools’ tests
	cargo test --workspace
	$(MAKE) test-py

check: ## Run all lint, project checks and tests
	$(MAKE) lint
	$(MAKE) controls
	$(MAKE) entries-check
	$(MAKE) seshat-check
	$(MAKE) test

tasks: ## Show Seshat tasks and specs on the fetched base
	@seshat tasks

# Not part of `make check` and not run in CI: builders and reviewers run it on the code a branch changed.
BASE ?= origin/develop
# Mutants and old test commits can allocate without bound. Run them in a systemd scope capped
# at MEMCAP, so a runaway is killed inside it, not the desktop session (the OOM kills of
# 2026-12-10). OOMPolicy=continue kills only the runaway process (exit 137), not the whole
# scope, so the other mutants carry on. Without a user systemd it warns and runs uncapped.
red-proof: MEMCAP ?= 12G
mutants: MEMCAP ?= 24G
# Mutants checked at once; each builds in its own copy of the tree, all under the one MEMCAP.
# MUTANTS_ARGS goes to cargo-mutants as written: -F is an unanchored regex over the mutant name
# and file path (`-F prompt_loop`; a method by its bare name, `-F timed`), so it may select
# extra mutants but never drops a function's own; a literal $ must be written $$.
# Four jobs share the CPU and memory limits. Use the
# lowest CPU and IO priority. Each mutant runs only its own crate’s tests, so a test that
# kills a mutant must live in the mutated crate (core code tested only from the CLI reads as missed).
# The screen-drawing code (tui/) is left out: hand plants and the screen tests cover it, and it
# was ~85% of the mutants of a TUI epic. Set MUTANTS_EXCLUDE= to include it.
JOBS ?= 4
MUTANTS_CPU ?= 1200%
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
