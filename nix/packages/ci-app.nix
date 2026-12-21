# Runs a CI-built Brulion desktop binary on NixOS without compiling (docs/TAURI.md "Driving the
# app as an agent", scripts/ci-build.sh fetch):
#
#   nix-build nix/packages/ci-app.nix --argstr src <the unpacked tarball> -o <that folder>/result
#
# The entry that needs no flake: nixpkgs is the one flake.lock pins (the same revision and hash as
# `nix build .#brulion`, so every library comes from the binary cache), fetched as a tarball, and
# the checkout is not copied into the store (`nix run .#…` would do that on every call). The `-o`
# link is a garbage-collection root: the next run is instant.
{
  src,
  system ? builtins.currentSystem,
}:
let
  pinned = (builtins.fromJSON (builtins.readFile ../../flake.lock)).nodes.nixpkgs.locked;
  pkgs = import (builtins.fetchTarball {
    url = "https://github.com/${pinned.owner}/${pinned.repo}/archive/${pinned.rev}.tar.gz";
    sha256 = pinned.narHash;
  }) { inherit system; };
in
pkgs.callPackage ./ci-app-wrap.nix {
  src = builtins.path {
    path = src;
    name = "brulion-ci-build";
    # What fetch leaves in the folder besides the build: a previous run's link and the marker.
    filter =
      path: _type:
      !(builtins.elem (baseNameOf path) [
        "result"
        ".verified"
      ]);
  };
}
