{
  description = "Brulion — offline-first Markdown notes (outliner + journals, calendar, reminders) in Rust + Tauri v2";

  # Pinned by flake.lock (the same nixpkgs revision as the developer's NixOS system).
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  # Rust's official builds, the version rust/rust-toolchain.toml pins (docs/RUST.md).
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;

      # The one Rust of every build: the version and components rust/rust-toolchain.toml names,
      # from rust-overlay, with the standard libraries of `targets` besides the host's.
      rustToolchain =
        pkgs: targets:
        let
          toolchain = (rust-overlay.lib.mkRustBin { } pkgs).fromRustupToolchain (
            (lib.importTOML ./rust/rust-toolchain.toml).toolchain // { inherit targets; }
          );
        in
        # Expose only the Rust toolchain binaries without propagating rust-overlay's default CC,
        # so the stdenv's C compiler remains first on PATH.
        pkgs.runCommand toolchain.name
          {
            passthru = {
              inherit toolchain;
              inherit (toolchain) targetPlatforms tier1TargetPlatforms badTargetPlatforms;
            };
          }
          ''
            mkdir -p $out/bin
            ln -s ${toolchain}/bin/* $out/bin/
          '';

      # The dev shell's targets: Linux (x86_64, aarch64), Android ABIs, Windows (MSVC), and the
      # browser WebAssembly shell (src-wasm: wasm32-unknown-unknown).
      rustDevTargets = [
        "x86_64-unknown-linux-gnu"
        "aarch64-unknown-linux-gnu"
        "aarch64-linux-android"
        "armv7-linux-androideabi"
        "x86_64-linux-android"
        "x86_64-pc-windows-msvc"
        "wasm32-unknown-unknown"
      ];

      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      # nix build .#brulion                 desktop app (Tauri v2 + pure-Rust brulion-app-shell; default)
      # nix build .#brulion-tauri           alias of .#brulion
      # nix build .#brulion-cli             pure-Rust command line (alias: .#brulion-cli-rs)
      # nix run .#brulion-android-sign -- result/*.apk   signs an APK/AAB with the release key
      packages = forAllSystems (pkgs: rec {
        # Tauri v2 desktop app (Linux: React 19 frontend + pure-Rust brulion-app-shell).
        brulion = pkgs.callPackage ./nix/tauri.nix {
          rustToolchain = rustToolchain pkgs [ ];
        };
        default = brulion;
        brulion-tauri = brulion;
        # Pure-Rust standalone command line (ships bin/brulion-cli and bin/brulion-cli-rs symlink).
        brulion-cli = pkgs.callPackage ./nix/cli-rs.nix {
          rustToolchain = rustToolchain pkgs [ ];
        };
        brulion-cli-rs = brulion-cli;
        brulion-android-sign = pkgs.callPackage ./nix/android/sign.nix { };
        # The dev shell's Rust (every target).
        rust-toolchain = rustToolchain pkgs rustDevTargets;
      });

      # nix run .#brulion                                      desktop app (Tauri v2; also default)
      # nix run .#brulion-tauri                                desktop app (Tauri v2)
      # nix run .#brulion-cli -- --vault ~/Notatki task list   the command line (docs/CLI.md)
      apps = forAllSystems (pkgs: rec {
        brulion = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.brulion;
          meta.description = "Brulion desktop app (Tauri v2)";
        };
        default = brulion;
        brulion-tauri = brulion;
        brulion-cli = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.brulion-cli;
          meta.description = "Brulion's command line for scripts and AI agents (brulion-cli mcp: MCP server)";
        };
        brulion-cli-rs = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.brulion-cli-rs;
          meta.description = "Brulion's pure-Rust command line for scripts and AI agents (alias of brulion-cli)";
        };
      });

      # pkgs.brulion (Tauri v2), pkgs.brulion-tauri, pkgs.brulion-cli and pkgs.brulion-cli-rs
      # built with the nixpkgs of whoever applies the overlay.
      overlays.default = final: _prev: {
        brulion = final.callPackage ./nix/tauri.nix {
          rustToolchain = rustToolchain final [ ];
        };
        brulion-tauri = final.brulion;
        brulion-cli = final.callPackage ./nix/cli-rs.nix {
          rustToolchain = rustToolchain final [ ];
        };
        brulion-cli-rs = final.brulion-cli;
      };

      # programs.brulion (desktop app, autostart in the tray), services.brulion-web (the
      # browser version behind nginx), services.brulion-mcp and services.brulion-acp: docs/NIXOS.md.
      nixosModules = {
        default = import ./nix/module.nix { inherit self; };
        brulion = self.nixosModules.default;
      };

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.brulion-tauri ];
          packages = with pkgs; [
            # First: wins over the package's own Rust, which has the host target only.
            self.packages.${pkgs.stdenv.hostPlatform.system}.rust-toolchain
            cargo-deny
            nodejs_22
            nixfmt
            pkg-config
          ];
        };
      });

      # `nix fmt`: every .nix file of the repository.
      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);

      checks = forAllSystems (
        pkgs:
        let
          inherit (pkgs.stdenv.hostPlatform) system;
        in
        {
          # Builds the Tauri v2 desktop app (running cargo test --workspace and
          # desktop-file-validate) and pure-Rust brulion-cli (with end-to-end installCheckPhase).
          inherit (self.packages.${system}) brulion brulion-cli;

          # The NixOS module evaluates; its nginx config and autostart entry build.
          nixos-module = import ./nix/tests/module-eval.nix {
            inherit pkgs lib nixpkgs;
            module = self.nixosModules.default;
          };

          # The .nix files are formatted (`nix fmt`).
          nixfmt =
            pkgs.runCommand "brulion-nixfmt"
              {
                nativeBuildInputs = [ pkgs.nixfmt ];
                src = lib.fileset.toSource {
                  root = ./.;
                  fileset = lib.fileset.fileFilter (file: file.hasExt "nix") ./.;
                };
              }
              ''
                cd "$src"
                find . -name '*.nix' -print0 | xargs -0 nixfmt --check
                touch "$out"
              '';
        }
        # services.brulion-web, programs.brulion and services.brulion-mcp in a VM (needs KVM;
        # x86_64 only, so aarch64 skips it).
        // lib.optionalAttrs (system == "x86_64-linux") {
          web-vm = import ./nix/tests/web-vm.nix {
            inherit pkgs;
            module = self.nixosModules.default;
          };
        }
      );
    };
}
