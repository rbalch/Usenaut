{
  description = "Usenaut: preference-aware Easynews client (CLI + MCP server)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
      in
      {
        packages.default = pkgs.rustPlatform.buildRustPackage {
          pname = cargoToml.package.name;
          version = cargoToml.package.version;
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          # reqwest 0.13's rustls uses aws-lc-rs. nixpkgs sets AWS_LC_SYS_USE_SYSTEM=1, but no
          # system AWS-LC matches aws-lc-sys's pinned sources, so build the vendored copy.
          preBuild = ''
            export AWS_LC_SYS_USE_SYSTEM=0
          '';
          # The `rust-test` CI job owns the test suite; `nix build` only proves the package builds.
          doCheck = false;
          meta = {
            description = cargoToml.package.description;
            license = pkgs.lib.licenses.asl20;
            mainProgram = "usenaut";
          };
        };

        apps.default = flake-utils.lib.mkApp { drv = self.packages.${system}.default; };

        devShells.default = pkgs.mkShell {
          packages = with pkgs; [
            # Application toolchain
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
            # Governance harness (Python tooling only; the app is pure Rust)
            python313
            uv
            # Workflow
            gnumake
            git
            gh
            # Mutation testing (`make mutants`)
            cargo-mutants
          ];
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
          # Use the shell's interpreter rather than letting uv download one.
          UV_PYTHON_DOWNLOADS = "never";
          UV_PYTHON = "${pkgs.python313}/bin/python3";
        };
      });
}
