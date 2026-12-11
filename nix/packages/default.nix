# Repository packages (exported via overlays.default and packages.<system>) plus the pinned
# Rust toolchain shared across builds and the dev shell.
{ inputs, pkgs }:
let
  inherit (pkgs) lib;

  # The one Rust of every build: the version and components rust/rust-toolchain.toml names,
  # from rust-overlay, with the standard libraries of `targets` besides the host's.
  rustToolchain =
    targets:
    let
      toolchain = (inputs.rust-overlay.lib.mkRustBin { } pkgs).fromRustupToolchain (
        (lib.importTOML ../../rust/rust-toolchain.toml).toolchain // { inherit targets; }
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

  # Tauri v2 desktop app (Linux: React 19 frontend + pure-Rust brulion-app-shell).
  brulion = pkgs.callPackage ./tauri.nix {
    rustToolchain = rustToolchain [ ];
  };
  # Pure-Rust standalone command line (ships bin/brulion-cli and bin/brulion-cli-rs symlink).
  brulion-cli = pkgs.callPackage ./cli-rs.nix {
    rustToolchain = rustToolchain [ ];
  };
in
{
  local = {
    inherit brulion brulion-cli;
    brulion-tauri = brulion;
    brulion-cli-rs = brulion-cli;
  };
  brulion-android-sign = pkgs.callPackage ./android-sign.nix { };
  rust-toolchain = rustToolchain rustDevTargets;
}
