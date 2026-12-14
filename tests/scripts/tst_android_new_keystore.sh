#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Tests scripts/android-new-keystore.sh (the release key and, with --play, Google Play's upload key
# of the Android app) and the documents that send a reader to it: docs/GOOGLE_PLAY.md and
# packaging/fdroid/README.md, plus the relative links of docs/PERFORMANCE.md.
#
#   1. The documents: every relative Markdown link leads to a file that exists and, with a
#      fragment, to a heading of it; every path of the repository they name (scripts/…, docs/…,
#      .github/workflows/…, android/…, …) exists; nothing of the build that was removed with the
#      C++/Qt code is left (scripts/android-build.sh, the CMake option BRULION_PLAY,
#      nix build .#brulion-android-play, …); Google Play's German listing (de-DE) is there.
#   2. The script's --help: the workflow and the build script of today.
#   3. With keytool: a key made in a folder whose name has Polish letters, spaces and an
#      apostrophe (mode 600, RSA 4096, the alias, the certificate printed), then the commands the
#      script prints are RUN — `gh` and scripts/tauri-android-build.sh replaced by stand-ins that
#      write down what they were given — so a path that the printed command quotes wrongly fails
#      here. Every secret it tells you to set is one .github/workflows/tauri-android.yml reads, and
#      every variable of its local build is one scripts/tauri-android-build.sh reads. The same for
#      --play; the default paths; a generated password; what it must refuse (a key inside the
#      repository, an existing key, a short password, a password with Polish letters — keytool
#      would end with a Java stack trace —, an unknown option, a second path).
#
# Part 3 is skipped without keytool, unless BRULION_KEYSTORE_REAL=1 (CI), which fails then.
# Exits 77 (skipped) without python3.
#
# Usage: tests/scripts/tst_android_new_keystore.sh [repository root]
#   nix shell nixpkgs#jdk21_headless -c bash tests/scripts/tst_android_new_keystore.sh
set -euo pipefail

root=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../..}")
script=$root/scripts/android-new-keystore.sh
build_script=$root/scripts/tauri-android-build.sh
workflow=$root/.github/workflows/tauri-android.yml
play_doc=$root/docs/GOOGLE_PLAY.md
fdroid_doc=$root/packaging/fdroid/README.md
perf_doc=$root/docs/PERFORMANCE.md
for file in "$script" "$build_script" "$workflow" "$play_doc" "$fdroid_doc" "$perf_doc"; do
  [[ -f $file ]] || {
    echo "no $file" >&2
    exit 2
  }
done
command -v python3 >/dev/null || {
  echo "SKIP: no python3"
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
refute() { # <description> <command...>: the command fails
  local what=$1
  shift
  if "$@"; then fail "$what"; else pass "$what"; fi
}
has() { grep -qF -- "$1" <<<"$out"; }

# --- 1. The documents ---------------------------------------------------------------------------

# check-docs.py <root> links|paths|removed <file>...: prints one line per problem, exits 1 if any.
cat >"$tmp/check-docs.py" <<'PY'
import re
import sys
import urllib.parse
from pathlib import Path

root = Path(sys.argv[1]).resolve()
mode = sys.argv[2]
files = [Path(p).resolve() for p in sys.argv[3:]]

FENCE = re.compile(r"^\s*(```|~~~)")
HEADING = re.compile(r"^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$")
INLINE_CODE = re.compile(r"`[^`]*`")
LINK = re.compile(r"\[(?:[^\]\[]|\[[^\]]*\])*\]\(\s*<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\s*\)")
REFERENCE = re.compile(r"^ {0,3}\[[^\]]+\]:\s*<?(\S+?)>?(?:\s|$)")
ANCHOR = re.compile(r"<a\s+(?:id|name)=\"([^\"]+)\"")
SCHEME = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*:")
# A path of this repository: one of its top-level folders, then anything a file name is made of.
REPO_PATH = re.compile(
    r"(?<![\w./~-])((?:scripts|docs|nix|android|packaging|fastlane|tests|src-tauri|src-wasm|rust"
    r"|web|plugins|assets|clipper|\.github)/[\w./-]+)"
)
# What went with the C++/Qt code (docs/DECISIONS.md, 2026-12-07) and must not come back.
REMOVED = [
    (r"(?<!tauri-)android-build\.sh", "scripts/android-build.sh (now scripts/tauri-android-build.sh)"),
    (r"(?<![A-Z_])BRULION_PLAY\b", "the CMake option BRULION_PLAY (now BRULION_ANDROID_PLAY=1)"),
    (r"brulion-android-play", "nix build .#brulion-android-play / the artifact brulion-android-play"),
    (r"nix/android\.nix", "nix/android.nix"),
    (r"BRULION_ANDROID_QT", "BRULION_ANDROID_QT"),
    (r"BRULION_AI_REPORT_EMAIL", "the CMake variable BRULION_AI_REPORT_EMAIL"),
    (r"\bCMake\b", "CMake"),
    (r"android-(?:qt|openssl)-from-source", "scripts/android-{qt,openssl}-from-source.sh"),
    (r"workflows/\{(?:release,android|android,release)\}\.yml", "the workflows release.yml and android.yml"),
    (r"workflows/(?:release|android)\.yml", "the workflows release.yml and android.yml"),
    (r"tst_fdroid_recipe", "tests/scripts/tst_fdroid_recipe.sh"),
]


def slug(heading):
    """GitHub's anchor of a heading: its text in lower case, letters, digits, - and _ kept."""
    text = INLINE_CODE.sub(lambda m: m.group(0)[1:-1], heading)
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"[^\w\- ]", "", text.lower())
    return text.replace(" ", "-")


def prose(path):
    """(line number, line, in a code block) of a Markdown file."""
    fenced = False
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if FENCE.match(line):
            fenced = not fenced
            yield number, line, True
        else:
            yield number, line, fenced


anchors_of = {}


def anchors(path):
    if path not in anchors_of:
        found, seen = set(), {}
        for _, line, fenced in prose(path):
            if fenced:
                continue
            found.update(ANCHOR.findall(line))
            heading = HEADING.match(line)
            if heading:
                base = slug(heading.group(2))
                count = seen.get(base, 0)
                seen[base] = count + 1
                found.add(base if count == 0 else f"{base}-{count}")
        anchors_of[path] = found
    return anchors_of[path]


problems = []
for path in files:
    name = path.relative_to(root)
    if mode == "links":
        for number, line, fenced in prose(path):
            if fenced:
                continue
            bare = INLINE_CODE.sub("", line)
            targets = LINK.findall(bare)
            reference = REFERENCE.match(bare)
            if reference:
                targets.append(reference.group(1))
            for target in targets:
                if SCHEME.match(target) or target.startswith("//"):
                    continue
                file_part, _, fragment = target.partition("#")
                dest = path if not file_part else (path.parent / urllib.parse.unquote(file_part))
                if not dest.exists():
                    problems.append(f"{name}:{number}: link to {target}: no such file")
                    continue
                dest = dest.resolve()
                if fragment and dest.is_file() and dest.suffix == ".md":
                    if urllib.parse.unquote(fragment) not in anchors(dest):
                        problems.append(f"{name}:{number}: link to {target}: no such heading")
    elif mode == "paths":
        text = path.read_text(encoding="utf-8")
        for number, line in enumerate(text.splitlines(), 1):
            for match in REPO_PATH.finditer(line):
                found = match.group(1)
                if found.startswith("src-tauri/gen/"):  # generated by the build, not committed
                    continue
                following = line[match.end() : match.end() + 1]
                if following in ("*", "<", "{", "[", "$"):  # a pattern: its folder must exist
                    found = found.rsplit("/", 1)[0]
                else:  # the full stop or the dash that ends a sentence is not the path's
                    found = found.rstrip(".-")
                if not (root / found).exists():
                    problems.append(f"{name}:{number}: names {found}, which does not exist")
    elif mode == "removed":
        text = path.read_text(encoding="utf-8")
        for number, line in enumerate(text.splitlines(), 1):
            for pattern, what in REMOVED:
                if re.search(pattern, line):
                    problems.append(f"{name}:{number}: still names {what}")
    else:
        sys.exit(f"unknown mode {mode}")

if problems:
    print("\n".join(problems))
    sys.exit(1)
PY
check_docs() { # <mode> <file...>
  local mode=$1 problems
  shift
  if problems=$(python3 -I "$tmp/check-docs.py" "$root" "$mode" "$@"); then
    return 0
  fi
  sed 's/^/           /' <<<"$problems"
  return 1
}

# The checker itself, on a document with one mistake of each kind.
mkdir -p "$tmp/doc/docs" "$tmp/doc/scripts"
: >"$tmp/doc/scripts/real.sh"
printf '# Other\n\n## Żółta sekcja: `kod` & more\n\n## Twice\n\n## Twice\n' >"$tmp/doc/docs/OTHER.md"
cat >"$tmp/doc/docs/GOOD.md" <<'EOF'
# Good

[a](OTHER.md), [b](OTHER.md#żółta-sekcja-kod--more), [c](#good), [d](OTHER.md#twice-1),
[e](https://example.org/tests/bench/x.md), `[not a link](missing.md)` and `scripts/real.sh`,
scripts/real.sh too, a pattern `docs/GOOD-*.md` and scripts/tauri-android-build.sh --help.

```sh
# not a heading
[f](missing.md)
```
EOF
: >"$tmp/doc/scripts/tauri-android-build.sh"
cat >"$tmp/doc/docs/BAD.md" <<'EOF'
# Bad

[a](../tests/bench/app/README.md), [b](OTHER.md#no-such-heading), [c](#not-a-heading),
`scripts/android-build.sh`, the option `BRULION_PLAY` and docs/GONE.md.
EOF
doc_check() { python3 -I "$tmp/check-docs.py" "$tmp/doc" "$@"; }
expect "the checker accepts a good document's links" doc_check links "$tmp/doc/docs/GOOD.md"
expect "the checker accepts a good document's paths" doc_check paths "$tmp/doc/docs/GOOD.md"
expect "the checker accepts BRULION_ANDROID_PLAY and scripts/tauri-android-build.sh" \
  doc_check removed "$tmp/doc/docs/GOOD.md"
out=$(doc_check links "$tmp/doc/docs/BAD.md" || true)
expect "the checker finds a link to a missing file" has "link to ../tests/bench/app/README.md: no such file"
expect "the checker finds a link to a missing heading" has "link to OTHER.md#no-such-heading: no such heading"
expect "the checker finds a link to a missing heading of the page" has "link to #not-a-heading: no such heading"
out=$(doc_check paths "$tmp/doc/docs/BAD.md" || true)
expect "the checker finds a path that does not exist" has "names docs/GONE.md, which does not exist"
expect "the checker finds a script that does not exist" has "names scripts/android-build.sh, which does not exist"
out=$(doc_check removed "$tmp/doc/docs/BAD.md" || true)
expect "the checker finds scripts/android-build.sh" has "still names scripts/android-build.sh"
expect "the checker finds the CMake option" has "still names the CMake option BRULION_PLAY"

expect "docs/GOOGLE_PLAY.md: every relative link leads somewhere" check_docs links "$play_doc"
expect "packaging/fdroid/README.md: every relative link leads somewhere" check_docs links "$fdroid_doc"
expect "docs/PERFORMANCE.md: every relative link leads somewhere" check_docs links "$perf_doc"
expect "docs/GOOGLE_PLAY.md: every path it names exists" check_docs paths "$play_doc"
expect "packaging/fdroid/README.md: every path it names exists" check_docs paths "$fdroid_doc"
expect "scripts/android-new-keystore.sh: every path it names exists" check_docs paths "$script"
expect "docs/GOOGLE_PLAY.md: nothing of the removed build" check_docs removed "$play_doc"
expect "packaging/fdroid/README.md: nothing of the removed build" check_docs removed "$fdroid_doc"
expect "scripts/android-new-keystore.sh: nothing of the removed build" check_docs removed "$script"

out=$(<"$play_doc")
expect "docs/GOOGLE_PLAY.md: Google Play's German listing (de-DE)" has 'de-DE'
expect "docs/GOOGLE_PLAY.md: the German texts' folder" has 'fastlane/metadata/android/de/'
expect "docs/GOOGLE_PLAY.md: the Polish listing (pl-PL)" has 'pl-PL'
expect "docs/GOOGLE_PLAY.md: the build of today" has 'scripts/tauri-android-build.sh'
expect "docs/GOOGLE_PLAY.md: the Android workflow of today" has '.github/workflows/tauri-android.yml'
out=$(<"$fdroid_doc")
expect "packaging/fdroid/README.md: the recipe builds with Tauri" has 'cargo tauri android build'
refute "packaging/fdroid/README.md: no Qt, no OpenSSL built from source" grep -qE 'Qt 6|OpenSSL 3' "$fdroid_doc"

# --- 2. The script, without a key ---------------------------------------------------------------

expect "bash -n scripts/android-new-keystore.sh" bash -n "$script"
out=$(bash "$script" --help)
expect "--help: the usage" has 'Usage: scripts/android-new-keystore.sh [--play] [KEYSTORE_PATH]'
expect "--help: the Android workflow of today" has '.github/workflows/tauri-android.yml'
expect "--help: the build script of today" has 'scripts/tauri-android-build.sh'
refute "--help: no Qt-era variable" has 'QT_ANDROID_KEYSTORE'
out=$(bash "$script" --play --help)
expect "--play --help is the help too" has 'Usage: scripts/android-new-keystore.sh [--play] [KEYSTORE_PATH]'
refute "scripts/android-new-keystore.sh: no Qt-era variable at all" grep -q 'QT_ANDROID_KEYSTORE' "$script"

# --- 3. The script, with keytool ----------------------------------------------------------------

if ! command -v keytool >/dev/null; then
  if [[ ${BRULION_KEYSTORE_REAL:-0} == 1 ]]; then
    fail "keytool is missing (BRULION_KEYSTORE_REAL=1)"
  else
    echo "SKIP   : no keytool — the keys are not made (nix shell nixpkgs#jdk21_headless)"
  fi
  echo
  if ((failed)); then
    echo "$failed check(s) failed"
    exit 1
  fi
  echo "All checks passed (the part with keytool skipped)"
  exit 0
fi

# ASCII, as a PKCS12 keystore wants it, with what a shell trips over.
password='two words, "quoted" & $HOME 42'
# Stand-ins for `gh` and for scripts/tauri-android-build.sh: each writes down what it was given.
mkdir -p "$tmp/bin" "$tmp/checkout/scripts" "$tmp/seen"
cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$@" >"$SEEN/gh-args"
cat >"$SEEN/gh-stdin"
EOF
cat >"$tmp/checkout/scripts/tauri-android-build.sh" <<'EOF'
#!/usr/bin/env bash
env | LC_ALL=C grep -E '^(ANDROID_|PLAY_UPLOAD_|BRULION_ANDROID_)' | LC_ALL=C sort >"$SEEN/build-env"
EOF
chmod +x "$tmp/bin/gh"

# run_script <arguments...>: sets $status, $out (stdout) and $err (stderr). No terminal on stdin.
run_script() {
  status=0
  out=$(env -u BRULION_KEY_ALIAS -u XDG_DATA_HOME HOME="$tmp/home" GH_REPO=example/notes \
    BRULION_KEYSTORE_PASSWORD="$password" bash "$script" "$@" 2>"$tmp/err" </dev/null) || status=$?
  err=$(<"$tmp/err")
}
# The printed command that holds <text>: exactly one line.
printed() {
  local lines
  lines=$(grep -F -- "$1" <<<"$out" || true)
  [[ -n $lines && $(wc -l <<<"$lines") == 1 ]] || return 1
  sed 's/^ *//' <<<"$lines"
}
# run_printed <text>: runs that line as a user would paste it, in a checkout with the stand-ins.
# env -i strips runner-provided ANDROID_* variables (such as ANDROID_NDK on ubuntu-latest) so the
# stand-in build script sees only what the printed command sets.
run_printed() {
  local line
  line=$(printed "$1") || return 1
  rm -f "$tmp/seen"/*
  (
    cd "$tmp/checkout" &&
      env -i HOME="$tmp/home" PATH="$tmp/bin:$PATH" SEEN="$tmp/seen" bash -c "$line" </dev/null
  )
}
keytool_list() { # <keystore> <password>
  KEYSTORE_TEST_PASSWORD=$2 keytool -J-Duser.language=en -list -v -keystore "$1" \
    -storepass:env KEYSTORE_TEST_PASSWORD
}
secret_is_read() { grep -qE "secrets\.$1\b" "$workflow"; }
variable_is_read() { grep -qE "\\$\{$1:-" "$build_script"; }
all_secrets_read() { # every `gh secret set NAME` of $out names a secret the workflow reads
  local name names
  names=$(grep -oE 'gh secret set [A-Z0-9_]+' <<<"$out" | cut -d' ' -f4)
  [[ -n $names ]] || return 1
  for name in $names; do
    secret_is_read "$name" || {
      echo "           $name is not a secret of ${workflow#"$root/"}"
      return 1
    }
  done
}
all_variables_read() { # every variable the stand-in build was given is one the real script reads
  local name
  [[ -s $tmp/seen/build-env ]] || return 1
  while IFS='=' read -r name _; do
    variable_is_read "$name" || {
      echo "           $name is not read by ${build_script#"$root/"}"
      return 1
    }
  done <"$tmp/seen/build-env"
}
seen_env() { grep -qxF -- "$1" "$tmp/seen/build-env"; }

# The release key, in a folder with Polish letters, spaces and an apostrophe.
key_dir="$tmp/Zażółć gęślą jaźń/it's here"
key="$key_dir/klucz wydania.jks"
run_script "$key"
expect "release key: made (exit 0)" test "$status" = 0
[[ $status == 0 ]] || printf '%s\n' "$err" | sed 's/^/           /'
expect "release key: the file is there" test -s "$key"
expect "release key: readable by its owner only" test "$(stat -c %a "$key" 2>/dev/null)" = 600
listing=$(keytool_list "$key" "$password" 2>&1 || true)
expect "release key: the alias brulion" grep -q '^Alias name: brulion$' <<<"$listing"
expect "release key: RSA 4096" grep -q '4096-bit RSA key' <<<"$listing"
expect "release key: the owner CN=Brulion, O=Brulion" grep -q '^Owner: CN=Brulion, O=Brulion$' <<<"$listing"
fingerprint=$(sed -nE 's/^\s*SHA256: *//p' <<<"$listing" | head -n1)
expect "release key: its certificate is printed" has "Certificate SHA256: $fingerprint"
expect "release key: the keystore's path is printed" has "Keystore: $key (alias: brulion)"
refute "release key: a password that was given is not printed" has "$password"
refute "release key: no Qt-era variable in what is printed" has 'QT_ANDROID_KEYSTORE'
refute "release key: no removed build script in what is printed" grep -qE '(^|[^-])android-build\.sh' <<<"$out"
expect "release key: names the workflow that reads the secrets" has '.github/workflows/tauri-android.yml'
expect "release key: names the release workflow" has '.github/workflows/tauri-release.yml'
for secret in ANDROID_KEYSTORE_BASE64 ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_ALIAS ANDROID_KEY_PASSWORD; do
  expect "release key: gh secret set $secret" has "gh secret set $secret --repo example/notes"
done
expect "release key: every secret is one tauri-android.yml reads" all_secrets_read

expect "release key: the printed base64 | gh secret set runs" run_printed 'gh secret set ANDROID_KEYSTORE_BASE64'
expect "release key: … and hands gh the keystore" \
  bash -c 'base64 --decode <"$1" | cmp -s - "$2"' _ "$tmp/seen/gh-stdin" "$key"
expect "release key: … as the secret ANDROID_KEYSTORE_BASE64 of the repository" \
  test "$(tr '\n' ' ' <"$tmp/seen/gh-args")" = 'secret set ANDROID_KEYSTORE_BASE64 --repo example/notes '
expect "release key: the printed alias command runs" run_printed 'gh secret set ANDROID_KEY_ALIAS'
expect "release key: … and gives the alias" \
  test "$(tr '\n' ' ' <"$tmp/seen/gh-args")" = 'secret set ANDROID_KEY_ALIAS --repo example/notes --body brulion '

expect "release key: the printed local build runs" run_printed 'scripts/tauri-android-build.sh'
expect "release key: … with the keystore's path, whole" seen_env "ANDROID_KEYSTORE_FILE=$key"
expect "release key: … and the alias" seen_env 'ANDROID_KEY_ALIAS=brulion'
refute "release key: … not as a Google Play build" grep -q '^BRULION_ANDROID_PLAY=' "$tmp/seen/build-env"
expect "release key: every variable of the local build is one the build script reads" all_variables_read
password_variable=$(sed -nE 's/.*; export ([A-Z0-9_]+)$/\1/p' <<<"$out")
expect "release key: the password goes into ANDROID_KEYSTORE_PASSWORD" \
  test "$password_variable" = ANDROID_KEYSTORE_PASSWORD
expect "release key: … which the build script reads" variable_is_read "$password_variable"

# It never overwrites a key.
before=$(cksum <"$key" 2>/dev/null || echo none)
run_script "$key"
expect "an existing key: refused" test "$status" != 0
expect "an existing key: says why" grep -q 'already exists' <<<"$err"
expect "an existing key: untouched" test "$(cksum <"$key" 2>/dev/null || echo gone)" = "$before"

# A key inside the repository is refused before anything is written.
inside=$root/tst-android-new-keystore-$$.jks
run_script "$inside"
expect "a key inside the repository: refused" test "$status" != 0
expect "a key inside the repository: says why" grep -q 'outside the repository' <<<"$err"
refute "a key inside the repository: nothing written" test -e "$inside"
rm -f -- "$inside"

# A short password.
status=0
env -u BRULION_KEY_ALIAS GH_REPO=example/notes BRULION_KEYSTORE_PASSWORD=short \
  bash "$script" "$tmp/short.jks" >/dev/null 2>"$tmp/err" </dev/null || status=$?
expect "a short password: refused" test "$status" != 0
expect "a short password: says why" grep -q 'at least 8 characters' "$tmp/err"
refute "a short password: nothing written" test -e "$tmp/short.jks"

# A password keytool's PKCS12 cannot take: said plainly, before keytool and its stack trace.
status=0
env -u BRULION_KEY_ALIAS GH_REPO=example/notes BRULION_KEYSTORE_PASSWORD='zażółć gęślą jaźń' \
  bash "$script" "$tmp/polish.jks" >/dev/null 2>"$tmp/err" </dev/null || status=$?
expect "a password with Polish letters: refused" test "$status" != 0
expect "a password with Polish letters: says why" grep -q 'ASCII characters only' "$tmp/err"
refute "a password with Polish letters: no Java stack trace" grep -q 'Exception' "$tmp/err"
refute "a password with Polish letters: nothing written" test -e "$tmp/polish.jks"

# A mistyped option is not taken for the keystore's path, nor a second path dropped.
run_script --plya
expect "an unknown option: refused" test "$status" != 0
expect "an unknown option: says which" grep -q 'unknown option: --plya' <<<"$err"
run_script "$tmp/one.jks" "$tmp/two.jks"
expect "two paths: refused" test "$status" != 0
refute "two paths: nothing written" test -e "$tmp/one.jks" -o -e "$tmp/two.jks"

# Google Play's upload key: the default path under XDG_DATA_HOME, its own alias and secrets.
data="$tmp/dane użytkownika"
status=0
out=$(env -u BRULION_KEY_ALIAS HOME="$tmp/home" XDG_DATA_HOME="$data" GH_REPO=example/notes \
  BRULION_KEYSTORE_PASSWORD="$password" bash "$script" --play 2>"$tmp/err" </dev/null) || status=$?
upload=$data/brulion/brulion-play-upload.jks
expect "upload key: made at the default path (exit 0)" test "$status" = 0
[[ $status == 0 ]] || sed 's/^/           /' "$tmp/err"
expect "upload key: the file is there" test -s "$upload"
expect "upload key: readable by its owner only" test "$(stat -c %a "$upload" 2>/dev/null)" = 600
listing=$(keytool_list "$upload" "$password" 2>&1 || true)
expect "upload key: the alias brulion-upload" grep -q '^Alias name: brulion-upload$' <<<"$listing"
expect "upload key: the owner CN=Brulion upload key" \
  grep -q '^Owner: CN=Brulion upload key, O=Brulion$' <<<"$listing"
for secret in PLAY_UPLOAD_KEYSTORE_BASE64 PLAY_UPLOAD_KEYSTORE_STORE_PASS PLAY_UPLOAD_KEYSTORE_KEY_PASS \
  PLAY_UPLOAD_KEYSTORE_ALIAS; do
  expect "upload key: gh secret set $secret" has "gh secret set $secret --repo example/notes"
done
refute "upload key: not the release key's secrets" has 'gh secret set ANDROID_KEYSTORE_BASE64'
refute "upload key: no Qt-era variable in what is printed" has 'QT_ANDROID_KEYSTORE'
expect "upload key: every secret is one tauri-android.yml reads" all_secrets_read
expect "upload key: names the workflow's play input" has 'play=true'
expect "upload key: says how Play Console gets the certificate" has 'upload_certificate.pem'
expect "upload key: the printed base64 | gh secret set runs" run_printed 'gh secret set PLAY_UPLOAD_KEYSTORE_BASE64'
expect "upload key: … and hands gh the keystore" \
  bash -c 'base64 --decode <"$1" | cmp -s - "$2"' _ "$tmp/seen/gh-stdin" "$upload"
expect "upload key: the printed local build runs" run_printed 'scripts/tauri-android-build.sh'
expect "upload key: … as a Google Play build" seen_env 'BRULION_ANDROID_PLAY=1'
expect "upload key: … with the bundle Google Play takes" seen_env 'BRULION_ANDROID_AAB=1'
expect "upload key: … as the Play app's own package" seen_env 'BRULION_ANDROID_ID_SUFFIX=.play'
expect "upload key: … under the launcher label Brulion" seen_env 'BRULION_ANDROID_LABEL=Brulion'
expect "upload key: … with the keystore's path, whole" seen_env "PLAY_UPLOAD_KEYSTORE_PATH=$upload"
expect "upload key: … and the alias" seen_env 'PLAY_UPLOAD_KEYSTORE_ALIAS=brulion-upload'
expect "upload key: every variable of the local build is one the build script reads" all_variables_read
password_variable=$(sed -nE 's/.*; export ([A-Z0-9_]+)$/\1/p' <<<"$out")
expect "upload key: the password goes into PLAY_UPLOAD_KEYSTORE_STORE_PASS" \
  test "$password_variable" = PLAY_UPLOAD_KEYSTORE_STORE_PASS
expect "upload key: … which the build script reads" variable_is_read "$password_variable"
expect "upload key: the printed certificate export runs" \
  bash -c 'cd "$1" && bash -c "$2" >/dev/null 2>&1 </dev/null && grep -q "BEGIN CERTIFICATE" upload_certificate.pem' \
  _ "$tmp/seen" "KEYSTORE_TEST_PASSWORD='$password' $(printed 'upload_certificate.pem' || echo false) -storepass:env KEYSTORE_TEST_PASSWORD"

# The release key's default path, an alias of one's own, and a generated password that opens it.
status=0
out=$(env -u BRULION_KEYSTORE_PASSWORD HOME="$tmp/home" XDG_DATA_HOME="$data" GH_REPO=example/notes \
  BRULION_KEY_ALIAS=własny bash "$script" 2>"$tmp/err" </dev/null) || status=$?
release=$data/brulion/brulion-release.jks
expect "default path: the release key is made (exit 0)" test "$status" = 0
[[ $status == 0 ]] || sed 's/^/           /' "$tmp/err"
expect "default path: \$XDG_DATA_HOME/brulion/brulion-release.jks" test -s "$release"
expect "generated password: announced" has 'Generated password'
generated=$(grep -A1 -F 'Generated password' <<<"$out" | tail -n1 | tr -d ' ')
expect "generated password: 36 hexadecimal digits" grep -qxE '[0-9a-f]{36}' <<<"$generated"
listing=$(keytool_list "$release" "$generated" 2>&1 || true)
expect "generated password: opens the keystore, under the alias given" \
  grep -q '^Alias name: własny$' <<<"$listing"

echo
if ((failed)); then
  echo "$failed check(s) failed"
  exit 1
fi
echo "All checks passed"
