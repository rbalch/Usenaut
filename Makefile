.PHONY: help sync build run fmt views views-check governance controls lint test check tasks

.DEFAULT_GOAL := help

# Every target assumes the flake's devShell: `nix develop`, or direnv with `.envrc`.

help: ## Show this help message
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-20s\033[0m %s\n", $$1, $$2}'

sync: ## Sync the governance harness's Python tools
	uv sync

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

controls: lint ## Run every fitness control, then lint
	@for c in controls/fitness/*.py; do \
		echo "control: $$c"; \
		uv run python "$$c" || exit 1; \
	done

lint: ## rustfmt + clippy (warnings are errors), then ruff + ty over the harness
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	uv run ruff check .
	uv run ruff format --check .
	uv run ty check

test: ## cargo test, then the harness's own pytest suite
	cargo test --workspace
	uv run pytest -q

check: ## The single gate: controls -> views --check -> governance -> tests
	$(MAKE) controls
	$(MAKE) views-check
	$(MAKE) governance
	$(MAKE) test

PLAN ?=
tasks: ## Task status derived from PR state (make tasks PLAN=tasks/<slug>; every plan if unset)
	@uv run python scripts/task-status.py $(PLAN)
