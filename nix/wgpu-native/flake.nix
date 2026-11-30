{
  # The toolchain scripts/wgpu-native-android.sh builds wgpu-native for Android with (the WebGPU
  # implementation of Atrament's GPU renderer, src/atrament/gpu): Rust with the Android targets,
  # cargo-ndk. Not part of Brulion's build; the NDK is the one nix/android.nix pins.
  description = "wgpu-native for Android: the toolchain";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };
  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
      rust = pkgs.rust-bin.stable."1.100.0".minimal.override {
        targets = [
          "aarch64-linux-android"
          "armv7-linux-androideabi"
          "x86_64-linux-android"
        ];
      };
    in
    {
      devShells.${system}.default = pkgs.mkShell {
        nativeBuildInputs = with pkgs; [
          rust
          cargo-ndk
          git
          llvmPackages.bintools # llvm-strip
        ];
        LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
      };
    };
}
