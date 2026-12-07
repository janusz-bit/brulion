# npm dependency cache (fixed-output derivation) for the React 19 + Vite frontend in web/.
#
# The root version fields in web/package-lock.json are normalized to "0.0.0" before hashing so
# routine release version bumps (e.g. 0.38.3 -> 0.39.0) do not invalidate the fixed-output hash.
# Recompute the hash after changing dependencies in web/package-lock.json with:
#
#   scripts/update-nix-npm-hash.sh
{
  lib,
  runCommand,
  jq,
  fetchNpmDeps,
}:

let
  normalizedLock = runCommand "brulion-web-lock" { nativeBuildInputs = [ jq ]; } ''
    mkdir -p "$out"
    jq '.version = "0.0.0" | .packages[""].version = "0.0.0"' \
      ${../web/package-lock.json} > "$out/package-lock.json"
  '';
in
fetchNpmDeps {
  name = "brulion-web-npm-deps";
  src = normalizedLock;
  # Update with `scripts/update-nix-npm-hash.sh` (or from CI's hash mismatch output).
  hash = "sha256-9/8or+Z4A576pSqkBKW6+UjN9I1SIl8YqrPJU6Blc+4=";
}
