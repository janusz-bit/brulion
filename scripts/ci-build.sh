#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# The Linux desktop binary CI builds for a pull request (.github/workflows/desktop-e2e.yml), packed
# there and fetched here: look at a change in the real app on a host that cannot compile (a
# Raspberry Pi 4 with 3.7 GB, a NixOS laptop on a train). `scripts/app-control.sh up --pr N` and
# `scenes … --pr N` call `fetch` for you.
#
# Usage:
#   scripts/ci-build.sh pack --app FILE --cli FILE --dictionaries DIR --out DIR
#   scripts/ci-build.sh fetch (--pr N | --run ID | --commit SHA | --branch B | --local TARBALL)
#                             [--arch auto|x86_64|aarch64] [--wrap auto|yes|no]
#
# pack     (CI) writes DIR/brulion-desktop-linux-<arch>.tar.gz: bin/brulion and bin/brulion-cli-rs
#          (stripped copies), bin/dictionaries/, build.json (the commit CI built, the pull request's
#          head and merge commits, the run, the runner, glibc, WebKitGTK, the libraries the binary
#          needs) and SHA256SUMS. A tar, because an artifact's zip loses the executable bit.
#          The commit comes from CI_HEAD_SHA (the pull request's head; default GITHUB_SHA, the merge
#          commit CI builds), CI_PR_NUMBER, GITHUB_RUN_ID, GITHUB_RUN_ATTEMPT and ImageOS.
# fetch    downloads that artifact with `gh` (a pull request's newest build, a run's, a commit's, a
#          branch's newest that still exists, or --local an unpacked-by-you tarball), checks every
#          file against SHA256SUMS and the build against this machine's CPU, keeps it in
#          ${XDG_CACHE_HOME:-~/.cache}/brulion-ci-builds/<commit>-<arch>/ and prints the folder
#          that holds bin/brulion and bin/brulion-cli-rs. --wrap yes (auto: when /etc/NIXOS exists)
#          makes the binary runnable on NixOS without compiling: nix-build of
#          nix/packages/ci-app.nix (every library from flake.lock's nixpkgs, from the binary cache).
#
# Exit codes: 0 done; 1 a download that fails its checksums or does not fit this machine; 2 wrong
# use or a tool that is missing (with the fix); 3 no build to be had (no run, expired, still being
# built). A build is never swapped for another commit's: only --branch means "the newest".
set -euo pipefail
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
root=$(cd "$(dirname "$script")/.." && pwd)
workflow=desktop-e2e.yml

die() {
  echo "ci-build: $*" >&2
  exit "${code:-2}"
}

usage() {
  awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$script"
}

command=${1:-}
[[ -n $command ]] || { usage; exit 2; }
shift
case $command in
  -h | --help) usage; exit 0 ;;
  pack | fetch) ;;
  *) die "unknown command $command (pack, fetch)" ;;
esac

# The CPU of this machine, as the artifacts name it.
host_arch() {
  case $(uname -m) in
    x86_64 | amd64) echo x86_64 ;;
    aarch64 | arm64) echo aarch64 ;;
    *) uname -m ;;
  esac
}

need() {
  command -v "$1" > /dev/null || die "$1 is not on PATH${2:+ ($2)}"
}

# ---- pack --------------------------------------------------------------------------------------

pack() {
  local app="" cli="" dictionaries="" out=""
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --app | --cli | --dictionaries | --out)
        [[ $# -ge 2 ]] || die "$1 requires an argument"
        case "$1" in
          --app) app="$2" ;;
          --cli) cli="$2" ;;
          --dictionaries) dictionaries="$2" ;;
          --out) out="$2" ;;
        esac
        shift 2
        ;;
      *) die "unknown option $1" ;;
    esac
  done
  [[ -x $app ]] || die "--app FILE: no executable at '$app'"
  [[ -x $cli ]] || die "--cli FILE: no executable at '$cli'"
  [[ -d $dictionaries ]] || die "--dictionaries DIR: no folder at '$dictionaries'"
  [[ -n $out ]] || die "--out DIR is required"
  need python3
  need tar
  need sha256sum
  local arch
  arch=$(host_arch)
  [[ $arch == x86_64 || $arch == aarch64 ]] || die "Linux x86_64 and aarch64 builds only (this is $(uname -m))"

  local stage tarball
  stage=$(mktemp -d)
  # shellcheck disable=SC2064
  trap "rm -rf '$stage'" RETURN
  mkdir -p "$stage/bin" "$out"
  install -m 755 "$app" "$stage/bin/brulion"
  install -m 755 "$cli" "$stage/bin/brulion-cli-rs"
  cp -R "$dictionaries" "$stage/bin/dictionaries"
  local binary
  for binary in "$stage/bin/brulion" "$stage/bin/brulion-cli-rs"; do
    # A debug build is large: strip what is an ELF file (a stand-in script is left as it is).
    if [[ $(head -c 4 "$binary" | od -An -tx1 | tr -d ' \n') == 7f454c46 ]] && command -v strip > /dev/null; then
      strip --strip-debug "$binary" || echo "ci-build: strip failed on $binary, packing it as it is" >&2
    fi
  done

  local needed=""
  if command -v readelf > /dev/null && [[ $(head -c 4 "$stage/bin/brulion" | od -An -tx1 | tr -d ' \n') == 7f454c46 ]]; then
    needed=$(readelf -d "$stage/bin/brulion" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | tr '\n' ' ')
  fi
  local glibc webkitgtk
  glibc=$(ldd --version 2> /dev/null | head -n 1 || true)
  webkitgtk=$(pkg-config --modversion webkit2gtk-4.1 2> /dev/null || true)
  ARCH=$arch GLIBC=$glibc WEBKITGTK=$webkitgtk NEEDED=$needed FEATURES=${BRULION_CI_FEATURES:-tauri/custom-protocol} \
    python3 -I - "$stage/build.json" << 'PY'
import json, os, sys

env = os.environ
merge = env.get("GITHUB_SHA", "")
head = env.get("CI_HEAD_SHA") or merge
pr = env.get("CI_PR_NUMBER", "")
run = env.get("GITHUB_RUN_ID", "")
attempt = env.get("GITHUB_RUN_ATTEMPT", "")
build = {
    "schema": 1,
    "head": head,
    "merge": merge,
    "pr": int(pr) if pr.isdigit() else None,
    "ciRun": int(run) if run.isdigit() else None,
    "runAttempt": int(attempt) if attempt.isdigit() else None,
    "arch": env["ARCH"],
    "profile": "debug",
    "features": env["FEATURES"],
    "runner": env.get("ImageOS", ""),
    "glibc": env["GLIBC"],
    "webkitgtk": env["WEBKITGTK"],
    "needed": env["NEEDED"].split(),
}
with open(sys.argv[1], "w", encoding="utf-8") as f:
    json.dump(build, f, ensure_ascii=False, indent=2)
    f.write("\n")
PY
  (cd "$stage" && find bin build.json -type f -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)

  tarball=$out/brulion-desktop-linux-$arch.tar.gz
  tar --sort=name --owner=0 --group=0 --numeric-owner -C "$stage" -czf "$tarball" bin build.json SHA256SUMS
  echo "$tarball"
  echo "ci-build: packed $(du -h "$tarball" | cut -f1), sha256 $(sha256sum "$tarball" | cut -d' ' -f1)" >&2
}

# ---- fetch -------------------------------------------------------------------------------------

# `gh` for the build's artifacts: logged in (a download needs it, even for a public repository).
gh_ready() {
  command -v gh > /dev/null || die "gh is not on PATH (NixOS: nix shell nixpkgs#gh; else https://cli.github.com)"
  gh auth status > /dev/null 2>&1 || die "gh is not logged in: gh auth login"
}

# `<run id> <status> <head sha>` of the newest run of the desktop workflow, one line a run, newest first.
runs_of() {
  (cd "$root" && gh run list --workflow "$workflow" "$@" --limit 20 --json databaseId,status,headSha \
    --jq '.[] | "\(.databaseId) \(.status) \(.headSha)"')
}

# "true" (expired), "false" (there) or nothing for run $1's artifact $2.
artifact_state() {
  (cd "$root" && gh api "repos/{owner}/{repo}/actions/runs/$1/artifacts" --paginate \
    --jq ".artifacts[] | select(.name == \"$2\") | .expired")
}

# Refuses a tarball that would write outside its folder or hold more than the packed layout.
check_members() {
  local member
  while IFS= read -r member; do
    case $member in
      /* | ../* | */../* | */.. | ..) code=1 die "the tarball has an unsafe path: $member" ;;
      bin | bin/* | build.json | SHA256SUMS) ;;
      *) code=1 die "the tarball has an unexpected member: $member" ;;
    esac
  done < <(tar -tzf "$1")
}

# Checks an unpacked build in $1 against its SHA256SUMS and this machine's CPU.
verify_build() {
  local folder=$1 want=$2
  [[ -f $folder/SHA256SUMS && -f $folder/build.json ]] || { code=1 die "$folder has no SHA256SUMS or build.json"; }
  (cd "$folder" && sha256sum --check --quiet SHA256SUMS > /dev/null 2>&1) ||
    { code=1 die "checksum mismatch in the downloaded build ($folder): the download is truncated or was changed"; }
  local arch
  arch=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1], encoding="utf-8")).get("arch", ""))' "$folder/build.json")
  [[ $arch == "$want" ]] || { code=1 die "the build is for $arch, this machine is $want"; }
  [[ -x $folder/bin/brulion && -x $folder/bin/brulion-cli-rs ]] || { code=1 die "$folder lacks bin/brulion or bin/brulion-cli-rs"; }
}

unpack() {
  local tarball=$1 folder=$2 want=$3
  check_members "$tarball"
  rm -rf "$folder"
  mkdir -p "$folder"
  if ! tar -xzf "$tarball" -C "$folder" --no-same-owner; then
    rm -rf "$folder"
    code=1 die "the tarball cannot be unpacked"
  fi
  if ! (verify_build "$folder" "$want"); then
    rm -rf "$folder"
    exit 1
  fi
  : > "$folder/.verified"
}

fetch() {
  local pr="" run="" commit="" branch="" local_tarball="" arch=auto wrap=auto
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --pr | --run | --commit | --branch | --local | --arch | --wrap)
        [[ $# -ge 2 ]] || die "$1 requires an argument"
        case "$1" in
          --pr) pr="$2" ;;
          --run) run="$2" ;;
          --commit) commit="$2" ;;
          --branch) branch="$2" ;;
          --local) local_tarball="$2" ;;
          --arch) arch="$2" ;;
          --wrap) wrap="$2" ;;
        esac
        shift 2
        ;;
      *) die "unknown option $1" ;;
    esac
  done
  local selectors=0 selector
  for selector in "$pr" "$run" "$commit" "$branch" "$local_tarball"; do
    [[ -z $selector ]] || selectors=$((selectors + 1))
  done
  [[ $selectors -eq 1 ]] || die "fetch needs exactly one of --pr N, --run ID, --commit SHA, --branch B, --local TARBALL"
  [[ -z $pr || $pr =~ ^[0-9]+$ ]] || die "--pr is a pull request's number"
  [[ -z $run || $run =~ ^[0-9]+$ ]] || die "--run is a run's id (a number)"
  [[ -z $commit || $commit =~ ^[0-9a-f]{7,40}$ ]] || die "--commit is a commit's hash (7 to 40 hex digits)"
  [[ -z $branch || $branch =~ ^[A-Za-z0-9._/-]+$ ]] || die "--branch is a branch's name"
  [[ $wrap =~ ^(auto|yes|no)$ ]] || die "--wrap is auto, yes or no"
  [[ $arch =~ ^(auto|x86_64|aarch64)$ ]] || die "--arch is auto, x86_64 or aarch64"
  [[ $(uname -s) == Linux ]] || die "the builds are Linux builds: this is $(uname -s)"
  need python3
  need tar
  need sha256sum
  local host
  host=$(host_arch)
  [[ $host == x86_64 || $host == aarch64 ]] || die "builds exist for x86_64 and aarch64; this machine is $(uname -m)"
  [[ $arch == auto ]] && arch=$host
  [[ $arch == "$host" ]] || die "this machine is $host: a $arch build cannot run here"

  local cache=${XDG_CACHE_HOME:-$HOME/.cache}/brulion-ci-builds
  local folder name=brulion-desktop-linux-$arch run_id="" run_status="" head=""

  if [[ -n $local_tarball ]]; then
    [[ -f $local_tarball ]] || die "--local: no file at $local_tarball"
    head=local-$(sha256sum "$local_tarball" | cut -c1-12)
    folder=$cache/$head-$arch
    unpack "$local_tarball" "$folder" "$arch"
  else
    gh_ready
    if [[ -n $pr ]]; then
      head=$(cd "$root" && gh pr view "$pr" --json headRefOid --jq .headRefOid) || die "pull request $pr not found"
      [[ $head =~ ^[0-9a-f]{40}$ ]] || die "pull request $pr has no head commit"
    elif [[ -n $commit ]]; then
      head=$commit
      if [[ ! $head =~ ^[0-9a-f]{40}$ ]]; then
        head=$(cd "$root" && gh api "repos/{owner}/{repo}/commits/$commit" --jq .sha) || die "commit $commit not found"
      fi
    fi

    if [[ -n $run ]]; then
      local line
      line=$(cd "$root" && gh run view "$run" --json status,headSha --jq '"\(.status) \(.headSha)"') || { code=3 die "run $run not found"; }
      read -r run_status head <<< "$line"
      run_id=$run
    elif [[ -n $head ]]; then
      # The newest run of this commit; an older one of the same commit holds the same sources.
      local line
      line=$(runs_of --commit "$head" | head -n 1 || true)
      [[ -n $line ]] ||
        { code=3 die "no $workflow run for commit $head: it starts for changes of src-tauri/, rust/crates/, web/src/, tests/desktop/ and the other paths its workflow names, not for every pull request"; }
      read -r run_id run_status _ <<< "$line"
    else
      # --branch: the newest run whose artifact is still there.
      local line candidate
      while IFS= read -r line; do
        read -r candidate run_status head <<< "$line"
        if [[ $(artifact_state "$candidate" "$name" | head -n 1 || true) == false ]]; then
          run_id=$candidate
          break
        fi
      done < <(runs_of --branch "$branch")
      [[ -n $run_id ]] || { code=3 die "no $workflow run of branch $branch has a $name artifact any more (they are kept for 7 to 14 days)"; }
    fi

    folder=$cache/${head:0:12}-$arch
    if [[ -f $folder/.verified ]] && (verify_build "$folder" "$arch") > /dev/null 2>&1; then
      echo "ci-build: $folder is in the cache" >&2
    else
      local state
      state=$(artifact_state "$run_id" "$name" | head -n 1 || true)
      case $state in
        false) ;;
        true) code=3 die "artifact $name of run $run_id has expired: gh run rerun $run_id (it is built again)" ;;
        *)
          if [[ $run_status != completed ]]; then
            code=3 die "run $run_id is $run_status and has not uploaded its build yet: wait for it (gh run watch $run_id)"
          fi
          code=3 die "run $run_id has no artifact $name (it failed before the build was packed, or it is older than the workflow change)"
          ;;
      esac
      local download
      download=$(mktemp -d)
      # shellcheck disable=SC2064
      trap "rm -rf '$download'" EXIT
      (cd "$root" && gh run download "$run_id" -n "$name" -D "$download") || { code=1 die "the download of $name from run $run_id failed"; }
      local tarballs=("$download"/*.tar.gz)
      [[ ${#tarballs[@]} -eq 1 && -f ${tarballs[0]} ]] || { code=1 die "artifact $name holds no single .tar.gz"; }
      mkdir -p "$cache"
      unpack "${tarballs[0]}" "$folder" "$arch"
    fi
  fi

  local result=$folder
  if [[ $wrap == auto ]]; then
    [[ -e /etc/NIXOS ]] && wrap=yes || wrap=no
  fi
  if [[ $wrap == yes ]]; then
    command -v nix-build > /dev/null || die "nix-build is not on PATH: --wrap yes needs Nix (or use --wrap no)"
    echo "ci-build: wrapping the build for NixOS (libraries from flake.lock's nixpkgs: fetched, nothing compiled)" >&2
    nix-build "$root/nix/packages/ci-app.nix" --argstr src "$folder" -o "$folder/result" >&2 ||
      { code=1 die "nix-build of nix/packages/ci-app.nix failed (its output is above)"; }
    result=$folder/result
  fi
  echo "$result"
}

case $command in
  pack) pack "$@" ;;
  fetch) fetch "$@" ;;
esac
