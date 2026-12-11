# The Rust half the builds use (docs/RUST.md): the workspace rust/ with Brulion's crates, without
# atrament-rs (rust/atrament and rust/crates/atrament-*), a workspace of its own that no binary links
# yet (P16) — a change there rebuilds no package.
{ lib }:
let
  crates = builtins.attrNames (builtins.readDir ../../rust/crates);
  atrament = map (name: ../../rust/crates + "/${name}") (
    builtins.filter (lib.hasPrefix "atrament-") crates
  );
in
lib.fileset.difference ../../rust (lib.fileset.unions ([ ../../rust/atrament ] ++ atrament))
