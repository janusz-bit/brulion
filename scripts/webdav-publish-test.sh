#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Password-protected publishing to a real WebDAV server (docs/UI.md "Publishing" → "Password-protected
# pages", docs/CLI.md "Publishing"): Apache httpd with mod_dav (via PATH or
# `nix build nixpkgs#apacheHttpd`) on 127.0.0.1, its WebDAV folder behind Basic auth with a Polish
# user name and password, read by anyone (GET/HEAD) as a web server serves a site, and the CORS
# rules docs/WASM.md gives for a WebDAV server the browser edition talks to.
#
# `brulion-cli` publishes a small Polish notebook (`ąćęłńóśźż`, a picture) there with
# `--protect on` and a password with Polish letters. The shipped binary carries no HTTP stack of
# its own (docs/RUST.md, "Differences from the C++"), so the target is set up with the binary and
# `publish run` goes through brulion-cli's `publish_live` test: the same command in-process with a
# loopback HTTP/1.1 client plugged in (`Context::with_http`). Checked:
#   * the server: `OPTIONS` answers DAV class 1,2 with PROPFIND, PUT, DELETE and MKCOL allowed; a
#     PUT without the password is refused; CORS preflights of the browser edition's requests
#     (`web/src/rpc/browserWebdavSync.ts`: PROPFIND, MKCOL, PUT, DELETE with Authorization, Depth,
#     Content-Type, If-Match, If-None-Match) from its origin are answered 204 without
#     authentication, `ETag` is exposed, another origin gets no CORS answer;
#   * the published files: every page is a lock page (generic title, noindex, the sealed page, no
#     external resource) under a name that tells nothing, every other file sealed (`BRL1`), and no
#     byte of the notes' text, their titles, the picture's name or bytes, nor either password in
#     any file the server holds;
#   * opening it as a browser does: the lock page's own script (taken from the served page, run in
#     Node with WebCrypto, `fetch` against the server and a minimal DOM) refuses a wrong password,
#     opens the index with the right one, follows a link to another page with the key kept in
#     sessionStorage (never the password), and decrypts the picture to the original bytes;
#   * the incremental publish: run again with nothing changed it sends nothing (no PUT, DELETE or
#     MKCOL in the server's log) and every file keeps its bytes and ETag; one note changed sends
#     only its page (the other sealed files keep their bytes).
#
# Usage:
#   scripts/webdav-publish-test.sh
#   BRULION_CLI_BIN=/path/to/brulion-cli-rs scripts/webdav-publish-test.sh
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

for tool in curl python3 node cargo; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "webdav-publish-test: missing required tool '$tool' (run inside 'nix develop')" >&2
    exit 2
  fi
done

resolve_httpd() {
  local httpd
  if httpd="$(command -v httpd 2>/dev/null)" && [[ -d "$(dirname "$httpd")/../modules" ]]; then
    (cd "$(dirname "$httpd")/.." && pwd)
    return 0
  fi
  if command -v nix >/dev/null 2>&1; then
    local out
    out="$(nix build --no-link --print-out-paths --inputs-from "$repo_root" nixpkgs#apacheHttpd 2>/dev/null \
      || nix build --no-link --print-out-paths nixpkgs#apacheHttpd)"
    out="$(grep -v -- '-man$' <<< "$out" | head -n 1)"
    if [[ -x "$out/bin/httpd" ]]; then
      printf '%s\n' "$out"
      return 0
    fi
  fi
  echo "webdav-publish-test: Apache 'httpd' (with its modules/) not found on PATH and could not be fetched via nix" >&2
  exit 2
}
httpd_root="$(resolve_httpd)"

cli_bin="${BRULION_CLI_BIN:-}"
if [[ -z "$cli_bin" ]]; then
  echo "==> Building brulion-cli-rs"
  cargo build --manifest-path "$repo_root/rust/Cargo.toml" --locked -p brulion-cli --bin brulion-cli-rs
  cli_bin="${CARGO_TARGET_DIR:-$repo_root/rust/target}/debug/brulion-cli-rs"
fi
if [[ ! -x "$cli_bin" ]]; then
  echo "webdav-publish-test: brulion-cli-rs binary not executable: $cli_bin" >&2
  exit 2
fi
echo "==> Compiling brulion-cli's publish_live test (brulion-cli with a loopback HTTP client)"
cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked -p brulion-cli --test publish_live --no-run

work="$(mktemp -d "${TMPDIR:-/tmp}/brulion-webdav-XXXXXX")"
cleanup() {
  local rc=$?
  if [[ -s "$work/httpd.pid" ]]; then
    local pid
    pid="$(cat "$work/httpd.pid")"
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 50); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.1
    done
    kill -KILL "$pid" 2>/dev/null || true
  fi
  if [[ "$rc" -ne 0 && -f "$work/error.log" ]]; then
    echo "--- httpd error log" >&2
    tail -n 30 "$work/error.log" >&2 || true
    echo "--- httpd access log (method, path, status)" >&2
    tail -n 30 "$work/access.log" >&2 || true
  fi
  rm -rf "$work"
  exit "$rc"
}
trap cleanup EXIT INT TERM

fail() {
  echo "webdav-publish-test: $*" >&2
  exit 1
}

port="$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
base="http://127.0.0.1:$port"
# The site as people open it, and the same folder over WebDAV (where Brulion publishes).
site_url="$base/strona/"
dav_url="$base/dav/strona/"
origin="http://notatki.example.test:1420"
dav_user="łucja"
dav_password="Hasło-żółć-2026"
pages_password="Źdźbło trawy na łące — ąćęłńóśźż"
text_one="Zażółć gęślą jaźń — pierwsza notatka"
text_two="Drugi tekst o łąkach i źródłach: ąćęłńóśźż"
text_two_changed="Drugi tekst o łąkach, poprawiony w środę: ĄĆĘŁŃÓŚŹŻ"
site_title="Sekretny dziennik Łucji"

# --- the server ---------------------------------------------------------------------------------
www="$work/www"
mkdir -p "$www" "$work/logs"
"$httpd_root/bin/htpasswd" -bcB "$work/htpasswd" "$dav_user" "$dav_password" 2>/dev/null
# The browser edition's origin, as a regex.
origin_re="$(python3 -I -c 'import re, sys; print(re.escape(sys.argv[1]))' "$origin")"
cat > "$work/httpd.conf" <<CONF
ServerRoot "$httpd_root"
ServerName 127.0.0.1
Listen 127.0.0.1:$port
PidFile "$work/httpd.pid"
ErrorLog "$work/error.log"
LogLevel warn
LoadModule mpm_event_module modules/mod_mpm_event.so
LoadModule unixd_module modules/mod_unixd.so
LoadModule authn_core_module modules/mod_authn_core.so
LoadModule authn_file_module modules/mod_authn_file.so
LoadModule authz_core_module modules/mod_authz_core.so
LoadModule authz_user_module modules/mod_authz_user.so
LoadModule auth_basic_module modules/mod_auth_basic.so
LoadModule dav_module modules/mod_dav.so
LoadModule dav_fs_module modules/mod_dav_fs.so
LoadModule dir_module modules/mod_dir.so
LoadModule alias_module modules/mod_alias.so
LoadModule mime_module modules/mod_mime.so
LoadModule headers_module modules/mod_headers.so
LoadModule setenvif_module modules/mod_setenvif.so
LoadModule rewrite_module modules/mod_rewrite.so
LoadModule log_config_module modules/mod_log_config.so
TypesConfig conf/mime.types
LogFormat "%m %U %>s" methods
CustomLog "$work/access.log" methods
DavLockDB "$work/logs/davlock"
# The site, read by anyone; its folder written over WebDAV at /dav/ with the password. (One URL
# for both does not work: mod_dir's DirectoryIndex turns a PROPFIND of the folder into one of its
# index.html, which mod_dav refuses with 405 once the site has an index.)
DocumentRoot "$www"
<Directory "$www">
  Options None
  AllowOverride None
  DirectoryIndex index.html
  Require all granted
</Directory>
Alias /dav "$www"
<Location /dav>
  Dav On
  DirectoryIndex disabled
  AuthType Basic
  AuthName "Brulion WebDAV"
  AuthBasicProvider file
  AuthUserFile "$work/htpasswd"
  Require valid-user
</Location>
# docs/WASM.md "CORS & Nextcloud deployment options", 2: only Brulion's exact origin, its methods
# and headers, ETag exposed, preflights answered 204 without authentication.
SetEnvIfNoCase Origin "^${origin_re}\$" BRULION_ORIGIN=\$0
Header always set Access-Control-Allow-Origin "%{BRULION_ORIGIN}e" env=BRULION_ORIGIN
Header always set Access-Control-Allow-Methods "OPTIONS, PROPFIND, MKCOL, GET, HEAD, PUT, DELETE, MOVE, COPY" env=BRULION_ORIGIN
Header always set Access-Control-Allow-Headers "Authorization, Content-Type, Depth, Destination, If-Match, If-None-Match, Overwrite" env=BRULION_ORIGIN
Header always set Access-Control-Expose-Headers "ETag, OC-ETag, DAV" env=BRULION_ORIGIN
Header always merge Vary Origin
RewriteEngine On
RewriteCond %{REQUEST_METHOD} =OPTIONS
RewriteCond %{HTTP:Access-Control-Request-Method} !^\$
RewriteRule ^ - [R=204,L]
CONF

echo "==> Starting Apache httpd with mod_dav on $base ($httpd_root)"
"$httpd_root/bin/httpd" -f "$work/httpd.conf" -k start
for _ in $(seq 1 100); do
  curl -s -o /dev/null --max-time 1 "$base/" && break
  sleep 0.1
done
curl -s -o /dev/null --max-time 2 "$base/" || fail "httpd did not start"

status() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
headers() { curl -s -o /dev/null -D - "$@" | tr -d '\r'; }
header_value() { # header_value <name> < headers
  grep -i "^$1:" | head -n 1 | cut -d: -f2- | sed 's/^ *//'
}

echo "==> The WebDAV server: OPTIONS, refused writes, CORS"
opts="$(headers -X OPTIONS -u "$dav_user:$dav_password" "$base/dav/")"
dav="$(header_value DAV <<< "$opts")"
allow="$(header_value Allow <<< "$opts")"
[[ "$dav" == *1* && "$dav" == *2* ]] || fail "OPTIONS: no DAV class 1,2 ($dav)"
for m in PROPFIND DELETE MOVE; do
  [[ ",$allow," == *",$m,"* ]] || fail "OPTIONS of the folder: $m not allowed ($allow)"
done
# Where the site goes (not there yet): made with MKCOL, written with PUT.
allow_new="$(headers -X OPTIONS -u "$dav_user:$dav_password" "$dav_url" | header_value Allow)"
for m in PUT MKCOL; do
  [[ ",$allow_new," == *",$m,"* ]] || fail "OPTIONS of a new folder: $m not allowed ($allow_new)"
done
echo "    DAV: $dav; Allow: $allow; a new folder: $allow_new"
[[ "$(status -X PUT --data-binary 'x' "$base/dav/bez-hasla.html")" == 401 ]] \
  || fail "a PUT without the password was not refused"
[[ "$(status -X PUT --data-binary 'x' -u "$dav_user:złe-hasło" "$base/dav/zle-haslo.html")" == 401 ]] \
  || fail "a PUT with a wrong password was not refused"
[[ "$(status -X PUT --data-binary 'x' -u "$dav_user:$dav_password" "$base/bez-dav.html")" == 405 ]] \
  || fail "the site's own address took a PUT"
[[ ! -e "$www/bez-hasla.html" && ! -e "$www/zle-haslo.html" ]] || fail "a refused PUT wrote a file"

# The browser edition's WebDAV requests (web/src/rpc/browserWebdavSync.ts) and their headers.
for preflight in \
  "PROPFIND:authorization,content-type,depth" \
  "MKCOL:authorization" \
  "PUT:authorization,content-type,if-match" \
  "PUT:authorization,content-type,if-none-match" \
  "DELETE:authorization,if-match"; do
  method="${preflight%%:*}"
  wanted="${preflight#*:}"
  answer="$(headers -X OPTIONS -H "Origin: $origin" -H "Access-Control-Request-Method: $method" \
    -H "Access-Control-Request-Headers: $wanted" -w 'status: %{http_code}\n' "${dav_url}index.html")"
  [[ "$(header_value status <<< "$answer")" == 204 ]] || fail "preflight $method: $(header_value status <<< "$answer")"
  [[ "$(header_value Access-Control-Allow-Origin <<< "$answer")" == "$origin" ]] \
    || fail "preflight $method: Access-Control-Allow-Origin is not $origin"
  methods="$(header_value Access-Control-Allow-Methods <<< "$answer")"
  [[ ", $methods," == *", $method,"* ]] || fail "preflight $method: not among $methods"
  allowed="$(header_value Access-Control-Allow-Headers <<< "$answer" | tr 'A-Z' 'a-z')"
  IFS=, read -ra names <<< "$wanted"
  for name in "${names[@]}"; do
    [[ ", $allowed," == *", $name,"* ]] || fail "preflight $method: header $name not allowed ($allowed)"
  done
done
# An answer the browser edition reads: its ETag exposed to the page (conditional writes need it).
answer="$(headers -X PROPFIND -H 'Depth: 0' -H "Origin: $origin" -u "$dav_user:$dav_password" "$base/dav/")"
[[ "$(header_value Access-Control-Allow-Origin <<< "$answer")" == "$origin" ]] \
  || fail "a PROPFIND from $origin got no Access-Control-Allow-Origin"
exposed="$(header_value Access-Control-Expose-Headers <<< "$answer" | tr 'A-Z' 'a-z')"
[[ ", $exposed," == *", etag,"* ]] || fail "ETag is not exposed ($exposed)"
foreign="$(headers -X OPTIONS -H "Origin: https://obca.example.test" -H "Access-Control-Request-Method: PUT" "$base/dav/")"
[[ -z "$(header_value Access-Control-Allow-Origin <<< "$foreign")" ]] \
  || fail "another origin got a CORS answer"
echo "    preflights of PROPFIND, MKCOL, PUT, DELETE from $origin: 204, ETag exposed; another origin: none"

# --- the notebook and its publishing target -----------------------------------------------------
home="$work/home"
vault="$work/Notatnik"
mkdir -p "$home"
# Preserve rustup/cargo homes across HOME="$home" so the rustup cargo shim on Ubuntu CI still
# finds its installed toolchain and crate cache when cli_with_http runs `cargo test`.
orig_rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"
orig_cargo_home="${CARGO_HOME:-$HOME/.cargo}"
cli_env=(env HOME="$home" XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data"
  XDG_STATE_HOME="$home/state" XDG_CACHE_HOME="$home/cache" LANGUAGE=en LC_ALL=C.UTF-8)
cli() { "${cli_env[@]}" "$cli_bin" --vault "$vault" "$@"; }
# cli_with_http <args…>: the command run by the publish_live test; its output on standard output.
cli_with_http() {
  local args
  args="$(python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1:]))' --vault "$vault" "$@")"
  (cd "$repo_root/rust" && "${cli_env[@]}" \
    RUSTUP_HOME="$orig_rustup_home" CARGO_HOME="$orig_cargo_home" \
    BRULION_LIVE_CLI_ARGS="$args" BRULION_LIVE_CLI_OUT="$work/cli-out.json" \
    cargo test --locked -q -p brulion-cli \
    --test publish_live cli_over_loopback_http -- --ignored --exact) > "$work/live-test.log" 2>&1 \
    || { cat "$work/live-test.log" >&2; fail "brulion-cli's publish_live test failed"; }
  grep -q "^test result: ok\. 1 passed" "$work/live-test.log" \
    || { cat "$work/live-test.log" >&2; fail "brulion-cli's publish_live test did not run"; }
  cat "$work/cli-out.json"
  return "$(cat "$work/cli-out.json.code")"
}
env HOME="$home" XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data" \
  XDG_STATE_HOME="$home/state" XDG_CACHE_HOME="$home/cache" "$cli_bin" init "$vault" >/dev/null
mkdir -p "$vault/Blog" "$vault/assets"
printf '# Pierwszy wpis\n\n%s, zobacz [[Drugi wpis]].\n' "$text_one" > "$vault/Blog/Pierwszy wpis.md"
printf '%s.\n\n![[łąka.png]]\n' "$text_two" > "$vault/Blog/Drugi wpis.md"
# A picture with bytes of its own (a PNG whose pixel row spells a Polish word).
python3 -I - "$vault/assets/łąka.png" <<'PY'
import struct, sys, zlib
row = b"\x00" + "łąka-żółć".encode("utf-8") * 3
w = len(row) - 1
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, 1, 8, 0, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(row)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
PY

quiet() { "$@" > "$work/cli.json" || { cat "$work/cli.json" >&2; fail "$*: failed"; }; }
quiet cli publish add webdav Rodzina --url "$dav_url" --site-url "$site_url" --username "$dav_user" \
  --protect on --title "$site_title"
quiet cli publish include Rodzina --folder Blog
printf '%s\n' "$dav_password" | quiet cli publish secret Rodzina --stdin
printf '%s\n' "$pages_password" | quiet cli publish secret Rodzina --pages --stdin

# publish_run <log>: publishes, prints {uploaded, updated, deleted, unchanged}.
publish_run() {
  : > "$work/access.log"
  cli_with_http publish run Rodzina > "$work/publish.json" \
    || { cat "$work/publish.json" >&2; fail "publish run failed"; }
  python3 -I - "$work/publish.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1], encoding="utf-8"))
r = d.get("result", d)
done = r["done"]
print(done["uploaded"], done["updated"], done["deleted"], done["unchanged"])
PY
}
# Changes the server made (a MKCOL of a folder already there answers 405 and changes nothing).
writes() { grep -cE '^(PUT|DELETE|MKCOL|MOVE|COPY|PROPPATCH) .* 2[0-9][0-9]$' "$work/access.log" || true; }

echo "==> Publishing the Polish notebook with password-protected pages"
read -r uploaded updated deleted unchanged < <(publish_run)
echo "    uploaded $uploaded, updated $updated, deleted $deleted, unchanged $unchanged; $(writes) writes"
[[ "$uploaded" -ge 4 && "$updated" -eq 0 && "$deleted" -eq 0 ]] || fail "first publish: unexpected counts"

site="$www/strona"
[[ -f "$site/index.html" ]] || fail "no index.html on the server"
mapfile -t pages < <(cd "$site" && find p -type f -name '*.html' | sort)
mapfile -t sealed < <(cd "$site" && find f -type f | sort)
[[ "${#pages[@]}" -eq 2 ]] || fail "expected 2 pages under p/, found ${#pages[@]}"
[[ "${#sealed[@]}" -eq 1 ]] || fail "expected 1 sealed file under f/, found ${#sealed[@]}"
echo "    on the server: $(cd "$site" && find . -type f | sed 's|^\./||' | sort | tr '\n' ' ')"

echo "==> Lock pages, sealed files, no plaintext on the server"
for p in index.html "${pages[@]}"; do
  [[ "$p" == index.html || "$p" =~ ^p/[0-9a-f]{20}\.html$ ]] || fail "$p: a page name that tells something"
  html="$site/$p"
  grep -q '<title>Protected page</title>' "$html" || fail "$p: not a lock page"
  grep -q 'name="robots" content="noindex, nofollow, noarchive"' "$html" || fail "$p: indexable"
  grep -q 'name="referrer" content="no-referrer"' "$html" || fail "$p: sends a referrer"
  grep -q '<script type="application/json" id="brulion-sealed">{"v":1,"kdf":"PBKDF2","hash":"SHA-256","iterations":600000,' "$html" \
    || fail "$p: no sealed page"
  if grep -qiE '(src|href)="(https?:)?//' "$html"; then fail "$p: an external resource"; fi
done
for f in "${sealed[@]}"; do
  [[ "$f" =~ ^f/[0-9a-f]{20}$ ]] || fail "$f: a file name that tells something"
  [[ "$(head -c 4 "$site/$f")" == BRL1 ]] || fail "$f: not a sealed file"
done
python3 -I - "$www" "$vault/assets/łąka.png" "$text_one" "$text_two" "Pierwszy wpis" "Drugi wpis" \
  "$site_title" "łąka.png" "$pages_password" "$dav_password" <<'PY'
import os, sys
root, picture, *secrets = sys.argv[1:]
needles = [s.encode("utf-8") for s in secrets]
# The picture's pixel row too (zlib-compressed in the PNG, so its raw bytes and the whole file).
pic = open(picture, "rb").read()
needles += [pic, "łąka-żółć".encode("utf-8")]
bad = []
count = 0
for d, _, files in os.walk(root):
    for f in files:
        path = os.path.join(d, f)
        data = open(path, "rb").read()
        count += 1
        for n in needles:
            if n in data or n in path.encode("utf-8"):
                bad.append((os.path.relpath(path, root), n[:40]))
if bad:
    for path, n in bad:
        print(f"webdav-publish-test: plaintext {n!r} in {path}", file=sys.stderr)
    sys.exit(1)
print(f"    no plaintext in the {count} files on the server")
PY

echo "==> Opening the site as a browser does (the lock page's own script, WebCrypto, fetch)"
# browser_open <page URL> <password|""> <sessionStorage file>: runs the served lock page's script;
# prints JSON {note, html, files: {src: base64}} — html "" while locked.
cat > "$work/open.cjs" <<'JS'
"use strict";
const fs = require("node:fs");
const [pageUrl, password, storageFile] = process.argv.slice(2);
(async () => {
  const served = await fetch(pageUrl);
  if (!served.ok) throw new Error(`${pageUrl}: ${served.status}`);
  const html = await served.text();
  const sealed = /<script type="application\/json" id="brulion-sealed">([^<]*)<\/script>/.exec(html);
  const script = /<script>\n([\s\S]*?)<\/script>/.exec(html);
  const form = /<form id="brulion-unlock"([^>]*)>/.exec(html);
  if (!sealed || !script || !form) throw new Error("not a lock page");
  const attrs = {};
  for (const m of form[1].matchAll(/ (data-[a-z]+)="([^"]*)"/g)) attrs[m[1]] = m[2];
  const storage = new Map(Object.entries(fs.existsSync(storageFile) ? JSON.parse(fs.readFileSync(storageFile, "utf8")) : {}));
  const out = { note: "", html: "", files: {} };
  let submit = null;
  const pending = [];
  const el = (props) => ({ hidden: false, disabled: false, textContent: "", focus() {}, select() {}, ...props });
  const note = el({});
  const button = el({});
  const input = el({ value: password });
  const remember = el({ checked: true });
  const formEl = el({
    getAttribute: (n) => attrs[n] ?? null,
    querySelector: () => button,
    addEventListener: (type, fn) => { if (type === "submit") submit = fn; },
  });
  let found = [];
  const document = {
    getElementById: (id) => ({ "brulion-sealed": { textContent: sealed[1] }, "brulion-unlock": formEl,
      "brulion-password": input, "brulion-remember": remember, "brulion-note": note })[id] ?? null,
    documentElement: { lock: true },
    adoptNode: (n) => n,
    replaceChild: (n) => { out.html = n.html; },
    querySelectorAll: () => found,
  };
  class DOMParser {
    parseFromString(text) {
      // The elements the script fills: data-sealed-src / data-sealed-href.
      found = [...text.matchAll(/data-sealed-(src|href)="([^"]*)"/g)].map((m) => {
        const a = { [`data-sealed-${m[1]}`]: m[2] };
        return {
          hasAttribute: (n) => n in a,
          getAttribute: (n) => a[n] ?? null,
          setAttribute: (n, v) => { a[n] = v; if (n === m[1]) out.files[m[2]] = v; },
        };
      });
      return { documentElement: { html: text } };
    }
  }
  const blobs = new Map();
  const window = { crypto: globalThis.crypto };
  const sandbox = {
    window, document, DOMParser, atob, btoa, TextEncoder, TextDecoder, Blob,
    location: { hash: "" },
    sessionStorage: { getItem: (k) => storage.get(k) ?? null, setItem: (k, v) => storage.set(k, String(v)), removeItem: (k) => storage.delete(k) },
    fetch: (u) => { const p = fetch(new URL(u, pageUrl)); pending.push(p); return p; },
    URL: { createObjectURL: (b) => { const id = `blob:${blobs.size}`; blobs.set(id, b); return id; } },
  };
  new Function(...Object.keys(sandbox), script[1])(...Object.values(sandbox));
  const settle = async () => { for (let i = 0; i < 200; i++) { await new Promise((r) => setTimeout(r, 25)); } };
  if (submit && password && !out.html) {
    await submit({ preventDefault() {} });
  }
  await settle();
  await Promise.allSettled(pending);
  await settle();
  for (const [src, id] of Object.entries(out.files)) {
    out.files[src] = Buffer.from(await blobs.get(id).arrayBuffer()).toString("base64");
  }
  out.note = note.hidden ? "" : note.textContent;
  fs.writeFileSync(storageFile, JSON.stringify(Object.fromEntries(storage)));
  process.stdout.write(JSON.stringify(out));
})().catch((e) => { console.error(e); process.exit(1); });
JS
browser_open() { node "$work/open.cjs" "$@"; }
check_json() { # check_json <json file> <python expression over d> <message>
  python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1], encoding="utf-8")); sys.exit(0 if eval(sys.argv[2]) else 1)' "$1" "$2" \
    || fail "$3"
}

browser_open "$site_url" "Zdzblo trawy na lace" "$work/session-wrong.json" > "$work/wrong.json"
check_json "$work/wrong.json" 'd["note"] == "Wrong password." and d["html"] == ""' "a wrong password: not refused"
check_json "$work/session-wrong.json" 'not any(k.startswith("brulion-key:") for k in d)' "a wrong password left a key"
echo "    a wrong password: \"Wrong password.\", nothing shown, nothing kept"

browser_open "$site_url" "$pages_password" "$work/session.json" > "$work/index.json"
check_json "$work/index.json" '"Pierwszy wpis" in d["html"] and "Drugi wpis" in d["html"]' "the index did not open"
python3 -I - "$work/session.json" "$pages_password" <<'PY' || fail "sessionStorage: not just the key"
import base64, json, sys
kept = json.load(open(sys.argv[1], encoding="utf-8"))
assert len(kept) == 1, kept
(key, value), = kept.items()
assert key.startswith("brulion-key:"), key
assert sys.argv[2] not in value and len(base64.b64decode(value)) == 32
PY
echo "    the right password opens the index; sessionStorage keeps the 32-byte key, not the password"

# The link to the page with the picture, followed with the kept key: no password asked.
second="$(python3 -I - "$work/index.json" <<'PY'
import json, re, sys
html = json.load(open(sys.argv[1], encoding="utf-8"))["html"]
links = re.findall(r'<a [^>]*href="(p/[0-9a-f]{20}\.html)"[^>]*>([^<]*)</a>', html)
print(next(href for href, text in links if "Drugi wpis" in text))
PY
)"
browser_open "$site_url$second" "" "$work/session.json" > "$work/second.json"
check_json "$work/second.json" '"łąkach i źródłach" in d["html"] and len(d["files"]) == 1' \
  "the linked page did not open with the kept key"
python3 -I - "$work/second.json" "$vault/assets/łąka.png" <<'PY' || fail "the picture did not decrypt to its bytes"
import base64, json, sys
files = json.load(open(sys.argv[1], encoding="utf-8"))["files"]
(src, data), = files.items()
assert src.startswith("../f/"), src
assert base64.b64decode(data) == open(sys.argv[2], "rb").read()
PY
echo "    $second opened with the kept key, its picture decrypted to the original bytes"

# --- the incremental publish --------------------------------------------------------------------
snapshot() { # snapshot <file>: every file's SHA-256, and the ETag the server gives it
  (cd "$www" && find . -type f -print0 | sort -z | xargs -0 sha256sum) > "$1"
  (cd "$www" && find . -type f | sort) | while IFS= read -r f; do
    printf '%s etag %s\n' "$f" "$(headers -I -u "$dav_user:$dav_password" "$base/dav/${f#./}" | header_value ETag)"
  done >> "$1"
}
echo "==> Publishing again with nothing changed"
snapshot "$work/before.txt"
[[ "$(grep -c ' etag "' "$work/before.txt")" -ge 5 ]] || fail "the server gave no ETags"
read -r uploaded updated deleted unchanged < <(publish_run)
echo "    uploaded $uploaded, updated $updated, deleted $deleted, unchanged $unchanged; $(writes) writes"
[[ "$uploaded" -eq 0 && "$updated" -eq 0 && "$deleted" -eq 0 && "$unchanged" -ge 4 ]] \
  || fail "an unchanged re-publish sent something"
[[ "$(writes)" -eq 0 ]] || fail "an unchanged re-publish wrote to the server: $(grep -E ' 2[0-9][0-9]$' "$work/access.log")"
snapshot "$work/after.txt"
cmp -s "$work/before.txt" "$work/after.txt" || { diff "$work/before.txt" "$work/after.txt" >&2; fail "files or ETags changed"; }
echo "    nothing sent; every file the same bytes and ETag"

echo "==> Publishing again with one note changed"
printf '%s.\n\n![[łąka.png]]\n' "$text_two_changed" > "$vault/Blog/Drugi wpis.md"
read -r uploaded updated deleted unchanged < <(publish_run)
echo "    uploaded $uploaded, updated $updated, deleted $deleted, unchanged $unchanged; $(writes) writes"
[[ "$updated" -ge 1 && "$uploaded" -eq 0 && "$deleted" -eq 0 ]] || fail "a changed note: unexpected counts"
grep -qE "^PUT /dav/strona/$second " "$work/access.log" || fail "the changed page was not sent"
if grep -qE '^PUT /dav/strona/f/' "$work/access.log"; then fail "the unchanged picture was sent again"; fi
(cd "$www" && sha256sum -c --quiet <(grep -v -- "$second\$" "$work/before.txt" | grep '^[0-9a-f]\{64\} ')) \
  || fail "files of unchanged notes changed"
before_sum="$(grep " \./strona/$second\$" "$work/before.txt" | cut -d' ' -f1)"
[[ -n "$before_sum" && "$(sha256sum < "$site/$second" | cut -d' ' -f1)" != "$before_sum" ]] \
  || fail "the changed page kept its bytes"
browser_open "$site_url$second" "" "$work/session.json" > "$work/changed.json"
check_json "$work/changed.json" '"poprawiony w środę" in d["html"]' "the changed page does not open with its new text"
echo "    only $second sent; the picture and other pages kept their bytes"

echo "==> webdav-publish-test: PASS"
