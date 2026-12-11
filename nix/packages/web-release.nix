# The browser build of a Brulion release: brulion-web-wasm-<version>.zip, attached to every GitHub
# release by .github/workflows/tauri-release.yml (built by scripts/wasm-web-pack.sh, with the
# site's files at the top level of the zip).
#
#   pkgs.callPackage ./web-release.nix { version = "0.39.1"; hash = "sha256-…"; }
#
# With hash = "" the build fails and prints the right hash ("got: sha256-…").
{
  fetchzip,
  version,
  tag ? null,
  hash ? "",
}:

fetchzip {
  name = "brulion-web-wasm-${version}";
  url = "https://github.com/janusz-bit/brulion/releases/download/${
    if tag != null then tag else "v${version}"
  }/brulion-web-wasm-${version}.zip";
  inherit hash;
  stripRoot = false;
}
