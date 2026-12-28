#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Builds Brulion's own F-Droid repository: the site GitHub Pages serves at
# https://<owner>.github.io/<repo>/ (docs/ANDROID.md, "Brulion's own F-Droid repository"):
#   OUT/index.html  the landing page (packaging/fdroid-repo/index.html): the files of the latest
#                   release to download (direct links, sizes, a button for the visitor's system:
#                   Android, Linux, Windows, macOS), the "Open in the browser" button, how to add
#                   the repository, its QR code and the fingerprint of its key
#   OUT/app/        the browser version of the same release (its brulion-web-wasm-X.Y.Z.zip
#                   unpacked, the Rust+WASM build of scripts/wasm-web-pack.sh, docs/WASM.md):
#                   Brulion opened right from the page, nothing to download
#   OUT/privacy.html  the privacy policy, docs/PRIVACY.md rendered (scripts/markdown-page.py into
#                   packaging/fdroid-repo/privacy.html): the address Google Play and the app link
#                   (docs/GOOGLE_PLAY.md "Privacy policy")
#   OUT/repo/       the repository (`fdroid update`): the APKs of the last releases, the signed
#                   index (index-v1.jar, index-v2.json + entry.jar), icon, screenshots and texts
#                   (fastlane/metadata/android, packaging/fdroid-repo/io.github.januszbit.brulion.yml)
# The APKs are the releases' own, signed with the release key: an app installed from a GitHub
# release updates from the repository and the other way round. The "added" dates of versions
# already in the published repository are kept (its index-v2.json is read first).
#
# Both APKs of a release: brulion-X.Y.Z-arm64-v8a.apk (64-bit phones) and
# brulion-X.Y.Z-armeabi-v7a.apk (older 32-bit ones). F-Droid wants a versionCode to name one APK,
# and each ABI's APK has its own: (major*1000000 + minor*1000 + patch) * 10 + the ABI's digit, 1 for
# armeabi-v7a and 2 for arm64-v8a (scripts/tauri-android-helpers.py), so a 64-bit phone, which runs
# both, is offered the arm64-v8a one. The releases up to 0.48.0 gave both APKs ONE versionCode
# (major*1000000 + minor*1000 + patch), and `fdroid update` would list both under it without a
# word: of such a release only the arm64-v8a APK goes in, its 32-bit one is only linked from the
# page. Which it is, is read from each APK's manifest, not guessed from its name; the name has to
# agree. After `fdroid update` the signed index is checked: one version per APK, with the
# versionCode read here.
#
# Usage: scripts/fdroid-repo.sh [-o OUT] [-n N] [-a APK_DIR] [-u URL] [-r TAG]
#   -o OUT      output directory, replaced [dist-fdroid]; only a missing or empty folder or a site
#               made here before (repo/index-v2.json), never /, $HOME, the current folder or the
#               repository
#   -n N        the APKs of the last N published releases (no drafts, no pre-releases) [3]
#   -a APK_DIR  the APKs from this directory instead of the releases (local runs, e.g.
#               dist-android-tauri): its brulion-X.Y.Z-<abi>.apk files
#   -u URL      the site's address, ending in / [https://<owner>.github.io/<repo>/ of GH_REPO]
#   -r TAG      the published release vX.Y.Z whose files the page offers and whose browser
#               version app/ holds [the newest of the N releases; with -a the latest published
#               release]
# Env: the repository's signing key (scripts/fdroid-new-keystore.sh): FDROID_KEYSTORE (a file) or
#      FDROID_KEYSTORE_BASE64, FDROID_KEYSTORE_PASS, FDROID_KEY_ALIAS [brulion-fdroid];
#      GH_REPO [janusz-bit/brulion]; GH_TOKEN for gh (downloads).
# Needs fdroidserver (`fdroid`, 2.4), keytool (JDK 17+), apksigner (on PATH or in the Android SDK's
# build-tools of $ANDROID_HOME), curl, unzip, gh (also with -a: the page's release and its browser
# version) and python3 (the APKs' versionCodes — scripts/tauri-android-helpers.py —, the index
# check and the privacy policy's page, its standard library only).
# On NixOS:
#   nix shell nixpkgs#fdroidserver nixpkgs#jdk21_headless nixpkgs#apksigner nixpkgs#gh nixpkgs#unzip \
#     -c scripts/fdroid-repo.sh
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
APP_ID=io.github.januszbit.brulion
HELPERS=$ROOT/scripts/tauri-android-helpers.py

die() {
  printf 'fdroid-repo: error: %s\n' "$*" >&2
  exit 1
}
log() { printf '\033[1m[fdroid-repo]\033[0m %s\n' "$*" >&2; }

out=dist-fdroid releases=3 apk_dir='' url='' page_tag=''
while getopts 'o:n:a:u:r:h' opt; do
  case $opt in
    o) out=$OPTARG ;;
    n) releases=$OPTARG ;;
    a) apk_dir=$OPTARG ;;
    u) url=$OPTARG ;;
    r) page_tag=$OPTARG ;;
    h)
      awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) exit 2 ;;
  esac
done
shift $((OPTIND - 1))
(($# == 0)) || die "unexpected argument: $1"
[[ $releases =~ ^[1-9][0-9]*$ ]] || die "-n needs a positive number"

# OUT is deleted and made again: refuse every folder whose loss could hurt. The path is resolved
# first (symbolic links, "..", ".", a trailing /), then refused: /, $HOME, the folder this runs in,
# the repository, any folder holding one of them, something that is not a folder, and a folder
# that is neither empty nor a site this script made before (its repo/index-v2.json; .nojekyll
# alone is not enough, any GitHub Pages site has one).
[[ -n $out ]] || die "-o needs a folder"
out_real=$(realpath -m -- "$out") || die "cannot resolve the output directory $out"
refuse_out() { die "refusing the output directory $out ($out_real): $*"; }
[[ $out_real != / ]] || refuse_out "it is /"
holds() { [[ -n $2 && ($2 == "$1" || $2 == "$1"/*) ]]; } # <folder> <path>: path is folder or in it
holds "$out_real" "$(realpath -m -- "${HOME:-/}")" && refuse_out "it is \$HOME or holds it"
holds "$out_real" "$(pwd -P)" && refuse_out "it is the current folder or holds it"
holds "$out_real" "$(realpath -m -- "$ROOT")" && refuse_out "it is the repository or holds it"
if [[ -e $out_real ]]; then
  [[ -d $out_real ]] || refuse_out "it is not a folder"
  if [[ -n $(ls -A -- "$out_real") && ! -f $out_real/repo/index-v2.json ]]; then
    refuse_out "it is not empty and holds no F-Droid site made before (repo/index-v2.json)"
  fi
fi

GH_REPO=${GH_REPO:-janusz-bit/brulion}
export GH_REPO
if [[ -z $url ]]; then
  owner=${GH_REPO%%/*}
  url="https://${owner,,}.github.io/${GH_REPO#*/}/"
fi
[[ $url =~ ^https://[^/]+/(.*/)?$ ]] || die "the site's address must be https://… and end in /: $url"
repo_url=${url}repo
alias=${FDROID_KEY_ALIAS:-brulion-fdroid}

for tool in fdroid keytool curl gh unzip python3; do
  command -v "$tool" >/dev/null || die "$tool not found (see --help)"
done
[[ -n ${FDROID_KEYSTORE_PASS:-} ]] || die "FDROID_KEYSTORE_PASS is not set (scripts/fdroid-new-keystore.sh)"

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/repo/icons" "$work/metadata"

# The signing key: a file of its own in the working directory, readable by us only.
(
  umask 077
  if [[ -n ${FDROID_KEYSTORE:-} ]]; then
    cp -- "$FDROID_KEYSTORE" "$work/keystore.p12"
  elif [[ -n ${FDROID_KEYSTORE_BASE64:-} ]]; then
    base64 -d <<<"$FDROID_KEYSTORE_BASE64" >"$work/keystore.p12"
  else
    die "neither FDROID_KEYSTORE nor FDROID_KEYSTORE_BASE64 is set (scripts/fdroid-new-keystore.sh)"
  fi
)
fingerprint=$(keytool -exportcert -keystore "$work/keystore.p12" -storetype PKCS12 -alias "$alias" \
  -storepass:env FDROID_KEYSTORE_PASS | sha256sum | cut -d' ' -f1 | tr a-f A-F) ||
  die "cannot read the key $alias from the keystore (wrong password or alias?)"
[[ $fingerprint =~ ^[0-9A-F]{64}$ ]] || die "no certificate for $alias in the keystore"

# fdroid reads the passwords from the environment ({env: …}); config.yml must not be readable by
# others.
(
  umask 077
  cat >"$work/config.yml" <<EOF
repo_url: $repo_url
repo_name: Brulion
repo_description: >-
  Official releases of Brulion (offline Markdown notes) from its author, the same as on GitHub.
  Oficjalne wydania Brulionu (notatki w Markdown offline) prosto od autora, te same co na GitHubie.
repo_icon: icon.png
archive_older: 0
keystore: $work/keystore.p12
keystorepass: {env: FDROID_KEYSTORE_PASS}
keypass: {env: FDROID_KEYSTORE_PASS}
repo_keyalias: $alias
EOF
)

# The APKs: both ABIs of each release (see the header).
if [[ -n $apk_dir ]]; then
  shopt -s nullglob
  found=("$apk_dir"/*.apk)
  shopt -u nullglob
  ((${#found[@]})) || die "no .apk in $apk_dir"
  cp -- "${found[@]}" "$work/repo/"
else
  mapfile -t tags < <(gh release list --exclude-drafts --exclude-pre-releases --limit "$releases" \
    --json tagName --jq '.[].tagName' | sed '/^[[:space:]]*$/d')
  ((${#tags[@]})) || die "no published release in $GH_REPO"
  for tag in "${tags[@]}"; do
    log "APKs of $tag"
    # Exact per-tag names exclude side-by-side brulion-native-<ver>-android-arm64-v8a.apk assets.
    gh release download "$tag" \
      --pattern "brulion-${tag#v}-arm64-v8a.apk" \
      --pattern "brulion-${tag#v}-armeabi-v7a.apk" \
      --dir "$work/repo" || die "no APK in the release $tag"
    [[ -s $work/repo/brulion-${tag#v}-arm64-v8a.apk ]] || die "the release $tag has no brulion-${tag#v}-arm64-v8a.apk"
  done
fi

# Each APK's versionCode, from its manifest: its ABI's own, or the one all ABIs of its version share
# (a release up to 0.48.0); the helper refuses an APK that says anything else, or has another name.
# Per APK: "<versionCode> <version> <abi> <the version's universal code> <its shared code>".
apks=("$work/repo"/*.apk)
apk_codes=$(python3 -I "$HELPERS" apk-codes "${apks[@]}") || die "cannot tell the versionCodes of the APKs"
mapfile -t apk_codes <<<"$apk_codes"
((${#apk_codes[@]} == ${#apks[@]})) || die "the versionCodes of ${#apks[@]} APKs: ${#apk_codes[@]} lines"
# One APK per versionCode. Where the APKs of a version share one, its arm64-v8a APK stays.
declare -A apk_with_code=() dropped=()
for i in "${!apks[@]}"; do
  read -r code version abi _ <<<"${apk_codes[$i]}"
  name=${apks[$i]##*/}
  other=${apk_with_code[$code]:-}
  if [[ -z $other ]]; then
    apk_with_code[$code]=$name
    continue
  fi
  if [[ $abi == arm64-v8a && $other == "brulion-$version-"* ]]; then
    drop=$other
    apk_with_code[$code]=$name
  elif [[ $other == "brulion-$version-arm64-v8a.apk" ]]; then
    drop=$name
  else
    die "$other and $name share the versionCode $code"
  fi
  log "$drop is left out: it shares the versionCode $code with brulion-$version-arm64-v8a.apk (a release from before each ABI had its own)"
  dropped[$drop]=1
  rm -- "$work/repo/$drop"
done
# The build entries: "<versionCode> <version> <universal code> <shared code>", lowest code first.
builds=$(for i in "${!apks[@]}"; do
  [[ -n ${dropped[${apks[$i]##*/}]:-} ]] && continue
  read -r code version _ universal shared <<<"${apk_codes[$i]}"
  echo "$code $version $universal $shared"
done | sort -n)

# The release the page offers for download (-r; else the newest of the repository's releases, with
# -a the latest published one). The page links its files directly (…/releases/download/<tag>/<file>),
# so every one of them has to be in the release; their sizes go next to the links.
[[ -n $page_tag || -n $apk_dir ]] || page_tag=${tags[0]}
release_info=$(gh release view ${page_tag:+"$page_tag"} --json tagName,publishedAt,isDraft,isPrerelease,assets \
  --jq '"\(.tagName) \(.publishedAt) \(.isDraft) \(.isPrerelease)", (.assets[] | "\(.size) \(.name)")') ||
  die "cannot read the release ${page_tag:-latest} (gh release view)"
mapfile -t release <<<"$release_info"
read -r tag published draft prerelease <<<"${release[0]}"
[[ $tag =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]] || die "the page offers a release vX.Y.Z, not '$tag'"
version=${BASH_REMATCH[1]}
[[ $draft == false && $prerelease == false ]] || die "the release $tag is a draft or a pre-release"
[[ $published =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T ]] || die "the release $tag has no publication date"
published=${published%%T*}
published_text=$(LC_ALL=C date -u -d "$published" '+%-d %B %Y') || die "bad date $published"
declare -A asset_size=()
for line in "${release[@]:1}"; do
  [[ $line =~ ^([0-9]+)\ ([^ ]+)$ ]] && asset_size[${BASH_REMATCH[2]}]=${BASH_REMATCH[1]}
done
download_url="https://github.com/$GH_REPO/releases/download/$tag"
page_subst=(
  -e "s|@VERSION@|$version|g" -e "s|@TAG@|$tag|g" -e "s|@REPO@|$GH_REPO|g" -e "s|@DOWNLOAD_URL@|$download_url|g"
  -e "s|@RELEASE_URL@|https://github.com/$GH_REPO/releases/tag/$tag|g"
  -e "s|@PUBLISHED@|$published|g" -e "s|@PUBLISHED_TEXT@|$published_text|g"
)
# @SIZE_<KEY>@ placeholders and the files they stand for (the page's links name the same files):
# the Tauri v2 packages and the Rust+WASM site as .github/workflows/tauri-release.yml attaches
# them (docs/RELEASE_TAURI.md).
web_zip=brulion-web-wasm-$version.zip
for entry in "APK brulion-$version-arm64-v8a.apk" "APK_ARMV7 brulion-$version-armeabi-v7a.apk" \
  "APPIMAGE_X86_64 Brulion_${version}_amd64.AppImage" "APPIMAGE_AARCH64 Brulion_${version}_aarch64.AppImage" \
  "WINDOWS_SETUP Brulion_${version}_x64-setup.exe" "WINDOWS_ZIP brulion-$version-windows-x86_64-tauri.zip" \
  "MACOS_DMG Brulion_${version}_aarch64.dmg" "WEB_ZIP $web_zip"; do
  file=${entry#* }
  [[ -n ${asset_size[$file]:-} ]] || die "the release $tag has no $file"
  size=$(LC_ALL=C awk -v b="${asset_size[$file]}" 'BEGIN { printf "%.1f MB", b / 1048576 }')
  page_subst+=(-e "s|@SIZE_${entry%% *}@|$size|g")
done
log "the page offers $tag ($published)"

# The browser version of the same release, served next to the page in app/ (its "Open in the
# browser" button): the release's brulion-web-wasm-X.Y.Z.zip has the site's files at the top level
# (scripts/wasm-web-pack.sh zips its site/), built with relative addresses only (BRULION_BASE=./),
# so it works under app/ as it is (docs/WASM.md). Only files and folders are taken: the Pages
# artifact's upload follows symbolic links.
mkdir -p "$work/web" "$work/app"
gh release download "$tag" --pattern "$web_zip" --dir "$work/web" && [[ -s $work/web/$web_zip ]] ||
  die "cannot download $web_zip of the release $tag"
unzip -q -o "$work/web/$web_zip" -d "$work/app" || die "cannot unpack $web_zip"
for f in index.html 404.html sw.js manifest.webmanifest wasm/brulion_wasm.js wasm/brulion_wasm_bg.wasm; do
  [[ -f $work/app/$f ]] || die "$web_zip is not a Brulion browser build (no $f)"
done
odd=$(find "$work/app" ! -type f ! -type d -print -quit)
[[ -z $odd ]] || die "$web_zip holds something other than files and folders: ${odd#"$work/app/"}"
log "the browser version of $tag in app/ ($(du -sh -- "$work/app" | cut -f1))"

# Texts, icon and screenshots: fdroid reads the fastlane layout from metadata/<app id>/<locale>/.
# A version gets its changelog (changelogs/<versionCode>.txt) only through a build entry of its
# own, so every APK gets one, with the versionCode read from it above. The current one is the
# highest: the newest release's arm64-v8a APK, so no APK of that release is above it (a client
# takes what is above the current versionCode for a beta).
{
  cat "$ROOT/packaging/fdroid-repo/$APP_ID.yml"
  echo
  echo "Builds:"
  while read -r code name _; do
    printf '  - versionName: %s\n    versionCode: %s\n    commit: v%s\n\n' "$name" "$code" "$name"
  done <<<"$builds"
  read -r code name _ <<<"$(tail -n 1 <<<"$builds")"
  printf 'CurrentVersion: %s\nCurrentVersionCode: %s\n' "$name" "$code"
} >"$work/metadata/$APP_ID.yml"
cp -r -- "$ROOT/fastlane/metadata/android" "$work/metadata/$APP_ID"
# fastlane has one changelog per version and locale, named by the versionCode of the version's
# universal package (ABI digit 0; scripts/release.sh) or, up to 0.48.0, by the one code all its
# APKs had. Each APK gets that text under its own versionCode (here, in the copy fdroid reads).
while read -r code _ universal shared; do
  for dir in "$work/metadata/$APP_ID"/*/changelogs; do
    [[ -d $dir && ! -e $dir/$code.txt ]] || continue
    for source in "$dir/$universal.txt" "$dir/$shared.txt"; do
      [[ -f $source ]] || continue
      cp -- "$source" "$dir/$code.txt"
      break
    done
  done
done <<<"$builds"
# The repository's icon: fdroidserver 2.4.5 (PyPI) reads `repo_icon` as a path from the working
# directory and copies it into repo/icons/ (a missing one becomes a QR code placeholder); newer
# ones look in repo/icons/ first. Both find it this way.
cp -- "$ROOT/fastlane/metadata/android/en-US/images/icon.png" "$work/icon.png"
cp -- "$work/icon.png" "$work/repo/icons/icon.png"

# The published index keeps the "added" dates of the versions already there (none yet: a new
# repository, every version added now).
if curl -fsSL --retry 3 -o "$work/repo/index-v2.json" "$repo_url/index-v2.json"; then
  log "the published index read ($repo_url/index-v2.json)"
else
  rm -f -- "$work/repo/index-v2.json"
  log "no published index at $repo_url (a new repository)"
fi

log "fdroid update ($(fdroid --version 2>/dev/null | head -n 1))"
(cd "$work" && fdroid update --pretty)
for f in index-v1.jar index-v2.json entry.jar index.png; do
  [[ -s $work/repo/$f ]] || die "fdroid update wrote no repo/$f"
done
# The signed index against the APKs: `fdroid update` reads the versionCode from each APK and lists
# two APKs with one versionCode without complaint, and it leaves out an APK it cannot read or
# verify. Neither may reach the site: every APK is one version, with the versionCode its build
# entry (and so its changelog) has.
mapfile -t build_codes < <(cut -d' ' -f1 <<<"$builds")
index_problem=$(python3 -I -c '
import json, sys
path, app, *names = sys.argv[1:]
with open(path, encoding="utf-8") as index:
    versions = json.load(index).get("packages", {}).get(app, {}).get("versions", {})
codes = sorted(int(v["manifest"]["versionCode"]) for v in versions.values())
shared = sorted({c for c in codes if codes.count(c) > 1})
show = lambda numbers: " ".join(map(str, numbers))
if shared:
    print(f"two APKs share the versionCode {shared[0]}")
elif codes != sorted(map(int, names)):
    print(f"the signed index lists the versionCodes {show(codes)}, the APKs say {show(sorted(map(int, names)))}")
' "$work/repo/index-v2.json" "$APP_ID" "${build_codes[@]}") || die "cannot read repo/index-v2.json"
[[ -z $index_problem ]] || die "$index_problem"

# The site.
out=$out_real
rm -rf -- "$out"
mkdir -p -- "$out"
cp -r -- "$work/repo" "$out/repo"
rm -rf -- "$out/repo/status"
cp -r -- "$work/app" "$out/app"
cp -- "$ROOT/assets/logo.svg" "$out/logo.svg"
touch "$out/.nojekyll"
versions=$(cd "$out/repo" && for f in *.apk; do printf '%s ' "$f"; done)
sed -e "s|@REPO_URL@|$repo_url|g" -e "s|@FINGERPRINT@|$fingerprint|g" \
  -e "s|@ADD_URL@|fdroidrepos://${repo_url#https://}?fingerprint=$fingerprint|g" \
  -e "s|@SOURCE_URL@|https://github.com/$GH_REPO|g" "${page_subst[@]}" \
  "$ROOT/packaging/fdroid-repo/index.html" >"$out/index.html"
grep -q '@[A-Z0-9_]*@' "$out/index.html" && die "unreplaced placeholder in index.html"
# The privacy policy: the same text as docs/PRIVACY.md at every rebuild of the site.
python3 -I "$ROOT/scripts/markdown-page.py" "$ROOT/packaging/fdroid-repo/privacy.html" \
  "$ROOT/docs/PRIVACY.md" >"$out/privacy.html" || die "cannot render docs/PRIVACY.md into privacy.html"

log "done: $out ($(du -sh -- "$out" | cut -f1); $versions)"
echo "repository: $repo_url?fingerprint=$fingerprint"
