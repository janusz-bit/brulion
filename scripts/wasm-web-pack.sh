#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Build and package the standalone Rust+WASM browser edition of Brulion
# (src-wasm/ + wasm-bindgen + web/ Vite) into a static site and deterministic zip archive.
#
# Usage:
#   scripts/wasm-web-pack.sh [OPTIONS]
#
# Options:
#   --skip-wasm                   Reuse existing web/src/wasm/ bindings and skip Rust/wasm-bindgen
#   --out-dir DIR                 Output staging directory (default: dist-wasm-web)
#   --print-wasm-bindgen-version  Print the pinned wasm-bindgen version from src-wasm/Cargo.lock and exit
#   -h, --help                    Show this help text and exit
#
# Environment:
#   BRULION_BASE                  Vite public base path (default: './', relocatable under any URL path)
#   BRULION_WASM_BUILD_ID         Override stamped frontend/WASM/SW build id (default: <version>-<git-sha>)
#   BRULION_WASM_OPT              Set to 0 to skip wasm-opt even when installed (default: 1)
#   OUT_DIR                       Default staging directory when --out-dir is not passed (default: dist-wasm-web)
#   GITHUB_OUTPUT                 When set, writes version, build_id, zip, site_dir, wasm_bytes,
#                                 wasm_gzip_bytes, site_bytes, and zip_bytes outputs for GitHub Actions
#
# Outputs (under OUT_DIR):
#   <OUT_DIR>/site/                         Deployable static site (with 404.html, .nojekyll, wasm/)
#   <OUT_DIR>/brulion-web-wasm-<ver>.zip    Deterministic zip archive of <OUT_DIR>/site/
set -euo pipefail

caller_pwd=$PWD
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
root=$(cd "$(dirname "$script")/.." && pwd)

skip_wasm=0
print_wbg_version=0
out_dir_arg=${OUT_DIR:-}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-wasm)
      skip_wasm=1
      shift
      ;;
    --out-dir)
      if [[ $# -lt 2 || -z "$2" ]]; then
        echo "wasm-web-pack: --out-dir requires a directory argument" >&2
        exit 2
      fi
      out_dir_arg=$2
      shift 2
      ;;
    --out-dir=*)
      out_dir_arg=${1#--out-dir=}
      if [[ -z "$out_dir_arg" ]]; then
        echo "wasm-web-pack: --out-dir requires a non-empty directory argument" >&2
        exit 2
      fi
      shift
      ;;
    --print-wasm-bindgen-version)
      print_wbg_version=1
      shift
      ;;
    -h | --help)
      awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$script"
      exit 0
      ;;
    *)
      echo "wasm-web-pack: unknown option: $1 (try --help)" >&2
      exit 2
      ;;
  esac
done

log() {
  printf '\033[1m[wasm-web-pack]\033[0m %s\n' "$*" >&2
}

die() {
  log "error: $*"
  exit 1
}

read_wasm_bindgen_version() {
  local lockfile="$root/src-wasm/Cargo.lock"
  [[ -f "$lockfile" ]] || die "missing lockfile: $lockfile"
  awk '
    /^\[\[package\]\][[:space:]]*$/ { in_pkg = 1; matched = 0; next }
    in_pkg && /^name[[:space:]]*=[[:space:]]*"/ {
      matched = ($0 ~ /^name[[:space:]]*=[[:space:]]*"wasm-bindgen"[[:space:]]*$/)
      next
    }
    in_pkg && matched && /^version[[:space:]]*=[[:space:]]*"/ {
      v = $0
      sub(/^version[[:space:]]*=[[:space:]]*"/, "", v)
      sub(/".*/, "", v)
      print v
      exit
    }
  ' "$lockfile"
}

read_crate_version() {
  local manifest="$root/src-wasm/Cargo.toml"
  [[ -f "$manifest" ]] || die "missing manifest: $manifest"
  awk '
    /^\[package\][[:space:]]*$/ { in_pkg = 1; next }
    /^\[/ { in_pkg = 0 }
    in_pkg && /^version[[:space:]]*=[[:space:]]*"/ {
      v = $0
      sub(/^version[[:space:]]*=[[:space:]]*"/, "", v)
      sub(/".*/, "", v)
      print v
      exit
    }
  ' "$manifest"
}

normalize_base_path() {
  local raw=${1:-./}
  if [[ -z "$raw" || "$raw" == "./" || "$raw" == "." ]]; then
    printf './\n'
    return
  fi
  if [[ "$raw" == "/" ]]; then
    printf '/\n'
    return
  fi
  # Strip repeated trailing slashes, then add a single trailing slash.
  while [[ "$raw" == */ && "$raw" != "/" ]]; do
    raw=${raw%/}
  done
  if [[ "$raw" == "/" ]]; then
    printf '/\n'
  elif [[ -z "$raw" || "$raw" == "." ]]; then
    printf './\n'
  else
    printf '%s/\n' "$raw"
  fi
}

wbg_version=$(read_wasm_bindgen_version)
[[ -n "$wbg_version" ]] || die "failed to determine wasm-bindgen version from src-wasm/Cargo.lock"

if ((print_wbg_version)); then
  printf '%s\n' "$wbg_version"
  exit 0
fi

version=$(read_crate_version)
[[ -n "$version" ]] || die "failed to determine package version from src-wasm/Cargo.toml"

if [[ -z "$out_dir_arg" ]]; then
  out_dir="$root/dist-wasm-web"
elif [[ "$out_dir_arg" == /* ]]; then
  out_dir=$out_dir_arg
else
  out_dir="$caller_pwd/$out_dir_arg"
fi
out_dir=${out_dir%/}
[[ -n "$out_dir" && "$out_dir" != "/" ]] || die "refusing unsafe --out-dir: '${out_dir_arg}'"

brulion_base=$(normalize_base_path "${BRULION_BASE:-./}")

cd "$root"

wasm_src_dir="$root/web/src/wasm"
wasm_src_js="$wasm_src_dir/brulion_wasm.js"
wasm_src_bg="$wasm_src_dir/brulion_wasm_bg.wasm"
wasm_build_id_file="$wasm_src_dir/.build-id"

command -v node >/dev/null 2>&1 || die "node not found on PATH (Node.js 22+ is required)"
command -v npm >/dev/null 2>&1 || die "npm not found on PATH (Node.js 22+ is required)"
command -v python3 >/dev/null 2>&1 || die "python3 not found on PATH (required for deterministic zip packaging)"

resolve_build_id() {
  if [[ -n "${BRULION_WASM_BUILD_ID:-}" ]]; then
    if [[ ! "$BRULION_WASM_BUILD_ID" =~ ^[A-Za-z0-9._+-]+$ ]]; then
      die "invalid BRULION_WASM_BUILD_ID '${BRULION_WASM_BUILD_ID}': expected [A-Za-z0-9._+-]+"
    fi
    printf '%s\n' "$BRULION_WASM_BUILD_ID"
    return
  fi

  if ((skip_wasm)); then
    if [[ -s "$wasm_build_id_file" ]]; then
      local saved_id
      saved_id=$(tr -d '[:space:]' < "$wasm_build_id_file")
      if [[ -n "$saved_id" ]]; then
        printf '%s\n' "$saved_id"
        return
      fi
    fi
    if [[ -s "$wasm_src_js" && -s "$wasm_src_bg" ]]; then
      local probed_id
      probed_id=$(node --input-type=module -e '
        import { readFileSync } from "node:fs";
        import { pathToFileURL } from "node:url";
        const mod = await import(pathToFileURL(process.argv[1]).href);
        const bytes = readFileSync(process.argv[2]);
        const wasmModule = await WebAssembly.compile(bytes);
        if (typeof mod.initSync === "function") mod.initSync({ module: wasmModule });
        else await mod.default({ module_or_path: wasmModule });
        if (typeof mod.wasm_build_id === "function") process.stdout.write(String(mod.wasm_build_id()).trim());
      ' "$wasm_src_js" "$wasm_src_bg" 2>/dev/null || true)
      if [[ -n "$probed_id" ]]; then
        printf '%s\n' "$probed_id"
        return
      fi
    fi
  fi

  if command -v git >/dev/null 2>&1 && git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    local git_sha
    git_sha=$(git -C "$root" rev-parse --short=12 HEAD 2>/dev/null || true)
    if [[ -n "$git_sha" ]]; then
      if [[ -n "$(git -C "$root" status --porcelain --untracked-files=no 2>/dev/null || true)" ]]; then
        local dirty_hash
        dirty_hash=$(git -C "$root" diff HEAD 2>/dev/null | python3 -c 'import hashlib,sys; print(hashlib.sha256(sys.stdin.buffer.read()).hexdigest()[:8])')
        printf '%s-%s-d%s\n' "$version" "$git_sha" "$dirty_hash"
      else
        printf '%s-%s\n' "$version" "$git_sha"
      fi
      return
    fi
  fi

  printf '%s\n' "$version"
}

build_id=$(resolve_build_id)
[[ -n "$build_id" ]] || die "failed to determine WASM build id"

if ((skip_wasm)); then
  log "skipping Rust/wasm-bindgen build (--skip-wasm, build_id=${build_id})"
  [[ -s "$wasm_src_js" && -s "$wasm_src_bg" ]] || \
    die "--skip-wasm requires existing web/src/wasm/brulion_wasm.js and brulion_wasm_bg.wasm"
else
  command -v cargo >/dev/null 2>&1 || \
    die "cargo not found on PATH (run: scripts/rust-setup.sh wasm32-unknown-unknown)"

  if ! command -v wasm-bindgen >/dev/null 2>&1; then
    die "wasm-bindgen CLI not found on PATH. Install exact version ${wbg_version} (matching src-wasm/Cargo.lock):
  cargo install --locked wasm-bindgen-cli --version ${wbg_version}
or download a prebuilt release binary from:
  https://github.com/wasm-bindgen/wasm-bindgen/releases/tag/${wbg_version}"
  fi

  wbg_cli_raw=$(wasm-bindgen --version 2>/dev/null || true)
  wbg_cli_version=$(awk '{print $2}' <<<"$wbg_cli_raw")
  if [[ -z "$wbg_cli_version" || "$wbg_cli_version" != "$wbg_version" ]]; then
    die "wasm-bindgen CLI version mismatch: found '${wbg_cli_raw:-<unknown>}', expected '${wbg_version}' (pinned in src-wasm/Cargo.lock).
Install the matching CLI version:
  cargo install --locked wasm-bindgen-cli --version ${wbg_version}"
  fi

  log "building brulion-wasm v${version} (build_id=${build_id}, wasm32-unknown-unknown, release, wasm-bindgen ${wbg_version})"
  # Run inside src-wasm/ so rustup picks up src-wasm/rust-toolchain.toml and Cargo loads
  # src-wasm/.cargo/config.toml (rustflags = ['--cfg', 'getrandom_backend="wasm_js"']).
  (
    cd "$root/src-wasm"
    BRULION_WASM_BUILD_ID="$build_id" \
      cargo build --manifest-path Cargo.toml --locked --release --target wasm32-unknown-unknown --lib
  )

  wasm_release_bin="$root/src-wasm/target/wasm32-unknown-unknown/release/brulion_wasm.wasm"
  [[ -s "$wasm_release_bin" ]] || die "expected release WASM binary not found: $wasm_release_bin"

  log "generating ES module bindings into web/src/wasm"
  rm -rf "$wasm_src_dir"
  mkdir -p "$wasm_src_dir"
  wasm-bindgen --target web --out-dir "$wasm_src_dir" "$wasm_release_bin"
  printf '%s\n' "$build_id" > "$wasm_build_id_file"

  [[ -s "$wasm_src_js" && -s "$wasm_src_bg" ]] || \
    die "wasm-bindgen did not emit expected brulion_wasm.js and brulion_wasm_bg.wasm in $wasm_src_dir"

  if [[ "${BRULION_WASM_OPT:-1}" != "0" ]]; then
    if command -v wasm-opt >/dev/null 2>&1; then
      wasm_opt_raw=$(wasm-opt --version 2>/dev/null || true)
      wasm_opt_ver=$(sed -nE 's/.*version[[:space:]]+([0-9]+).*/\1/p' <<<"$wasm_opt_raw" | head -n1)
      if [[ -z "$wasm_opt_ver" ]]; then
        wasm_opt_ver=$(grep -oE '[0-9]+' <<<"$wasm_opt_raw" | head -n1 || true)
      fi
      if [[ -z "$wasm_opt_ver" || "$wasm_opt_ver" -lt 117 ]]; then
        log "skipping wasm-opt: found '${wasm_opt_raw:-<unknown>}' (version ${wasm_opt_ver:-unknown} < 117); binaryen < 117 corrupts wasm-bindgen multi-table externrefs"
      else
        log "optimizing brulion_wasm_bg.wasm with wasm-opt -Os (version ${wasm_opt_ver})"
        wasm_opt_tmp="${wasm_src_bg}.opt.$$"
        trap 'rm -f "$wasm_opt_tmp"' EXIT
        wasm-opt -Os \
          --enable-bulk-memory \
          --enable-nontrapping-float-to-int \
          --enable-sign-ext \
          --enable-mutable-globals \
          --enable-reference-types \
          --enable-multivalue \
          -o "$wasm_opt_tmp" "$wasm_src_bg"
        mv -f "$wasm_opt_tmp" "$wasm_src_bg"
        trap - EXIT
      fi
    else
      log "wasm-opt not on PATH; skipping optional post-optimization"
    fi
  else
    log "skipping wasm-opt (BRULION_WASM_OPT=0)"
  fi
fi

if [[ ! -d "$root/web/node_modules" ]]; then
  log "installing web dependencies (npm --prefix web ci)"
  npm --prefix "$root/web" ci
fi

log "building web frontend (VITE_ENABLE_WASM_AUTOBOOT=true, VITE_WASM_BUILD_ID=${build_id}, BRULION_BASE=${brulion_base})"
VITE_ENABLE_WASM_AUTOBOOT=true VITE_WASM_BUILD_ID="$build_id" BRULION_BASE="$brulion_base" \
  npm --prefix "$root/web" run build

log "verifying and staging WASM bindings into web/dist/wasm"
node "$root/web/scripts/wasm-verify.mjs" --strict --copy-to-dist

log "adding GitHub Pages / SPA fallback files (404.html, .nojekyll) and stamping PWA Service Worker build id (${build_id})"
cp "$root/web/dist/index.html" "$root/web/dist/404.html"
touch "$root/web/dist/.nojekyll"

dist_dir="$root/web/dist"
dist_wasm_js="$dist_dir/wasm/brulion_wasm.js"
dist_wasm_bin="$dist_dir/wasm/brulion_wasm_bg.wasm"
dist_index="$dist_dir/index.html"
dist_404="$dist_dir/404.html"
dist_nojekyll="$dist_dir/.nojekyll"
dist_manifest="$dist_dir/manifest.webmanifest"
dist_sw="$dist_dir/sw.js"
dist_icon_192="$dist_dir/icons/icon-192.png"
dist_icon_512="$dist_dir/icons/icon-512.png"
dist_icon_apple="$dist_dir/icons/apple-touch-icon.png"

if [[ -f "$dist_sw" ]]; then
  python3 - "$dist_sw" "$dist_index" "$dist_dir/assets" "$build_id" <<'PY'
import json
import os
import re
import sys

sw_path, index_path, assets_dir, build_id = sys.argv[1:5]

with open(index_path, "r", encoding="utf-8") as fh:
    index_html = fh.read()

precache = set()
for match in re.finditer(r'(?:src|href)="[^"]*(assets/[^"?#]+)"', index_html):
    precache.add(f"./{match.group(1)}")

if os.path.isdir(assets_dir):
    for name in sorted(os.listdir(assets_dir)):
        if re.match(
            r'^(?:browserParity|wasmTabs|WasmPersistenceDialog|i18n-(?:en|pl|de))-[^.]+\.(?:js|css)$',
            name,
        ):
            precache.add(f"./assets/{name}")

precache_list = sorted(precache)

with open(sw_path, "r", encoding="utf-8") as fh:
    sw_src = fh.read()

sw_src, n_cache = re.subn(
    r"const CACHE_VERSION = 'brulion-pwa-v[^']*';",
    lambda _: f"const CACHE_VERSION = 'brulion-pwa-v{build_id}';",
    sw_src,
    count=1,
)
if n_cache != 1:
    raise SystemExit(f"failed to stamp CACHE_VERSION in {sw_path}")

sw_src, n_build = re.subn(
    r"const WASM_BUILD_ID = '[^']*';",
    lambda _: f"const WASM_BUILD_ID = '{build_id}';",
    sw_src,
    count=1,
)
if n_build != 1:
    raise SystemExit(f"failed to stamp WASM_BUILD_ID in {sw_path}")

sw_src, n_assets = re.subn(
    r"const APP_ASSETS_PRECACHE = \[[^\]]*\];",
    lambda _: f"const APP_ASSETS_PRECACHE = {json.dumps(precache_list)};",
    sw_src,
    count=1,
)
if n_assets != 1:
    raise SystemExit(f"failed to stamp APP_ASSETS_PRECACHE in {sw_path}")

with open(sw_path, "w", encoding="utf-8") as fh:
    fh.write(sw_src)
PY
fi

for required_file in \
  "$dist_wasm_js" \
  "$dist_wasm_bin" \
  "$dist_index" \
  "$dist_404" \
  "$dist_manifest" \
  "$dist_sw" \
  "$dist_icon_192" \
  "$dist_icon_512" \
  "$dist_icon_apple"; do
  [[ -s "$required_file" ]] || die "missing or empty required build artifact: $required_file"
done
[[ -f "$dist_nojekyll" ]] || die "missing required marker file: $dist_nojekyll"

wasm_magic=$(od -An -tx1 -N 4 "$dist_wasm_bin" | tr -d ' \t\r\n' | tr '[:upper:]' '[:lower:]')
if [[ "$wasm_magic" != "0061736d" ]]; then
  die "invalid WASM binary header in $dist_wasm_bin: got '${wasm_magic:-<empty>}', expected '0061736d'"
fi

site_dir="$out_dir/site"
zip_path="$out_dir/brulion-web-wasm-${version}.zip"

log "staging static site into $site_dir and packaging $zip_path"
mkdir -p "$out_dir"
rm -rf "$site_dir"
mkdir -p "$site_dir"
cp -R "$dist_dir/." "$site_dir/"
rm -f "$zip_path"

metrics=$(python3 - "$site_dir" "$zip_path" <<'PY'
import gzip
import os
import sys
import zipfile

site_dir, zip_path = sys.argv[1], sys.argv[2]
site_bytes = 0

with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
    for folder, dirs, names in os.walk(site_dir):
        dirs.sort()
        rel_dir = os.path.relpath(folder, site_dir)
        for name in sorted(names):
            if name == ".DS_Store":
                continue
            full_path = os.path.join(folder, name)
            if not os.path.isfile(full_path):
                continue
            arc_name = name if rel_dir == "." else os.path.join(rel_dir, name).replace(os.sep, "/")
            with open(full_path, "rb") as fh:
                data = fh.read()
            site_bytes += len(data)
            info = zipfile.ZipInfo(arc_name, date_time=(2026, 1, 1, 0, 0, 0))
            info.external_attr = 0o644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            zf.writestr(info, data)

wasm_path = os.path.join(site_dir, "wasm", "brulion_wasm_bg.wasm")
with open(wasm_path, "rb") as fh:
    wasm_data = fh.read()

wasm_bytes = len(wasm_data)
wasm_gzip_bytes = len(gzip.compress(wasm_data, compresslevel=9, mtime=0))
zip_bytes = os.path.getsize(zip_path)

if wasm_bytes <= 0:
    raise SystemExit("wasm binary is empty")

print(f"{wasm_bytes} {wasm_gzip_bytes} {site_bytes} {zip_bytes}")
PY
)

read -r wasm_bytes wasm_gzip_bytes site_bytes zip_bytes <<<"$metrics"

format_size() {
  python3 - "$1" <<'PY'
import sys
n = int(sys.argv[1])
if n >= 1024 * 1024:
    print(f"{n / (1024 * 1024):.2f} MiB ({n:,} bytes)")
elif n >= 1024:
    print(f"{n / 1024:.1f} KiB ({n:,} bytes)")
else:
    print(f"{n} B ({n:,} bytes)")
PY
}

printf '\n'
printf 'Brulion Browser WASM Bundle v%s (build: %s, base: %s)\n' "$version" "$build_id" "$brulion_base"
printf '  WASM raw:     %s\n' "$(format_size "$wasm_bytes")"
printf '  WASM gzip:    %s\n' "$(format_size "$wasm_gzip_bytes")"
printf '  Site total:   %s -> %s\n' "$(format_size "$site_bytes")" "$site_dir"
printf '  Zip archive:  %s -> %s\n' "$(format_size "$zip_bytes")" "$zip_path"
printf '\n'

if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
  {
    printf 'version=%s\n' "$version"
    printf 'build_id=%s\n' "$build_id"
    printf 'zip=%s\n' "$zip_path"
    printf 'site_dir=%s\n' "$site_dir"
    printf 'wasm_bytes=%s\n' "$wasm_bytes"
    printf 'wasm_gzip_bytes=%s\n' "$wasm_gzip_bytes"
    printf 'site_bytes=%s\n' "$site_bytes"
    printf 'zip_bytes=%s\n' "$zip_bytes"
  } >> "$GITHUB_OUTPUT"
fi
