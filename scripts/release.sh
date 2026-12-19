#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Releases Brulion from main: commits the new version on main ("Release v<version>"), moves the
# release branch forward to that commit (a fast-forward, never a merge) and puts the annotated
# tag v<version> on it: the same commit on main and on release. Pushing the tag starts
# .github/workflows/tauri-release.yml (desktop packages, Android APK/AAB, browser WASM, CLI,
# source tarball & Web Clipper -> GitHub release).
#
# Every commit goes on main: the development, the release notes (.github/release-notes.md) and
# the version. The release branch has nothing but commits of main: it is main or an ancestor of
# main (git rev-list main..release is empty), at the last release's tagged commit, so the two
# branches differ only in how many commits they have. Run it on main with a clean working tree.
# It first fetches main and release from origin and refuses when main lacks commits of
# origin/main, when the local release and origin/release have diverged, when release has a
# commit that main lacks (a commit of its own, or a merge — the releases up to v0.3.7 were
# merges of main into release), or when release is checked out in another worktree. The branch
# moves without checking release out: the working tree stays on main. When a step fails,
# everything the run did is undone (and nothing is pushed).
#
# Usage: scripts/release.sh <X.Y.Z[-pre] | major | minor | patch> [--push] [--yes] [--dry-run]
#   X.Y.Z[-pre]  the new version; a suffix (0.2.0-rc.1) only marks the tag as a pre-release
#                (the manifests and the Android versionName keep 0.2.0)
#   major|minor|patch  bump that part of the current version (refused while the current version
#              has pre-releases but no release: give the version itself)
#   --push     then push main, release and the tag, atomically:
#              git push --atomic origin main release refs/tags/v<version>
#   --yes      do not ask for confirmation
#   --dry-run  show what a real run would do and what it would refuse; change nothing (no fetch:
#              origin is only asked for its refs). From another branch it shows what a real run
#              on main would do.
#
# Updated files: rust/Cargo.toml ([workspace.package] version — the canonical version, with
# Android versionCode = (major*1000000 + minor*1000 + patch) * 10 + the ABI's digit, so minor and
# patch stay below 1000 and major below 210; scripts/tauri-android-helpers.py),
# and — when scripts/sync-versions.py is present — all Rust/Tauri/WASM/plugin/web manifests and
# lockfiles it manages (rust/Cargo.{toml,lock}, src-tauri/Cargo.{toml,lock},
# src-tauri/tauri.conf.json, src-wasm/Cargo.{toml,lock}, plugins/Cargo.{toml,lock},
# web/package{,-lock}.json). The built-in WASM plugins are built from plugins/, and
# rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256 records the SHA-256 of every file there
# (plugins/Cargo.toml and plugins/Cargo.lock among them) and of the built .wasm files: the
# version commit therefore rebuilds them with scripts/build-wasm-plugins.sh and carries that
# manifest and the .wasm files it names (builtin/*.wasm, tests/fixtures/example_hello.wasm), so
# that the `builtin_freshness` test of brulion-wasm-plugins holds for the release. This needs
# cargo with the wasm32-unknown-unknown target (nix develop); a dry run builds nothing. Plus,
# when main has fastlane/metadata/android (the store
# texts of F-Droid and IzzyOnDroid), each locale's changelogs/<versionCode>.txt — the store's
# "what's new" of the version, at most 500 characters, one file per locale under the versionCode
# of the version's universal package (the .aab; ABI digit 0: 480010.txt for 0.48.1), which
# scripts/fdroid-repo.sh hands to each ABI's APK under its own versionCode: the news of
# .github/release-notes.md, from its English "What's new in …" section (or, if present, a Polish
# "Nowości w …" section for pl* / German "Neu in …" section for de*), under each locale's own
# heading and link to the release notes. They are written from the notes on every release
# of the version (also its pre-releases, which share the versionCode): change the notes, not the
# files. Releasing the version that is already recorded (a
# further pre-release, or the final release after its pre-releases) makes no version commit when
# the changelogs are written already: release moves to main's last commit (when it is not there
# already) and the tag goes on that.
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}
warn() { printf 'warning: %s\n' "$*" >&2; }
usage() { awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "${BASH_SOURCE[0]}"; }

bump='' push=0 yes=0 dry=0
for arg in "$@"; do
  case $arg in
    --push) push=1 ;;
    --yes | -y) yes=1 ;;
    --dry-run | -n) dry=1 ;;
    -h | --help)
      usage
      exit 0
      ;;
    -*) die "unknown option $arg (see --help)" ;;
    *)
      [[ -z $bump ]] || die "more than one version given"
      bump=$arg
      ;;
  esac
done
[[ -n $bump ]] || {
  usage >&2
  exit 2
}

git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die "not a git repository"

# refuse <message>: a real run stops here; a dry run reports it and goes on.
refused=0
refuse() {
  ((dry)) || die "$1"
  warn "$1"
  refused=1
}
known() { git rev-parse -q --verify "$1^{commit}" || true; }
short() { git rev-parse --short "$1"; }
commits() { # <count>: "1 commit", "2 commits"
  if (($1 == 1)); then echo "1 commit"; else echo "$1 commits"; fi
}

# The branch first, so that nothing below hides this message. A dry run elsewhere shows what a
# real run on main would do: it reads main (the local one, else origin's), not this checkout.
branch=$(git symbolic-ref --short -q HEAD || echo "(detached)")
main_ref=refs/heads/main from=main
if [[ $branch != main ]]; then
  msg="releases are made on main, not '$branch' (git switch main)"
  ((dry)) || die "$msg"
  warn "$msg; this is what a real run on main would do:"
  if [[ -z $(known "$main_ref") ]]; then main_ref=refs/remotes/origin/main from=origin/main; fi
fi
main_head=$(known "$main_ref")
[[ -n $main_head ]] || die "there is no branch main here"

if [[ $branch == main ]] && { ! git diff --quiet || ! git diff --cached --quiet; }; then
  refuse "the working tree has uncommitted changes (commit or stash them first)"
fi

cargo_file=rust/Cargo.toml
sync_script=scripts/sync-versions.py
# The built-in WASM plugins (see the header): their build script and the manifest it writes.
wasm_build=scripts/build-wasm-plugins.sh
wasm_manifest=rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256
has_sync=0
synced_files=()
if [[ -f $sync_script ]] && command -v python3 >/dev/null 2>&1; then
  mapfile -t synced_files < <(python3 "$sync_script" --list-files)
  if ((${#synced_files[@]} > 0)); then
    has_sync=1
    for f in "${synced_files[@]}"; do
      if ! git cat-file -e "$main_head:$f" 2>/dev/null; then
        has_sync=0
        break
      fi
    done
  fi
fi
cargo_text=$(git show "$main_head:$cargo_file") || die "cannot read $cargo_file"
current=$(awk '
  /^[[:space:]]*\[workspace\.package\][[:space:]]*(#.*)?$/ { in_sec = 1; next }
  /^[[:space:]]*\[/ { in_sec = 0 }
  in_sec && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[0-9]+\.[0-9]+\.[0-9]+"/ {
    sub(/^[^"]*"/, ""); sub(/".*/, ""); print; exit
  }
' <<<"$cargo_text")
[[ $current =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]] || die "no [workspace.package] version = \"X.Y.Z\" found in $cargo_file"
major=${BASH_REMATCH[1]} minor=${BASH_REMATCH[2]} patch=${BASH_REMATCH[3]}
if ((has_sync)) && ! python3 "$sync_script" --check --git-ref "$main_head" --expect "$current" --quiet; then
  warn "some manifests/lockfiles managed by $sync_script differ from $current; all will be synchronized to the new version"
fi

case $bump in
  major) new=$((major + 1)).0.0 ;;
  minor) new=$major.$((minor + 1)).0 ;;
  patch) new=$major.$minor.$((patch + 1)) ;;
  *) new=${bump#v} ;;
esac
[[ $new =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z][0-9A-Za-z.-]*)?$ ]] ||
  die "not a version X.Y.Z[-pre]: $new"
release=${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.${BASH_REMATCH[3]}
((BASH_REMATCH[2] < 1000 && BASH_REMATCH[3] < 1000)) ||
  die "minor and patch must be below 1000 (Android versionCode = (major*1000000 + minor*1000 + patch) * 10 + the ABI's digit)"
((BASH_REMATCH[1] < 210)) || die "major must be below 210 (an Android versionCode is at most 2100000000)"
# The versionCode of the version's universal package (ABI digit 0) names its changelogs.
version_code=$(((BASH_REMATCH[1] * 1000000 + BASH_REMATCH[2] * 1000 + BASH_REMATCH[3]) * 10))
newest=$(printf '%s\n%s\n' "$current" "$release" | sort -V | tail -n 1)
[[ $newest == "$release" ]] || die "$release is older than the current version $current"
tag=v$new final=v$release

# One round trip to origin for its main, its release and the tags; a real run then fetches the
# branches, so that the checks below see every commit on origin.
remote_refs='' have_origin=0 reached=0
if git remote get-url origin >/dev/null 2>&1; then
  have_origin=1
  if remote_refs=$(git ls-remote origin refs/heads/main refs/heads/release "refs/tags/$tag" "refs/tags/$final" "refs/tags/v$current" 2>/dev/null); then
    reached=1
  else
    warn "origin is not reachable: comparing with the last fetched origin/main and origin/release"
  fi
fi
((!push || have_origin)) || die "--push: there is no remote origin"
((!push || reached)) || refuse "--push: origin is not reachable (release without --push and push later)"
remote_commit() { awk -v ref="$1" '$2 == ref { print $1; exit }' <<<"$remote_refs"; }
if ((reached && !dry)); then
  specs=()
  for b in main release; do
    if [[ -n $(remote_commit "refs/heads/$b") ]]; then specs+=("+refs/heads/$b:refs/remotes/origin/$b"); fi
  done
  if ((${#specs[@]})); then
    git fetch -q --no-tags origin "${specs[@]}" || die "could not fetch main and release from origin"
  fi
fi
origin_head() { # <branch>: origin's commit of it, as far as this run knows
  if ((reached)); then remote_commit "refs/heads/$1"; else known "refs/remotes/origin/$1"; fi
}
origin_main=$(origin_head main) origin_release=$(origin_head release)

# Main must have everything origin/main has: else the release lacks those commits (and the push
# of main would be rejected after the release was made).
if [[ -n $origin_main && $origin_main != "$main_head" ]]; then
  if ! git cat-file -e "$origin_main^{commit}" 2>/dev/null; then
    refuse "main lacks commits of origin/main that are not fetched yet (git pull --ff-only)"
  elif ! git merge-base --is-ancestor "$origin_main" "$main_head"; then
    refuse "main lacks $(commits "$(git rev-list --count "$main_head..$origin_main")") of origin/main (git pull --ff-only, or git pull --rebase when main has commits of its own)"
  fi
fi

# The release branch that moves to main: the local one, created from origin/release when there
# is none, fast-forwarded to origin/release when that moved on.
local_release=$(known refs/heads/release)
if [[ -n $origin_release ]] && ! git cat-file -e "$origin_release^{commit}" 2>/dev/null; then
  warn "origin/release has commits that are not fetched yet: a real run fetches and checks them too"
  origin_release=$(known refs/remotes/origin/release)
fi
release_head=$local_release release_note='' create_release=0 ff_release=0
if [[ -n $origin_release && $origin_release != "$local_release" ]]; then
  if [[ -z $local_release ]]; then
    release_head=$origin_release create_release=1
    release_note="the local branch release is created from origin/release ($(short "$origin_release"))"
  elif git merge-base --is-ancestor "$local_release" "$origin_release"; then
    release_head=$origin_release ff_release=1
    release_note="the local release is fast-forwarded to origin/release ($(short "$origin_release"))"
  elif git merge-base --is-ancestor "$origin_release" "$local_release"; then
    # An earlier release made without --push (a release with commits of its own is refused below).
    if git merge-base --is-ancestor "$local_release" "$main_head"; then
      warn "the local release is $(commits "$(git rev-list --count "$origin_release..$local_release")") ahead of origin/release (not pushed yet): pushing sends them along"
      # Its tag is not part of this run's push.
      unpushed=$(git tag -l 'v[0-9]*' --merged "$local_release" --no-merged "$origin_release" | paste -sd ' ' -)
      [[ -z $unpushed ]] || warn "they carry the tags $unpushed, which this run does not push (git push origin $unpushed)"
    fi
  else
    refuse "the local release and origin/release have diverged (see git log --graph release origin/release; when the local one is wrong: git branch -f release origin/release)"
  fi
fi
[[ -n $release_head ]] ||
  die "there is no release branch, neither here nor on origin (create it once at the last release: git branch release v<version> && git push origin release)"

# The rule: release has nothing but commits of main (it is main or an ancestor of main), so that
# every release is exactly a commit of main and releasing only moves release forward. A commit of
# release's own, or a merge, would ship without ever being on main (nor in what GitHub Pages and
# the CI build from it). When main itself lacks commits of origin/main that release has (another
# machine released), that is refused above: git pull --ff-only, not a reset of release.
rule="The release branch has nothing but commits of main: main or an ancestor of main, which a release moves forward."
if ! git merge-base --is-ancestor "$release_head" "$main_head" &&
  ! { [[ -n $origin_main ]] && git merge-base --is-ancestor "$release_head" "$origin_main" 2>/dev/null; }; then
  ahead=$(git rev-list --count "$main_head..$release_head")
  more=''
  ((ahead <= 10)) || more=$'\n'"  … and $((ahead - 10)) more"
  if base=$(git merge-base "$main_head" "$release_head"); then
    # The last commit of main that release has: the last release's commit (main's "Release v…",
    # also when release still is a merge of it).
    fix="Put release back at $(git log -1 --format='%h "%s"' "$base"), the last commit of main it has: git branch -f release $(short "$base")"
    if [[ -n $origin_release ]] && ! git merge-base --is-ancestor "$origin_release" "$main_head" 2>/dev/null; then
      fix+=" (on origin too: git push --force-with-lease origin $(short "$base"):refs/heads/release)"
    fi
  else
    fix="Main and release have no commit in common: put release at the commit of main of the last release (git branch -f release <commit>)"
  fi
  refuse "release has $(commits "$ahead") that main lacks (git rev-list main..release must be empty):
$(git log --format='  %h %s' -n 10 "$main_head..$release_head")$more
$rule $fix. A change among them that main needs goes on main first (git cherry-pick <commit> on main); then release."
fi

# A checkout of release elsewhere (another worktree) would be left behind when the branch moves:
# its files and index would show the reverse of the fast-forward as changes of its own. This
# checkout does not count: a real run has main checked out here (a dry run may be on release).
release_checkout=$(git worktree list --porcelain | awk -v here="$(git rev-parse --show-toplevel)" '
  /^worktree / { path = substr($0, 10) }
  $0 == "branch refs/heads/release" && path != here && !found { print path; found = 1 }')

if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then refuse "tag $tag already exists"; fi
[[ -z $(remote_commit "refs/tags/$tag") ]] || refuse "tag $tag already exists on origin"
if [[ $new != "$release" ]] &&
  { git rev-parse -q --verify "refs/tags/$final" >/dev/null || [[ -n $(remote_commit "refs/tags/$final") ]]; }; then
  refuse "$final is already released: the pre-release $tag would come after it"
fi
# After 0.4.0-rc.N the files record 0.4.0, still unreleased: `patch` would skip it for 0.4.1.
case $bump in
  major | minor | patch)
    pre_tags=$(git tag -l "v$current-*" | paste -sd ' ' -)
    if [[ -n $pre_tags ]] && ! git rev-parse -q --verify "refs/tags/v$current" >/dev/null &&
      [[ -z $(remote_commit "refs/tags/v$current") ]]; then
      refuse "$current has pre-releases ($pre_tags) but no release: $bump would skip it for $new (release it with: scripts/release.sh $current; or give $new itself)"
    fi
    ;;
esac

# The notes are published as the release's description: unchanged ones repeat the last release's,
# which are those of release's commit (named by its tag; the tags v0.3.6 and v0.3.7 sit on merges
# of main, not on main's "Release v0.3.7" where release starts). Only the news count: the English
# "What's new in …", the Polish "Nowości w …" and the German "Neu in …" sections without their
# "From version …" / "Z wersji …" / "Aus Version …" summary lines, so that editing the summaries
# alone does not hide unchanged news (the whole file when it has no section). A section ends at the
# next bold line (**…**), heading, HTML line (<details>) or Markdown table (|).
notes=.github/release-notes.md
news_of() {
  git show "$1:$notes" 2>/dev/null | awk '
    /^\*\*(What'\''s new in|Nowości w|Neu in) / { on = 1; seen = 1; next }
    on && /^(\*\*|#|<|\|)/ { on = 0 }
    on && !/^(From version|Z wersji|Aus Version) / { news = news $0 "\n" }
    { all = all $0 "\n" }
    END { printf "%s", seen ? news : all }'
}
if [[ $(news_of "$release_head") == "$(news_of "$main_head")" ]]; then
  last=$(git describe --tags --exact-match --match 'v[0-9]*' "$release_head" 2>/dev/null) ||
    last=$(git log -1 --format='%h "%s"' "$release_head")
  warn "$notes has not changed since $last (its news; commit \"Update release notes for $tag\" on main first)"
fi
# The documentation notebook's list of changes has a section "## X.Y.Z — <date>" per release (a
# pre-release needs none), in each of its places main has (guide/en/Changelog.md,
# guide/pl/Lista zmian.md — before that guide/Lista zmian.md — and guide/de/Änderungsprotokoll.md).
# grep reads the whole list (no -q): stopping at the section would kill git show
# with SIGPIPE, which pipefail reports as a missing section.
for changelog in 'docs/guide/en/Changelog.md' 'docs/guide/pl/Lista zmian.md' \
  'docs/guide/Lista zmian.md' 'docs/guide/de/Änderungsprotokoll.md'; do
  if [[ $new == "$release" ]] && git cat-file -e "$main_head:$changelog" 2>/dev/null &&
    ! git show "$main_head:$changelog" | grep -E "^## ${release//./\\.}( |$)" >/dev/null; then
    warn "$changelog has no section \"## $release\" (add the changes of $tag to it on main first)"
  fi
done

# The fastlane changelogs of the release's versionCode (see the header), for each locale
# directory main has: those whose text changes go into the "Release" commit.
fastlane=fastlane/metadata/android
releases_url=https://github.com/janusz-bit/brulion/releases/tag/$final
changelog_of() { # <locale>: the changelog's text (at most 500 bytes, so 500 characters)
  # Polish (pl*) from the "Nowości w …" section, German (de*) from the "Neu in …" one, every other
  # locale from the English "What's new in …" one, each with its own heading and link line. Their
  # bullets: a bold lead's text, else the bullet up to its " — "; those that do not fit end in
  # "• …". Without the locale's section, English gives the bullets (else Polish or German when
  # English is missing), without any section the whole file's.
  local own=en
  case $1 in
    pl | pl-*) own=pl ;;
    de | de-*) own=de ;;
  esac
  { git show "$main_head:$notes" 2>/dev/null || true; } | LC_ALL=C awk -v own="$own" -v version="$release" -v link="$releases_url" '
    function plain(t,  out) { # [[page|text]], [[page]] and [text](url) give their text
      gsub(/\[\[[^]|]*\|/, "[[", t)
      gsub(/\*\*|`|\[\[|\]\]/, "", t)
      while (match(t, /\[[^]]*\]\([^)]*\)/)) {
        out = out substr(t, 1, RSTART - 1) substr(t, RSTART + 1, index(substr(t, RSTART), "]") - 2)
        t = substr(t, RSTART + RLENGTH)
      }
      return out t
    }
    BEGIN {
      title["en"] = "What'\''s new in"; foot["en"] = "Full release notes: "
      title["pl"] = "Nowości w"; foot["pl"] = "Pełny opis: "
      title["de"] = "Neu in"; foot["de"] = "Vollständige Versionshinweise: "
    }
    /^\*\*/ {
      on = ""
      for (l in title) if (index($0, "**" title[l] " ") == 1) { on = l; seen[l] = 1; any = 1 }
      if (on != "") next
    }
    /^(#|<|\|)/ { on = "" }
    /^[*-][[:space:]]+[^[:space:]]/ {
      item = $0
      sub(/^[*-][[:space:]]+/, "", item)
      if (match(item, /^\*\*[^*]+\*\*/)) item = substr(item, 3, RLENGTH - 4)
      else sub(/[[:space:]]+—[[:space:]].*/, "", item)
      item = "• " plain(item)
      if (on != "") list[on, ++count[on]] = item
      else if (!any) list["all", ++count["all"]] = item
    }
    END {
      if (seen[own]) from = own
      else if (seen["en"]) from = "en"
      else if (seen["pl"]) from = "pl"
      else if (seen["de"]) from = "de"
      else from = "all"
      n = count[from] + 0
      for (i = 1; i <= n; i++) news[i] = list[from, i]
      tail = foot[own] link "\n"
      if (!n) { printf "Brulion %s.\n\n%s", version, tail; exit }
      text = title[own] " " version ":\n"
      room = 500 - length(text) - 1 - length(tail)
      used = 0
      for (i = 1; i <= n; i++) used += length(news[i]) + 1
      if (used > room) room -= length("• …") + 1
      for (i = 1; i <= n && length(news[i]) + 1 <= room; i++) {
        text = text news[i] "\n"
        room -= length(news[i]) + 1
      }
      if (i <= n) text = text "• …\n"
      printf "%s\n%s", text, tail
    }'
}
changelogs=()
declare -A changelog_text=()
if locales=$(git ls-tree -d --name-only "$main_head:$fastlane" 2>/dev/null); then
  while IFS= read -r locale; do
    [[ -n $locale ]] || continue
    file=$fastlane/$locale/changelogs/$version_code.txt
    text=$(changelog_of "$locale")
    old=$(git show "$main_head:$file" 2>/dev/null) || old=''
    [[ $text != "$old" ]] || continue
    changelogs+=("$file")
    changelog_text[$file]=$text
    if [[ $branch == main && -e $file && -n $(git status --porcelain --ignored -- "$file") ]]; then
      refuse "$file is not committed (commit or remove it first)"
    fi
  done <<<"$locales"
fi

version_files=()
if ((has_sync)); then
  if [[ $release != "$current" ]] ||
    ! python3 "$sync_script" --check --git-ref "$main_head" --expect "$release" --quiet; then
    version_files=("${synced_files[@]}")
  fi
elif [[ $release != "$current" ]]; then
  version_files=("$cargo_file")
fi
# A version commit that reaches the plugins/ workspace rebuilds the built-in WASM plugins: the
# manifest and the .wasm files it names (every entry outside plugins/) go into the commit.
wasm_files=()
if [[ " ${version_files[*]} " == *" plugins/Cargo.toml "* ]] && git cat-file -e "$main_head:$wasm_build" 2>/dev/null &&
  wasm_listed=$(git show "$main_head:$wasm_manifest" 2>/dev/null); then
  mapfile -t wasm_files < <(awk '!/^#/ && sub(/^[0-9a-f]+  /, "") && !/^plugins\// { print }' <<<"$wasm_listed")
  wasm_files=("$wasm_manifest" "${wasm_files[@]}")
  command -v cargo >/dev/null 2>&1 ||
    refuse "the version commit rebuilds the built-in WASM plugins ($wasm_build): cargo is not on PATH (it needs cargo with the wasm32-unknown-unknown target: nix develop)"
fi
files=("${version_files[@]}" "${wasm_files[@]}" "${changelogs[@]}")
# Release moves to main's head (the version commit, or main as it is). Without a version commit
# main may bring nothing new: then release is there already (e.g. the final release of what the
# last pre-release had), and its commit only gets the tag.
move=1
if ((${#files[@]} == 0)) && [[ $release_head == "$main_head" ]]; then move=0; fi
if [[ -n $release_checkout ]] && ((move || ff_release)); then
  refuse "release is checked out in $release_checkout: moving the branch would leave that checkout behind (switch it to another branch, or remove it: git worktree remove)"
fi
push_cmd=(git push --atomic origin main release "refs/tags/$tag")

echo "Brulion $current -> $new (tag $tag, from $from)"
if ((${#version_files[@]})); then
  what="updates ${version_files[*]} to $release"
  ((${#wasm_files[@]} == 0)) || what+=", rebuilds the built-in WASM plugins ($wasm_build)"
  ((${#changelogs[@]} == 0)) || what+=", writes the fastlane changelogs"
  echo "  main:    $what and commits \"Release $tag\""
elif ((${#changelogs[@]})); then
  echo "  main:    $cargo_file already has $release; writes the fastlane changelogs and commits \"Release $tag\""
else
  echo "  main:    $cargo_file already has $release: no version commit"
fi
for file in "${changelogs[@]}"; do
  echo "  fastlane: $file:"
  printf '%s\n' "${changelog_text[$file]}" | sed 's/^/           | /'
done
[[ -z $release_note ]] || echo "  release: $release_note"
forward=$(git rev-list --count "$release_head..$main_head" 2>/dev/null || echo 0)
if ((${#files[@]})); then
  forward=$((forward + 1)) head_of_main="\"Release $tag\""
else
  head_of_main=$(git log -1 --format='%h "%s"' "$main_head")
fi
if ((move)); then
  echo "  release: fast-forwards from $(short "$release_head") to main's $head_of_main ($(commits "$forward") of main) and tags it $tag"
else
  echo "  release: is at main's $head_of_main already: tags it $tag"
fi
if ((push)); then echo "  push:    ${push_cmd[*]}"; fi
if ((dry)); then
  if ((refused)); then echo "A real run refuses to release (see the warnings above)."; fi
  exit 0
fi

if ((!yes)) && [[ -t 0 ]]; then
  # Ctrl+D (end of input) answers no, instead of ending the script without a word under set -e.
  read -r -p "Release $tag? [y/N] " answer || answer=''
  [[ $answer == [yY]* ]] || die "aborted"
fi

# From here on refs change. When a step fails, the trap undoes everything this run did (the tag,
# the release branch, the version commit) and says so; HEAD stays on main throughout.
orig_main=$main_head step='' finished=0 bumped=0 release_moved=0 tagged=0 made_dirs=()
undo() {
  local status=$?
  ((finished)) && return "$status"
  set +e
  local undone=()
  if ((tagged)) && git tag -d "$tag" >/dev/null; then undone+=("deleted the tag $tag"); fi
  if ((release_moved)); then
    if [[ -n $local_release ]]; then
      git update-ref -m "release.sh: undo" refs/heads/release "$local_release" &&
        undone+=("put release back at $(short "$local_release")")
    else
      git branch -q -D release && undone+=("deleted the local branch release again")
    fi
  fi
  if ((bumped)); then
    rm -f -- "$cargo_file.tmp"
    # Back to main's files: all version files and the changelogs main had, the new ones out of the index and the tree.
    local restore=("$cargo_file") added=() file dir
    if ((${#version_files[@]})); then
      restore=("${version_files[@]}" "${wasm_files[@]}")
    fi
    # What an interrupted build of the plugins leaves next to their manifest.
    ((${#wasm_files[@]} == 0)) || rm -f -- "$wasm_manifest".tmp.* "$wasm_manifest".list.*
    for file in "${changelogs[@]}"; do
      if git cat-file -e "$orig_main:$file" 2>/dev/null; then restore+=("$file"); else added+=("$file"); fi
    done
    git reset -q --soft "$orig_main" && git checkout -q "$orig_main" -- "${restore[@]}" &&
      { ((${#added[@]} == 0)) || { git rm -q -f --cached --ignore-unmatch -- "${added[@]}" && rm -f -- "${added[@]}"; }; } &&
      undone+=("put main back at $(short "$orig_main") (without \"Release $tag\")")
    for dir in "${made_dirs[@]}"; do rmdir -- "$dir" 2>/dev/null; done
  fi
  printf '%s\n' "release.sh failed while $step." >&2
  if ((${#undone[@]})); then printf 'Undone: %s.\n' "${undone[@]}" >&2; fi
  echo "The repository is as it was before; fix the cause and run release.sh again." >&2
  exit "$((status ? status : 1))"
}
sha256() { # the SHA-256 of standard input
  if command -v sha256sum >/dev/null 2>&1; then sha256sum; else shasum -a 256; fi | awk '{ print $1 }'
}
# The plugins' manifest against what is staged for the commit: every file it names is there,
# with that SHA-256. (The build script hashes the files on disk: one under plugins/ that git
# does not track would be in the manifest and not in the commit.)
check_wasm_manifest() {
  local digest path
  while read -r digest path; do
    [[ $digest != \#* && -n $path ]] || continue
    git cat-file -e ":$path" 2>/dev/null ||
      die "$wasm_manifest names $path, which git does not track (commit or remove it first)"
    [[ $(git cat-file blob ":$path" | sha256) == "$digest" ]] ||
      die "$wasm_manifest does not have the SHA-256 of $path as it is committed"
  done <"$wasm_manifest"
}

trap undo EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

if ((create_release)); then
  step="creating the local branch release"
  release_moved=1
  git branch -q --track release refs/remotes/origin/release
elif ((ff_release)); then
  step="fast-forwarding release to origin/release"
  release_moved=1
  git update-ref -m "release.sh: fast-forward to origin/release" refs/heads/release "$release_head" "$local_release"
fi

if ((${#files[@]})); then
  step="committing \"Release $tag\" on main"
  bumped=1
  if ((${#version_files[@]})); then
    if ((has_sync)); then
      python3 "$sync_script" --set "$release" || die "could not synchronize versions with $sync_script"
    else
      # rust/Cargo.toml: the `version = "X.Y.Z"` line under `[workspace.package]`.
      awk -v new="$release" '
        /^[[:space:]]*\[workspace\.package\][[:space:]]*(#.*)?$/ { in_sec = 1; print; next }
        /^[[:space:]]*\[/ { in_sec = 0 }
        in_sec && !done && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[0-9]+\.[0-9]+\.[0-9]+"/ {
          sub(/"[0-9]+\.[0-9]+\.[0-9]+"/, "\"" new "\""); done = 1
        }
        { print }
        END { if (!done) exit 3 }
      ' "$cargo_file" >"$cargo_file.tmp" || die "could not update $cargo_file"
      mv -- "$cargo_file.tmp" "$cargo_file"
    fi
  fi
  if ((${#wasm_files[@]})); then
    step="rebuilding the built-in WASM plugins ($wasm_build)"
    bash "$wasm_build" ||
      die "could not rebuild the built-in WASM plugins with $wasm_build (it needs cargo with the wasm32-unknown-unknown target: nix develop)"
    step="committing \"Release $tag\" on main"
  fi
  for file in "${changelogs[@]}"; do
    dir=$(dirname -- "$file")
    if [[ ! -d $dir ]]; then
      mkdir -- "$dir" || die "could not create $dir"
      made_dirs+=("$dir")
    fi
    printf '%s\n' "${changelog_text[$file]}" >"$file" || die "could not write $file"
  done
  git add -- "${files[@]}"
  ((${#wasm_files[@]} == 0)) || check_wasm_manifest
  git --no-pager diff --cached --stat -- "${files[@]}"
  git commit -q -m "Release $tag" -- "${files[@]}"
fi

# The release is main's head: the tag goes there, on main and release alike.
target=$(git rev-parse HEAD)
if ((move)); then
  # `git merge --ff-only main` on release without checking it out (no file on disk changes, so
  # nothing gets rebuilt): release is an ancestor of main (checked above). The old value makes
  # the update fail when release moved since.
  step="fast-forwarding release to main"
  release_moved=1
  git update-ref -m "release.sh: fast-forward to main for $tag" refs/heads/release "$target" "$release_head"
fi

step="tagging $(short "$target") $tag"
git tag -a "$tag" -m "Brulion $new" "$target"
tagged=1

if ((push)); then
  step="pushing to origin (origin is unchanged: the push is atomic)"
  "${push_cmd[@]}"
fi
finished=1

echo "Released $tag: main and release at $(git log -1 --format='%h "%s"' "$target")."
if ((push)); then
  echo "Pushed main, release and $tag to origin: tauri-release.yml builds and publishes the release."
else
  undo_cmd="git tag -d $tag"
  if ((move)); then undo_cmd+=" && git branch -f release $(short "$release_head")"; fi
  if ((${#files[@]})); then undo_cmd+=" && git reset --keep $(short "$orig_main")"; fi
  echo "Publish it with:  ${push_cmd[*]}"
  echo "Undo it (before pushing) with:  $undo_cmd"
fi
