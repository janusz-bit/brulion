#!/usr/bin/env bash
# Browser E2E tests (tests/web: Playwright):
#   - Default mode: the standalone Rust+WASM + Vite web build (tests/web/wasm-app*.e2e.mjs via
#     wasm-app.config.mjs, headless Chromium across Desktop + Mobile viewports; set
#     BRULION_WEB_WORKERS=N or pass `-- --workers=N` to override worker count). GitHub Actions
#     runs it in .github/workflows/web-e2e.yml.
#   - --flows: declarative flow-spec.v1 warm-tab UI flow suite (tests/web/flow-runner.mjs against
#     the built Rust+WASM site; set BRULION_WEB_WORKERS=N or pass `-- --workers N`).
#   - --clipper: the Web Clipper's shipped Chrome package (scripts/clipper-pack.sh; $BRULION_CLIPPER_ZIP
#     names one already made) in Chromium with brulion-cli as its native
#     messaging host (tests/web/clipper.e2e.mjs, docs/CLIPPER.md "Tests"), in English, Polish and
#     German whatever the machine's language is; no web build needed. GitHub Actions runs it in
#     .github/workflows/clipper.yml.
#   - --publish: password-protected published pages (tests/web/publish.e2e.mjs, docs/UI.md
#     "Publishing") in headless Chromium and Firefox; no web build needed.
#
# Usage:
#   scripts/web-test.sh [--dist DIR] [--install] [-- <playwright test arguments>]
#   scripts/web-test.sh --flows [--dist DIR] [--install] [-- <flow-runner arguments>]
#   scripts/web-test.sh --clipper [--cli FILE] [--install] [-- …]
#   scripts/web-test.sh --publish [--cli FILE] [--install] [-- …]
#
#   --dist DIR   the built Rust+WASM site (default dist-wasm-web/site, scripts/wasm-web-pack.sh)
#   --install    npm ci and Playwright's Chromium (plus Firefox with --publish; on Ubuntu/Debian
#                with sudo also their system libraries)
#   --flows      run the declarative flow-spec.v1 warm-tab runner (Chromium)
#   --clipper    run the Web Clipper extension E2E tests (Chromium)
#   --publish    run the password-protected published pages E2E tests (Chromium + Firefox)
#   --cli FILE   brulion-cli binary for --clipper and --publish (default:
#                rust/target/release/brulion-cli-rs, rust/target/debug/brulion-cli-rs,
#                or brulion-cli / brulion-cli-rs on PATH)
#   -- …         passed to `playwright test` (e.g. -- --project=mobile) or `flow-runner.mjs`
#
# NixOS: Node.js comes from nixpkgs (a `nix shell`); Playwright's prebuilt browsers run through
# nix-ld (programs.nix-ld) with their libraries from nixpkgs (NIX_LD_LIBRARY_PATH). Reports:
# tests/web/playwright-report-{wasm-app,clipper,publish}/ (`npx playwright show-report …`) and
# tests/web/flow-report/; failure traces and screenshots: tests/web/test-results-{wasm-app,clipper,publish}/.
# The exit code is Playwright's (or flow-runner.mjs's).
set -euo pipefail
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
root=$(cd "$(dirname "$script")/.." && pwd)

dist="$root/dist-wasm-web/site"
install=0
flows=0
clipper=0
publish=0
cli=""
pw_args=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dist)
      [[ $# -ge 2 ]] || { echo "web-test: --dist requires an argument" >&2; exit 2; }
      dist="$2"
      shift 2
      ;;
    --install) install=1; shift ;;
    --flows) flows=1; shift ;;
    --clipper) clipper=1; shift ;;
    --publish) publish=1; shift ;;
    --cli)
      [[ $# -ge 2 ]] || { echo "web-test: --cli requires an argument" >&2; exit 2; }
      cli="$2"
      shift 2
      ;;
    --) shift; pw_args=("$@"); break ;;
    -h | --help) awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$script"; exit 0 ;;
    *) echo "web-test: unknown option $1" >&2; exit 2 ;;
  esac
done

if ((flows + clipper + publish > 1)); then
  echo "web-test: use only one of --flows, --clipper, or --publish" >&2
  exit 2
fi

log() { printf '\033[1m[web-test]\033[0m %s\n' "$*" >&2; }

if [[ -e /etc/NIXOS && -z ${BRULION_WEB_IN_NIX_SHELL:-} ]]; then
  [[ -e /lib64/ld-linux-x86-64.so.2 ]] ||
    { log "NixOS without nix-ld: Playwright's browsers are prebuilt binaries (enable programs.nix-ld)"; exit 2; }
  log "NixOS: entering nix shell (nodejs_22) with Playwright browser libraries for nix-ld"
  # What Playwright's Chromium and Firefox link (its Ubuntu dependency list).
  libs=$(nix build --no-link --print-out-paths nixpkgs#nss.out nixpkgs#nspr.out nixpkgs#at-spi2-core.out \
    nixpkgs#libxcomposite.out nixpkgs#libxdamage.out nixpkgs#libxrandr.out nixpkgs#libxfixes.out \
    nixpkgs#libxext.out nixpkgs#libx11.out nixpkgs#libxcb.out nixpkgs#libxcursor.out nixpkgs#libxi.out \
    nixpkgs#libxtst.out nixpkgs#libxrender.out nixpkgs#libxkbcommon.out nixpkgs#libgbm.out nixpkgs#alsa-lib.out \
    nixpkgs#cups.lib nixpkgs#dbus.lib nixpkgs#expat.out nixpkgs#glib.out nixpkgs#pango.out nixpkgs#cairo.out \
    nixpkgs#libdrm.out nixpkgs#systemd.out nixpkgs#gtk3.out nixpkgs#gdk-pixbuf.out nixpkgs#harfbuzz.out \
    nixpkgs#freetype.out nixpkgs#fontconfig.lib nixpkgs#zlib.out nixpkgs#libffi.out nixpkgs#dbus-glib.out \
    nixpkgs#stdenv.cc.cc.lib nixpkgs#libGL.out nixpkgs#mesa.out) ||
    { log "nix build of the browsers' libraries failed"; exit 2; }
  ld_path=
  for p in $libs; do ld_path+="$p/lib:"; done
  [[ -d /run/opengl-driver/lib ]] && ld_path+="/run/opengl-driver/lib:"
  export NIX_LD_LIBRARY_PATH="${ld_path}${NIX_LD_LIBRARY_PATH:-/run/current-system/sw/share/nix-ld/lib}"
  # Playwright checks the libraries with ldd, which does not see nix-ld's.
  export PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS=1
  if [[ -d /run/opengl-driver/share/glvnd/egl_vendor.d ]]; then
    export __EGL_VENDOR_LIBRARY_DIRS=/run/opengl-driver/share/glvnd/egl_vendor.d
  fi
  export BRULION_WEB_IN_NIX_SHELL=1
  again=(--dist "$dist")
  if ((install)); then again+=(--install); fi
  if ((flows)); then again+=(--flows); fi
  if ((clipper)); then again+=(--clipper); fi
  if ((publish)); then again+=(--publish); fi
  if [[ -n $cli ]]; then again+=(--cli "$cli"); fi
  exec nix shell nixpkgs#nodejs_22 --command bash "$script" "${again[@]}" \
    -- ${pw_args[@]+"${pw_args[@]}"}
fi

if ((clipper || publish)); then
  # The Web Clipper and the published pages need brulion-cli, not the web build.
  if [[ -z $cli ]]; then
    for candidate in \
      "$root/rust/target/release/brulion-cli-rs" \
      "$root/rust/target/debug/brulion-cli-rs"; do
      [[ -x $candidate ]] && { cli=$candidate; break; }
    done
    if [[ -z $cli ]]; then
      cli=$(command -v brulion-cli || command -v brulion-cli-rs || true)
    fi
  fi
  [[ -n $cli && -x $cli ]] ||
    { log "no brulion-cli (build rust/crates/brulion-cli, install brulion-cli, or pass --cli FILE)"; exit 2; }
  BRULION_CLI=$(realpath -- "$cli")
  export BRULION_CLI
else
  dist=$(cd "$dist" 2>/dev/null && pwd) || { log "no site in $dist (run scripts/wasm-web-pack.sh)"; exit 2; }
  for required in index.html wasm/brulion_wasm.js wasm/brulion_wasm_bg.wasm; do
    [[ -s "$dist/$required" ]] || { log "$dist/$required missing or empty (run scripts/wasm-web-pack.sh)"; exit 2; }
  done
  export BRULION_WASM_SITE="$dist"
fi
command -v node >/dev/null || { log "Node.js 22 or newer is needed"; exit 2; }

cd "$root/tests/web"

if ((install)); then
  log "npm ci"
  npm ci --no-audit --no-fund
  deps=()
  if [[ ! -e /etc/NIXOS ]] && command -v apt-get >/dev/null && sudo -n true 2>/dev/null; then
    deps=(--with-deps)
  fi
  browsers=(chromium)
  if ((publish)); then
    browsers+=(firefox)
  fi
  log "installing Playwright's ${browsers[*]} ${deps[*]:-}"
  npx playwright install ${deps[@]+"${deps[@]}"} "${browsers[@]}"
fi
[[ -d node_modules/@playwright/test ]] || { log "tests/web/node_modules missing: run with --install"; exit 2; }

status=0
if ((flows)); then
  node flow-runner.mjs ${pw_args[@]+"${pw_args[@]}"} || status=$?
  log "report: $root/tests/web/flow-report/flow-report.md (exit code $status)"
  exit "$status"
fi
if ((clipper)); then
  # Chromium only (Firefox cannot load an unpacked extension in Playwright), headless.
  npx playwright test -c clipper.config.mjs ${pw_args[@]+"${pw_args[@]}"} || status=$?
  log "report: $root/tests/web/playwright-report-clipper/index.html (exit code $status)"
  exit "$status"
fi
if ((publish)); then
  # Headless Chromium and Firefox.
  npx playwright test -c publish.config.mjs ${pw_args[@]+"${pw_args[@]}"} || status=$?
  log "report: $root/tests/web/playwright-report-publish/index.html (exit code $status)"
  exit "$status"
fi
# Default: headless Chromium (Desktop + Mobile) against the Rust+WASM + Vite bundle.
npx playwright test -c wasm-app.config.mjs ${pw_args[@]+"${pw_args[@]}"} || status=$?
log "report: $root/tests/web/playwright-report-wasm-app/index.html (exit code $status)"
exit "$status"
