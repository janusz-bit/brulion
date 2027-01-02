# Flake skeleton (flake-parts + import-tree ./nix/modules): systems, overlay, NixOS modules,
# per-system packages, apps, formatter, pre-commit hooks, devShell and checks.
{ inputs, self, ... }:
{
  systems = [
    "x86_64-linux"
    "aarch64-linux"
  ];

  imports = [
    inputs.flake-parts.flakeModules.modules
    inputs.git-hooks-nix.flakeModule
  ];

  flake = {
    # pkgs.brulion (Tauri v2), pkgs.brulion-tauri, pkgs.brulion-gtk4, pkgs.brulion-native,
    # pkgs.brulion-cli and pkgs.brulion-cli-rs built with the nixpkgs of whoever applies the overlay.
    overlays.default =
      final: _prev:
      let
        pkgSet = import ../packages {
          inherit inputs;
          pkgs = final;
        };
      in
      {
        inherit (pkgSet.local) brulion brulion-cli brulion-gtk4;
        brulion-tauri = final.brulion;
        brulion-native = final.brulion-gtk4;
        brulion-cli-rs = final.brulion-cli;
      };

    # programs.brulion (desktop app, autostart in the tray), services.brulion-web (the browser
    # edition behind nginx), services.brulion-mcp and services.brulion-acp: docs/NIXOS.md.
    nixosModules = {
      default = {
        key = "brulion:nixos:default";
        imports = [
          self.modules.nixos.options
          self.modules.nixos.desktop
          self.modules.nixos.web
          self.modules.nixos.mcp
          self.modules.nixos.acp
        ];
      };
      brulion = self.nixosModules.default;
    };
  };

  perSystem =
    {
      config,
      lib,
      pkgs,
      system,
      ...
    }:
    let
      pkgSet = import ../packages { inherit inputs pkgs; };
      brulionApp = {
        type = "app";
        program = lib.getExe config.packages.brulion;
        meta.description = "Brulion desktop app (Tauri v2)";
      };
      brulionGtk4App = {
        type = "app";
        program = lib.getExe config.packages.brulion-gtk4;
        meta.description = "Brulion desktop app (native Linux GTK4 / Libadwaita shell)";
      };
    in
    {
      # nix build .#brulion                 desktop app (Tauri v2 + pure-Rust brulion-app-shell; default)
      # nix build .#brulion-tauri           alias of .#brulion
      # nix build .#brulion-gtk4            native Linux GTK4 / Libadwaita desktop app (Blood + Rust FFI)
      # nix build .#brulion-native          alias of .#brulion-gtk4
      # nix build .#blood-toolchain         pinned Blood v0.0.30 compiler toolchain
      # nix build .#brulion-cli             pure-Rust command line (alias: .#brulion-cli-rs)
      # nix run .#brulion-android-sign -- result/*.apk   signs an APK/AAB with the release key
      packages = pkgSet.local // {
        default = pkgSet.local.brulion;
        inherit (pkgSet) blood-toolchain brulion-android-sign rust-toolchain;
      };

      # nix run .#brulion                                      desktop app (Tauri v2; also default)
      # nix run .#brulion-tauri                                desktop app (Tauri v2)
      # nix run .#brulion-gtk4                                 native Linux GTK4 / Libadwaita desktop app
      # nix run .#brulion-native                               alias of .#brulion-gtk4
      # nix run .#brulion-cli -- --vault ~/Notatki task list   the command line (docs/CLI.md)
      apps = {
        brulion = brulionApp;
        default = brulionApp;
        brulion-tauri = brulionApp;
        brulion-gtk4 = brulionGtk4App;
        brulion-native = brulionGtk4App;
        brulion-cli = {
          type = "app";
          program = lib.getExe config.packages.brulion-cli;
          meta.description = "Brulion's command line for scripts and AI agents (brulion-cli mcp: MCP server)";
        };
        brulion-cli-rs = {
          type = "app";
          program = lib.getExe config.packages.brulion-cli-rs;
          meta.description = "Brulion's pure-Rust command line for scripts and AI agents (alias of brulion-cli)";
        };
      };

      formatter = pkgs.nixfmt-tree;

      pre-commit.settings.hooks = {
        gitleaks.enable = true;
        nixfmt.enable = true;
        statix.enable = true;
        deadnix = {
          enable = true;
          settings.noLambdaPatternNames = true;
        };
      };

      devShells.default = pkgs.mkShell {
        # Pull from checks.brulion (doCheck = true) so the dev shell keeps nativeCheckInputs
        # (git, python3) alongside the desktop package's build inputs.
        inputsFrom = [ config.checks.brulion ];
        shellHook = config.pre-commit.installationScript;
        # A note's audio and video in an app built here (`cargo build`, scripts/desktop-test.sh,
        # scripts/app-control.sh): the package's GStreamer plugins come with `inputsFrom`, and
        # this is the source for `asset://` addresses that the package's wrapper gets from
        # cargo-tauri.hook. As a build input its folder lands in GST_PLUGIN_SYSTEM_PATH_1_0 too
        # (docs/TAURI.md "Embedded audio and video on Linux").
        buildInputs = lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.cargo-tauri.gst-plugin ];
        packages = [
          # First: wins over the package's own Rust, which has the host target only.
          config.packages.rust-toolchain
        ]
        ++ config.pre-commit.settings.enabledPackages
        ++ [
          config.pre-commit.settings.package
          pkgs.cargo-deny
          pkgs.nodejs_22
          pkgs.pkg-config
        ]
        # scripts/desktop-test.sh: a display nobody sees and a session bus of its own for the app,
        # and xclip, with which tests/desktop reads what the app put on the clipboard.
        ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [
          pkgs.xorg-server
          pkgs.dbus
          pkgs.xclip
        ];
      };

      checks = {
        # Builds the Tauri v2 desktop app with Rust workspace tests (cargo test --workspace) and
        # desktop-file-validate enabled; normal package builds (`packages.<system>.brulion`) skip
        # checkPhase so installs do not recompile the workspace in debug profile.
        brulion = config.packages.brulion.overrideAttrs { doCheck = true; };
        # Pure-Rust brulion-cli (with end-to-end installCheckPhase).
        inherit (config.packages) brulion-cli;

        # The NixOS module evaluates; its nginx config, autostart entry and systemd units build.
        nixos-module = import ../tests/module-eval.nix {
          inherit pkgs lib;
          inherit (inputs) nixpkgs;
          flake = self;
          module = self.nixosModules.default;
        };
      }
      # services.brulion-web, programs.brulion and services.brulion-mcp in a VM, and
      # services.brulion-acp with a scripted agent in VMs (need KVM; x86_64 only, so aarch64 skips
      # them; CI: nix-rust.yml's nixos-vm job).
      // lib.optionalAttrs (system == "x86_64-linux") {
        web-vm = import ../tests/web-vm.nix {
          inherit pkgs;
          module = self.nixosModules.default;
        };
        acp-vm = import ../tests/acp-vm.nix {
          inherit pkgs;
          module = self.nixosModules.default;
        };
      };
    };
}
