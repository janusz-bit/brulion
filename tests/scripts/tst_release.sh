#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests scripts/release.sh in throwaway repositories: a local bare repository is origin, so
# nothing goes over the network. Each case starts from the state after the switch to releases
# made from main: v0.3.4 was cut on main, v0.3.5 on the release branch (its notes and version
# commits only there), then main took them over and moved on. From there on main has every
# commit and release is a commit of main (an ancestor of main, or main itself) that each release
# moves forward; the tag goes on that commit, the same on both branches. The last part gives main
# scripts/sync-versions.py and scripts/build-wasm-plugins.sh of this checkout (it needs python3;
# cargo is a stand-in there, nothing is compiled).
#
# Usage: tests/scripts/tst_release.sh [path/to/release.sh]   (default: scripts/release.sh)
set -euo pipefail

script=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../../scripts/release.sh}")
[[ -f $script ]] || {
  echo "no $script" >&2
  exit 2
}
# The scripts a release calls when main has them, from this checkout (the last part's fixtures).
scripts_dir=$(realpath -- "$(dirname -- "${BASH_SOURCE[0]}")/../../scripts")
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

# Only this test's git settings: no user configuration (signing, hooks, default branch).
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Tester GIT_AUTHOR_EMAIL=tester@example.invalid
export GIT_COMMITTER_NAME=Tester GIT_COMMITTER_EMAIL=tester@example.invalid
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE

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
has() { grep -qF -- "$1" <<<"$out"; } # the last run printed <text>
lacks() { ! has "$1"; }
succeeds_with() { [[ $status == 0 ]] && has "$1"; } # the last run succeeded and printed <text>
first_line_has() { grep -qF -- "$1" <<<"${out%%$'\n'*}"; }
sha() { git -C "$1" rev-parse -q --verify "$2^{commit}" 2>/dev/null || echo none; }
same() { [[ $(sha "$1" "$2") == $(sha "$3" "$4") ]]; } # <repo> <rev> <repo> <rev>
subject() { git -C "$1" log -1 --format=%s "$2"; }
short() { git -C "$1" rev-parse --short "$2"; }
# release has nothing but commits of main: git rev-list main..release is empty.
release_in_main() { [[ -z $(git -C "$1" rev-list main..release) ]]; }
no_merge_since() { [[ -z $(git -C "$1" rev-list --merges "$2..release") ]]; } # <repo> <rev>
ancestor() { git -C "$1" merge-base --is-ancestor "$2" "$3"; }                # <repo> <old> <new>
version_on() {
  git -C "$1" show "$2:rust/Cargo.toml" | awk '
    /^[[:space:]]*\[workspace\.package\][[:space:]]*(#.*)?$/ { in_sec = 1; next }
    /^[[:space:]]*\[/ { in_sec = 0 }
    in_sec && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[0-9]+\.[0-9]+\.[0-9]+"/ {
      sub(/^[^"]*"/, ""); sub(/".*/, ""); print; exit
    }
  '
}
no_tag() { [[ -z $(git -C "$1" tag -l "$2") ]]; }
# What a run must not change: the branches, the tags and the working tree (a real run may fetch,
# so the remote-tracking branches are left out; state also has those and HEAD).
snapshot() {
  git -C "$1" for-each-ref --format='%(refname) %(objectname)' refs/heads refs/tags
  git -C "$1" status --porcelain
}
state() {
  git -C "$1" for-each-ref --format='%(refname) %(objectname)'
  git -C "$1" symbolic-ref -q HEAD || git -C "$1" rev-parse HEAD
  git -C "$1" status --porcelain
}
origin_refs() { git -C "$origin" for-each-ref --format='%(refname) %(objectname)'; }
on_main_clean() { # HEAD on main, no change in the working tree, no merge in progress
  [[ $(git -C "$1" symbolic-ref -q HEAD) == refs/heads/main && -z $(git -C "$1" status --porcelain) ]] &&
    ! git -C "$1" rev-parse -q --verify MERGE_HEAD >/dev/null
}

# rel <clone> <arguments...>: runs release.sh there; sets $status and $out (stdout + stderr).
rel() {
  local dir=$1
  shift
  status=0
  out=$(cd -- "$dir" && bash scripts/release.sh "$@" </dev/null 2>&1) || status=$?
  printf '%s\n' "$out" | sed 's/^/        | /'
}

commit() { # <clone> <file> <text> <message>
  printf '%s\n' "$3" >>"$1/$2"
  git -C "$1" add -- "$2"
  git -C "$1" commit -q -m "$4"
}

hook() { # <clone or bare repository> <name> <bash code>: installs that git hook
  local dir=$1/.git/hooks
  [[ -d $1/.git ]] || dir=$1/hooks
  mkdir -p -- "$dir"
  printf '#!%s\n%s\n' "$BASH" "$3" >"$dir/$2"
  chmod +x "$dir/$2"
}
bump_version() { # <clone> <version>: commits "Release v<version>" by hand (rust/Cargo.toml)
  sed -i -E "s/^(version = \")[^\"]+/\1$2/" "$1/rust/Cargo.toml"
  git -C "$1" commit -q -am "Release v$2"
}

# fixture <name> [legacy]: $tmp/<name>/origin.git and a clone $tmp/<name>/work on main, with a
# local release branch; $start is release's commit (v0.3.5). With "legacy" main never took
# v0.3.5 over (the state before the switch).
fixture() {
  local root=$tmp/$1 seed=$tmp/$1/seed
  mkdir -p "$seed/scripts" "$seed/rust" "$seed/.github"
  cat >"$seed/rust/Cargo.toml" <<'EOF'
[workspace]
resolver = "3"
members = []

[workspace.package]
version = "0.3.4"
edition = "2024"
EOF
  printf '%s\n' '**Brulion {{VERSION}}** — notatki' '' '* Zażółć gęślą jaźń (0.3.4)' >"$seed/.github/release-notes.md"
  cp -- "$script" "$seed/scripts/release.sh"
  git init -q -b main "$seed"
  git -C "$seed" add -A
  git -C "$seed" commit -q -m "Initial"
  git -C "$seed" tag -a v0.3.4 -m "Brulion 0.3.4"
  git -C "$seed" switch -q -c release
  commit "$seed" .github/release-notes.md '* Zegar (0.3.5)' "Update release notes for v0.3.5"
  sed -i 's/0\.3\.4/0.3.5/' "$seed/rust/Cargo.toml"
  git -C "$seed" commit -q -am "Release v0.3.5"
  git -C "$seed" tag -a v0.3.5 -m "Brulion 0.3.5"
  git -C "$seed" switch -q main
  [[ ${2-} == legacy ]] || git -C "$seed" merge -q --ff-only release
  commit "$seed" fix.txt 'poprawka' "Fix on main"
  git init -q --bare -b main "$root/origin.git"
  git -C "$seed" push -q "$root/origin.git" main release --tags
  git clone -q "$root/origin.git" "$root/work"
  git -C "$root/work" branch -q --track release origin/release
  work=$root/work origin=$root/origin.git
  start=$(sha "$work" release)
}

# other <name>: a second clone of the fixture's origin (another machine), on main, without a
# local release branch.
other() {
  git clone -q "$origin" "$tmp/$1"
  other=$tmp/$1
}

echo "--- a release from main: the version on main, release fast-forwarded to it, the tag on it"
fixture normal
commit "$work" .github/release-notes.md '* Poprawka (0.3.6)' "Update release notes for v0.3.6"
main0=$(sha "$work" main) origin0=$(origin_refs)
rel "$work" patch --yes
expect "the release succeeds" test "$status" = 0
expect "main gets the commit \"Release v0.3.6\"" test "$(subject "$work" main)" = "Release v0.3.6"
expect "... on top of main" test "$(sha "$work" main^)" = "$main0"
expect "... with 0.3.6 in rust/Cargo.toml" test "$(version_on "$work" main)" = 0.3.6
expect "release is that very commit of main" same "$work" release "$work" main
expect "... reached by a fast-forward from v0.3.5" ancestor "$work" "$start" release
expect "... without a merge" no_merge_since "$work" "$start"
expect "git rev-list main..release is empty" release_in_main "$work"
expect "it says so" has "release: fast-forwards from $(short "$work" "$start") to main's \"Release v0.3.6\" (3 commits of main) and tags it v0.3.6"
expect "the tag is annotated" test "$(git -C "$work" cat-file -t v0.3.6)" = tag
expect "... and on that commit, main's and release's" same "$work" v0.3.6 "$work" main
expect "... as the run says" has "Released v0.3.6: main and release at $(short "$work" main) \"Release v0.3.6\"."
expect "the checkout stays on main, clean" on_main_clean "$work"
expect "without --push nothing is pushed" test "$(origin_refs)" = "$origin0"
expect "it prints the atomic push" has "Publish it with:  git push --atomic origin main release refs/tags/v0.3.6"
undo=$(sed -n 's/^Undo it (before pushing) with:  //p' <<<"$out")
expect "... and how to undo the release" test -n "$undo"
(cd -- "$work" && eval "$undo") >/dev/null
expect "that undoes it: main" test "$(sha "$work" main)" = "$main0"
expect "... release" test "$(sha "$work" release)" = "$start"
expect "... and the tag" no_tag "$work" v0.3.6
expect "... and leaves a clean main" on_main_clean "$work"

echo "--- --push pushes main, release and the tag atomically"
rel "$work" patch --yes --push
expect "the release succeeds" test "$status" = 0
expect "origin's main is main with the version commit" same "$origin" main "$work" main
expect "origin's release is the same commit" same "$origin" release "$work" main
expect "origin has the tag (the same tag object)" test "$(git -C "$origin" rev-parse v0.3.6)" = "$(git -C "$work" rev-parse v0.3.6)"
expect "... on that commit" same "$origin" v0.3.6 "$origin" main
expect "on origin too, git rev-list main..release is empty" release_in_main "$origin"
expect "origin/main and origin/release follow" test "$(sha "$work" origin/main)/$(sha "$work" origin/release)" = "$(sha "$work" main)/$(sha "$work" release)"
expect "main on origin has the released version" test "$(version_on "$origin" main)" = 0.3.6

echo "--- release after release: release only moves forward along main"
commit "$work" fix.txt 'druga poprawka' "Second fix on main"
commit "$work" .github/release-notes.md '* Druga (0.3.7)' "Update release notes for v0.3.7"
rel "$work" patch --yes --push
expect "v0.3.7 is released" test "$status/$(sha "$origin" v0.3.7)" = "0/$(sha "$work" release)"
commit "$work" feature.txt 'nowość' "Feature on main"
commit "$work" .github/release-notes.md '* Nowa funkcja (0.4.0)' "Update release notes for v0.4.0"
rel "$work" minor --yes --push
expect "v0.4.0 is released" test "$status/$(sha "$origin" v0.4.0)" = "0/$(sha "$work" release)"
expect "... from 0.3.7" has "Brulion 0.3.7 -> 0.4.0 (tag v0.4.0, from main)"
expect "release is main" same "$origin" release "$origin" main
expect "git rev-list main..release is empty" release_in_main "$origin"
expect "release has no merge since v0.3.5" no_merge_since "$origin" "$start"
expect "... its log is main's" test "$(git -C "$origin" log --format=%H release)" = "$(git -C "$origin" log --format=%H main)"
for t in v0.3.6 v0.3.7 v0.4.0; do
  expect "$t: on main's \"Release $t\"" test "$(subject "$origin" "$t")" = "Release $t"
  expect "... a commit of main" ancestor "$origin" "$t" main
  expect "... and of release" ancestor "$origin" "$t" release
done
expect "the releases are the tags on release" test "$(git -C "$origin" tag -l 'v*' --merged release --sort=v:refname | paste -sd ' ')" = "v0.3.4 v0.3.5 v0.3.6 v0.3.7 v0.4.0"
expect "main has every release's version commit" test "$(git -C "$origin" log --format=%s --grep='^Release v' main | paste -sd '|')" = "Release v0.4.0|Release v0.3.7|Release v0.3.6|Release v0.3.5"
expect "... and the version" test "$(version_on "$origin" main)" = 0.4.0

echo "--- a real run only on main"
fixture branch
git -C "$work" branch -q topic
before=$(snapshot "$work") origin0=$(origin_refs)
for where in release topic detached; do
  if [[ $where == detached ]]; then git -C "$work" switch -q --detach main; else git -C "$work" switch -q "$where"; fi
  rel "$work" patch --yes --push
  name=$where
  [[ $where != detached ]] || name="(detached)"
  expect "on $where it fails" test "$status" != 0
  expect "... with the branch message first" first_line_has "error: releases are made on main, not '$name' (git switch main)"
  expect "... changes nothing" test "$(snapshot "$work")" = "$before"
  expect "... and pushes nothing" test "$(origin_refs)" = "$origin0"
done

echo "--- a dry run from any branch shows what a real run on main would do, and changes nothing"
fixture dry
commit "$work" .github/release-notes.md '* Nowe (0.3.6)' "Update release notes for v0.3.6"
git -C "$work" branch -q topic release
origin0=$(origin_refs)
for where in main release topic detached; do
  if [[ $where == detached ]]; then git -C "$work" switch -q --detach release; else git -C "$work" switch -q "$where"; fi
  before=$(state "$work")
  rel "$work" --dry-run patch --push
  expect "from $where: it succeeds" test "$status" = 0
  expect "... shows main's versions" has "Brulion 0.3.5 -> 0.3.6 (tag v0.3.6, from main)"
  expect "... the version commit" has 'commits "Release v0.3.6"'
  expect "... the fast-forward and the tag" has "release: fast-forwards from $(short "$work" "$start") to main's \"Release v0.3.6\" (3 commits of main) and tags it v0.3.6"
  expect "... and the push" has "git push --atomic origin main release refs/tags/v0.3.6"
  expect "... refuses nothing" lacks "A real run refuses"
  expect "... and changes nothing" test "$(state "$work")" = "$before"
  if [[ $where == release ]]; then
    expect "... after a warning about the branch" first_line_has "warning: releases are made on main, not 'release'"
  fi
done
expect "origin is untouched" test "$(origin_refs)" = "$origin0"
git -C "$work" switch -q topic
git -C "$work" branch -q -D main
rel "$work" -n minor
expect "without a local main: origin/main's versions" has "Brulion 0.3.5 -> 0.4.0 (tag v0.4.0, from origin/main)"

echo "--- main behind origin/main is refused"
fixture behind
other behind-other
commit "$other" fix2.txt 'z innego komputera' "Fix pushed from elsewhere"
git -C "$other" push -q origin main
before=$(state "$work")
rel "$work" --dry-run patch
expect "a dry run warns: commits not fetched yet" has "main lacks commits of origin/main that are not fetched yet (git pull --ff-only)"
expect "... that a real run refuses" has "A real run refuses to release"
expect "... and changes nothing (no fetch either)" test "$(state "$work")" = "$before"
before=$(snapshot "$work") origin0=$(origin_refs)
rel "$work" patch --yes --push
expect "a real run fetches and fails" test "$status" != 0
expect "... saying what main lacks" has "main lacks 1 commit of origin/main (git pull --ff-only"
expect "... changes nothing" test "$(snapshot "$work")" = "$before"
expect "... and pushes nothing" test "$(origin_refs)" = "$origin0"
git -C "$work" pull -q --ff-only
rel "$work" patch --yes --push
expect "after git pull it releases" test "$status/$(sha "$origin" v0.3.6)" = "0/$(sha "$work" release)"
expect "... with the fix from elsewhere" git -C "$work" merge-base --is-ancestor "$(sha "$other" main)" v0.3.6

echo "--- ... also after a release made elsewhere: main is to be pulled, release is not wrong"
other behind-elsewhere
commit "$other" .github/release-notes.md '* Z innego komputera (0.3.7)' "Update release notes for v0.3.7"
rel "$other" patch --yes --push
expect "the other clone releases v0.3.7" test "$status/$(sha "$origin" v0.3.7)" = "0/$(sha "$origin" release)"
git -C "$work" fetch -q origin # origin's commits are here, main is not pulled yet
before=$(state "$work")
rel "$work" --dry-run patch
expect "a dry run says main lacks origin/main's commits" has "main lacks 2 commits of origin/main (git pull --ff-only"
expect "... not that release has commits of its own" lacks "that main lacks (git rev-list main..release"
expect "... nor to put release back" lacks "git branch -f release"
expect "... and changes nothing" test "$(state "$work")" = "$before"
before=$(snapshot "$work") origin0=$(origin_refs)
rel "$work" patch --yes --push
expect "a real run refuses" has "main lacks 2 commits of origin/main (git pull --ff-only"
expect "... changing nothing" test "$(snapshot "$work")" = "$before"
expect "... and pushing nothing" test "$(origin_refs)" = "$origin0"
git -C "$work" pull -q --ff-only
commit "$work" .github/release-notes.md '* Kolejna (0.3.8)' "Update release notes for v0.3.8"
rel "$work" patch --yes --push
expect "after git pull it releases v0.3.8" test "$status/$(sha "$origin" v0.3.8)" = "0/$(sha "$work" release)"
expect "... moving release on from v0.3.7" ancestor "$work" v0.3.7 release

echo "--- release with a commit of its own is refused, with the way back"
fixture stray
git -C "$work" switch -q release
commit "$work" hotfix.txt 'szybka poprawka' "Hotfix on release"
git -C "$work" switch -q main
commit "$work" .github/release-notes.md '* Poprawka (0.3.6)' "Update release notes for v0.3.6"
before=$(snapshot "$work") origin0=$(origin_refs)
rel "$work" patch --yes --push
expect "a real run fails" test "$status" != 0
expect "... with the rule" has "release has 1 commit that main lacks (git rev-list main..release must be empty):"
expect "... naming the commit" has "Hotfix on release"
expect "... and the way back" has "Put release back at $(short "$work" "$start") \"Release v0.3.5\", the last commit of main it has: git branch -f release $(short "$work" "$start")"
expect "... (origin's release is fine)" lacks "force-with-lease"
expect "... and what to do with a change main needs" has "goes on main first (git cherry-pick <commit> on main)"
expect "... changes nothing" test "$(snapshot "$work")" = "$before"
expect "... and pushes nothing" test "$(origin_refs)" = "$origin0"
rel "$work" --dry-run patch
expect "a dry run says a real run refuses" succeeds_with "A real run refuses"
fix=$(sed -n 's/.*the last commit of main it has: \(git branch -f release [0-9a-f]*\).*/\1/p' <<<"$out")
expect "the way back is a command" test -n "$fix"
(cd -- "$work" && eval "$fix")
expect "... that puts release back at v0.3.5" test "$(sha "$work" release)" = "$start"
rel "$work" patch --yes --push
expect "then it releases" test "$status/$(sha "$origin" v0.3.6)" = "0/$(sha "$work" main)"
expect "... release is main" same "$origin" release "$origin" main
expect "... without the hotfix" release_in_main "$work"

echo "--- ... also when the commit is only on origin/release"
fixture stray-origin
other stray-origin-other
git -C "$other" switch -q release
commit "$other" hotfix.txt 'z innego komputera' "Hotfix pushed to release"
git -C "$other" push -q origin release
commit "$work" .github/release-notes.md '* Poprawka (0.3.6)' "Update release notes for v0.3.6"
before=$(snapshot "$work") origin0=$(origin_refs)
rel "$work" patch --yes --push
expect "a real run fails" test "$status" != 0
expect "... naming the commit from origin" has "Hotfix pushed to release"
expect "... with the way back here" has "git branch -f release $(short "$work" "$start")"
expect "... and on origin" has "(on origin too: git push --force-with-lease origin $(short "$work" "$start"):refs/heads/release)"
expect "... changes nothing" test "$(snapshot "$work")" = "$before"
expect "... and pushes nothing" test "$(origin_refs)" = "$origin0"
hint=$(sed -n 's/.*(on origin too: \(git push [^)]*\)).*/\1/p' <<<"$out")
(cd -- "$work" && eval "$hint") >/dev/null 2>&1
expect "the hint puts origin's release back" test "$(sha "$origin" release)" = "$start"
rel "$work" patch --yes --push
expect "then it releases" test "$status/$(sha "$origin" v0.3.6)" = "0/$(sha "$origin" release)"
expect "... release is main" same "$origin" release "$origin" main

echo "--- a release branch made of merges (as v0.3.6 and v0.3.7 were) is refused and put back"
fixture merges
commit "$work" .github/release-notes.md '* Poprawka (0.3.6)' "Update release notes for v0.3.6"
bump_version "$work" 0.3.6
main6=$(sha "$work" main)
git -C "$work" switch -q release
git -C "$work" merge -q --no-ff -m "Merge main into release for v0.3.6" main
git -C "$work" tag -a v0.3.6 -m "Brulion 0.3.6"
git -C "$work" switch -q main
git -C "$work" push -q origin main release v0.3.6
merge6=$(sha "$work" release)
other merges-other # a clone that keeps the merge as its local release
git -C "$other" branch -q --track release origin/release
commit "$work" fix.txt 'po 0.3.6' "Fix after v0.3.6"
before=$(snapshot "$work") origin0=$(origin_refs)
rel "$work" patch --yes --push
expect "a real run fails" test "$status" != 0
expect "... naming the merge" has "release has 1 commit that main lacks"
expect "... by its message" has "Merge main into release for v0.3.6"
expect "... and the way back to main's \"Release v0.3.6\"" has "Put release back at $(short "$work" "$main6") \"Release v0.3.6\", the last commit of main it has: git branch -f release $(short "$work" "$main6")"
expect "... on origin too" has "(on origin too: git push --force-with-lease origin $(short "$work" "$main6"):refs/heads/release)"
expect "... changes nothing" test "$(snapshot "$work")" = "$before"
expect "... and pushes nothing" test "$(origin_refs)" = "$origin0"
fix=$(sed -n 's/.*the last commit of main it has: \(git branch -f release [0-9a-f]*\).*/\1/p' <<<"$out")
hint=$(sed -n 's/.*(on origin too: \(git push [^)]*\)).*/\1/p' <<<"$out")
(cd -- "$work" && eval "$fix" && eval "$hint") >/dev/null 2>&1
expect "the way back puts release at main's commit" test "$(sha "$work" release)" = "$main6"
expect "... on origin too" test "$(sha "$origin" release)" = "$main6"
expect "... and leaves the tag v0.3.6 on the merge" test "$(sha "$origin" v0.3.6)" = "$merge6"
rel "$work" --dry-run patch
expect "unchanged notes: compared with release's commit, which has no tag" has ".github/release-notes.md has not changed since $(short "$work" "$main6") \"Release v0.3.6\""
commit "$work" .github/release-notes.md '* Druga (0.3.7)' "Update release notes for v0.3.7"
rel "$work" patch --yes --push
expect "then v0.3.7 is released" test "$status/$(sha "$origin" v0.3.7)" = "0/$(sha "$work" main)"
expect "... fast-forwarding release from main's \"Release v0.3.6\"" has "release: fast-forwards from $(short "$work" "$main6") to main's \"Release v0.3.7\""
expect "... release is main" same "$origin" release "$origin" main
expect "... without the merge" release_in_main "$origin"
expect "... and v0.3.6 still on the merge" test "$(sha "$origin" v0.3.6)" = "$merge6"
git -C "$other" pull -q --ff-only
commit "$other" .github/release-notes.md '* Trzecia (0.3.8)' "Update release notes for v0.3.8"
before=$(snapshot "$other") origin0=$(origin_refs)
rel "$other" patch --yes --push
expect "a clone whose release still is the merge refuses: diverged" has "the local release and origin/release have diverged"
expect "... with the way out" has "git branch -f release origin/release"
expect "... changing nothing" test "$(snapshot "$other")" = "$before"
expect "... and pushing nothing" test "$(origin_refs)" = "$origin0"
git -C "$other" branch -q -f release origin/release
rel "$other" patch --yes --push
expect "after git branch -f release origin/release it releases" test "$status/$(sha "$origin" v0.3.8)" = "0/$(sha "$origin" release)"

echo "--- before main took v0.3.5 over: refused until main has release's commits"
fixture legacy legacy
rel "$work" patch --yes
expect "a real run fails" test "$status" != 0
expect "... naming v0.3.5's commits" has "Release v0.3.5"
expect "... both" has "Update release notes for v0.3.5"
expect "... not with a tag error" lacks "already exists"
git -C "$work" merge -q --no-edit release
rel "$work" patch --yes
expect "after git merge release on main it releases" test "$status" = 0
expect "... 0.3.5 -> 0.3.6" has "Brulion 0.3.5 -> 0.3.6 (tag v0.3.6, from main)"
expect "... fast-forwarding release to main" test "$(sha "$work" release)" = "$(sha "$work" main)"
expect "... from v0.3.5" ancestor "$work" "$start" release

echo "--- release already at main (fast-forwarded by hand) is fine"
fixture at-main
git -C "$work" branch -q -f release main
commit "$work" .github/release-notes.md '* Poprawka (0.3.6)' "Update release notes for v0.3.6"
rel "$work" patch --yes --push
expect "the release succeeds" test "$status/$(sha "$origin" v0.3.6)" = "0/$(sha "$work" main)"
expect "... release is main" same "$origin" release "$origin" main

echo "--- release checked out in another worktree is refused"
fixture checkout
git -C "$work" worktree add -q "$tmp/checkout/release-checkout" release
before=$(snapshot "$work")
rel "$work" patch --yes
expect "a real run fails" test "$status" != 0
expect "... naming the checkout" has "release-checkout: moving the branch would leave that checkout behind"
expect "... changes nothing" test "$(snapshot "$work")" = "$before"
expect "... and leaves that checkout clean" test -z "$(git -C "$tmp/checkout/release-checkout" status --porcelain)"
git -C "$work" worktree remove "$tmp/checkout/release-checkout"
# A dry run in a checkout of release does not count that one (git lists it with the path
# resolved, also when it was added through a symbolic link, like --show-toplevel).
ln -s -- "$tmp/checkout" "$tmp/checkout-link"
git -C "$work" worktree add -q "$tmp/checkout-link/via-link" release
rel "$tmp/checkout-link/via-link" --dry-run patch
expect "a dry run in the release checkout itself does not count it" lacks "is checked out in"
git -C "$work" worktree remove "$tmp/checkout-link/via-link"
rel "$work" patch --yes
expect "once it is gone it releases" test "$status/$(sha "$work" v0.3.6)" = "0/$(sha "$work" release)"
expect "... release is main" same "$work" release "$work" main

echo "--- pre-releases, and versions that are already recorded"
fixture rc
commit "$work" .github/release-notes.md '* Wydanie testowe' "Update release notes for v0.4.0-rc.1"
rel "$work" 0.4.0-rc.1 --yes --push
expect "rc.1 succeeds" test "$status" = 0
expect "... with \"Release v0.4.0-rc.1\" on main" test "$(subject "$work" main)" = "Release v0.4.0-rc.1"
expect "... which records 0.4.0" test "$(version_on "$work" main)" = 0.4.0
expect "... and its tag on that commit" same "$origin" v0.4.0-rc.1 "$work" main
expect "... which release is too" same "$work" release "$work" main
commit "$work" fix.txt 'poprawka do rc' "Fix for rc.2"
main0=$(sha "$work" main) release0=$(sha "$work" release)
rel "$work" 0.4.0-rc.2 --yes --push
expect "rc.2 makes no version commit" has "rust/Cargo.toml already has 0.4.0: no version commit"
expect "... main stays" test "$(sha "$work" main)" = "$main0"
expect "... release fast-forwards to main's fix" test "$(sha "$work" release)" = "$main0"
expect "... as it says" has "release: fast-forwards from $(short "$work" "$release0") to main's $(short "$work" "$main0") \"Fix for rc.2\" (1 commit of main) and tags it v0.4.0-rc.2"
expect "... tagged rc.2 there and pushed" same "$origin" v0.4.0-rc.2 "$work" main
expect "... with release" same "$origin" release "$work" release
before=$(snapshot "$work")
rel "$work" patch --yes
expect "patch while 0.4.0 has only pre-releases is refused" has "0.4.0 has pre-releases (v0.4.0-rc.1 v0.4.0-rc.2) but no release: patch would skip it for 0.4.1"
expect "... naming the way out" has "release it with: scripts/release.sh 0.4.0"
expect "... changing nothing" test "$(snapshot "$work")" = "$before"
# Release does not move now: a checkout of it elsewhere is no obstacle.
git -C "$work" worktree add -q "$tmp/rc/release-checkout" release
release0=$(sha "$work" release)
rel "$work" 0.4.0 --yes --push
expect "the final release succeeds (release checked out elsewhere, but not moving)" test "$status" = 0
expect "... says release is there already" has "release: is at main's $(short "$work" "$main0") \"Fix for rc.2\" already: tags it v0.4.0"
expect "... moves nothing" test "$(sha "$work" release)" = "$release0"
expect "... and adds no commit on main" test "$(sha "$work" main)" = "$main0"
expect "... tags rc.2's commit" same "$work" v0.4.0 "$work" v0.4.0-rc.2
expect "... on origin too" same "$origin" v0.4.0 "$origin" release
expect "... which is main" same "$origin" v0.4.0 "$origin" main
git -C "$work" worktree remove "$tmp/rc/release-checkout"
before=$(snapshot "$work")
rel "$work" 0.4.0-rc.3 --yes
expect "a pre-release after the final one is refused" test "$status" != 0
expect "... as too late" has "v0.4.0 is already released"
expect "... changing nothing" test "$(snapshot "$work")" = "$before"
rel "$work" --dry-run patch
expect "once 0.4.0 is released, patch is fine" lacks "pre-releases"
rel "$work" v0.4.1-rc.1 --yes
expect "a leading v is accepted" same "$work" v0.4.1-rc.1 "$work" release
expect "... and the pre-release bumps to 0.4.1" test "$(subject "$work" main)/$(version_on "$work" main)" = "Release v0.4.1-rc.1/0.4.1"
expect "... on main's head" same "$work" v0.4.1-rc.1 "$work" main
expect "release has no merge since v0.3.5" no_merge_since "$work" "$start"

echo "--- versions and tags that cannot be released"
fixture versions
before=$(snapshot "$work")
rel "$work" 0.3.4 --yes
expect "an older version is refused" has "0.3.4 is older than the current version 0.3.5"
rel "$work" 0.1000.0 --yes
expect "minor 1000 is refused" has "minor and patch must be below 1000"
rel "$work" 210.0.0 --yes
expect "major 210 is refused (its versionCodes pass Android's limit)" has "major must be below 210"
rel "$work" 0.3.5 --yes
expect "an existing tag is refused" has "tag v0.3.5 already exists"
rel "$work" 1.0 --yes
expect "a malformed version is refused" has "not a version X.Y.Z[-pre]: 1.0"
other versions-other
git -C "$other" tag -a v0.3.6 -m "Elsewhere"
git -C "$other" push -q origin v0.3.6
rel "$work" patch --yes --push
expect "a tag only on origin is refused" has "tag v0.3.6 already exists on origin"
expect "none of these changes anything" test "$(snapshot "$work")" = "$before"

echo "--- a failed step undoes the whole run"
fixture fail
other fail-other
commit "$work" .github/release-notes.md '* Poprawka (0.3.6)' "Update release notes for v0.3.6"
before=$(snapshot "$work") origin0=$(origin_refs)
hook "$work" pre-commit 'exit 1'
rel "$work" patch --yes --push
expect "a refused version commit fails the run" test "$status" != 0
expect "... saying where" has 'release.sh failed while committing "Release v0.3.6" on main.'
expect "... and that main is back" has "Undone: put main back at"
expect "... leaving everything as before" test "$(snapshot "$work")" = "$before"
expect "... on a clean main" on_main_clean "$work"
expect "... pushing nothing" test "$(origin_refs)" = "$origin0"
rm -- "$work/.git/hooks/pre-commit"
# $1 is the hook's own argument (the transaction's state).
# shellcheck disable=SC2016
hook "$work" reference-transaction '[[ $1 != prepared ]] || ! grep " refs/tags/v0.3.6$" >/dev/null'
rel "$work" patch --yes --push
expect "a tag that cannot be made fails the run after release moved" test "$status" != 0
expect "... saying where" has "release.sh failed while tagging"
expect "... putting release back" has "Undone: put release back at $(short "$work" "$start")."
expect "... and the version commit" has "Undone: put main back at"
expect "... leaving everything as before" test "$(snapshot "$work")" = "$before"
expect "... on a clean main" on_main_clean "$work"
expect "... pushing nothing" test "$(origin_refs)" = "$origin0"
rm -- "$work/.git/hooks/reference-transaction"
# Origin refuses the push (a server-side hook): the atomic push changes nothing there.
hook "$origin" pre-receive 'cat >/dev/null; echo "odrzucone przez serwer" >&2; exit 1'
rel "$work" patch --yes --push
expect "a push refused by origin fails the run" test "$status" != 0
expect "... saying origin is unchanged" has "release.sh failed while pushing to origin (origin is unchanged: the push is atomic)."
expect "... with origin's reason" has "odrzucone przez serwer"
expect "... undoing the tag" has "Undone: deleted the tag v0.3.6."
expect "... putting release back" has "Undone: put release back at $(short "$work" "$start")."
expect "... and main" has "Undone: put main back at $(short "$work" main)"
expect "... leaving everything as before" test "$(snapshot "$work")" = "$before"
expect "... on a clean main" on_main_clean "$work"
expect "... and origin as it was" test "$(origin_refs)" = "$origin0"
rm -- "$origin/hooks/pre-receive"
# The tag appears on origin after the checks: pushed from elsewhere just before this push.
hook "$work" pre-push "cat >/dev/null
unset \$(git rev-parse --local-env-vars)
git -C '$other' tag -a v0.3.6 -m Elsewhere && git -C '$other' push -q origin refs/tags/v0.3.6"
rel "$work" patch --yes --push
expect "a rejected push fails the run" test "$status" != 0
expect "... saying origin is unchanged" has "release.sh failed while pushing to origin (origin is unchanged: the push is atomic)."
expect "... undoing the tag" has "Undone: deleted the tag v0.3.6."
expect "... release's move" has "Undone: put release back at"
expect "... and the version commit" has "Undone: put main back at"
expect "... leaving everything as before" test "$(snapshot "$work")" = "$before"
expect "... on a clean main" on_main_clean "$work"
expect "origin's main did not move" same "$origin" main "$work" origin/main
expect "... nor its release (atomic push)" test "$(sha "$origin" release)" = "$start"
expect "... it has only the tag from elsewhere" same "$origin" v0.3.6 "$other" main
rm -- "$work/.git/hooks/pre-push"
rel "$work" patch --yes --push
expect "run again it refuses the tag on origin" has "tag v0.3.6 already exists on origin"
expect "... before changing anything" test "$(snapshot "$work")" = "$before"
git -C "$origin" tag -d v0.3.6 >/dev/null
rel "$work" patch --yes --push
expect "once that tag is gone it releases" test "$status/$(sha "$origin" v0.3.6)" = "0/$(sha "$work" release)"
expect "... release is main" same "$origin" release "$origin" main

echo "--- a missing, a stale and a diverged local release branch"
fixture stale
other stale-other
commit "$other" .github/release-notes.md '* Z innego komputera (0.3.6)' "Update release notes for v0.3.6"
rel "$other" patch --yes --push
expect "a clone without a local release releases" test "$status" = 0
expect "... creating it from origin/release" has "release: the local branch release is created from origin/release"
expect "... tracking it" test "$(git -C "$other" rev-parse --abbrev-ref 'release@{upstream}')" = origin/release
expect "... and fast-forwarding it to main" same "$other" release "$other" main
expect "... from origin's release" has "release: fast-forwards from $(short "$other" "$start") to main's \"Release v0.3.6\""
expect "... pushed" same "$origin" release "$other" release
git -C "$work" pull -q --ff-only
commit "$work" .github/release-notes.md '* Następna (0.3.7)' "Update release notes for v0.3.7"
expect "here the local release is behind" test "$(sha "$work" release)" = "$start"
rel "$work" patch --yes --push
expect "the next release succeeds" test "$status" = 0
expect "... fast-forwarding release to origin/release first" has "release: the local release is fast-forwarded to origin/release"
expect "... then on to main" has "release: fast-forwards from $(short "$work" "$(sha "$other" release)") to main's \"Release v0.3.7\""
expect "... release is main" same "$work" release "$work" main
expect "... and is pushed" same "$origin" release "$work" release
# Diverged: a commit of its own made here on release but never pushed, while origin's release
# moved on.
git -C "$work" update-ref refs/heads/release "$(git -C "$work" commit-tree -p release -m "Unpushed commit" "release^{tree}")"
git -C "$other" pull -q --ff-only
commit "$other" .github/release-notes.md '* Jeszcze (0.3.8)' "Update release notes for v0.3.8"
rel "$other" patch --yes --push
git -C "$work" pull -q --ff-only
before=$(snapshot "$work") origin0=$(origin_refs)
rel "$work" patch --yes --push
expect "a diverged release is refused" has "the local release and origin/release have diverged"
expect "... with the way out" has "when the local one is wrong: git branch -f release origin/release"
expect "... changing nothing" test "$(snapshot "$work")" = "$before"
expect "... and pushing nothing" test "$(origin_refs)" = "$origin0"
git -C "$work" branch -q -f release origin/release
commit "$work" .github/release-notes.md '* Ostatnia (0.3.9)' "Update release notes for v0.3.9"
rel "$work" patch --yes --push
expect "after git branch -f release origin/release it releases" test "$status/$(sha "$origin" v0.3.9)" = "0/$(sha "$origin" release)"
expect "... release is main" same "$origin" release "$origin" main

echo "--- unchanged release notes are pointed out: those of release's commit, the last release"
fixture notes
rel "$work" --dry-run patch
expect "notes unchanged since v0.3.5" has ".github/release-notes.md has not changed since v0.3.5"
commit "$work" .github/release-notes.md '* Nowość (0.3.6)' "Update release notes for v0.3.6"
rel "$work" --dry-run patch
expect "changed notes: no warning" lacks "has not changed"
rel "$work" patch --yes --push
commit "$work" fix.txt 'kolejna' "Next fix on main"
rel "$work" --dry-run patch
expect "after v0.3.6: unchanged since v0.3.6 (release's commit, on main too)" has ".github/release-notes.md has not changed since v0.3.6"

echo "--- with a news section only its news count, not the summary line under it"
fixture news
news_notes() { # <clone> <EN news> <EN summary> <PL news> <PL summary> <DE news> <DE summary>
  # Rewrites the notes with English, Polish and German news sections (Polish and German in
  # <details>, as the real notes have them).
  printf '%s\n' '**Brulion {{VERSION}}** — notes' '' "**What's new in {{VERSION}}**" '' "$2" '' "$3" '' \
    '**Highlights**' '' '* Outlines and a journal' '' '<details>' '<summary>Po polsku</summary>' '' \
    '**Nowości w {{VERSION}}**' '' "$4" '' "$5" '' '**Najważniejsze**' '' '* Konspekty i dziennik' '' \
    '</details>' '' '<details>' '<summary>Auf Deutsch</summary>' '' \
    '**Neu in {{VERSION}}**' '' "$6" '' "$7" '' '**Wichtigste Funktionen**' '' '* Gliederung und Journal' '' \
    '</details>' >"$1/.github/release-notes.md"
  git -C "$1" commit -q -am "Update release notes"
}
news_notes "$work" '* Clock (0.3.6)' 'From version 0.3.5: pictures.' \
  '* Zegar (0.3.6)' 'Z wersji 0.3.5: obrazy.' \
  '* Uhr mit Übung (0.3.6)' 'Aus Version 0.3.5: Bilder.'
rel "$work" patch --yes --push
expect "a release with news sections" test "$status" = 0
news_notes "$work" '* Clock (0.3.6)' 'From version 0.3.6: a clock. From version 0.3.5: pictures.' \
  '* Zegar (0.3.6)' 'Z wersji 0.3.6: zegar. Z wersji 0.3.5: obrazy.' \
  '* Uhr mit Übung (0.3.6)' 'Aus Version 0.3.6: eine Uhr. Aus Version 0.3.5: Bilder.'
rel "$work" --dry-run patch
expect "only the summaries changed: still unchanged news" has ".github/release-notes.md has not changed since v0.3.6"
news_notes "$work" '* Clock (0.3.6)' 'From version 0.3.6: a clock. From version 0.3.5: pictures.' \
  '* Statusy zadań (0.3.7)' 'Z wersji 0.3.6: zegar. Z wersji 0.3.5: obrazy.' \
  '* Uhr mit Übung (0.3.6)' 'Aus Version 0.3.6: eine Uhr. Aus Version 0.3.5: Bilder.'
rel "$work" --dry-run patch
expect "new Polish news: no warning" lacks "has not changed"
news_notes "$work" '* Task statuses (0.3.7)' 'From version 0.3.6: a clock. From version 0.3.5: pictures.' \
  '* Zegar (0.3.6)' 'Z wersji 0.3.6: zegar. Z wersji 0.3.5: obrazy.' \
  '* Uhr mit Übung (0.3.6)' 'Aus Version 0.3.6: eine Uhr. Aus Version 0.3.5: Bilder.'
rel "$work" --dry-run patch
expect "new English news: no warning" lacks "has not changed"
news_notes "$work" '* Clock (0.3.6)' 'From version 0.3.6: a clock. From version 0.3.5: pictures.' \
  '* Zegar (0.3.6)' 'Z wersji 0.3.6: zegar. Z wersji 0.3.5: obrazy.' \
  '* Aufgabenstatus für Größe (0.3.7)' 'Aus Version 0.3.6: eine Uhr. Aus Version 0.3.5: Bilder.'
rel "$work" --dry-run patch
expect "new German news: no warning" lacks "has not changed"

echo "--- concise English-only notes: a download table ends the news section"
fixture concise-notes
for locale in en-US pl de; do
  mkdir -p "$work/fastlane/metadata/android/$locale"
  printf 'Brulion\n' >"$work/fastlane/metadata/android/$locale/title.txt"
done
concise_notes() { # <clone> <news bullet> <cli count> [post-table bullet]
  {
    cat <<EOF
**Brulion {{VERSION}}** — Markdown notes that work offline.

**What's new in {{VERSION}}**

$2

| Platform | Download |
|---|---|
| Command line (\`brulion-cli\`, $3 commands) | \`brulion-cli-{{FILE_VERSION}}-linux-x86_64.tar.gz\` |
EOF
    [[ -z ${4-} ]] || printf '\n%s\n' "$4"
    cat <<'EOF'

**Installation**

* **Linux:** install the package.

SHA-256 checksums: `SHA256SUMS.txt` (`sha256sum -c SHA256SUMS.txt --ignore-missing`).
EOF
  } >"$1/.github/release-notes.md"
  git -C "$1" add -A
  git -C "$1" commit -q -m "Update concise release notes"
}
concise_notes "$work" '* **Auto-start** — picks an agent.' 187 '* **After table** — must not leak into fastlane.'
rel "$work" patch --yes --push
expect "concise English-only notes release succeeds" test "$status" = 0
expect "... English fastlane changelog has only the news bullet" test "$(git -C "$work" show main:fastlane/metadata/android/en-US/changelogs/30060.txt)" = "What's new in 0.3.6:
• Auto-start

Full release notes: https://github.com/janusz-bit/brulion/releases/tag/v0.3.6"
expect "... Polish fastlane changelog uses the English bullet under its Polish heading" test "$(git -C "$work" show main:fastlane/metadata/android/pl/changelogs/30060.txt)" = "Nowości w 0.3.6:
• Auto-start

Pełny opis: https://github.com/janusz-bit/brulion/releases/tag/v0.3.6"
expect "... German fastlane changelog uses the English bullet under its German heading" test "$(git -C "$work" show main:fastlane/metadata/android/de/changelogs/30060.txt)" = "Neu in 0.3.6:
• Auto-start

Vollständige Versionshinweise: https://github.com/janusz-bit/brulion/releases/tag/v0.3.6"
concise_notes "$work" '* **Auto-start** — picks an agent.' 190
rel "$work" --dry-run patch
expect "editing only the download table after What's new still warns about unchanged news" has ".github/release-notes.md has not changed since v0.3.6"
concise_notes "$work" '* **Worktrees** — isolated per thread.' 190
rel "$work" --dry-run patch
expect "editing the What's new bullet clears the warning" lacks "has not changed"

echo "--- the documentation's list of changes needs a section for the release"
fixture changelog
mkdir -p "$work/docs/guide"
commit "$work" 'docs/guide/Lista zmian.md' '## 0.3.5 — 21 października 2026' "List the changes of 0.3.5"
rel "$work" --dry-run patch
expect "no section for 0.3.6: pointed out" has 'Lista zmian.md has no section "## 0.3.6"'
commit "$work" 'docs/guide/Lista zmian.md' '## 0.3.6 — 22 października 2026' "List the changes of 0.3.6"
rel "$work" --dry-run patch
expect "a section for 0.3.6: no warning" lacks 'has no section'
# A long list after the section: the search stops at the section while git is still writing,
# which must not count as a missing section (SIGPIPE under pipefail).
yes 'Starsza zmiana z długim opisem, żeby lista była dłuższa niż bufor potoku.' |
  head -c 2000000 >>"$work/docs/guide/Lista zmian.md" || true
commit "$work" 'docs/guide/Lista zmian.md' '' "List older changes"
rel "$work" --dry-run patch
expect "a section above a long list: no warning" lacks 'has no section'
rel "$work" --dry-run 0.4.0-rc.1
expect "a pre-release needs no section" lacks 'has no section'
# The Polish guide in its own folder (guide/pl/): checked there too.
mkdir -p "$work/docs/guide/pl"
git -C "$work" mv 'docs/guide/Lista zmian.md' 'docs/guide/pl/Lista zmian.md'
git -C "$work" commit -q -m "The Polish guide in guide/pl"
rel "$work" --dry-run 0.3.7
expect "guide/pl: no section for 0.3.7, pointed out" has 'docs/guide/pl/Lista zmian.md has no section "## 0.3.7"'
rel "$work" --dry-run patch
expect "... a section for 0.3.6 there: no warning" lacks 'has no section'
# The English guide's changelog (guide/en/Changelog.md) next to it: checked as well.
mkdir -p "$work/docs/guide/en"
commit "$work" 'docs/guide/en/Changelog.md' '## 0.3.5 — October 21, 2026' "The English changelog"
rel "$work" --dry-run patch
expect "guide/en: no section for 0.3.6, pointed out" has 'docs/guide/en/Changelog.md has no section "## 0.3.6"'
expect "... the Polish one has it" lacks 'Lista zmian.md has no section'
commit "$work" 'docs/guide/en/Changelog.md' '## 0.3.6 — October 22, 2026' "List the changes of 0.3.6 in English"
rel "$work" --dry-run patch
expect "... both have it: no warning" lacks 'has no section'
# The German one (guide/de/Änderungsprotokoll.md): checked as well.
mkdir -p "$work/docs/guide/de"
commit "$work" 'docs/guide/de/Änderungsprotokoll.md' '## 0.3.5 — 21. Oktober 2026' "The German changelog"
rel "$work" --dry-run patch
expect "guide/de: no section for 0.3.6, pointed out" has 'docs/guide/de/Änderungsprotokoll.md has no section "## 0.3.6"'
commit "$work" 'docs/guide/de/Änderungsprotokoll.md' '## 0.3.6 — 22. Oktober 2026' "List the changes of 0.3.6 in German"
rel "$work" --dry-run patch
expect "... all three have it: no warning" lacks 'has no section'

echo "--- a dirty working tree, an unreachable origin"
fixture misc
printf '%s\n' 'niezapisane' >>"$work/fix.txt"
rel "$work" patch --yes
expect "uncommitted changes are refused" has "error: the working tree has uncommitted changes"
rel "$work" --dry-run patch
expect "... a dry run on main warns about them" succeeds_with "A real run refuses"
git -C "$work" checkout -q -- fix.txt
git -C "$work" remote set-url origin "$tmp/misc/nowhere.git"
before=$(snapshot "$work")
rel "$work" patch --yes --push
expect "--push without a reachable origin is refused" has "--push: origin is not reachable"
expect "... before changing anything" test "$(snapshot "$work")" = "$before"
rel "$work" patch --yes
expect "without --push it releases locally" test "$status/$(sha "$work" v0.3.6)" = "0/$(sha "$work" release)"
expect "... after a warning" has "warning: origin is not reachable"
git -C "$work" remote set-url origin "$origin"
commit "$work" .github/release-notes.md '* Następna (0.3.7)' "Update release notes for v0.3.7"
rel "$work" patch --yes --push
expect "the next release with --push succeeds" test "$status/$(sha "$origin" v0.3.7)" = "0/$(sha "$work" release)"
expect "... sending release's unpushed commits along" ancestor "$origin" "$(sha "$work" v0.3.6)" release
expect "... release is main" same "$origin" release "$origin" main
expect "... but says v0.3.6's tag stays here" has "they carry the tags v0.3.6, which this run does not push (git push origin v0.3.6)"

# One changelog per locale, named by the versionCode of the version's universal package (the
# .aab): (major*1000000 + minor*1000 + patch) * 10. The APKs' own codes end in their ABI's digit
# (scripts/tauri-android-helpers.py); scripts/fdroid-repo.sh gives each of them this text.
echo "--- the fastlane changelogs of the release's versionCode (F-Droid, IzzyOnDroid)"
fixture fastlane
rel "$work" --dry-run patch
expect "without fastlane/metadata/android there is none" lacks "fastlane"
for locale in en-US pl de; do
  mkdir -p "$work/fastlane/metadata/android/$locale"
  printf 'Brulion\n' >"$work/fastlane/metadata/android/$locale/title.txt"
done
english_news() { # the English part of the notes below, up to the Polish <details>
  cat <<'EOF'
**Brulion {{VERSION}}** — notes

**What's new in {{VERSION}}**

* **A clock with `⏰`** — reminders ring.
* Faster [[Search|searching]] in the [[Journal]] and [links](https://example.invalid/a) — diacritics optional.
- **Tables** that sort
  * an indented bullet does not count

From version 0.3.5: a clock.

**Highlights**

* A journal page for every day

<details>
<summary>Po polsku</summary>

EOF
}
german_news() { # the German <details> part of the notes below
  cat <<'EOF'

<details>
<summary>Auf Deutsch</summary>

**Brulion {{VERSION}}** — Notizen

**Neu in {{VERSION}}**

* **Eine Uhr mit `⏰`** — Erinnerungen klingeln.
* Schnelleres [[Suche|Suchen]] im [[Journal]] und [Links](https://example.invalid/a) — auch ohne Umlaute.
- **Größe, Übung und Öl (äöüß)** in Tabellen
  * ein eingerückter Punkt zählt nicht

Aus Version 0.3.5: eine Uhr.

**Wichtigste Funktionen**

* Ein Journal für jeden Tag

</details>
EOF
}
{
  english_news
  cat <<'EOF'
**Brulion {{VERSION}}** — notatki

**Nowości w {{VERSION}}**

* **Zegar z `⏰`** — przypomnienia dzwonią.
* Szybsze [[Wyszukiwanie|szukanie]] w [[Dziennik]]u i [linkach](https://example.invalid/a) — także bez polskich znaków.
- **Zażółć gęślą jaźń** w tabelach
  * wcięty punkt się nie liczy

Z wersji 0.3.5: zegar.

**Najważniejsze**

* Dziennik na każdy dzień

</details>
EOF
  german_news
} >"$work/.github/release-notes.md"
git -C "$work" add -A
git -C "$work" commit -q -m "Update release notes for v0.3.6, fastlane texts"
pl=fastlane/metadata/android/pl/changelogs/30060.txt en=fastlane/metadata/android/en-US/changelogs/30060.txt de=fastlane/metadata/android/de/changelogs/30060.txt
before=$(snapshot "$work")
rel "$work" --dry-run patch
expect "a dry run names all three changelogs of versionCode 30060 (0.3.6, the ABI digit 0)" has "fastlane: $pl:"
expect "... the English one too" has "fastlane: $en:"
expect "... the German one too" has "fastlane: $de:"
expect "... with the texts it writes" has "| • Zegar z ⏰"
expect "... in English" has "| • A clock with ⏰"
expect "... and in German (with umlauts)" has "| • Größe, Übung und Öl (äöüß)"
expect "... with the German heading and link" has "| Vollständige Versionshinweise: https://github.com/janusz-bit/brulion/releases/tag/v0.3.6"
expect "... saying the commit has them" has "updates rust/Cargo.toml to 0.3.6, writes the fastlane changelogs and commits \"Release v0.3.6\""
expect "... and changes nothing" test "$(snapshot "$work")" = "$before"
rel "$work" patch --yes
expect "the release succeeds" test "$status" = 0
expect "... with all three changelogs in \"Release v0.3.6\", one per locale (none per ABI)" test "$(git -C "$work" show --format= --name-only main | sort | paste -sd ' ' -)" = "$de $en $pl rust/Cargo.toml"
expected_pl='Nowości w 0.3.6:
• Zegar z ⏰
• Szybsze szukanie w Dzienniku i linkach
• Zażółć gęślą jaźń

Pełny opis: https://github.com/janusz-bit/brulion/releases/tag/v0.3.6'
expect "... the Polish one lists the news' leads" test "$(git -C "$work" show "main:$pl")" = "$expected_pl"
expected_en="What's new in 0.3.6:
• A clock with ⏰
• Faster searching in the Journal and links
• Tables

Full release notes: https://github.com/janusz-bit/brulion/releases/tag/v0.3.6"
expect "... the English one lists the English news' leads" test "$(git -C "$work" show "main:$en")" = "$expected_en"
expected_de='Neu in 0.3.6:
• Eine Uhr mit ⏰
• Schnelleres Suchen im Journal und Links
• Größe, Übung und Öl (äöüß)

Vollständige Versionshinweise: https://github.com/janusz-bit/brulion/releases/tag/v0.3.6'
expect "... the German one lists the German news' leads" test "$(git -C "$work" show "main:$de")" = "$expected_de"
expect "... the Polish one has neither English nor German news" test "$(git -C "$work" show "main:$pl" | grep -Ec 'clock|Uhr')" = 0
expect "... nor the English one Polish or German news" test "$(git -C "$work" show "main:$en" | grep -Ec 'Zegar|Uhr')" = 0
expect "... nor the German one English or Polish news" test "$(git -C "$work" show "main:$de" | grep -Ec 'clock|Zegar')" = 0
expect "... on a clean main" on_main_clean "$work"

rel "$work" 0.4.0-rc.1 --yes
pl=fastlane/metadata/android/pl/changelogs/40000.txt en=fastlane/metadata/android/en-US/changelogs/40000.txt de=fastlane/metadata/android/de/changelogs/40000.txt
expect "a pre-release writes its version's changelogs (versionCode 40000)" test "$(git -C "$work" show --format= --name-only main | grep -c 'changelogs/40000\.txt$')" = 3
expect "... pointing to the final release" has "| Full release notes: https://github.com/janusz-bit/brulion/releases/tag/v0.4.0"
expect "... in German too" has "| Vollständige Versionshinweise: https://github.com/janusz-bit/brulion/releases/tag/v0.4.0"
main0=$(sha "$work" main)
commit "$work" fix.txt 'poprawka do rc' "Fix for rc.2"
rel "$work" 0.4.0-rc.2 --yes
expect "the next pre-release with the same notes makes no commit" test "$(subject "$work" main)/$(sha "$work" main~1)" = "Fix for rc.2/$main0"
expect "... as it says" has "rust/Cargo.toml already has 0.4.0: no version commit"
expect "... and tags the fix" same "$work" v0.4.0-rc.2 "$work" main
# Longer Polish news (the English and German ones unchanged): what does not fit in 500 characters
# ends in "• …"; a failed run puts the changelog back as it was.
{
  english_news
  printf '%s\n' '**Nowości w {{VERSION}}**' ''
  for i in $(seq 1 40); do printf '* **Nowość numer %d z polskimi znakami: ąćęłńóśźż** — opis\n' "$i"; done
  printf '\n%s\n' '</details>'
  german_news
} >"$work/.github/release-notes.md"
git -C "$work" commit -q -am "Update release notes for v0.4.0"
before=$(snapshot "$work")
old_pl=$(git -C "$work" show "main:$pl")
hook "$work" pre-commit 'exit 1'
rel "$work" 0.4.0 --yes
expect "a refused commit of the changelogs fails the run" has 'release.sh failed while committing "Release v0.4.0" on main.'
expect "... putting the changelog back" test "$(cat "$work/$pl")" = "$old_pl"
expect "... leaving everything as before" test "$(snapshot "$work")" = "$before"
expect "... on a clean main" on_main_clean "$work"
rm -- "$work/.git/hooks/pre-commit"
rel "$work" 0.4.0 --yes
expect "the final release commits only the changed Polish changelog" test "$(subject "$work" main)/$(git -C "$work" show --format= --name-only main)" = "Release v0.4.0/$pl"
expect "... saying so" has "rust/Cargo.toml already has 0.4.0; writes the fastlane changelogs and commits \"Release v0.4.0\""
expect "... at most 500 bytes" test "$(wc -c <"$work/$pl")" -le 500
expect "... but close to it" test "$(wc -c <"$work/$pl")" -gt 400
expect "... the news that do not fit end in \"• …\"" grep -qx '• …' "$work/$pl"
expect "... the first news is there" grep -qx '• Nowość numer 1 z polskimi znakami: ąćęłńóśźż' "$work/$pl"
expect "... the last is not" test "$(grep -c 'numer 40' "$work/$pl")" = 0
expect "... nor the link missing" test "$(tail -n 1 "$work/$pl")" = "Pełny opis: https://github.com/janusz-bit/brulion/releases/tag/v0.4.0"

# A changelog the run would write that is in the working tree but not committed is refused.
commit "$work" .github/release-notes.md '* Jeszcze jedna (0.4.1)' "Update release notes for v0.4.1"
mkdir -p "$work/fastlane/metadata/android/pl/changelogs"
printf 'ręcznie\n' >"$work/fastlane/metadata/android/pl/changelogs/40010.txt"
before=$(snapshot "$work")
rel "$work" patch --yes
expect "an uncommitted changelog of the version is refused" has "error: fastlane/metadata/android/pl/changelogs/40010.txt is not committed"
expect "... changing nothing" test "$(snapshot "$work")" = "$before"
rm -- "$work/fastlane/metadata/android/pl/changelogs/40010.txt"
# A new changelogs directory goes again when the run fails.
git -C "$work" rm -q -r fastlane/metadata/android/en-US/changelogs
git -C "$work" commit -q -m "No English changelogs"
before=$(snapshot "$work")
hook "$work" pre-commit 'exit 1'
rel "$work" patch --yes
expect "a failed run removes the changelogs directory it made" test ! -e "$work/fastlane/metadata/android/en-US/changelogs"
expect "... leaving everything as before" test "$(snapshot "$work")" = "$before"
expect "... on a clean main" on_main_clean "$work"
rm -- "$work/.git/hooks/pre-commit"
# Notes without a news section: all their bullets; without bullets: the version and the link.
printf '%s\n' '**Brulion {{VERSION}}** — notatki' '' '* Bez sekcji — wszystkie punkty' '* **Drugi** punkt' >"$work/.github/release-notes.md"
git -C "$work" commit -q -am "Notes without a section"
rel "$work" --dry-run patch
expect "notes without a news section give all their bullets" has "| • Bez sekcji"
expect "... each" has "| • Drugi"
printf '%s\n' '**Brulion {{VERSION}}** — same poprawki.' >"$work/.github/release-notes.md"
git -C "$work" commit -q -am "Notes without bullets"
rel "$work" --dry-run patch
expect "notes without bullets give the version" has "| Brulion 0.4.1."
expect "... and the link" has "| Pełny opis: https://github.com/janusz-bit/brulion/releases/tag/v0.4.1"
expect "... in English too" has "| Full release notes: https://github.com/janusz-bit/brulion/releases/tag/v0.4.1"
expect "... in German too" has "| Vollständige Versionshinweise: https://github.com/janusz-bit/brulion/releases/tag/v0.4.1"
# Only an English section, with longer news: English truncated like Polish; the Polish and German
# changelogs list the English news under their own headings.
{
  printf '%s\n' "**What's new in {{VERSION}}**" ''
  for i in $(seq 1 40); do printf '* **News number %d, written in English** — a description\n' "$i"; done
} >"$work/.github/release-notes.md"
git -C "$work" commit -q -am "Only English notes"
rel "$work" patch --yes
pl=fastlane/metadata/android/pl/changelogs/40010.txt en=fastlane/metadata/android/en-US/changelogs/40010.txt de=fastlane/metadata/android/de/changelogs/40010.txt
expect "English news: the release succeeds" test "$status/$(subject "$work" main)" = "0/Release v0.4.1"
expect "... the English changelog at most 500 bytes" test "$(wc -c <"$work/$en")" -le 500
expect "... but close to it" test "$(wc -c <"$work/$en")" -gt 400
expect "... its heading" test "$(head -n 1 "$work/$en")" = "What's new in 0.4.1:"
expect "... the first news" grep -qx '• News number 1, written in English' "$work/$en"
expect "... the news that do not fit end in \"• …\"" grep -qx '• …' "$work/$en"
expect "... not the last" test "$(grep -c 'number 40' "$work/$en")" = 0
expect "... and the link" test "$(tail -n 1 "$work/$en")" = "Full release notes: https://github.com/janusz-bit/brulion/releases/tag/v0.4.1"
expect "without a Polish section the Polish changelog has the English news" grep -qx '• News number 1, written in English' "$work/$pl"
expect "... under its Polish heading and link" test "$(head -n 1 "$work/$pl")/$(tail -n 1 "$work/$pl")" = "Nowości w 0.4.1:/Pełny opis: https://github.com/janusz-bit/brulion/releases/tag/v0.4.1"
expect "... at most 500 bytes" test "$(wc -c <"$work/$pl")" -le 500
expect "without a German section the German changelog has the English news" grep -qx '• News number 1, written in English' "$work/$de"
expect "... under its German heading and link" test "$(head -n 1 "$work/$de")/$(tail -n 1 "$work/$de")" = "Neu in 0.4.1:/Vollständige Versionshinweise: https://github.com/janusz-bit/brulion/releases/tag/v0.4.1"
expect "... at most 500 bytes" test "$(wc -c <"$work/$de")" -le 500

# English and Polish sections without a German section: German falls back to English (not Polish).
{
  english_news
  cat <<'EOF'
**Brulion {{VERSION}}** — notatki

**Nowości w {{VERSION}}**

* **Tylko po polsku** — opis.

</details>
EOF
} >"$work/.github/release-notes.md"
git -C "$work" commit -q -am "English and Polish notes without German"
rel "$work" --dry-run patch
de_dry=$(awk '/^  fastlane: fastlane\/metadata\/android\/de\/changelogs\/40020\.txt:$/ { on = 1; next } on && /^           \| / { print; next } on { exit }' <<<"$out")
expect "missing German section with English and Polish present: dry-run previews German file" test -n "$de_dry"
expect "... using English bullets, not Polish" grep -qF -- "| • A clock with ⏰" <<<"$de_dry"
expect "... without Polish bullets" test "$(grep -cF -- "Tylko po polsku" <<<"$de_dry")" = 0
expect "... under the German heading" grep -qF -- "| Neu in 0.4.2:" <<<"$de_dry"
expect "... with the German link" grep -qF -- "| Vollständige Versionshinweise: https://github.com/janusz-bit/brulion/releases/tag/v0.4.2" <<<"$de_dry"

# Long German news with umlauts (äöüß) and a regional locale (de-DE): truncated at 500 bytes.
mkdir -p "$work/fastlane/metadata/android/de-DE"
printf 'Brulion\n' >"$work/fastlane/metadata/android/de-DE/title.txt"
{
  english_news
  printf '%s\n' '**Nowości w {{VERSION}}**' '' '* **Zegar** — opis.' '' '</details>' '' \
    '<details>' '<summary>Auf Deutsch</summary>' '' '**Neu in {{VERSION}}**' ''
  for i in $(seq 1 40); do printf '* **Neuheit Nummer %d mit Umlauten: äöüßÄÖÜ** — Beschreibung\n' "$i"; done
  printf '\n%s\n' '</details>'
} >"$work/.github/release-notes.md"
git -C "$work" add -A
git -C "$work" commit -q -am "Long German notes with umlauts and de-DE"
rel "$work" --dry-run patch
expect "dry-run previews de-DE too" has "fastlane: fastlane/metadata/android/de-DE/changelogs/40020.txt:"
expect "... with German umlauts" has "| • Neuheit Nummer 1 mit Umlauten: äöüßÄÖÜ"
rel "$work" patch --yes
de=fastlane/metadata/android/de/changelogs/40020.txt de_de=fastlane/metadata/android/de-DE/changelogs/40020.txt
expect "long German news: the release succeeds" test "$status/$(subject "$work" main)" = "0/Release v0.4.2"
expect "... de and de-DE get the same German changelog" cmp -s "$work/$de" "$work/$de_de"
expect "... at most 500 bytes" test "$(wc -c <"$work/$de")" -le 500
expect "... but close to it" test "$(wc -c <"$work/$de")" -gt 400
expect "... with the German heading" test "$(head -n 1 "$work/$de")" = "Neu in 0.4.2:"
expect "... the first German bullet (with äöüßÄÖÜ) is there" grep -qx '• Neuheit Nummer 1 mit Umlauten: äöüßÄÖÜ' "$work/$de"
expect "... the news that do not fit end in \"• …\"" grep -qx '• …' "$work/$de"
expect "... the last is not" test "$(grep -c 'Nummer 40' "$work/$de")" = 0
expect "... and the German link is intact" test "$(tail -n 1 "$work/$de")" = "Vollständige Versionshinweise: https://github.com/janusz-bit/brulion/releases/tag/v0.4.2"

# With scripts/sync-versions.py on main every manifest and lockfile takes the version, those of
# the plugins/ workspace among them. builtin/SOURCE_SHA256 records the hashes of
# plugins/Cargo.toml and plugins/Cargo.lock (and of the built .wasm files), so the version
# commit rebuilds the built-in WASM plugins and carries the result. The fixture has the real
# scripts/sync-versions.py and scripts/build-wasm-plugins.sh; `cargo` is a stand-in that writes
# a line with the package and its version where the compiler would put the .wasm file.
echo "--- with sync-versions.py: plugins/ takes the version, the built-in WASM plugins are rebuilt"
manifest=rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256
blobs=(rust/crates/brulion-wasm-plugins/builtin/{asystent,fiszki,nawyki,silownia}.wasm
  rust/crates/brulion-wasm-plugins/tests/fixtures/{example_hello,e2e_smoke,e2e_hooks}.wasm)
cargo_log=$tmp/cargo.log
mkdir -p "$tmp/fakebin"
# cargo build --release --target wasm32-unknown-unknown -p <package>, run in plugins/.
# shellcheck disable=SC2016
printf '#!%s\n%s\n' "$BASH" 'set -eu
pkg=""
while (($#)); do
  if [[ $1 == -p ]]; then pkg=$2; fi
  shift
done
[[ -n $pkg ]] || exit 2
printf "%s\n" "$pkg" >>"$FAKE_CARGO_LOG"
if [[ ${FAKE_CARGO_FAIL-} == "$pkg" ]]; then
  echo "error: could not compile $pkg" >&2
  exit 101
fi
version=$(sed -n "s/^version = \"\(.*\)\"\$/\1/p" Cargo.toml)
mkdir -p target/wasm32-unknown-unknown/release
printf "wasm %s %s zażółć gęślą jaźń\n" "$pkg" "$version" >"target/wasm32-unknown-unknown/release/${pkg//-/_}.wasm"' >"$tmp/fakebin/cargo"
chmod +x "$tmp/fakebin/cargo"
real_path=$PATH
export FAKE_CARGO_LOG=$cargo_log BRULION_WASM_OPT=0
PATH=$tmp/fakebin:$PATH
builds() { [[ -f $cargo_log ]] && paste -sd ' ' - <"$cargo_log"; } # the packages cargo built
lock() {                                                             # <version> <path package...>: a Cargo.lock with them and a registry package
  local version=$1 name
  shift
  printf '%s\n' '# This file is automatically @generated by Cargo.' 'version = 4'
  for name; do printf '\n[[package]]\nname = "%s"\nversion = "%s"\n' "$name" "$version"; done
  printf '\n[[package]]\nname = "zazolc"\nversion = "%s"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n' "$version"
}
# synced <clone>: commits (and pushes) every file sync-versions.py manages at main's 0.3.5, the
# plugins/ workspace with its six members, both scripts and the plugins as built from that.
synced() {
  local dir=$1 pkg
  cp -- "$scripts_dir/sync-versions.py" "$scripts_dir/build-wasm-plugins.sh" "$dir/scripts/"
  mkdir -p "$dir/src-tauri/plugins/brulion-android/android" "$dir/src-wasm" "$dir/web" "$dir/plugins" \
    "$dir/blood/packages/brulion_cabi" "$dir/packaging/fdroid"
  lock 0.3.5 brulion-core >"$dir/rust/Cargo.lock"
  printf '%s\n' '[package]' 'name = "brulion"' 'version = "0.3.5"' >"$dir/src-tauri/Cargo.toml"
  lock 0.3.5 brulion brulion-core >"$dir/src-tauri/Cargo.lock"
  printf '%s\n' '{' '  "productName": "Brulion",' '  "version": "0.3.5"' '}' >"$dir/src-tauri/tauri.conf.json"
  printf '%s\n' '[toolchain]' 'channel = "1.100.0"' 'profile = "minimal"' >"$dir/src-tauri/rust-toolchain.toml"
  printf '%s\n' 'android {' '    compileSdk = 37' '}' >"$dir/src-tauri/plugins/brulion-android/android/build.gradle.kts"
  printf '%s\n' '[package]' 'name = "brulion-wasm"' 'version = "0.3.5"' >"$dir/src-wasm/Cargo.toml"
  lock 0.3.5 brulion-core brulion-wasm >"$dir/src-wasm/Cargo.lock"
  printf '%s\n' '{' '  "name": "brulion-web",' '  "version": "0.3.5"' '}' >"$dir/web/package.json"
  printf '%s\n' '{' '  "name": "brulion-web",' '  "version": "0.3.5",' '  "packages": {' \
    '    "": { "name": "brulion-web", "version": "0.3.5" }' '  }' '}' >"$dir/web/package-lock.json"
  printf '%s\n' 'Package {' '    name: "brulion_cabi"' '    version: "0.3.5"' '}' >"$dir/blood/packages/brulion_cabi/package.blood"
  printf '%s\n' 'namespace brulion_cabi' 'pub const BRULION_BLOOD_VERSION: str = "0.3.5"' >"$dir/blood/packages/brulion_cabi/tokens.blood"
  cat >"$dir/packaging/fdroid/io.github.januszbit.brulion.yml" <<'EOF'
Categories:
  - Note
License: MIT
AutoName: Brulion
RepoType: git
Repo: https://github.com/janusz-bit/brulion.git

Builds:
  - versionName: 0.3.5
    versionCode: 3005
    commit: v0.3.5
    prebuild:
      - sdkmanager 'platforms;android-37' 'build-tools;37.0.0' 'platforms;android-36'
      - RUSTUP_VERSION=1.29.3 $$rustup$$/rustup-init.sh -y --no-modify-path --profile minimal --default-toolchain 1.100.0 --target aarch64-linux-android
    ndk: r27c

AutoUpdateMode: Version
UpdateCheckMode: Tags ^v[0-9]+\.[0-9]+\.[0-9]+$
CurrentVersion: 0.3.5
CurrentVersionCode: 3005
EOF
  printf '%s\n' '[workspace]' 'resolver = "3"' \
    'members = ["brulion-plugin-sdk", "example-hello", "e2e-smoke", "e2e-hooks", "nawyki", "silownia", "fiszki", "asystent"]' '' \
    '[workspace.package]' 'version = "0.3.5"' 'edition = "2024"' >"$dir/plugins/Cargo.toml"
  lock 0.3.5 asystent brulion-plugin-sdk e2e-hooks e2e-smoke example-hello fiszki nawyki silownia >"$dir/plugins/Cargo.lock"
  printf '%s\n' '/target/' >"$dir/plugins/.gitignore"
  for pkg in brulion-plugin-sdk example-hello e2e-smoke e2e-hooks nawyki silownia fiszki asystent; do
    mkdir -p "$dir/plugins/$pkg/src"
    printf '%s\n' '[package]' "name = \"$pkg\"" 'version.workspace = true' >"$dir/plugins/$pkg/Cargo.toml"
    printf '%s\n' "// Wtyczka $pkg: zażółć gęślą jaźń" >"$dir/plugins/$pkg/src/lib.rs"
  done
  (cd -- "$dir" && bash scripts/build-wasm-plugins.sh) >/dev/null
  rm -rf -- "$dir/plugins/target" "$cargo_log"
  git -C "$dir" add -A
  git -C "$dir" commit -q -m "Every manifest, the plugins workspace and its built plugins"
  git -C "$dir" push -q origin main
}
file_on() { git -C "$1" show "$2:$3"; } # <repo> <rev> <file>
agree() { (cd -- "$1" && python3 scripts/sync-versions.py --check --git-ref "$2" --expect "$3" --quiet); } # <clone> <rev> <version>
# fresh <repo> <rev>: that commit's builtin/SOURCE_SHA256 is what its own files give — a line
# for every file under plugins/ (hidden ones aside) and for each of the seven .wasm files, with
# the file's SHA-256, sorted (what the builtin_freshness test of brulion-wasm-plugins asks).
fresh() {
  local dir
  dir=$(mktemp -d -p "$tmp")
  git -C "$1" archive "$2" | tar -x -C "$dir"
  (
    cd -- "$dir"
    printf '%s\n' '# Generated by scripts/build-wasm-plugins.sh - do not edit by hand.' \
      '# SHA-256 of plugins/ inputs and built .wasm outputs (sorted by POSIX path).'
    {
      find plugins -type f ! -name '.*'
      printf '%s\n' "${blobs[@]}"
    } | LC_ALL=C sort | xargs -d '\n' sha256sum
  ) | diff - "$dir/$manifest" | sed 's/^/        | /'
  return "${PIPESTATUS[1]}"
}
fixture plugins
synced "$work"
mapfile -t managed < <(python3 "$scripts_dir/sync-versions.py" --list-files)
commit "$work" .github/release-notes.md '* Wtyczki (0.3.6)' "Update release notes for v0.3.6"
expect "the fixture's built-in plugins are fresh" fresh "$work" main
main0=$(sha "$work" main) before=$(state "$work")
rel "$work" --dry-run patch
expect "a dry run names the plugins workspace's manifest and lockfile" has "plugins/Cargo.toml plugins/Cargo.lock"
expect "... and the rebuild of the built-in plugins" has "to 0.3.6, rebuilds the built-in WASM plugins (scripts/build-wasm-plugins.sh) and commits \"Release v0.3.6\""
expect "... refuses nothing" lacks "A real run refuses"
expect "... changes nothing" test "$(state "$work")" = "$before"
expect "... runs no cargo" test ! -e "$cargo_log"
expect "... and builds nothing" test ! -e "$work/plugins/target"
rel "$work" patch --yes
expect "the release succeeds" test "$status/$(subject "$work" main)" = "0/Release v0.3.6"
expect "... building the four plugins, the example and both e2e fixtures" test "$(builds)" = "nawyki silownia fiszki asystent example-hello e2e-smoke e2e-hooks"
expect "... its commit has every managed file, the manifest and the seven .wasm files" test \
  "$(git -C "$work" show --format= --name-only main | LC_ALL=C sort)" = "$(printf '%s\n' "${managed[@]}" "$manifest" "${blobs[@]}" | LC_ALL=C sort)"
expect "... plugins/Cargo.toml has 0.3.6" test "$(file_on "$work" main plugins/Cargo.toml | grep -c '^version = "0\.3\.6"$')" = 1
expect "... plugins/Cargo.lock has its eight members at 0.3.6" test "$(file_on "$work" main plugins/Cargo.lock | grep -c '^version = "0\.3\.6"$')" = 8
expect "... and the registry package where it was" test "$(file_on "$work" main plugins/Cargo.lock | grep -A1 '^name = "zazolc"$' | tail -n 1)" = 'version = "0.3.5"'
expect "... packaging/fdroid/io.github.januszbit.brulion.yml has 0.3.6 / 3006 / v0.3.6" test \
  "$(file_on "$work" main packaging/fdroid/io.github.januszbit.brulion.yml | grep -cE '^(  - versionName: 0\.3\.6|    versionCode: 3006|    commit: v0\.3\.6|CurrentVersion: 0\.3\.6|CurrentVersionCode: 3006)$')" = 5
expect "... every manifest, lockfile and F-Droid recipe agrees on 0.3.6" agree "$work" main 0.3.6
expect "... the plugins are built from 0.3.6" test "$(file_on "$work" main "${blobs[2]}")" = "wasm nawyki 0.3.6 zażółć gęślą jaźń"
expect "... the example too" test "$(file_on "$work" main "${blobs[4]}")" = "wasm example-hello 0.3.6 zażółć gęślą jaźń"
expect "... and SOURCE_SHA256 is that of the commit's files" fresh "$work" main
expect "release is that commit, tagged" test "$(sha "$work" release)/$(sha "$work" v0.3.6)" = "$(sha "$work" main)/$(sha "$work" main)"
expect "the checkout stays on main, clean" on_main_clean "$work"
undo=$(sed -n 's/^Undo it (before pushing) with:  //p' <<<"$out")
(cd -- "$work" && eval "$undo") >/dev/null
expect "the printed undo puts main back" test "$(sha "$work" main)" = "$main0"
expect "... with the plugins of 0.3.5" test "$(cat "$work/${blobs[2]}")" = "wasm nawyki 0.3.5 zażółć gęślą jaźń"
expect "... on a clean main" on_main_clean "$work"

echo "--- ... a failed rebuild undoes the version, the manifest and the plugins built so far"
before=$(snapshot "$work") origin0=$(origin_refs)
FAKE_CARGO_FAIL=fiszki
export FAKE_CARGO_FAIL
rel "$work" patch --yes --push
unset FAKE_CARGO_FAIL
expect "a plugin that does not compile fails the run" test "$status" != 0
expect "... saying where" has "release.sh failed while rebuilding the built-in WASM plugins (scripts/build-wasm-plugins.sh)."
expect "... with cargo's own words" has "error: could not compile fiszki"
expect "... and that main is back" has "Undone: put main back at $(short "$work" "$main0")"
expect "... leaving everything as before" test "$(snapshot "$work")" = "$before"
expect "... on a clean main" on_main_clean "$work"
expect "... the plugin built before the failure is the committed one again" test "$(cat "$work/${blobs[2]}")" = "wasm nawyki 0.3.5 zażółć gęślą jaźń"
expect "... the manifest fresh" fresh "$work" main
expect "... pushing nothing" test "$(origin_refs)" = "$origin0"

echo "--- ... a file under plugins/ that git does not track would be in the manifest only"
printf '%s\n' '// szkic' >"$work/plugins/nawyki/src/szkic.rs"
before=$(snapshot "$work")
rel "$work" patch --yes
expect "it is refused" test "$status" != 0
expect "... naming the file" has "$manifest names plugins/nawyki/src/szkic.rs, which git does not track"
expect "... with everything put back" test "$(snapshot "$work")" = "$before"
expect "... the manifest too" test -z "$(git -C "$work" status --porcelain -- "$manifest" "${blobs[@]}" "${managed[@]}")"
expect "... and the file left alone" test "$(cat "$work/plugins/nawyki/src/szkic.rs")" = "// szkic"
rm -- "$work/plugins/nawyki/src/szkic.rs"

echo "--- ... without cargo the release is refused before anything changes"
no_cargo=$(tr ':' '\n' <<<"$real_path" | while IFS= read -r dir; do [[ -x $dir/cargo ]] || printf '%s\n' "$dir"; done | paste -sd ':' -)
if (PATH=$no_cargo && command -v bash git python3 awk sed sort paste >/dev/null); then
  PATH=$no_cargo
  before=$(snapshot "$work")
  rel "$work" patch --yes
  expect "a real run fails" test "$status" != 0
  expect "... saying what is missing" has "error: the version commit rebuilds the built-in WASM plugins (scripts/build-wasm-plugins.sh): cargo is not on PATH"
  expect "... changing nothing" test "$(snapshot "$work")" = "$before"
  rel "$work" --dry-run patch
  expect "a dry run says a real run refuses" succeeds_with "A real run refuses"
  PATH=$tmp/fakebin:$real_path
else
  echo "SKIP   : cargo shares its directory with git or python3 here"
fi

echo "--- ... pushed, and a later release of the recorded version rebuilds nothing"
rm -f -- "$cargo_log"
rel "$work" patch --yes --push
expect "the release is pushed" test "$status/$(sha "$origin" v0.3.6)" = "0/$(sha "$work" main)"
expect "... origin's main has fresh plugins of 0.3.6" fresh "$origin" main
commit "$work" .github/release-notes.md '* Wydanie testowe (0.4.0)' "Update release notes for v0.4.0-rc.1"
rel "$work" 0.4.0-rc.1 --yes
expect "a pre-release rebuilds them for its version" test "$status/$(file_on "$work" main "${blobs[0]}")" = "0/wasm asystent 0.4.0 zażółć gęślą jaźń"
expect "... fresh" fresh "$work" main
commit "$work" fix.txt 'poprawka do rc' "Fix for rc.2"
rm -f -- "$cargo_log"
rel "$work" 0.4.0-rc.2 --yes
expect "the next pre-release makes no version commit" has "rust/Cargo.toml already has 0.4.0: no version commit"
expect "... and builds nothing" test ! -e "$cargo_log"
# The plugins workspace left behind by hand (as before sync-versions.py managed it): the
# release of the recorded version brings it along, with the plugins rebuilt.
sed -i 's/^version = "0\.4\.0"$/version = "0.3.9"/' "$work/plugins/Cargo.toml" "$work/plugins/Cargo.lock"
(cd -- "$work" && bash scripts/build-wasm-plugins.sh) >/dev/null
git -C "$work" commit -q -am "The plugins workspace falls behind"
rm -f -- "$cargo_log"
rel "$work" 0.4.0 --yes
expect "plugins/ behind the recorded version: the final release brings it along" test "$status/$(subject "$work" main)" = "0/Release v0.4.0"
expect "... after a warning" has "differ from 0.4.0; all will be synchronized to the new version"
expect "... committing only what changed" test "$(git -C "$work" show --format= --name-only main | LC_ALL=C sort)" = \
  "$(printf '%s\n' plugins/Cargo.toml plugins/Cargo.lock "$manifest" "${blobs[@]}" | LC_ALL=C sort)"
expect "... with the plugins rebuilt" test "$(builds)" = "nawyki silownia fiszki asystent example-hello e2e-smoke e2e-hooks"
expect "... and fresh" fresh "$work" main
PATH=$real_path

# mawk 1.3.4-20240819 (nixpkgs) finds no match for a pattern ending in ".*" and "$" when the ".*"
# is empty at the end of the text: the version was read as 0.3.6" there, and the awk of a CI runner
# (gawk, older mawk) does not show it. ".*" runs to the end of the line by itself, so no awk
# program of the scripts and their tests anchors it.
anchored=$(grep -nE '(sub|gsub|match)\([^)]*\.\*\$/' "$script" "$scripts_dir"/*.sh "$(dirname -- "${BASH_SOURCE[0]}")"/*.sh || true)
expect "no awk sub(), gsub() or match() pattern ends in .* and \$ (mawk 1.3.4-20240819)" test -z "$anchored"
[[ -z $anchored ]] || sed 's/^/        | /' <<<"$anchored"

echo "--- repository .github/release-notes.md matches the concise English-only format"
repo_notes=$(realpath -- "$(dirname -- "${BASH_SOURCE[0]}")/../../.github/release-notes.md")
expect ".github/release-notes.md exists" test -f "$repo_notes"
if [[ -f $repo_notes ]]; then
  expect "... starts with **Brulion {{VERSION}}** —" grep -qE '^\*\*Brulion \{\{VERSION\}\}\*\* — ' <(head -n 1 "$repo_notes")
  # shellcheck disable=SC2016
  expect "... has the required sections in order (What's new, Platform table, Installation, SHA-256)" awk '
    /^\*\*What'\''s new in \{\{VERSION\}\}\*\*$/ && s == 0 { s = 1; next }
    /^\| Platform \| Download \|$/ && s == 1 { s = 2; next }
    /^\*\*Installation\*\*$/ && s == 2 { s = 3; next }
    /^SHA-256 checksums: `SHA256SUMS\.txt`/ && s == 3 { s = 4; next }
    END { exit(s == 4 ? 0 : 1) }
  ' "$repo_notes"
  for placeholder in '{{VERSION}}' '{{FILE_VERSION}}' '{{TAG}}' '{{REPO}}' '{{PAGES_URL}}'; do
    expect "... uses placeholder $placeholder" grep -qF -- "$placeholder" "$repo_notes"
  done
  expect "... has no cumulative From version history, generic Highlights, or <details> PL/DE blocks" test -z "$(
    grep -nE '^(From version |Z wersji |Aus Version |\*\*(Highlights|Najważniejsze|Wichtigste Funktionen)\*\*|\*\*(Nowości w|Neu in) |<details>|<summary>(Po polsku|Auf Deutsch)</summary>)' "$repo_notes" || true
  )"
fi

echo
if ((failed)); then
  echo "Totals: $failed failed"
  exit 1
fi
echo "Totals: all passed"
