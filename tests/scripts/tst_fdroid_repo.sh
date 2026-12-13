#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Tests scripts/fdroid-repo.sh (Brulion's own F-Droid repository, docs/ANDROID.md "Brulion's
# own F-Droid repository") in two parts.
#
# With stand-ins for fdroid, keytool, gh, curl and unzip on PATH — what the script itself decides:
# the APKs of the last releases (one per versionCode: arm64-v8a), fdroid's config (the site's
# address, the passwords only as {env: …}, readable by its owner only), a build entry per APK so
# each version gets its changelog (sorted, the newest current), the texts and icon from fastlane,
# the signed index checked against the APKs, the landing page (the release it offers for download:
# direct links to the Tauri v2 files the release has, their sizes and date; address, fingerprint =
# SHA-256 of the certificate, the "Add to F-Droid" link), the same release's browser version in
# app/ (its brulion-web-wasm zip unpacked, "Open in the browser") and what it refuses.
#
# With the real fdroid, keytool, apksigner and unzip (only gh and curl stay stand-ins: nothing is
# downloaded) — a fixture APK (tests/scripts/fdroid-fixture-apk.py) signed with a key made here,
# a repository key made here and a real zip: the signed index (index-v2.json, entry.jar,
# index-v1.jar), the QR code, the page, the privacy policy and app/. This part is skipped when the
# tools are missing, unless BRULION_FDROID_REAL=1 asks for it (CI: .github/workflows/fdroid.yml).
# On NixOS:
#   nix shell nixpkgs#fdroidserver nixpkgs#jdk21_headless nixpkgs#apksigner nixpkgs#unzip \
#     nixpkgs#python3 -c bash tests/scripts/tst_fdroid_repo.sh
#
# Usage: tests/scripts/tst_fdroid_repo.sh [path/to/fdroid-repo.sh]
set -euo pipefail

script=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../../scripts/fdroid-repo.sh}")
[[ -f $script ]] || {
  echo "no $script" >&2
  exit 2
}
root=$(dirname -- "$(dirname -- "$script")")
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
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

# --- stand-ins ------------------------------------------------------------------------------------
orig_path=$PATH
bin=$tmp/bin log=$tmp/log
mkdir -p "$bin" "$log"
{
  printf '#!%s\n' "$BASH"
  cat <<'EOF'
[[ $1 == --version ]] && { echo 2.4.5; exit 0; }
[[ $1 == update ]] || exit 9
cp config.yml metadata/io.github.januszbit.brulion.yml "$STUB_LOG/"
stat -c %a config.yml >"$STUB_LOG/config.mode"
ls metadata/io.github.januszbit.brulion >"$STUB_LOG/locales.txt"
ls repo >"$STUB_LOG/repo.txt"
cmp -s repo/icons/icon.png "$STUB_ICON" && cmp -s icon.png "$STUB_ICON" && touch "$STUB_LOG/icon"
[[ $FDROID_KEYSTORE_PASS == 'hasło-ząb 123' && -s keystore.p12 ]] && touch "$STUB_LOG/key"
for f in index-v1.jar entry.jar index.png; do echo signed >"repo/$f"; done
# index-v2.json: a version per APK, its versionCode from the file name (STUB_INDEX_CODES: these
# versionCodes instead, as if the APKs said something else than their names).
codes=${STUB_INDEX_CODES:-}
if [[ -z $codes ]]; then
  for f in repo/*.apk; do
    [[ $f =~ brulion-([0-9]+)\.([0-9]+)\.([0-9]+)- ]] &&
      codes+=" $((BASH_REMATCH[1] * 1000000 + BASH_REMATCH[2] * 1000 + BASH_REMATCH[3]))"
  done
fi
{
  printf '{"packages": {"io.github.januszbit.brulion": {"versions": {'
  n=0
  for code in $codes; do
    ((n == 0)) || printf ', '
    printf '"hash%d": {"manifest": {"versionCode": %d}}' "$n" "$code"
    n=$((n + 1))
  done
  printf '}}}}\n'
} >repo/index-v2.json
mkdir -p repo/status && echo '{}' >repo/status/update.json
EOF
} >"$bin/fdroid"
{
  printf '#!%s\n' "$BASH"
  cat <<'EOF'
# -exportcert … -alias <alias> -storepass:env FDROID_KEYSTORE_PASS: the certificate of that alias.
args=" $* "
[[ $args == *" -exportcert "* && $args == *" -storepass:env FDROID_KEYSTORE_PASS "* ]] || exit 3
[[ $args == *" -alias ${STUB_ALIAS:-brulion-fdroid} "* ]] || { echo "keytool error: alias" >&2; exit 1; }
printf 'certificate of Brulion'
EOF
} >"$bin/keytool"
{
  printf '#!%s\n' "$BASH"
  cat <<'EOF'
echo "gh $*" >>"$STUB_LOG/gh.txt"
case "$1 $2" in
  "release list") printf '%s\n' ${STUB_TAGS:-v0.10.0 v0.9.1 v0.9.0} ;;
  "release download")
    # <tag> --pattern <pattern> --dir <dir>
    tag=$3 pattern=$5 dir=${@: -1}
    if [[ $pattern == brulion-web-* ]]; then
      # The browser version: a stand-in zip for the unzip below, one entry per line.
      [[ $tag == "$STUB_NO_WEB" ]] && exit 1
      [[ $pattern == "brulion-web-wasm-${tag#v}.zip" ]] || exit 8
      files=${STUB_WEB_FILES:-index.html 404.html sw.js manifest.webmanifest wasm/brulion_wasm.js wasm/brulion_wasm_bg.wasm}
      {
        printf '%s\n' $files assets/index-BziIZ5Ob.js icons/icon-192.png .nojekyll
        [[ -z ${STUB_WEB_LINK:-} ]] || echo "$STUB_WEB_LINK -> /etc/hostname"
      } >"$dir/$pattern"
      exit 0
    fi
    [[ $tag == "$STUB_NO_APK" ]] && exit 1
    echo "apk $tag" >"$dir/brulion-${tag#v}-arm64-v8a.apk" ;;
  "release view")
    # [tag] --json … --jq …: the first line "tag publishedAt isDraft isPrerelease", then "size name".
    # The files and sizes of the Tauri v2 release v0.48.0.
    tag=$3
    [[ $tag == --* ]] && tag=${STUB_LATEST:-v0.10.0}
    [[ $tag == "$STUB_NO_RELEASE" ]] && { echo "release not found" >&2; exit 1; }
    v=${tag#v}
    printf '%s %s %s %s\n' "$tag" "${STUB_PUBLISHED:-2026-11-07T19:13:26Z}" "${STUB_DRAFT:-false}" "${STUB_PRE:-false}"
    while read -r size name; do
      [[ $name == "$STUB_MISSING" ]] || echo "$size $name"
    done <<LIST
20175929 Brulion-$v-1.aarch64.rpm
21303901 Brulion-$v-1.x86_64.rpm
21145039 brulion-$v-arm64-v8a.apk
19467887 brulion-$v-armeabi-v7a.apk
49615246 brulion-$v-source.tar.gz
82446523 brulion-$v-tauri.aab
20432727 brulion-$v-windows-x86_64-tauri.zip
10547185 brulion-cli-$v-linux-x86_64.tar.gz
67733 brulion-clipper-$v-chrome.zip
8665356 brulion-web-wasm-$v.zip
95058440 Brulion_${v}_aarch64.AppImage
20102102 Brulion_${v}_aarch64.dmg
97991160 Brulion_${v}_amd64.AppImage
21298462 Brulion_${v}_amd64.deb
15146828 Brulion_${v}_x64-setup.exe
20160512 Brulion_${v}_x64_en-US.msi
2048 SHA256SUMS.txt
LIST
    ;;
  *) exit 9 ;;
esac
EOF
} >"$bin/gh"
printf '#!%s\necho "curl: (22) 404" >&2\nexit 22\n' "$BASH" >"$bin/curl"
{
  printf '#!%s\n' "$BASH"
  cat <<'EOF'
# [-q] [-o] <zip> -d <dir>: unpacks gh's stand-in zip — "<name>" is a file holding "<name> of <zip>",
# "<name> -> <target>" a symbolic link.
zip='' dir=''
while (($#)); do
  case $1 in
    -d) dir=$2; shift 2 ;;
    -*) shift ;;
    *) zip=$1; shift ;;
  esac
done
[[ -f $zip && -n $dir ]] || exit 10
echo "unzip $zip -d $dir" >>"$STUB_LOG/unzip.txt"
[[ -n ${STUB_WEB_BROKEN:-} ]] && { echo "End-of-central-directory signature not found." >&2; exit 9; }
while read -r name arrow target; do
  mkdir -p "$dir/$(dirname -- "$name")"
  if [[ $arrow == '->' ]]; then ln -s -- "$target" "$dir/$name"; else echo "$name of ${zip##*/}" >"$dir/$name"; fi
done <"$zip"
EOF
} >"$bin/unzip"
chmod +x "$bin"/*

export STUB_LOG=$log STUB_ICON=$root/fastlane/metadata/android/en-US/images/icon.png
export PATH="$bin:$PATH"
printf 'p12' >"$tmp/key.p12"
fingerprint=$(printf 'certificate of Brulion' | sha256sum | cut -d' ' -f1 | tr a-f A-F)

# run <env assignments…> -- <arguments…>: sets $status and $out (stdout + stderr).
run() {
  local envs=()
  while [[ $1 != -- ]]; do envs+=("$1"); shift; done
  shift
  rm -rf "${log:?}"/* "$tmp/site"
  status=0
  out=$(env -u GH_REPO -u FDROID_KEYSTORE_BASE64 -u FDROID_KEY_ALIAS FDROID_KEYSTORE="$tmp/key.p12" \
    FDROID_KEYSTORE_PASS='hasło-ząb 123' ${envs[@]+"${envs[@]}"} bash "$script" -o "$tmp/site" "$@" 2>&1) || status=$?
  printf '%s\n' "$out" | sed 's/^/        | /'
}
has() { grep -qF -- "$1" <<<"$out"; }

# --- the last releases ------------------------------------------------------------------------------
run --
expect "builds the site (exit 0)" test "$status" -eq 0
expect "asks for the last three published releases" \
  grep -qF 'gh release list --exclude-drafts --exclude-pre-releases --limit 3 --json tagName --jq .[].tagName' "$log/gh.txt"
expect "downloads each release's APK" \
  test "$(grep -c -- '--pattern brulion-\*-arm64-v8a\.apk ' "$log/gh.txt")" -eq 3
expect "the APKs reach fdroid" grep -qx 'brulion-0.10.0-arm64-v8a.apk' "$log/repo.txt"
expect "one APK per release: arm64-v8a only (armeabi-v7a has the same versionCode)" \
  test "$(grep -c '\.apk$' "$log/repo.txt")" -eq 3 -a "$(grep -c 'arm64-v8a\.apk$' "$log/repo.txt")" -eq 3
config=$log/config.yml
expect "the repository's address from the default GitHub repository" \
  grep -qx 'repo_url: https://janusz-bit.github.io/brulion/repo' "$config"
expect "the passwords are read from the environment" \
  bash -c "grep -qx 'keystorepass: {env: FDROID_KEYSTORE_PASS}' '$config' && grep -qx 'keypass: {env: FDROID_KEYSTORE_PASS}' '$config'"
expect "no password in config.yml" bash -c "! grep -q 'hasło' '$config'"
expect "config.yml is readable by its owner only" test "$(cat "$log/config.mode")" = 600
expect "the default key alias" grep -qx 'repo_keyalias: brulion-fdroid' "$config"
expect "no archive (only the repository's versions)" grep -qx 'archive_older: 0' "$config"
expect "fdroid gets the key and its password" test -e "$log/key"
expect "the repository's icon is the app's (in repo/icons/ and as repo_icon's path)" test -e "$log/icon"
expect "the texts of every locale" bash -c "grep -qx en-US '$log/locales.txt' && grep -qx pl '$log/locales.txt'"

meta=$log/io.github.januszbit.brulion.yml
expect "the metadata start with packaging/fdroid-repo's" \
  bash -c "head -n \"\$(wc -l <'$root/packaging/fdroid-repo/io.github.januszbit.brulion.yml')\" '$meta' | cmp -s - '$root/packaging/fdroid-repo/io.github.januszbit.brulion.yml'"
codes=$(grep -oE 'versionCode: [0-9]+' "$meta" | cut -d' ' -f2 | tr '\n' ' ')
expect "a build entry per APK, oldest first, versionCode from the name ($codes)" test "$codes" = "9000 9001 10000 "
expect "a build entry's name and tag" bash -c "grep -qx '  - versionName: 0.10.0' '$meta' && grep -qx '    commit: v0.10.0' '$meta'"
expect "the newest is the current version" \
  bash -c "grep -qx 'CurrentVersion: 0.10.0' '$meta' && grep -qx 'CurrentVersionCode: 10000' '$meta'"
if python3 -c 'import yaml' 2>/dev/null; then
  expect "the metadata are valid YAML" python3 -c 'import sys, yaml; d = yaml.safe_load(open(sys.argv[1])); assert len(d["Builds"]) == 3' "$meta"
fi

page=$tmp/site/index.html
expect "the landing page" test -s "$page"
expect "no placeholder left" bash -c "! grep -qE '@[A-Z0-9_]+@' '$page'"
expect "the fingerprint is the certificate's SHA-256" grep -qF "<code class=\"value\">$fingerprint</code>" "$page"
expect "the link that adds the repository to F-Droid" \
  grep -qF "href=\"fdroidrepos://janusz-bit.github.io/brulion/repo?fingerprint=$fingerprint\"" "$page"
expect "the source links" grep -qF 'href="https://github.com/janusz-bit/brulion/releases/latest"' "$page"
privacy=$tmp/site/privacy.html
expect "the privacy policy's page, from docs/PRIVACY.md" bash -c "grep -qF '<title>Brulion — privacy policy</title>' '$privacy' &&
  grep -qF '<section lang=\"pl\">' '$privacy' && grep -qF '<h1 id=\"polityka-prywatnosci\">Polityka prywatności</h1>' '$privacy'"
expect "... with nothing of the template or Markdown left" bash -c "! grep -qE '@[A-Z0-9_]+@|\\*\\*|\\]\\(' '$privacy'"
expect "the landing page links it, the Polish section to its Polish part" bash -c "grep -qF '<a href=\"privacy.html\">Privacy policy</a>' '$page' &&
  grep -qF '<a href=\"privacy.html#polityka-prywatnosci\">Polityka prywatności</a>' '$page'"

# The downloads: the newest release's files (the Tauri v2 and WASM ones), linked directly.
expect "the page's release is read with its files" \
  grep -qF 'gh release view v0.10.0 --json tagName,publishedAt,isDraft,isPrerelease,assets --jq' "$log/gh.txt"
expect "the version and the publication date" \
  grep -qF 'Download Brulion 0.10.0 <time class="released" datetime="2026-11-07">7 November 2026</time>' "$page"
links=$(grep -oE 'https://github\.com/[^"]*/releases/download/[^"]*' "$page" | sort -u)
expect "eight files linked directly ($(wc -l <<<"$links"))" test "$(wc -l <<<"$links")" -eq 8
expect "every link is a file of v0.10.0" \
  test -z "$(grep -vE '^https://github\.com/janusz-bit/brulion/releases/download/v0\.10\.0/[^/]+$' <<<"$links")"
for name in brulion-0.10.0-arm64-v8a.apk brulion-0.10.0-armeabi-v7a.apk Brulion_0.10.0_amd64.AppImage \
  Brulion_0.10.0_aarch64.AppImage Brulion_0.10.0_x64-setup.exe brulion-0.10.0-windows-x86_64-tauri.zip \
  Brulion_0.10.0_aarch64.dmg brulion-web-wasm-0.10.0.zip; do
  expect "a link to $name" grep -qxF "https://github.com/janusz-bit/brulion/releases/download/v0.10.0/$name" <<<"$links"
done
expect "nothing of the Qt releases is linked (one HTML file, brulion-web-X.Y.Z.zip, Brulion-X.Y.Z-x86_64.AppImage)" \
  bash -c "! grep -qE 'brulion-web-0\\.10\\.0\\.(html|zip)|Brulion-0\\.10\\.0-|one HTML file|jednym pliku HTML' '$page'"
expect "each file's size in MiB, one decimal" bash -c "grep -qF 'data-size=\"20.2 MB\"' '$page' &&
  grep -qF '18.6 MB' '$page' && grep -qF 'data-size=\"93.5 MB\"' '$page' && grep -qF 'data-size=\"90.7 MB\"' '$page' &&
  grep -qF 'data-size=\"14.4 MB\"' '$page' && grep -qF '19.5 MB' '$page' &&
  grep -qF 'data-size=\"19.2 MB\"' '$page' && grep -qF '8.3 MB' '$page'"
expect "the release page" grep -qF 'href="https://github.com/janusz-bit/brulion/releases/tag/v0.10.0"' "$page"
expect "the NixOS command" grep -qF 'nix run github:janusz-bit/brulion/v0.10.0' "$page"
mapfile -t keys < <(grep -oE "offer\('[a-z0-9_-]+'" "$page" | cut -d"'" -f2 | sort -u)
expect "the download button offers five systems (${keys[*]})" \
  test "${keys[*]}" = "android linux-aarch64 linux-x86_64 macos windows"
for key in "${keys[@]}"; do
  expect "the button's system $key has a link" grep -qF "data-for=\"$key\"" "$page"
done
expect "macOS in the list: the Apple Silicon .dmg" bash -c "grep -qF '<b>macOS</b>' '$page' &&
  grep -qF 'data-for=\"macos\"' '$page' && grep -qF 'href=\"https://github.com/janusz-bit/brulion/releases/download/v0.10.0/Brulion_0.10.0_aarch64.dmg\">.dmg</a>' '$page'"
expect "the page names macOS among its systems (the header and the description)" \
  test "$(grep -c 'Android, Linux, Windows, macOS and the browser' "$page")" -eq 2
polish=$(sed -n '/<section lang="pl">/,/<\/section>/p' "$page")
expect "the Polish section links the same files" bash -c "
  for text in 'brulion-0.10.0-arm64-v8a.apk\">Android (APK)</a>' 'brulion-0.10.0-armeabi-v7a.apk\">Android 32-bit</a>' \
    'Brulion_0.10.0_amd64.AppImage\">Linux x86_64</a>' 'Brulion_0.10.0_aarch64.AppImage\">Linux aarch64</a>' \
    'Brulion_0.10.0_x64-setup.exe\">Windows (instalator)</a>' 'Brulion_0.10.0_aarch64.dmg\">macOS (Apple Silicon)</a>' \
    'brulion-web-wasm-0.10.0.zip\">'; do
    grep -qF -- \"\$text\" <<<\"\$1\" || { echo \"        | missing in the Polish section: \$text\"; exit 1; }
  done" _ "$polish"

# The browser version: the same release's Rust+WASM zip unpacked into app/, next to the page.
expect "downloads the browser version of the page's release" \
  grep -qE '^gh release download v0\.10\.0 --pattern brulion-web-wasm-0\.10\.0\.zip --dir ' "$log/gh.txt"
expect "unpacks it once" test "$(wc -l <"$log/unzip.txt")" -eq 1
app=$tmp/site/app
expect "its files in app/, as in the zip" bash -c "grep -qx 'index.html of brulion-web-wasm-0.10.0.zip' '$app/index.html' &&
  grep -qx '404.html of brulion-web-wasm-0.10.0.zip' '$app/404.html' &&
  grep -qx 'sw.js of brulion-web-wasm-0.10.0.zip' '$app/sw.js' &&
  grep -qx 'wasm/brulion_wasm.js of brulion-web-wasm-0.10.0.zip' '$app/wasm/brulion_wasm.js' &&
  grep -qx 'wasm/brulion_wasm_bg.wasm of brulion-web-wasm-0.10.0.zip' '$app/wasm/brulion_wasm_bg.wasm' &&
  grep -qx 'icons/icon-192.png of brulion-web-wasm-0.10.0.zip' '$app/icons/icon-192.png' && test -s '$app/.nojekyll'"
expect "the page's own button opens app/" grep -qE '<a class="button open" id="open" href="app/">Open in the browser' "$page"
expect "the Polish section's button opens app/" grep -qF '<a class="button" href="app/">Otwórz w przeglądarce</a>' "$page"
expect "the browser's row opens app/" grep -qF '<div><a href="app/">Open in the browser</a>' "$page"
expect "the repository's address printed" has "repository: https://janusz-bit.github.io/brulion/repo?fingerprint=$fingerprint"
expect "the signed index in the site" test -s "$tmp/site/repo/index-v1.jar"
expect "fdroid's status files are left out" test ! -e "$tmp/site/repo/status"
expect "the logo and .nojekyll" bash -c "test -s '$tmp/site/logo.svg' && test -e '$tmp/site/.nojekyll'"

# --- options ----------------------------------------------------------------------------------------
run GH_REPO=Someone/notes FDROID_KEY_ALIAS=inny STUB_ALIAS=inny -- -n 1
expect "-n 1, another GitHub repository and key alias (exit 0)" test "$status" -eq 0
expect "-n 1 asks for one release" grep -qF -- '--limit 1 ' "$log/gh.txt"
expect "the address of another owner, in lower case" grep -qx 'repo_url: https://someone.github.io/notes/repo' "$log/config.yml"
expect "the other alias" grep -qx 'repo_keyalias: inny' "$log/config.yml"
expect "the downloads from the other GitHub repository" \
  grep -qF 'href="https://github.com/Someone/notes/releases/download/v0.10.0/brulion-0.10.0-arm64-v8a.apk"' "$tmp/site/index.html"

mkdir -p "$tmp/apks"
echo apk >"$tmp/apks/brulion-1.2.3-arm64-v8a.apk"
run -- -a "$tmp/apks" -u https://example.org/brulion/
expect "-a and -u: APKs from a folder, another address (exit 0)" test "$status" -eq 0
expect "-a downloads no APK" bash -c "! grep -q -- '--pattern brulion-\*-arm64-v8a\.apk' '$log/gh.txt'"
expect "-a: the page offers the latest published release" grep -qF 'gh release view --json ' "$log/gh.txt"
expect "-a: app/ holds that release's browser version" \
  bash -c "grep -qF 'gh release download v0.10.0 --pattern brulion-web-wasm-0.10.0.zip ' '$log/gh.txt' &&
  grep -qx 'index.html of brulion-web-wasm-0.10.0.zip' '$tmp/site/app/index.html'"
expect "-u sets the repository's address" grep -qx 'repo_url: https://example.org/brulion/repo' "$log/config.yml"
expect "1.2.3 is versionCode 1002003" grep -qx 'CurrentVersionCode: 1002003' "$log/io.github.januszbit.brulion.yml"

# dist-android-tauri/ as scripts/tauri-android-build.sh leaves it: both ABIs of one version, with
# one versionCode. Only arm64-v8a goes into the repository.
echo apk >"$tmp/apks/brulion-1.2.3-armeabi-v7a.apk"
run -- -a "$tmp/apks"
expect "-a with both ABIs of a version (exit 0)" test "$status" -eq 0
expect "-a: the armeabi-v7a APK stays out of the repository" \
  bash -c "grep -qx 'brulion-1.2.3-arm64-v8a.apk' '$log/repo.txt' && ! grep -q armeabi '$log/repo.txt'"
expect "-a: it says which APK it left out" has 'brulion-1.2.3-armeabi-v7a.apk is left out'
rm "$tmp/apks/brulion-1.2.3-armeabi-v7a.apk"

run STUB_PUBLISHED=2026-01-31T23:59:59Z -- -a "$tmp/apks" -r v0.9.1
expect "-r: another release on the page (exit 0)" test "$status" -eq 0
expect "-r reads that release" grep -qF 'gh release view v0.9.1 --json ' "$log/gh.txt"
expect "-r: its version, files and date" bash -c "grep -qF 'Download Brulion 0.9.1 <time class=\"released\" datetime=\"2026-01-31\">31 January 2026</time>' '$tmp/site/index.html' &&
  grep -qF '/releases/download/v0.9.1/brulion-web-wasm-0.9.1.zip\"' '$tmp/site/index.html'"
expect "-r: its browser version in app/" grep -qx 'index.html of brulion-web-wasm-0.9.1.zip' "$tmp/site/app/index.html"

run FDROID_KEYSTORE= FDROID_KEYSTORE_BASE64="$(base64 -w0 "$tmp/key.p12")" -- -a "$tmp/apks"
expect "the key from FDROID_KEYSTORE_BASE64 (exit 0)" test "$status" -eq 0
expect "fdroid gets the decoded key" test -e "$log/key"

# --- refused -------------------------------------------------------------------------------------------
refused() { # <description> <text in the output> <env…> -- <arguments…>
  local what=$1 text=$2
  shift 2
  run "$@"
  if [[ $status -ne 0 ]] && has "$text" && [[ ! -e $tmp/site/index.html ]]; then pass "$what"; else fail "$what"; fi
}
refused "no password" 'FDROID_KEYSTORE_PASS is not set' FDROID_KEYSTORE_PASS= --
refused "no key" 'neither FDROID_KEYSTORE nor FDROID_KEYSTORE_BASE64' FDROID_KEYSTORE= --
refused "a key without the alias" 'cannot read the key' STUB_ALIAS=other --
refused "an http:// address" 'must be https://' -- -u http://example.org/
refused "an address without the final /" 'must be https://' -- -u https://example.org/brulion
refused "-n 0" '-n needs a positive number' -- -n 0
refused "a release without an APK" 'no APK in the release v0.9.1' STUB_NO_APK=v0.9.1 --
refused "no published release" 'no published release' STUB_TAGS=' ' --
for name in brulion-0.10.0-armeabi-v7a.apk Brulion_0.10.0_amd64.AppImage Brulion_0.10.0_aarch64.AppImage \
  Brulion_0.10.0_x64-setup.exe brulion-0.10.0-windows-x86_64-tauri.zip Brulion_0.10.0_aarch64.dmg \
  brulion-web-wasm-0.10.0.zip; do
  refused "a release without the linked $name" "the release v0.10.0 has no $name" STUB_MISSING="$name" --
done
refused "the page's release cannot be read" 'cannot read the release v0.10.0' STUB_NO_RELEASE=v0.10.0 --
refused "a pre-release's tag on the page" "the page offers a release vX.Y.Z, not 'v1.0.0-rc.1'" -- -r v1.0.0-rc.1
refused "a pre-release on the page" 'the release v1.1.0 is a draft or a pre-release' STUB_PRE=true -- -r v1.1.0
refused "a draft on the page" 'the release v0.10.0 is a draft or a pre-release' STUB_DRAFT=true --
refused "the browser version cannot be downloaded" 'cannot download brulion-web-wasm-0.10.0.zip of the release v0.10.0' \
  STUB_NO_WEB=v0.10.0 --
refused "a browser version that does not unpack" 'cannot unpack brulion-web-wasm-0.10.0.zip' STUB_WEB_BROKEN=1 --
refused "a zip without the WASM module" \
  'brulion-web-wasm-0.10.0.zip is not a Brulion browser build (no wasm/brulion_wasm_bg.wasm)' \
  STUB_WEB_FILES='index.html 404.html sw.js manifest.webmanifest wasm/brulion_wasm.js' --
refused "a zip of the removed Qt browser build" 'brulion-web-wasm-0.10.0.zip is not a Brulion browser build (no 404.html)' \
  STUB_WEB_FILES='index.html sw.js manifest.webmanifest brulion.js brulion.wasm qtloader.js' --
refused "a symbolic link in the browser version" \
  'brulion-web-wasm-0.10.0.zip holds something other than files and folders: icons/hostname' STUB_WEB_LINK=icons/hostname --
refused "two APKs with one versionCode in the signed index" 'two APKs share the versionCode 10000' \
  STUB_INDEX_CODES='9000 9001 10000 10000' --
refused "an APK whose versionCode is not its name's" \
  'the signed index lists the versionCodes 9000 9001 48000, the APK names say 9000 9001 10000' \
  STUB_INDEX_CODES='9000 9001 48000' --
refused "an APK that fdroid left out of the index" \
  'the signed index lists the versionCodes 9001 10000, the APK names say 9000 9001 10000' STUB_INDEX_CODES='9001 10000' --
echo apk >"$tmp/apks/brulion-debug.apk"
refused "an APK name without the version" 'unexpected APK name brulion-debug.apk' -- -a "$tmp/apks"
rm "$tmp/apks"/*
echo apk >"$tmp/apks/brulion-1.2.3-armeabi-v7a.apk"
refused "a folder with the armeabi-v7a APK only" 'no brulion-X.Y.Z-arm64-v8a.apk in' -- -a "$tmp/apks"
rm "$tmp/apks"/*
refused "an empty APK folder" 'no .apk in' -- -a "$tmp/apks"

# --- the real fdroid, keytool, apksigner and unzip --------------------------------------------------
# Only gh and curl are stand-ins here: gh serves the files of $real/assets/<tag>/, curl finds no
# published index.
real=$tmp/real
apksigner=$(PATH=$orig_path command -v apksigner || true)
if [[ -z $apksigner && -n ${ANDROID_HOME:-} ]]; then
  apksigner=$(find "$ANDROID_HOME/build-tools" -maxdepth 2 -name apksigner 2>/dev/null | sort -V | tail -n 1)
fi
missing=()
for tool in fdroid keytool unzip python3; do
  PATH=$orig_path command -v "$tool" >/dev/null || missing+=("$tool")
done
[[ -n $apksigner ]] || missing+=(apksigner)
echo
if ((${#missing[@]})); then
  if [[ -n ${BRULION_FDROID_REAL:-} ]]; then
    fail "the real fdroid update: BRULION_FDROID_REAL is set, but there is no ${missing[*]}"
  else
    echo "SKIP   : the real fdroid update (no ${missing[*]}; see the header for the NixOS command)"
  fi
else
  mkdir -p "$real/bin" "$real/web/wasm" "$real/web/assets" "$real/web/icons"
  {
    printf '#!%s\n' "$BASH"
    cat <<'EOF'
case "$1 $2" in
  "release list") printf '%s\n' $REAL_TAGS ;;
  "release download")
    tag=$3 pattern=$5 dir=${@: -1} found=0
    for f in "$REAL_ASSETS/$tag"/$pattern; do
      [[ -f $f ]] && cp -- "$f" "$dir/" && found=1
    done
    ((found)) ;;
  "release view")
    tag=$3
    [[ $tag == --* ]] && tag=${REAL_TAGS%% *}
    printf '%s 2026-12-13T21:52:20Z false false\n' "$tag"
    (cd "$REAL_ASSETS/$tag" && stat -c '%s %n' -- *) ;;
  *) exit 9 ;;
esac
EOF
  } >"$real/bin/gh"
  cp "$bin/curl" "$real/bin/curl"
  chmod +x "$real/bin/gh"
  real_path="$real/bin:$(dirname -- "$apksigner"):$orig_path"

  # The newest version is the one fastlane has the newest changelog of (so the index must carry its
  # "what's new" in both languages); 0.9.0 stands for an older release.
  code=$(find "$root/fastlane/metadata/android/en-US/changelogs" -name '*.txt' -printf '%f\n' | sed 's/\.txt$//' | sort -n | tail -n 1)
  version=$((code / 1000000)).$((code / 1000 % 1000)).$((code % 1000))
  export REAL_ASSETS=$real/assets REAL_TAGS="v$version v0.9.0" REAL_PASS=brulion-test-123
  mkdir -p "$REAL_ASSETS/v$version" "$REAL_ASSETS/v0.9.0"

  # The browser version: a real zip with the layout of scripts/wasm-web-pack.sh's.
  for f in index.html 404.html sw.js manifest.webmanifest wasm/brulion_wasm.js assets/index-BziIZ5Ob.js icons/icon-192.png; do
    echo "$f of Brulion $version" >"$real/web/$f"
  done
  printf '\0asm\1\0\0\0' >"$real/web/wasm/brulion_wasm_bg.wasm"
  : >"$real/web/.nojekyll"
  python3 -I - "$real/web" "$REAL_ASSETS/v$version/brulion-web-wasm-$version.zip" <<'PY'
import os
import sys
import zipfile

site, out = sys.argv[1:]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
    for folder, _, names in os.walk(site):
        for name in names:
            path = os.path.join(folder, name)
            archive.write(path, os.path.relpath(path, site))
PY

  # The keys (made here, thrown away with $tmp) and the APKs: both ABIs of each release, as in a
  # real one, with one versionCode.
  make_fixtures() {
    local v abi major minor patch PATH=$real_path
    keytool -genkeypair -keystore "$real/apk.p12" -storetype PKCS12 -alias apk -keyalg RSA -keysize 2048 \
      -validity 2 -dname 'CN=Brulion test APK' -storepass:env REAL_PASS >/dev/null 2>&1 || return 1
    keytool -genkeypair -keystore "$real/repo.p12" -storetype PKCS12 -alias brulion-fdroid -keyalg RSA \
      -keysize 2048 -validity 2 -dname 'CN=Brulion test repository' -storepass:env REAL_PASS >/dev/null 2>&1 || return 1
    for v in "$version" 0.9.0; do
      IFS=. read -r major minor patch <<<"$v"
      for abi in arm64-v8a armeabi-v7a; do
        python3 -I "$here/fdroid-fixture-apk.py" "$real/unsigned.apk" io.github.januszbit.brulion \
          $((major * 1000000 + minor * 1000 + patch)) "$v" "$abi" || return 1
        apksigner sign --ks "$real/apk.p12" --ks-key-alias apk --ks-pass env:REAL_PASS \
          --out "$REAL_ASSETS/v$v/brulion-$v-$abi.apk" "$real/unsigned.apk" || return 1
      done
    done
  }
  expect "real tools: the keys and the fixture APKs (both ABIs of two releases)" make_fixtures
  rm -f "$REAL_ASSETS"/*/*.idsig
  for name in "Brulion_${version}_amd64.AppImage" "Brulion_${version}_aarch64.AppImage" "Brulion_${version}_x64-setup.exe" \
    "brulion-$version-windows-x86_64-tauri.zip" "Brulion_${version}_aarch64.dmg"; do
    head -c 1500000 /dev/zero >"$REAL_ASSETS/v$version/$name"
  done

  site=$tmp/realsite
  status=0
  out=$(env -u GH_REPO -u FDROID_KEYSTORE_BASE64 -u FDROID_KEY_ALIAS PATH="$real_path" \
    FDROID_KEYSTORE="$real/repo.p12" FDROID_KEYSTORE_PASS="$REAL_PASS" \
    bash "$script" -o "$site" -u https://example.org/brulion/ 2>&1) || status=$?
  printf '%s\n' "$out" | sed 's/^/        | /'
  expect "real tools: builds the site (exit 0)" test "$status" -eq 0
  key_print=$(PATH=$real_path keytool -exportcert -keystore "$real/repo.p12" -storetype PKCS12 -alias brulion-fdroid \
    -storepass:env REAL_PASS | sha256sum | cut -d' ' -f1 | tr a-f A-F)
  expect "real tools: the repository's address and the key's fingerprint printed" \
    has "repository: https://example.org/brulion/repo?fingerprint=$key_print"
  expect "real tools: repo/index-v2.json lists both versions once, arm64-v8a, the newest with its changelog" \
    python3 -I - "$site/repo/index-v2.json" "$code" "$version" <<'PY'
import json
import sys

path, code, version = sys.argv[1], int(sys.argv[2]), sys.argv[3]
index = json.load(open(path, encoding="utf-8"))
package = index["packages"]["io.github.januszbit.brulion"]
versions = sorted(package["versions"].values(), key=lambda v: v["manifest"]["versionCode"])
assert [v["manifest"]["versionCode"] for v in versions] == [9000, code], versions
assert [v["file"]["name"] for v in versions] == ["/brulion-0.9.0-arm64-v8a.apk", f"/brulion-{version}-arm64-v8a.apk"]
for v in versions:
    assert v["manifest"]["nativecode"] == ["arm64-v8a"], v["manifest"]
newest = versions[-1]
assert newest["manifest"]["versionName"] == version
assert set(newest["whatsNew"]) >= {"en-US", "pl"}, newest.get("whatsNew")
metadata = package["metadata"]
assert metadata["name"]["en-US"] == "Brulion", metadata["name"]
assert metadata["summary"]["pl"] and metadata["description"]["en-US"] and metadata["icon"]["en-US"]["name"]
assert index["repo"]["address"] == "https://example.org/brulion/repo", index["repo"]["address"]
PY
  expect "real tools: repo/entry.jar is signed with the repository's key" bash -c "
    PATH='$real_path' unzip -l '$site/repo/entry.jar' | grep -q 'entry\\.json' &&
    test \"\$(PATH='$real_path' keytool -printcert -jarfile '$site/repo/entry.jar' | sed -n 's/^[[:space:]]*SHA256: //p' | head -n 1 | tr -d ':')\" = '$key_print'"
  expect "real tools: repo/index-v1.jar for the older clients" bash -c "PATH='$real_path' unzip -l '$site/repo/index-v1.jar' | grep -q 'index-v1\\.json'"
  expect "real tools: repo/index.png is a picture (the QR code)" \
    test "$(head -c 8 "$site/repo/index.png" | od -An -tx1 | tr -d ' \n')" = 89504e470d0a1a0a
  expect "real tools: the repository holds the arm64-v8a APKs only" \
    test "$(cd "$site/repo" && printf '%s\n' *.apk | sort -V | tr '\n' ' ')" = "brulion-0.9.0-arm64-v8a.apk brulion-$version-arm64-v8a.apk "
  expect "real tools: the APKs are the releases' own, byte for byte" \
    cmp -s "$site/repo/brulion-$version-arm64-v8a.apk" "$REAL_ASSETS/v$version/brulion-$version-arm64-v8a.apk"
  expect "real tools: the landing page, nothing left to fill in" \
    bash -c "test -s '$site/index.html' && ! grep -qE '@[A-Z0-9_]+@' '$site/index.html'"
  expect "real tools: the page shows the key's fingerprint and the release" bash -c "
    grep -qF '<code class=\"value\">$key_print</code>' '$site/index.html' &&
    grep -qF 'Download Brulion $version ' '$site/index.html' && grep -qF 'data-size=\"1.4 MB\"' '$site/index.html'"
  expect "real tools: privacy.html" grep -qF '<title>Brulion — privacy policy</title>' "$site/privacy.html"
  expect "real tools: app/ is the zip unpacked (the WASM module and its loader, the fallback page, the worker)" bash -c "
    cmp -s '$site/app/wasm/brulion_wasm_bg.wasm' '$real/web/wasm/brulion_wasm_bg.wasm' &&
    cmp -s '$site/app/wasm/brulion_wasm.js' '$real/web/wasm/brulion_wasm.js' &&
    cmp -s '$site/app/index.html' '$real/web/index.html' && cmp -s '$site/app/404.html' '$real/web/404.html' &&
    cmp -s '$site/app/sw.js' '$real/web/sw.js' && cmp -s '$site/app/icons/icon-192.png' '$real/web/icons/icon-192.png'"
  expect "real tools: nothing but files and folders in the site" test -z "$(find "$site" ! -type f ! -type d -print -quit)"
fi

echo
if ((failed)); then
  echo "Totals: $failed failed"
  exit 1
fi
echo "Totals: all passed"
