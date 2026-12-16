#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests scripts/clipper-pack.sh:
#   * valid X.Y.Z versions in rust/Cargo.toml (including inline comments, CRLF, and --store)
#     package reproducible archives whose manifest.json records the exact version;
#   * malformed $version values emitted by awk (trailing quotes like mawk's 0.48.0", missing
#     patch, prerelease/build suffixes, whitespace, newlines, carriage returns, path characters,
#     non-ASCII digits, empty output) are rejected with non-zero exit, a clear error on stderr,
#     and no output directory created;
#   * malformed or missing [workspace.package] versions in rust/Cargo.toml are rejected;
#   * each package's manifest.json has its browser's shape (Chrome: the key and the MV3 service
#     worker, no browser_specific_settings or background scripts; Chrome Web Store: the same without
#     the key; Firefox: browser_specific_settings and background scripts, no key or service worker)
#     and the archives hold the extension's files without its tests;
#   * the real repository packages cleanly and reproducibly.
#
# Exits 77 (skipped) without python3.
#
# Usage: tests/scripts/tst_clipper_pack.sh [path/to/clipper-pack.sh [repository root]]
set -euo pipefail

script=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../../scripts/clipper-pack.sh}")
root=$(realpath -- "${2:-$(dirname -- "$script")/..}")
[[ -f $script && -d $root/clipper && -f $root/rust/Cargo.toml ]] || {
  echo "tst_clipper_pack: missing $script, $root/clipper, or $root/rust/Cargo.toml" >&2
  exit 2
}
command -v python3 >/dev/null || {
  echo "SKIP   : no python3"
  exit 77
}

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

failed=0
pass() { printf 'PASS   : %s\n' "$1"; }
fail() {
  printf 'FAIL!  : %s\n' "$1"
  failed=$((failed + 1))
}
expect() { # <description> <command...>: the command succeeds
  local what=$1
  shift
  if "$@"; then pass "$what"; else fail "$what"; fi
}

# Build an isolated repository copy so synthetic rust/Cargo.toml fixtures never touch $root.
repo=$tmp/repo
mkdir -p -- "$repo/scripts" "$repo/rust"
cp -- "$script" "$repo/scripts/clipper-pack.sh"
chmod +x -- "$repo/scripts/clipper-pack.sh"
cp -R -- "$root/clipper" "$repo/clipper"

# Fake awk binary that emits FAKE_AWK_OUTPUT verbatim (followed by a newline) to test $version
# validation directly regardless of the host awk implementation.
fake_awk_dir=$tmp/fake-awk
mkdir -p -- "$fake_awk_dir"
cat >"$fake_awk_dir/awk" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "${FAKE_AWK_OUTPUT-}"
EOF
chmod +x -- "$fake_awk_dir/awk"

write_cargo_toml() {
  printf '%b' "$1" >"$repo/rust/Cargo.toml"
}

status=0
stdout=''
stderr=''
run_pack() { # <out_dir> [extra args...]
  local out_dir=$1
  shift
  status=0
  stdout=$(bash "$repo/scripts/clipper-pack.sh" --out "$out_dir" "$@" 2>"$tmp/err") || status=$?
  stderr=$(<"$tmp/err")
}

run_pack_fake_awk() { # <raw_version> <out_dir>
  local raw=$1 out_dir=$2
  status=0
  stdout=$(PATH="$fake_awk_dir:$PATH" FAKE_AWK_OUTPUT=$raw \
    bash "$repo/scripts/clipper-pack.sh" --out "$out_dir" 2>"$tmp/err") || status=$?
  stderr=$(<"$tmp/err")
}

zip_manifest_version() { # <archive_path>
  python3 - "$1" <<'PY'
import json, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    print(json.loads(z.read("manifest.json").decode("utf-8"))["version"])
PY
}

# 1. Valid X.Y.Z versions with the real awk.
write_cargo_toml '[package]\nname = "other"\nversion = "9.9.9"\n\n[workspace.package]\nedition = "2024"\nversion = "0.48.0"\n\n[workspace.dependencies]\nversion = "8.8.8"\n'
out_valid=$tmp/out-valid
run_pack "$out_valid"
expect "valid 0.48.0 in [workspace.package] succeeds" test "$status" -eq 0
expect "... writes Chrome archive" test -s "$out_valid/brulion-clipper-0.48.0-chrome.zip"
expect "... writes Firefox archive" test -s "$out_valid/brulion-clipper-0.48.0-firefox.xpi"
expect "... omits Chrome Web Store archive without --store" test ! -e "$out_valid/brulion-clipper-0.48.0-chrome-store.zip"
expect "... stamps 0.48.0 into Chrome manifest.json" \
  test "$(zip_manifest_version "$out_valid/brulion-clipper-0.48.0-chrome.zip")" = "0.48.0"
expect "... stamps 0.48.0 into Firefox manifest.json" \
  test "$(zip_manifest_version "$out_valid/brulion-clipper-0.48.0-firefox.xpi")" = "0.48.0"

# 1a. Each package carries its own browser's manifest (and only the extension's files): Chromium's
#     with the key and the MV3 service worker, without Firefox's settings or background scripts;
#     Firefox's with its settings and background scripts, without the key or the service worker.
manifest_shape() { # <archive_path> <chrome|firefox|chrome-store>: prints each difference, nothing when it fits
  python3 -I - "$@" <<'PY'
import json, sys, zipfile
path, kind = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(path) as z:
    names = z.namelist()
    m = json.loads(z.read("manifest.json").decode("utf-8"))
with open(sys.argv[3], encoding="utf-8") as f:
    source = json.load(f)
problems = []
def need(ok, what):
    if not ok:
        problems.append(what)
need(m.get("manifest_version") == 3, f"manifest_version {m.get('manifest_version')!r}, expected 3")
if kind in ("chrome", "chrome-store"):
    need("browser_specific_settings" not in m, "has browser_specific_settings")
    need(m.get("background") == {"service_worker": "background.js", "type": "module"},
         f"background {m.get('background')!r}, expected the module service worker alone")
    need(m.get("minimum_chrome_version") == source["minimum_chrome_version"], "minimum_chrome_version differs")
    if kind == "chrome":
        need(m.get("key") == source["key"], "key missing or not the source's")
    else:
        need("key" not in m, "has key")
else:
    need("key" not in m, "has key")
    need("minimum_chrome_version" not in m, "has minimum_chrome_version")
    need("service_worker" not in json.dumps(m), "names a service_worker")
    need(m.get("background") == {"scripts": ["background.js"], "type": "module"},
         f"background {m.get('background')!r}, expected the module background scripts alone")
    need(m.get("browser_specific_settings") == source["browser_specific_settings"],
         "browser_specific_settings missing or not the source's")
# Everything else is the source's manifest as it is.
rest = lambda d: {k: v for k, v in d.items()
                  if k not in ("version", "key", "background", "browser_specific_settings", "minimum_chrome_version")}
need(rest(m) == rest(source), "other keys differ from clipper/manifest.json")
need(names[0] == "manifest.json" and names.count("manifest.json") == 1, "manifest.json not the one first entry")
need(not any(n.startswith("test/") or n == "README.md" or "/." in "/" + n for n in names),
     "holds tests, README.md or hidden files")
for n in ("background.js", "popup.html", "options.html", "content/extract.js", "vendor/Readability.js",
          "_locales/pl/messages.json", "icons/brulion-128.png"):
    need(n in names, f"lacks {n}")
print("\n".join(problems))
PY
}
expect_shape() { # <description> <archive_path> <kind>
  local problems
  problems=$(manifest_shape "$2" "$3" "$repo/clipper/manifest.json" 2>&1) || problems="manifest_shape failed: $problems"
  if [[ -z $problems ]]; then pass "$1"; else fail "$1: ${problems//$'\n'/; }"; fi
}
expect_shape "... Chrome manifest: key and MV3 service worker, no Firefox settings or scripts" \
  "$out_valid/brulion-clipper-0.48.0-chrome.zip" chrome
expect_shape "... Firefox manifest: settings and scripts, no key or service worker" \
  "$out_valid/brulion-clipper-0.48.0-firefox.xpi" firefox

# 1b. A file removed from clipper/ does not linger in the staged folders (web-ext lint reads
#     $out/firefox), and a folder of the same name that is no staged extension is left alone.
stale_rel='lib/zażółć-ąćęłńóśźż.js'
printf '// Zażółć gęślą jaźń\n' >"$repo/clipper/$stale_rel"
out_stale=$tmp/out-stale
run_pack "$out_stale"
expect "a source file is staged in chrome/ and firefox/" \
  test "$status" -eq 0 -a -f "$out_stale/chrome/$stale_rel" -a -f "$out_stale/firefox/$stale_rel"
rm -- "$repo/clipper/$stale_rel"
printf 'stray\n' >"$out_stale/firefox/stray-ąę.txt"
run_pack "$out_stale"
expect "repacking after removing it succeeds" test "$status" -eq 0
expect "... the removed file is gone from chrome/" test ! -e "$out_stale/chrome/$stale_rel"
expect "... the removed file is gone from firefox/" test ! -e "$out_stale/firefox/$stale_rel"
expect "... a stray file in firefox/ is gone" test ! -e "$out_stale/firefox/stray-ąę.txt"
expect "... the staged folders still hold the manifest" \
  test -s "$out_stale/chrome/manifest.json" -a -s "$out_stale/firefox/manifest.json"
out_foreign=$tmp/out-foreign
mkdir -p -- "$out_foreign/chrome"
printf 'notatka — ąćęłńóśźż\n' >"$out_foreign/chrome/notatka.md"
run_pack "$out_foreign"
expect "a chrome/ folder that is no staged extension is refused" test "$status" -ne 0
expect "... with a clear error" grep -qF 'is not a staged extension' <<<"$stderr"
expect "... and its file is kept" \
  test "$(cat -- "$out_foreign/chrome/notatka.md")" = 'notatka — ąćęłńóśźż'

write_cargo_toml '[workspace.package]\r\nversion = "12.34.56" # comment with "quotes"\r\n'
out_store=$tmp/out-store
run_pack "$out_store" --store
expect "valid 12.34.56 with CRLF, inline comment, and --store succeeds" test "$status" -eq 0
expect "... writes Chrome Web Store archive" test -s "$out_store/brulion-clipper-12.34.56-chrome-store.zip"
expect "... stamps 12.34.56 into Chrome Web Store manifest.json" \
  test "$(zip_manifest_version "$out_store/brulion-clipper-12.34.56-chrome-store.zip")" = "12.34.56"
expect_shape "... Chrome Web Store manifest: no key, MV3 service worker, no Firefox settings or scripts" \
  "$out_store/brulion-clipper-12.34.56-chrome-store.zip" chrome-store

# 2. Malformed $version values injected via a broken awk on PATH.
write_cargo_toml '[workspace.package]\nversion = "0.48.0"\n'
case_idx=0
expect_rejected_awk() { # <label> <raw_version> <expected_stderr_substring>
  local label=$1 raw=$2 needle=$3 case_out
  case_idx=$((case_idx + 1))
  case_out=$tmp/bad-awk-$case_idx
  run_pack_fake_awk "$raw" "$case_out"
  if [[ $status -eq 2 && -z $stdout && $stderr == *"$needle"* && ! -e $case_out ]]; then
    pass "rejects awk output ($label)"
  else
    fail "rejects awk output ($label): status=$status stdout=$stdout out_exists=$([[ -e $case_out ]] && echo yes || echo no) stderr=$stderr"
  fi
}

expect_rejected_awk 'trailing quote 0.48.0"' '0.48.0"' 'X.Y.Z'
expect_rejected_awk 'surrounding quotes "0.48.0"' '"0.48.0"' 'X.Y.Z'
expect_rejected_awk 'missing patch 0.48' '0.48' 'X.Y.Z'
expect_rejected_awk 'single number 1' '1' 'X.Y.Z'
expect_rejected_awk 'four components 1.2.3.4' '1.2.3.4' 'X.Y.Z'
expect_rejected_awk 'prerelease suffix 0.48.0-rc.1' '0.48.0-rc.1' 'X.Y.Z'
expect_rejected_awk 'build metadata 0.48.0+build.1' '0.48.0+build.1' 'X.Y.Z'
expect_rejected_awk 'leading v prefix v0.48.0' 'v0.48.0' 'X.Y.Z'
expect_rejected_awk 'leading space' ' 0.48.0' 'X.Y.Z'
expect_rejected_awk 'trailing space' '0.48.0 ' 'X.Y.Z'
expect_rejected_awk 'trailing tab' $'0.48.0\t' 'X.Y.Z'
expect_rejected_awk 'embedded newline' $'0.48.0\n0.48.1' 'X.Y.Z'
expect_rejected_awk 'leading newline' $'\n0.48.0' 'X.Y.Z'
expect_rejected_awk 'trailing carriage return' $'0.48.0\r' 'X.Y.Z'
expect_rejected_awk 'path traversal ../0.48.0' '../0.48.0' 'X.Y.Z'
expect_rejected_awk 'fullwidth Unicode digits' '０.１.２' 'X.Y.Z'
expect_rejected_awk 'empty output' '' 'X.Y.Z'

# Also verify the non-empty bad-version error message names the invalid value.
run_pack_fake_awk '0.48.0"' "$tmp/bad-awk-msg"
expect "malformed version error names the offending value" \
  bash -c '[[ $1 == *"invalid [workspace.package] version"* && $1 == *"0.48.0\""* ]]' _ "$stderr"

# 3. Malformed or missing versions in rust/Cargo.toml with the real awk.
toml_idx=0
expect_rejected_toml() { # <label> <cargo_toml_content> <expected_stderr_substring>
  local label=$1 content=$2 needle=$3 case_out
  toml_idx=$((toml_idx + 1))
  case_out=$tmp/bad-toml-$toml_idx
  write_cargo_toml "$content"
  run_pack "$case_out"
  if [[ $status -eq 2 && -z $stdout && $stderr == *"$needle"* && ! -e $case_out ]]; then
    pass "rejects Cargo.toml ($label)"
  else
    fail "rejects Cargo.toml ($label): status=$status stdout=$stdout out_exists=$([[ -e $case_out ]] && echo yes || echo no) stderr=$stderr"
  fi
}

expect_rejected_toml 'no [workspace.package] section' \
  '[package]\nversion = "0.48.0"\n' 'X.Y.Z'
expect_rejected_toml 'missing version key in [workspace.package]' \
  '[workspace.package]\nedition = "2024"\n[package]\nversion = "0.48.0"\n' 'X.Y.Z'
expect_rejected_toml 'empty version string' \
  '[workspace.package]\nversion = ""\n' 'X.Y.Z'
expect_rejected_toml 'missing patch 0.48' \
  '[workspace.package]\nversion = "0.48"\n' 'invalid [workspace.package] version'
expect_rejected_toml 'prerelease suffix 0.48.0-rc.1' \
  '[workspace.package]\nversion = "0.48.0-rc.1"\n' 'invalid [workspace.package] version'
expect_rejected_toml 'whitespace inside quotes' \
  '[workspace.package]\nversion = " 0.48.0 "\n' 'invalid [workspace.package] version'
expect_rejected_toml 'unclosed quote' \
  '[workspace.package]\nversion = "0.48.0\n' 'X.Y.Z'
expect_rejected_toml 'trailing garbage after closing quote' \
  '[workspace.package]\nversion = "0.48.0"trailing\n' 'X.Y.Z'

# 4. Smoke test on the real repository (valid and reproducible).
real_a=$tmp/real-a
real_b=$tmp/real-b
status=0
out_real=$(bash "$script" --out "$real_a" 2>&1) || status=$?
expect "real repository packages cleanly" test "$status" -eq 0
if ((status != 0)); then printf '%s\n' "$out_real" | sed 's/^/        | /'; fi
status=0
bash "$script" --out "$real_b" >/dev/null 2>&1 || status=$?
expect "real repository second run succeeds" test "$status" -eq 0
chrome_a=("$real_a"/brulion-clipper-*-chrome.zip)
firefox_a=("$real_a"/brulion-clipper-*-firefox.xpi)
expect "... produces one Chrome zip and one Firefox xpi" \
  test "${#chrome_a[@]}" -eq 1 -a -s "${chrome_a[0]}" -a "${#firefox_a[@]}" -eq 1 -a -s "${firefox_a[0]}"
if [[ -s ${chrome_a[0]} && -s ${firefox_a[0]} ]]; then
  chrome_name=$(basename -- "${chrome_a[0]}")
  firefox_name=$(basename -- "${firefox_a[0]}")
  expect "... Chrome zip is reproducible" cmp -s -- "$real_a/$chrome_name" "$real_b/$chrome_name"
  expect "... Firefox xpi is reproducible" cmp -s -- "$real_a/$firefox_name" "$real_b/$firefox_name"
  repo=$root expect_shape "... real Chrome manifest has Chromium's shape" "$real_a/$chrome_name" chrome
  repo=$root expect_shape "... real Firefox manifest has Firefox's shape" "$real_a/$firefox_name" firefox
fi

echo
if ((failed)); then
  echo "Totals: $failed failed"
  exit 1
fi
echo "Totals: all passed"
