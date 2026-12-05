#!/usr/bin/env bash
# The gallery from Rust in headless Chromium: builds the site (build-web.sh) and runs
# check-web.mjs on it (WebGPU and WebGL2 against the C++ gallery's frames, the hidden textarea's
# keys, input events, composition and paste, the accessibility DOM, the browser's picture
# decoder and file picker). Never on anyone's screen.
# Run from anywhere: rust/crates/atrament-winit/web/check-web.sh [--shots DIR] [--only frames|a11y|services]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
"$here/build-web.sh"
dist=$(cd "$here/../../.." && pwd)/target-cross/web-gallery
nix shell nixpkgs#nodejs nixpkgs#chromium -c node "$here/check-web.mjs" --dist "$dist" "$@"
