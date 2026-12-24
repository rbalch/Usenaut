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
        lib = nixpkgs.lib;
        # Keep both project skills in sync with this revision via seshat init.
        seshat = pkgs.python313Packages.buildPythonApplication {
          pname = "seshat";
          version = "0.1.0.dev0";
          pyproject = true;
          src = pkgs.fetchFromGitHub {
            owner = "rbalch";
            repo = "seshat";
            rev = "6f1209fd21584ccf7d531ee4dee39bc51f4f3977";
            hash = "sha256-pkar7Tt/OEDWus8Ajm1wn+k0W+T00ocMlxCpmXRLArM=";
          };
          build-system = [ pkgs.python313Packages.hatchling ];
          dependencies = with pkgs.python313Packages; [ rich textual ];
          pythonImportsCheck = [ "seshat.cli" ];
        };
        cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
        # CalVer from the commit's UTC date: YYYY.M.D, month and day not zero-padded.
        # (builtins.fromJSON rejects "09", so go through lib.toIntBase10.)
        date = self.lastModifiedDate;
        part = start: toString (lib.toIntBase10 (builtins.substring start 2 date));
        version = "${builtins.substring 0 4 date}.${part 4}.${part 6}";
        rev = self.shortRev or self.dirtyShortRev or "unknown";
      in
      {
        packages.default = pkgs.rustPlatform.buildRustPackage {
          pname = cargoToml.package.name;
          inherit version;
          # Read by `usenaut_cli::version()` at compile time.
          env.USENAUT_VERSION = "${version} (${rev})";
          src = lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          # reqwest 0.13's rustls uses aws-lc-rs. nixpkgs sets AWS_LC_SYS_USE_SYSTEM=1, but no
          # system AWS-LC matches aws-lc-sys's pinned sources, so build the vendored copy.
          preBuild = ''
            export AWS_LC_SYS_USE_SYSTEM=0
          '';
          # nixpkgs' cargo setup hook exports LIBSQLITE3_SYS_USE_PKG_CONFIG=1, which overrides
          # rusqlite's `bundled` feature and links the system SQLite, so the package needs it.
          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = [ pkgs.sqlite ];
          # The `rust-test` CI job owns the test suite; `nix build` only proves the package builds.
          doCheck = false;
          meta = {
            description = cargoToml.package.description;
            license = lib.licenses.asl20;
            mainProgram = "usenaut";
          };
        };

        # Evaluates a minimal NixOS system with the module enabled and succeeds only if the
        # Usenaut package ended up in environment.systemPackages. Linux only.
        checks = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
          nixos-module =
            let
              sys = lib.nixosSystem {
                modules = [
                  self.nixosModules.default
                  {
                    nixpkgs.hostPlatform = system;
                    programs.usenaut.enable = true;
                    boot.isContainer = true;
                    system.stateVersion = "25.11";
                  }
                ];
              };
              installed = builtins.any
                (p: (p.outPath or null) == self.packages.${system}.default.outPath)
                sys.config.environment.systemPackages;
            in
            pkgs.runCommand "usenaut-nixos-module-check" { } (
              if installed then "touch $out"
              else "echo 'programs.usenaut.enable did not add usenaut to environment.systemPackages' >&2; exit 1"
            );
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
            # Project checks and feature workflow
            python313
            uv
            seshat
            gnumake
            git
            gh
            # Mutation testing (`make mutants`)
            cargo-mutants
            util-linux # ionice, for the gentle `make mutants`
            # The Try it drives the full-screen UI headlessly (tryit/README.md)
            tmux
            # Inspect the history database by hand (`sqlite3`)
            sqlite
          ];
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
          # Use the shell's interpreter rather than letting uv download one.
          UV_PYTHON_DOWNLOADS = "never";
          UV_PYTHON = "${pkgs.python313}/bin/python3";
        };
      }) // {
        overlays.default = final: prev: {
          usenaut = self.packages.${final.stdenv.hostPlatform.system}.default;
        };

        nixosModules.default = { config, lib, pkgs, ... }:
          let
            cfg = config.programs.usenaut;
          in
          {
            options.programs.usenaut = {
              enable = lib.mkEnableOption "Usenaut, a preference-aware Easynews client";
              package = lib.mkOption {
                type = lib.types.package;
                default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
                defaultText = lib.literalExpression "usenaut.packages.\${pkgs.stdenv.hostPlatform.system}.default";
                description = "The Usenaut package to install.";
              };
            };

            config = lib.mkIf cfg.enable {
              environment.systemPackages = [ cfg.package ];
            };
          };
      };
}
