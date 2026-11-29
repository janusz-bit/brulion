{
  # The GPUI prototype's toolchain (docs/GPUI-EVALUATION.md). Not part of Brulion's build:
  # `nix develop ./experiments/gpui` then `cargo build --release` in this directory.
  description = "GPUI evaluation prototype for Brulion";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; };
      # Zed's rust-toolchain.toml at the pinned commit asks for 1.100.0.
      rust = pkgs.rust-bin.stable."1.100.0".minimal.override {
        extensions = [ "rust-src" "clippy" "rustfmt" ];
        targets = [ "wasm32-unknown-unknown" "x86_64-pc-windows-msvc" ];
      };
      runtimeLibs = with pkgs; [
        vulkan-loader wayland libxkbcommon fontconfig freetype libglvnd
        libx11 libxcb libxcursor libxi libxrandr
      ];
    in {
      devShells.${system}.default = pkgs.mkShell {
        nativeBuildInputs = with pkgs; [ rust pkg-config cmake perl clang mold wasm-bindgen-cli binaryen ];
        buildInputs = with pkgs; [ fontconfig freetype libxkbcommon wayland libxcb libx11 alsa-lib openssl zstd vulkan-loader ];
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
        LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
      };
    };
}
