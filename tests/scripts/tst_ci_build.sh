#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests scripts/ci-build.sh (pack and fetch) and `scripts/app-control.sh up --pr N` against stand-ins
# for `gh`, the app, brulion-cli, Xvfb and dbus-run-session — nothing is downloaded or compiled: the
# tarball CI would upload is packed here, a stub `gh` "downloads" it, and every refusal of `fetch`
# (a changed download, a build for another CPU, no run, an expired or still unbuilt artifact, a
# logged-out `gh`, an unsafe tarball) has its own exit code. Also checks that the Nix wrapper and the
# release package share one list of runtime libraries (nix/packages/desktop-runtime-inputs.nix).
#
# Usage: tests/scripts/tst_ci_build.sh [repository root]
set -euo pipefail

root=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../..}")
ci=$root/scripts/ci-build.sh
control=$root/scripts/app-control.sh
[[ -f $ci ]] || { echo "no $ci" >&2; exit 2; }
case $(uname -m) in
  x86_64 | aarch64 | arm64) ;;
  *) echo "tst_ci_build: builds exist for x86_64 and aarch64 only (this is $(uname -m)): skipped"; exit 0 ;;
esac
[[ $(uname -s) == Linux ]] || { echo "tst_ci_build: Linux only: skipped"; exit 0; }
arch=$(uname -m)
[[ $arch == arm64 ]] && arch=aarch64

# Short: the app's control socket has to fit in about a hundred bytes.
tmp=$(mktemp -d /tmp/brl-cib-XXXXXX)
trap 'rm -rf -- "$tmp"' EXIT

failed=0
pass() { printf 'PASS   : %s\n' "$1"; }
fail() {
  printf 'FAIL!  : %s\n' "$1"
  failed=$((failed + 1))
}
expect() {
  local what=$1
  shift
  if "$@"; then pass "$what"; else fail "$what"; fi
}

status=0
out=""
# Runs a command, keeping its exit status and everything it printed.
run() {
  status=0
  out=$("$@" 2>&1) || status=$?
}
contains() { [[ $out == *"$1"* ]]; }
status_is() { [[ $status -eq $1 ]]; }

# ---- stand-ins ---------------------------------------------------------------------------------

bin=$tmp/bin
mkdir -p "$bin" "$tmp/gh"
stub() {
  printf '#!/usr/bin/env bash\n%s\n' "$2" > "$bin/$1"
  chmod +x "$bin/$1"
}
stub brulion 'exec sleep 300'
# `brulion-cli app state` as the real one answers it (what `up` waits for); `app quit` and the rest are fine.
stub brulion-cli-rs '[[ $1 == app && $2 == state ]] && { echo "{\"result\": {\"window\": {\"width\": 1200}, \"language\": \"pl\"}}"; exit 0; }
exit 0'
stub Xvfb 'echo 97 >&3
exec sleep 300'
stub dbus-run-session '[[ $1 == -- ]] && shift
exec "$@"'
# A `gh` that knows one pull request, one run and one artifact, and counts its downloads. What it
# answers is set by files in $GH_STUB: auth (exit status), head, runs (lines of `<id> <status> <sha>`),
# artifact (false, true or empty), tarball (what a download copies), downloads (the count).
cat > "$bin/gh" << 'EOF'
#!/usr/bin/env bash
dir=$GH_STUB
case "$1 $2" in
  "auth status") exit "$(cat "$dir/auth" 2> /dev/null || echo 0)" ;;
  "pr view") cat "$dir/head" ;;
  "run list")
    # --commit SHA / --branch B: the same runs; `--limit 20` and the rest are ignored.
    cat "$dir/runs" 2> /dev/null || true ;;
  "run view") echo "completed $(cat "$dir/head")" ;;
  "run download")
    n=$(cat "$dir/downloads" 2> /dev/null || echo 0)
    echo $((n + 1)) > "$dir/downloads"
    # gh run download <id> -n <name> -D <dir>
    target=
    while [[ $# -gt 0 ]]; do [[ $1 == -D ]] && target=$2; shift; done
    cp "$(cat "$dir/tarball")" "$target/"
    ;;
  "api repos/{owner}/{repo}/actions/runs/"*) ;;
  *) ;;
esac
if [[ $1 == api ]]; then
  cat "$dir/artifact" 2> /dev/null || true
fi
EOF
chmod +x "$bin/gh"

export PATH=$bin:$PATH
export GH_STUB=$tmp/gh
export XDG_CACHE_HOME=$tmp/cache
export XDG_RUNTIME_DIR=$tmp/run
mkdir -p "$XDG_RUNTIME_DIR"

head=0123456789abcdef0123456789abcdef01234567
merge=89abcdef0123456789abcdef0123456789abcdef
mkdir -p "$tmp/dictionaries"
echo 'SET UTF-8' > "$tmp/dictionaries/pl_PL.aff"
echo '1' > "$tmp/dictionaries/pl_PL.dic"

# ---- pack --------------------------------------------------------------------------------------

export CI_HEAD_SHA=$head GITHUB_SHA=$merge CI_PR_NUMBER=7 GITHUB_RUN_ID=99 GITHUB_RUN_ATTEMPT=2 ImageOS=ubuntu24
run "$ci" pack --app "$bin/brulion" --cli "$bin/brulion-cli-rs" --dictionaries "$tmp/dictionaries" --out "$tmp/packed"
expect "pack succeeds and names the tarball" status_is 0
tarball=$tmp/packed/brulion-desktop-linux-$arch.tar.gz
expect "pack writes brulion-desktop-linux-<arch>.tar.gz" test -s "$tarball"
members=$(tar -tzf "$tarball" | LC_ALL=C sort | tr '\n' ' ')
expect "the tarball holds bin/brulion, bin/brulion-cli-rs, bin/dictionaries, build.json and SHA256SUMS" \
  [ "$members" = "SHA256SUMS bin/ bin/brulion bin/brulion-cli-rs bin/dictionaries/ bin/dictionaries/pl_PL.aff bin/dictionaries/pl_PL.dic build.json " ]
mkdir "$tmp/unpacked"
tar -xzf "$tarball" -C "$tmp/unpacked"
expect "the executables keep their exec bits (an artifact's zip would lose them)" test -x "$tmp/unpacked/bin/brulion" -a -x "$tmp/unpacked/bin/brulion-cli-rs"
expect "SHA256SUMS verifies every file" bash -c "cd '$tmp/unpacked' && sha256sum --check --quiet SHA256SUMS"
field() { python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$tmp/unpacked/build.json" "$1"; }
expect "build.json records the pull request's head and the merge commit CI built, which differ" \
  [ "$(field head)" = "$head" -a "$(field merge)" = "$merge" -a "$head" != "$merge" ]
expect "build.json records the pull request, the run and its attempt" [ "$(field pr)" = 7 -a "$(field ciRun)" = 99 -a "$(field runAttempt)" = 2 ]
expect "build.json records the CPU and the profile" [ "$(field arch)" = "$arch" -a "$(field profile)" = debug ]

env -u CI_HEAD_SHA -u CI_PR_NUMBER "$ci" pack --app "$bin/brulion" --cli "$bin/brulion-cli-rs" --dictionaries "$tmp/dictionaries" --out "$tmp/packed-push" > /dev/null 2>&1
mkdir "$tmp/unpacked-push"
tar -xzf "$tmp/packed-push/brulion-desktop-linux-$arch.tar.gz" -C "$tmp/unpacked-push"
expect "without a pull request the head is the commit CI built and pr is null" \
  [ "$(python3 -I -c 'import json, sys; b = json.load(open(sys.argv[1])); print(b["head"] == b["merge"], b["pr"])' "$tmp/unpacked-push/build.json")" = "True None" ]

run "$ci" pack --app "$tmp/nope" --cli "$bin/brulion-cli-rs" --dictionaries "$tmp/dictionaries" --out "$tmp/x"
expect "pack without the app is refused" status_is 2
run "$ci" pack --app "$bin/brulion" --cli "$bin/brulion-cli-rs" --dictionaries "$tmp/dictionaries"
expect "pack needs --out" status_is 2

# ---- fetch -------------------------------------------------------------------------------------

gh_state() { # head runs artifact
  echo "$1" > "$GH_STUB/head"
  printf '%s' "$2" > "$GH_STUB/runs"
  printf '%s' "$3" > "$GH_STUB/artifact"
  echo "$tarball" > "$GH_STUB/tarball"
  echo 0 > "$GH_STUB/auth"
  rm -f "$GH_STUB/downloads"
}
downloads() { cat "$GH_STUB/downloads" 2> /dev/null || echo 0; }

gh_state "$head" "555 completed $head
" "false
"
run "$ci" fetch --pr 942 --wrap no
expect "fetch --pr resolves the head, finds its run, downloads and verifies" status_is 0
folder=$(printf '%s\n' "$out" | tail -n 1)
expect "fetch prints the folder that holds bin/brulion and bin/brulion-cli-rs" test -x "$folder/bin/brulion" -a -x "$folder/bin/brulion-cli-rs"
expect "the folder is the cache's, named by commit and CPU" [ "$folder" = "$XDG_CACHE_HOME/brulion-ci-builds/${head:0:12}-$arch" ]
expect "one download so far" [ "$(downloads)" = 1 ]
run "$ci" fetch --pr 942 --wrap no
expect "a second fetch of the same build is served from the cache" [ "$status" = 0 ]
expect "…without downloading again" [ "$(downloads)" = 1 ]
expect "…and says so" contains "in the cache"

rm -rf "$XDG_CACHE_HOME"
run "$ci" fetch --run 555 --wrap no
expect "fetch --run takes the run's own commit" status_is 0
rm -rf "$XDG_CACHE_HOME"
run "$ci" fetch --commit "$head" --wrap no
expect "fetch --commit finds the run of that commit" status_is 0
rm -rf "$XDG_CACHE_HOME"
gh_state "$head" "556 completed $head
555 completed $head
" "false
"
run "$ci" fetch --branch feat/x --wrap no
expect "fetch --branch takes the newest run whose artifact is still there" status_is 0
run "$ci" fetch --local "$tarball" --wrap no
expect "fetch --local unpacks a tarball you already have, with no gh" status_is 0
rm -rf "$XDG_CACHE_HOME"

# Refusals: each has its exit code and says why.
tamper() { # <new tarball> <name> <member> <text>: the tarball with one file changed behind SHA256SUMS' back
  rm -rf "$tmp/tamper"
  mkdir "$tmp/tamper"
  tar -xzf "$tarball" -C "$tmp/tamper"
  printf '%s' "$3" > "$tmp/tamper/$2"
  tar -C "$tmp/tamper" -czf "$1" bin build.json SHA256SUMS
}
tamper "$tmp/changed.tar.gz" bin/brulion $'#!/bin/sh\necho evil\n'
gh_state "$head" "555 completed $head
" "false
"
echo "$tmp/changed.tar.gz" > "$GH_STUB/tarball"
run "$ci" fetch --pr 942 --wrap no
expect "a download that fails its checksums is refused (exit 1)" status_is 1
expect "…saying checksum" contains "checksum mismatch"
expect "…and nothing of it is kept" test ! -e "$XDG_CACHE_HOME/brulion-ci-builds/${head:0:12}-$arch"

# A build for another CPU: SHA256SUMS made consistent for it, so only the CPU check can refuse.
rm -rf "$tmp/foreign"
mkdir "$tmp/foreign"
tar -xzf "$tarball" -C "$tmp/foreign"
sed -i "s/\"arch\": \"$arch\"/\"arch\": \"riscv64\"/" "$tmp/foreign/build.json"
(cd "$tmp/foreign" && find bin build.json -type f -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
tar -C "$tmp/foreign" -czf "$tmp/foreign.tar.gz" bin build.json SHA256SUMS
echo "$tmp/foreign.tar.gz" > "$GH_STUB/tarball"
run "$ci" fetch --pr 942 --wrap no
expect "a build for another CPU is refused before it runs (exit 1)" status_is 1
expect "…naming both" contains "the build is for riscv64, this machine is $arch"
other=x86_64
[[ $arch == x86_64 ]] && other=aarch64
run "$ci" fetch --pr 942 --arch "$other" --wrap no
expect "--arch of another CPU is refused (exit 2)" status_is 2
expect "…saying it cannot run here" contains "cannot run here"

python3 -I - "$tmp/unsafe.tar.gz" << 'PY'
import io, sys, tarfile

with tarfile.open(sys.argv[1], "w:gz") as tar:
    for name in ("build.json", "../evil.txt"):
        data = b"x"
        info = tarfile.TarInfo(name)
        info.size = len(data)
        tar.addfile(info, io.BytesIO(data))
PY
echo "$tmp/unsafe.tar.gz" > "$GH_STUB/tarball"
run "$ci" fetch --pr 942 --wrap no
expect "a tarball with members outside the layout is refused (exit 1)" status_is 1

gh_state "$head" "" ""
run "$ci" fetch --pr 942 --wrap no
expect "no run for the commit is exit 3" status_is 3
expect "…naming the paths that start the workflow" contains "src-tauri/"
gh_state "$head" "555 in_progress $head
" ""
run "$ci" fetch --pr 942 --wrap no
expect "a run still building, with no artifact yet, is exit 3" status_is 3
expect "…saying it has not uploaded yet" contains "has not uploaded its build yet"
gh_state "$head" "555 completed $head
" ""
run "$ci" fetch --pr 942 --wrap no
expect "a finished run with no artifact is exit 3" status_is 3
gh_state "$head" "555 completed $head
" "true
"
run "$ci" fetch --pr 942 --wrap no
expect "an expired artifact is exit 3" status_is 3
expect "…saying to rerun the run" contains "has expired: gh run rerun 555"
expect "…and nothing was downloaded" [ "$(downloads)" = 0 ]
gh_state "$head" "" ""
echo 1 > "$GH_STUB/auth"
run "$ci" fetch --pr 942 --wrap no
expect "a logged-out gh is exit 2" status_is 2
expect "…saying gh auth login" contains "gh auth login"
run "$ci" fetch --branch feat/x --wrap no
expect "a logged-out gh is refused for --branch too (exit 2)" status_is 2

run "$ci" fetch --wrap no
expect "fetch needs a selector (exit 2)" status_is 2
run "$ci" fetch --pr 1 --run 2
expect "fetch takes exactly one selector (exit 2)" status_is 2
run "$ci" fetch --pr abc
expect "a pull request is a number (exit 2)" status_is 2
run "$ci" fetch --commit xyz
expect "a commit is hex digits (exit 2)" status_is 2
run "$ci" fetch --pr 1 --wrap maybe
expect "--wrap is auto, yes or no (exit 2)" status_is 2

# ---- app-control.sh up --pr --------------------------------------------------------------------

run "$control" up --pr 1 --app x
expect "up --pr with --app is refused (exit 2)" status_is 2
expect "…saying it fetches the app itself" contains "fetches the app and brulion-cli itself"
run "$control" up --pr abc
expect "up --pr abc is refused (exit 2)" status_is 2
run "$control" cli --pr 1 app state
expect "--pr is an option of up and scenes only (exit 2)" status_is 2
run "$control" up --pr 1 --run 2
expect "two selectors are refused (exit 2)" status_is 2

echo "$tarball" > "$GH_STUB/tarball"
gh_state "$head" "555 completed $head
" "false
"
name=t$$
run "$control" up --pr 942 --wrap no --name "$name" --no-setup
expect "up --pr runs the fetched build" status_is 0
expect "…and says which build it is" contains "CI build of pr 942 (commit ${head:0:12}, arch $arch, CI run 99)"
run "$control" status --name "$name"
expect "the instance runs" status_is 0
run "$control" cli --name "$name" app state
expect "later commands drive it with the brulion-cli it started with" status_is 0
run "$control" down --name "$name"
expect "down removes it" status_is 0

# ---- the Nix wrapper shares the release package's list of libraries ----------------------------

inputs=$root/nix/packages/desktop-runtime-inputs.nix
expect "desktop-runtime-inputs.nix is the one list (it names WebKitGTK)" grep -q 'webkitgtk_4_1' "$inputs"
expect "tauri.nix takes its buildInputs from it" grep -q 'callPackage ./desktop-runtime-inputs.nix' "$root/nix/packages/tauri.nix"
expect "ci-app-wrap.nix takes its buildInputs from it" grep -q 'callPackage ./desktop-runtime-inputs.nix' "$root/nix/packages/ci-app-wrap.nix"
expect "tauri.nix does not repeat the list" bash -c "! grep -q 'webkitgtk_4_1' '$root/nix/packages/tauri.nix'"
expect "ci-app-wrap.nix does not repeat the list" bash -c "! grep -q 'webkitgtk_4_1' '$root/nix/packages/ci-app-wrap.nix'"
expect "the fixture the Nix evaluation uses is a build as pack makes it" bash -c "cd '$root/tests/scripts/fixtures/ci-app' && sha256sum --check --quiet SHA256SUMS"

echo
if [[ $failed -gt 0 ]]; then
  echo "tst_ci_build: FAILED, $failed failure(s)"
  exit 1
fi
echo "tst_ci_build: all passed"
