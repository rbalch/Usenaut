# Usenaut

<img src="docs/assets/usenaut.jpg" alt="Usenaut mascot: an astronaut reaching into a wall of glowing green data panels" align="right" width="240">

A preference-aware client for [Easynews](https://www.easynews.com/). Tell it what you
want; it searches Easynews, ranks the results against your stored preferences (size,
resolution, codec, source, and so on) with help from a local LLM, asks when the choice
is genuinely ambiguous, and downloads over HTTPS. It runs as a plain CLI and as an MCP
server, so the same engine works from a terminal or from Claude.

<br clear="right">

## Configuration

Everything user-specific lives outside the repo, under `~/.config/usenaut/`
(`$XDG_CONFIG_HOME/usenaut/` if set):

```
~/.config/usenaut/
├── secrets.toml      # Easynews credentials; must be mode 0600 or Usenaut refuses to start
├── config.toml       # LLM endpoint, download directory, defaults
└── prefs/            # one file per domain of taste, e.g. video.toml
```

Draft files were created on 2026-12-09. To start:

1. Fill in `secrets.toml` with your Easynews username and password. Keep it `chmod 600`,
   or set `USENAUT_EASYNEWS_USER` / `USENAUT_EASYNEWS_PASS` instead.
2. Check the `[llm]` endpoint and the `[downloads]` folders in `config.toml`.
3. Edit `prefs/video.toml` and `prefs/music.toml` to taste. Ordered lists are
   most-preferred first. Hard limits (sizes, blocked sources) are applied before the LLM
   and the LLM cannot override them.

Usenaut may also update `prefs/` itself when you tell it about a new preference.

The schema is a draft until the config-loading task lands; see `docs/specs/`.

## Install on NixOS

Add Usenaut as a flake input and enable the module:

```nix
# flake.nix
{
  inputs.usenaut.url = "github:rbalch/Usenaut";   # tracks main, which moves only on releases

  outputs = { nixpkgs, usenaut, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      modules = [
        usenaut.nixosModules.default
        { programs.usenaut.enable = true; }
      ];
    };
  };
}
```

Update with `nix flake update usenaut`. Once releases exist, pin one with
`github:rbalch/Usenaut/v2026.12.9`. There is no binary cache, so the box compiles Usenaut
on update. Config, secrets and prefs still live in `~/.config/usenaut/`.

## Development

The toolchain comes from the Nix flake. With direnv, `cd` in and run `direnv allow`
once; otherwise run `nix develop`.

```bash
make check       # the single gate: controls → views --check → governance → tests
make run ARGS="--help"
make views       # regenerate governance/views/RULES.md + registry.json
make governance  # integrity + drift check
make controls    # every controls/fitness/*.py, plus rustfmt, clippy, ruff, ty
make test        # cargo test, then the harness's pytest suite
make entries-check  # ledger and preference files: names, ids, fields
make tasks       # each plan's task status, derived from PR state
make ledger      # sighting counts → build/ledger.md
make preferences # standing preferences → build/preferences.md
nix build        # build the package; ./result/bin/usenaut
```

The application is Rust. Python appears only as the governance harness's tooling
(`governance/`, `controls/`, `tests/governance/`), with `uv` pinning its dev tools.

## How work gets done

```
/planner                 plan with the agent → docs/specs/, tasks/<slug>/, docs/adr/ if earned
/orchestrate tasks/<slug>  each task: worktree → acceptance tests first → build → two reviews
                         → one squashed commit → PR to the plan's epic branch → findings triaged
                         into the ledger; the epic lands on develop by a landing PR
```

Branches: `main` and `develop`, plus one `epic-<slug>` branch per plan. Agents open task
PRs to the epic (stacked when a task depends on an open one), and merge them there once
reviewed. The epic lands on `develop` by a landing PR, which you approve. `develop` to
`main` is yours. Task files are untracked; run `make tasks` for each plan's state, derived
from PR state. The task file format is in `tasks/README.md`; the whole loop is in
`AGENTS.md`.

## Governance

This repo runs a ledger governance harness. Architectural rules live as decisions under
`governance/decisions/`, each backed by an executable control under `controls/`, and CI
fails on any drift between them.

- **Agents read `governance/views/RULES.md`** — generated, live rules only.
- **`AGENTS.md`** is the hand-written contract.
- **`docs/governance-harness.md`** explains why the harness exists.
- **`docs/ledger/`** is the experiment log, one file per entry. `docs/preferences/` holds
  how you want agents to work.

Change a rule by supersession, never by edit. See the `ledger-ops` skill.

## License

Apache License 2.0. See [LICENSE](LICENSE).
