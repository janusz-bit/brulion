# Brulion in Rust — the migration plan

The user's decision (2026-12-04, updated 2026-12-07): Brulion moves from C++20 + Qt 6 to Rust,
**incrementally**, and its interface ends on **Tauri v2** (decided 2026-12-07, superseding the
2026-12-04 choice of `atrament-rs`; `docs/DECISIONS.md`). This document is the plan: the decisions,
the starting point, what replaces what, the order of the work with each phase's gate, the risks and
the rules for anyone changing code while the move runs. A change to a decision recorded here
changes this document first.

**Status:** started 2026-12-04 (the user: "rewrite the whole project in Rust"): Phase 0's
foundation is built (below, "Phase 0 as built"): every binary links Rust and calls it at start, and
crypto's SHA-2 is the first function in Rust; its gate holds but for the release itself (Progress).
Phases 1–7 (core, CLI, app logic) run as pure Rust crates (below, "Before the bridge"); on
2026-12-07 the user switched the target UI layer from `atrament-rs` (Phase 8, superseded) to
**Tauri v2** (Phase 9) and decided **not to expand transitional C++/Qt facades further** — existing
facades already in `main` remain intact, while all remaining core, CLI, and app logic moves straight
into pure Rust crates that serve Tauri v2 (desktop and Android), WebAssembly (browser), and the CLI.

## Decisions

| # | Decision | Why |
|---|---|---|
| R1 | **Incremental, never a second app beside the first.** Originally each module moved behind a [`cxx`](https://cxx.rs) C++/Qt facade while the Qt app kept shipping from `main`. On 2026-12-07, after choosing **Tauri v2** as the target UI layer, the user dropped further transitional C++/Qt facades: existing facades stay working in `main`, and remaining modules land directly as tested pure-Rust crates powering the Rust CLI, background runners, Tauri v2, and WASM. | Avoids writing throwaway C++/Qt glue for a UI layer that is leaving, while keeping `main` continuously green and every ported crate verified against the C++ test suites and differential oracles. |
| R2 | **The end state has no Qt and no C++ of Brulion's own:** the core, the CLI, the app's logic and the backend platform layer are Rust; the interface is a **Tauri v2** web frontend over that Rust backend on desktop and Android, sharing the same frontend with the browser build (Rust compiled to WebAssembly). C++ stays only inside third-party libraries reached through bindings (llama.cpp, whisper.cpp, Luau's Analysis, PDFium). *(Updated 2026-12-07 from `atrament-rs` to Tauri v2; the earlier TypeScript/Tauri v2 app on `archive/web-v1` is a shell/packaging reference, except heavy logic now lives in Rust.)* | The user's choice. One Rust backend (`brulion-*` core and `brulion-app-*` logic) drives desktop, Android and the browser, while Tauri v2 provides a standard web UI layer without maintaining a custom GUI framework across platforms. |
| R3 | **Bottom-up along the core's dependency graph.** Existing C++ facades in `main` remain thin wrappers over Rust; per the 2026-12-07 decision, **no new transitional C++/Qt facades are added**. New ports land as pure Rust crates (using narrow host traits for platform I/O, R7) verified against the C++ test suites until the Tauri v2 + WASM app replaces the Qt shell. | Keeps the dependency order clean without spending effort on throwaway C++/Qt bindings. |
| R4 | **Once a module is in Rust, it changes only in Rust.** Its C++ files hold the facade and nothing else; a CI check fails a change that adds logic there. | Otherwise the streams keep fixing C++ that is about to go, and the two drift. |
| R5 | **Text is UTF-8 in Rust; positions are byte offsets.** The UTF-16 offsets of `QString`, the editor (`BlockDocument`, `PageController`, Vim's columns, PDF character boxes) and Atrament (D3) are converted only in facades, only for positions that cross the bridge. | Every Rust text library (regex, parley, harfrust, tree-sitter, …) works in UTF-8; carrying UTF-16 into Rust would fight all of them. The conversion is in one place and testable. |
| R6 | **The C++ tests are the oracle.** Before a module's C++ implementation goes, the same inputs — its test rows plus generated ones — run through both implementations over the bridge and agree (differential tests); then its tests move to `cargo test` with the same rows (Polish text, edge cases, malformed input), and ctest runs them. | 231 of the 281 test files in `tests/core` are data-driven (1137 `_data()` functions): years of edge cases, the specification the port must meet. |
| R7 | **The core does no I/O of its own during the move: the host lends it.** HTTP, timers, processes and the event loop come in through Rust traits (`Http`, `Clock`, `Spawner`, …). While the app is Qt, C++ implements them over `QNetworkAccessManager` (`sync/http.h`) and Qt's event loop; at the end, Rust implementations (reqwest + rustls natively, fetch in the browser) take over. Blocking work runs on a thread the host owns and reports back through a callback posted to the main thread. **No async runtime inside the core.** | One network stack and one event loop in the app (proxies, certificates, Android's lifecycle) until Qt goes; the browser build is single-threaded; a runtime-free core runs the same in the app, the CLI and the tests. |
| R8 | **Persisted formats and protocols do not change** (list below). Rust reads and writes them byte for byte as C++ does; a format change is its own decision recorded here. Caches (`index-cache.bin`, the semantic vector index) may be rebuilt once when their writer moves. | Old and new versions sync with each other over Syncthing and Nextcloud; a notebook is the user's data; scripts and AI agents parse the CLI's JSON. |
| R9 | **One Rust static library per binary** (`brulion_rust`), from one crate (`brulion-bridge`) that holds every `#[cxx::bridge]` and depends on the module crates. | Two Rust static libraries in one binary each carry Rust's standard library and clash at link time. |
| R10 | **No exceptions and no panics across the bridge.** Bridge functions return status values, never throw; a panic in Rust aborts through the crash reporter. | The Android and browser builds must not rely on exceptions crossing a language boundary. |
| R11 | **`#![forbid(unsafe_code)]` in every core crate;** `unsafe` only in `brulion-bridge`, the platform crates and Atrament's GPU and platform layers, each block with a `// SAFETY:` comment. | Notes come from anywhere (imports, sync): memory safety in the code that reads them is the main gain of the move. |
| R12 | **Rust's interface texts are `tr!` calls translated from a catalog built into the binary** (updated 2026-12-14). `brulion-tr`'s `tr!(context, text, args…)` marks a text and translates it at run time; the Polish and German translations are rows of `rust/crates/brulion-tr/src/catalog.rs` (`CATALOG`, keyed by the exact context, text and disambiguation), and a text without a row stays English. `brulion-app-shell` alone sets the process's translator — `brulion_tr::set_translator(brulion_tr::catalog_translator(language))` when a shell starts, when its settings are restored, when `settings.set` changes the language, and again on `app.bootstrap` and whenever a notebook is mounted (opened, switched to, created, loaded again) — so the desktop and Android app (`src-tauri`) and the browser build (`src-wasm`) follow the interface's language live with no call of their own. The catalog covers the Todoist download (`brulion-cloudimport/src/todoist.rs`) and the app's cloud import commands (`src-tauri/src/cloud_import.rs`); its tests (`brulion-tr/tests/catalog.rs`, and `cloud_import.rs`'s own in the `src-tauri` workspace) fail when a `tr!` of a covered source has no row or a row has no `tr!`. The decision of 2026-12-04 kept the texts in Qt's catalogs until Qt was gone; they left with Qt. | One format, written in Rust and checked by the compiler and the tests, with no second catalog format or build step; English is the fallback the whole way, so a missing row is never a missing text. |
| R13 | **MIT License (relicensed from AGPL-3.0 on 2026-12-16);** all four active Cargo workspaces (`rust/`, `src-tauri/`, `src-wasm/`, `plugins/`) share `rust/deny.toml` checked by `cargo deny` (`advisories licenses bans sources`, `yanked = "deny"`) in `.github/workflows/{rust,tauri,wasm-shell,plugins}.yml`, allowing permissive licenses plus weak file-level `MPL-2.0` and `CDLA-Permissive-2.0` for `webpki-roots`'s root CA certificate bundle (`tauri-plugin-http` → `reqwest` → `hyper-rustls`); crates are vendored for offline builds (Nix, F-Droid). | Brulion's license (LICENSE); shared dependency security and license enforcement across every workspace; Nix and F-Droid build without network. |
| R14 | **The frontend's RPC types are generated from the Rust types (2026-12-11).** `brulion-app-shell`'s typed method table (`src/methods.rs`) types the dispatcher; with its optional `schema` feature every payload derives `schemars::JsonSchema` (MIT), and `brulion-rpc-tsgen` emits `web/src/rpc/protocol.generated.ts` from the schemas in two contracts — what Rust reads (params) and what Rust writes (results, events). CI fails on a stale file. Chosen over `ts-rs` (which types a non-`Option` field with `#[serde(default)]` as required and `u64` as `bigint`) and `specta` (a release candidate); see docs/TAURI.md, "The RPC contract". | The hand-written `protocol.ts` had drifted (fields the frontend read that Rust never sent, 48 methods missing from `RPC_METHODS`); only names were checked. |

**Recording the oracles' answers again.** The fixtures of the differential tests
(`rust/crates/*/tests/*.txt.gz`) are what the C++ answered when they were recorded; when the C++
changes (a new role, a different signal order, a spell-check rule) they go stale and the Rust tests
that replay them fail. Where nothing compiles (the Raspberry Pi) GitHub records them:
`.github/workflows/oracle.yml` runs on every pushed branch `oracle/**` and by hand. The request is a
commit, `.github/oracle-request.txt`, one line per oracle — `<crate> <generator.py> <count> <output
path in the repository> [seed]` (count `-` for a generator that takes only the oracle, as
brulion-spell's `generate.py`); the counts and seeds are those the committed fixture was made with
(the count a Rust test asserts, the fixture's line count). The job configures as ci.yml's Linux job (Qt 6.12.0,
Clang 18, sanitizers, main's compiler cache), reads the build recipe in the header of the oracle's
`.cpp` (`scripts/oracle.py`: the libraries it names become CMake targets, so the link comes from the
project's CMake), builds only those programs, runs each generator (TZ=UTC, offscreen, fresh HOME)
and uploads the files under their repository paths as the artifact `oracle-<branch>` (`/` as `-`).
Then `gh run download <run> -n oracle-<branch> -D <folder>` and commit the files on the branch that
needs them. A generator must not name a folder of its own machine (a hard-coded `/tmp/…`).

## Where it starts (measured 2026-12-04, v0.36.8)

| Part | Lines | Notes |
|---|---|---|
| `src/core` | 242 k C++ | 60 modules, GUI-free (QtCore + QtNetwork; QtGui only in io's paper documents) |
| `src/app` | 255 k C++ + 142 k QML | of the C++: roughly 100 k logic under the QML (the shell's 75 k besides its self-tests, mostly `Workspace*` and `AppSettings`; content, planning, io, gitpanel, codefiles, notify, the editor's model) and 38 k views already drawn by Atrament (block editor 18 k, views 17 k, extension pages 3 k) |
| `src/atrament` | 51 k C++ | 27 k Qt-free core (ui, text, layout, scene, raster, gpu, base), 5 k Qt host, 17 k its own platforms (Wayland, X11, freedesktop, Win32, Android, web), the gallery |
| `src/cli` | 27 k C++ | `brulion-cli`, MCP, ACP; built on `core/notebook` only |
| `src/platform`, `src/ipc`, `src/app/background` | 16 k C++ | JNI, D-Bus, WinRT, Emscripten; the single-instance socket and the remote control; Android's headless processes |
| `android/` | 12 k Kotlin | stays Kotlin; 92 `@JvmStatic` methods called from C++, 14 `external fun` called from Kotlin |
| `tests/` | 373 k | 135 core, 175 app (plus 64 in-app self-tests), 90 Atrament, 19 platform, 10 CLI, 3 IPC test targets; Playwright browser tests; Android emulator tests; benchmarks |
| third party | — | BearSSL, HarfBuzz, llama.cpp, Luau (with Analysis), miniz, qrcodegen, whisper.cpp, zstd; wgpu-native (Rust) from nixpkgs and `nix/wgpu-native/flake.nix` (rust-overlay 1.100 + cargo-ndk) |

The core's modules by layer (a module depends only on lower layers; thousands of C++ lines):

| Layer | Modules |
|---|---|
| L0 | util 1.5, log 1.6, crypto 1.2, syntax 0.5, diagram 4.3, docscan 1.2, fsrsfit 0.5, gitcli 5.5, term 3.8, vim 7.5, webhook 0.4, tailscale 0.8, appupdate 0.2, uilayout 0.2 |
| L1 | text 1.1, applock 0.3, chat 1.8, drawing 8.1, secretdrop 0.3, webpicture 0.7 |
| L2 | dates 4.3, codefiles 3.7 |
| L3 | markdown 22.9, calc 7.5, periodic 0.7, schedule 0.6 |
| L4 | vault 8.1, canvas 3.4, chart 1.2, encryption 1.0, spell 1.0, media 1.0, qr 0.5, stats 0.4, codethreads 0.3 |
| L5 | index 13.2, sync 12.8, comments 0.4 |
| L6 | acp 6.3, ai 6.9, dataview 7.2, github 5.1, attachments 4.1, reminders 2.5, mstodo 1.0, agentlimits 0.8 |
| L7 | views 3.5, agentusage 2.0, semantic 2.0, speech 1.2, codeai 0.5, writing 0.5, aireport 0.4 |
| L8 | notebook 6.6 |
| L9 | io 29.0, extensions 11.5, backup 2.9, automation 2.4 |
| L10 | caldav 9.5, publish 4.6, clipper 2.8, pdfoutline 1.8, cloudimport 1.3 |

A facade costs what the module's API is wide and how many files use it: markdown 3.3 k lines of
public headers / 170 including files, sync 2.6 k / 49, index 1.7 k / 84, notebook 1.6 k / 62,
vault 1.1 k / 103, calc 0.8 k / 17, dates 0.5 k / 127, crypto 0.4 k / 15, vim 0.8 k / 2, term
0.8 k / 6.

What the core takes from Qt (occurrences in `src/core`): `QString` 20 k, `QList` 4.2 k,
`QStringView` 3.7 k, `QJsonObject` 1.2 k, `QRegularExpression` 861 in 144 files (120 lookarounds,
which Rust's `regex` does not have), `QDateTime` 773, `QDate` 640, `QUrl` 628, `QTimeZone` 179,
`QXmlStreamReader` 80; `QObject` classes with signals in 31 headers (the sync engine, the WebDAV
client, the schedulers, the vault, the terminal, …); `QNetworkAccessManager` behind `sync/http.h`
and in five other modules; `QProcess` in gitcli, codefiles' search, acp and tailscale; `tr()` 577
and `QCoreApplication::translate` 139 times.

## Formats and protocols that stay (R8)

| What | Where it is defined |
|---|---|
| Notes, `.brulion/config.json` (unknown keys kept), `.brulion/dictionary.txt`, `.brulion/comments/*.md` | docs/SYNTAX.md, docs/NOTEBOOK-SETTINGS.md, `vault/vaultconfig.h` |
| Meld Encrypt: inline `%%🔐γ…🔐%%` (v0–v2 read, v3 read and written) and `.mdenc` JSON (1.0, 2.0 read, 3.0 read and written) | `encryption/meld.h` |
| End-to-end sync encryption: the `BRLN` v1 header, AES-256-GCM in 64 KiB STREAM chunks, HKDF, AES-SIV names in base32, `.brulion/encryption.json` with PBKDF2-SHA-512 (600 k rounds) | docs/SYNC-ENCRYPTION.md, `sync/encryption*.h` |
| The device's state per notebook, `<AppData>/vaults/<id>/`: `store.json` (sync state, merge bases, renames, trash, reminders, UI state, extension timers), `sync-history.json`, `.sync-lock`, version history (`history/index/<sha1>.json`, `objects/<id>.txt`) | `vault/localstore.h`, `sync/synchistory.h`, `sync/syncengine.h`, `vault/history.h`, `notebook/session.h` |
| Conflict copies `Name.conflict-<device>-<yyyyMMdd-HHmmss>.ext`; backups `Brulion-<notebook>-…zip` with the manifest in the ZIP's comment | `sync/`, `backup/backup.h` |
| The app's settings: **QSettings' INI format** (`Brulion/Brulion.ini`, `Brulion-<profile>`; `settings.ini` in IDBFS on the web), read by the CLI too; secrets as files under `<AppData>/secrets/`; PIN hashes `pbkdf2-sha512$iter$salt$hash` | `shell/appsettings.cpp`, `cli/context.cpp`, `ipc/profile.h`, `crypto/secrethash.h` |
| Caches, rebuilt when their writer moves: `index-cache.bin` (`BRULIDX1`, version 2), the semantic vector index | `index/indexcache.h`, `semantic/vectorindex.h` |
| The CLI's output `{ok, command, vault, result\|error, warnings}` with its error codes, the `brulion-export v1` JSON, the MCP tools' schemas | docs/CLI.md, `cli/registry.cpp`, `cli/mcp.cpp` |
| The single-instance messages, the remote control's JSON lines (protocol version in `hello`), ACP (JSON-RPC 2.0 over stdio, version 1) | `ipc/appmessage.h`, `ipc/controlprotocol.h`, docs/CLI.md, `acp/acp.h` |

## What replaces what

| Today | In Rust | Notes |
|---|---|---|
| `QString`, `QStringView`, `QChar` | `String`, `&str`, `char` | UTF-8 (R5) |
| `QList`, `QHash`, `QSet` | `Vec`, `HashMap`, `HashSet`; `indexmap` where order matters | |
| `QDate`, `QTime`, `QDateTime`, `QTimeZone` | [`jiff`](https://docs.rs/jiff) (`civil::Date`, `civil::DateTime`, `Zoned`) with its bundled time-zone database on Windows, Android and the web | reminders stay local wall-clock time (`DateSpec`), never through UTC |
| `QLocale`'s formats | own tables beside `languages.h`'s list; [`icu4x`](https://github.com/unicode-org/icu4x) where CLDR data is needed | |
| `QRegularExpression` (PCRE2) | [`regex`](https://docs.rs/regex); [`fancy-regex`](https://docs.rs/fancy-regex) or a hand-written scanner for the 120 lookarounds | `\w`, `\b` and case folding differ; every pattern keeps its old tests |
| `QJsonDocument` | [`serde_json`](https://docs.rs/serde_json) with a writer matching Qt's output (sorted keys, 4-space indent, Qt's number format) | for files that are compared or synced (R8) |
| `QXmlStreamReader` | [`quick-xml`](https://docs.rs/quick-xml) | WebDAV, CalDAV, OPML, imports |
| `QUrl` | [`url`](https://docs.rs/url) | |
| `QNetworkAccessManager` | the `Http` trait (R7) | |
| `QProcess` | `std::process` behind `Spawner`; [`portable-pty`](https://docs.rs/portable-pty) for terminals (POSIX PTY, ConPTY) | |
| `QObject` and signals | plain structs, callbacks and channels; state machines without I/O where a module allows | a facade turns callbacks into Qt signals |
| `QSaveFile` | write a temporary file, then rename over the target | Windows: an open file blocks a replace, as today |
| `QSettings` (INI) | an own reader and writer of QSettings' INI dialect (`%`-escaped keys, `@Variant(…)`, `@ByteArray(…)`, `[General]`) | needed by the CLI (Phase 6) and the app's logic (Phase 7) |
| BearSSL, `QCryptographicHash` | RustCrypto: `sha1`, `sha2`, `hmac`, `hkdf`, `pbkdf2`, `aes-gcm`, `aes-siv` | docs/SYNC-ENCRYPTION.md's test vectors |
| miniz, zstd | `flate2` (miniz_oxide), `zip`, `zstd` | |
| (the web scanner's JPEGs) | `image` (feature `jpeg` only, over `zune-jpeg`) in `brulion-app-scan` | pure Rust, MIT OR Apache-2.0; already in `src-tauri/Cargo.lock` through `arboard` |
| qrcodegen | [`qrcodegen`](https://docs.rs/qrcodegen) (the same author's Rust port) | |
| io's own SQLite reader | ported as it is (read-only, no C) | imports of Apple Notes, Trilium |
| Luau | [`mlua`](https://docs.rs/mlua) with its `luau` feature | Luau's **Analysis** (type checking against `brulion.d.luau`) has no Rust binding: a small C++ shim behind `cxx` |
| llama.cpp, whisper.cpp | `llama-cpp-2`, `whisper-rs`, or the existing wrappers behind `cxx` | `3rdparty/*/pin.json` stays the pin |
| Hunspell | [`spellbook`](https://github.com/helix-editor/spellbook) (`0.4.2`, pure Rust, `no_std`, `MPL-2.0`, allowed in `rust/deny.toml`) in `brulion-spell` | Decodes UTF-8 and 8-bit `.aff`/`.dic` files (ISO8859-1/-2/-15) via `brulion_spell::encoding` and discovers desktop Hunspell/LibreOffice dictionaries; Android and browser fall back to the native WebView/browser checker by default |
| Tesseract (loaded at run time) | `libloading` | |
| PDF: PDFium, Qt PDF, poppler, Android's `PdfRenderer` | `pdfium-render` on the desktop, `PdfRenderer` through Kotlin on Android; Qt PDF and poppler dropped | io's paper documents: [`krilla`](https://github.com/LaurenzV/krilla) or `printpdf` for PDF, an own DOCX writer |
| QPainter, Qt SVG (drawings, canvases, their export) | HTML5 Canvas / SVG in the Tauri v2 web frontend; [`resvg`](https://github.com/linebender/resvg) / `tiny-skia` where Rust rasterizes headlessly (e.g. paper export) | |
| Image decoding (Qt's plugins, Atrament's libpng, libjpeg, libwebp, WIC) | the [`image`](https://docs.rs/image) crate's pure-Rust decoders (and the WebView / browser for display) | untrusted pictures meet memory-safe code |
| Qt Multimedia + FFmpeg (playback, video, recording) | HTML5 `<audio>`/`<video>` + Web Audio / MediaRecorder in the Tauri v2 frontend (and native Rust/Kotlin plugins where the WebView falls short, e.g. background recording on Android) | decided in Phase 9 |
| Printing (`QPrintDialog`, Android's `PrintManager`, the browser) | WebView / browser `window.print()`, `PrintManager` through Kotlin on Android, or XDG print portal / Windows print API from Rust where needed | |
| File pickers (QPA, portals, `QWasmLocalFileAccess`, SAF) | Tauri v2 dialog plugin (`rfd` / `ashpd` on desktop), SAF through Kotlin on Android (`archive/web-v1`), `<input type=file>` / File System Access API on the web | |
| The tray, its layer-shell calendar | Tauri v2 tray (`tray-icon` / `ksni` on Linux), optional small native/Tauri window for the tray calendar | |
| D-Bus notifications; WinRT toasts, the Run key | Tauri v2 notification plugin / `zbus` on Linux, `windows` crate on Windows | |
| Qt's JNI (`QJniObject`, `RegisterNatives`) | Tauri v2 Android plugins + [`jni`](https://docs.rs/jni) + `ndk`; the Kotlin stays (reference: `archive/web-v1`) | |
| Emscripten (`EM_JS`, IDBFS, Qt for WebAssembly single-threaded) | `wasm32-unknown-emscripten` while Qt stays; `wasm32-unknown-unknown` + `wasm-bindgen`/`web-sys` (IndexedDB, Notification, BroadcastChannel) under the shared Tauri v2 web frontend at the end | |
| `QLocalServer` (single instance, remote control) | Unix sockets with `SO_PEERCRED` (`rustix`), named pipes with the SID check (`windows`); Tauri single-instance plugin where applicable | |
| Qt Quick / QML + Atrament (`src/app/qml`, `src/atrament`) | **Tauri v2** web frontend (DOM/Canvas/WebView on desktop and Android, browser on the web) over the Rust core and Phase 7 `brulion-app-*` backend | Decided 2026-12-07; supersedes `atrament-rs` (Phase 8). Existing `rust/crates/atrament-*` crates stay archived in `rust/atrament` (P16) |
| QtTest | `cargo test`, [`insta`](https://insta.rs) snapshots, [`proptest`](https://proptest-rs.github.io/proptest/) for the parsers | |

## Phases

Each phase ends with a **gate**: checks that hold on `main`, in a release. Lines are C++ to
replace; their tests come on top. Phases 1–5 can overlap where the graph allows (a module moves
when everything it depends on has moved, or through the C++ facade of what has not).

### Phase 0 — the foundation (no feature moves)

* The toolchain in the flake: one pinned Rust (rust-overlay, as `nix/wgpu-native/flake.nix` does)
  in the dev shell, the package and the checks; targets `x86_64`/`aarch64-unknown-linux-gnu`, the
  three Android ABIs (cargo-ndk with the NDK `nix/android.nix` pins), `x86_64-pc-windows-msvc`,
  `wasm32-unknown-emscripten` (matching emsdk's version and flags). Crates vendored
  (`importCargoLock`); `rust/` in `nix/package.nix`'s source set; the F-Droid recipe builds Rust
  from source.
* A Cargo workspace in `rust/`: `crates/brulion-<module>` per module, `crates/brulion-bridge` (R9).
  CMake reaches it through [Corrosion](https://github.com/corrosion-rs/corrosion), or a custom
  command calling Cargo where Corrosion falls short (Emscripten);
  `brulion_add_core_module(… RUST)` links the bridge into a module whose implementation is Rust.
* The bridge's toolkit: `QString` ↔ `&str`/`String`, UTF-16 ↔ UTF-8 offset maps (R5), `QDate` ↔
  `jiff::civil::Date`, status values for errors (R10), the `tr!` macro and its catalog script
  (R12), Rust's `log` records into the C++ logger, the I/O traits (R7) with their Qt
  implementations.
* Tests: `cargo test`, `cargo clippy -D warnings`, `cargo fmt --check`, `cargo deny` in ctest and
  CI's lint job; `brulion_add_rust_test` (one crate's tests as one ctest entry); the
  differential-test harness (R6); the sanitizer job with Rust linked.
* The first real function in Rust, small and without state, called by the app on every platform
  (a candidate: `fsrsfit`, or `crypto`'s SHA-256).

**Gate:** a release whose Nix package, AppImages, Windows ZIP and installer, Android APK (every
ABI, the Play build, F-Droid's recipe) and browser build call Rust; `nix flake check` and CI's
sanitizer job green; the build's time and the binaries' sizes recorded in docs/PERFORMANCE.md.

### Phase 0 as built (2026-12-04)

What Phase 0 put in place, and the decisions taken on the way (P1–P18; each changes here first).

* **The toolchain.** `flake.nix` builds the Rust `rust/rust-toolchain.toml` names from rust-overlay
  (pinned in `flake.lock`): the dev shell's and `packages.rust-toolchain` have every target
  (`x86_64`/`aarch64-unknown-linux-gnu`, `aarch64-linux-android`, `armv7-linux-androideabi`,
  `x86_64-linux-android`, `x86_64-pc-windows-msvc`, `wasm32-unknown-emscripten`), the package, the
  command line and the checks the host's, each APK its ABI's. `rust/Cargo.lock`'s crates are vendored
  with `importCargoLock` and found through `rustPlatform.cargoSetupHook`. Outside Nix,
  `scripts/rust-setup.sh` installs the same Rust through rustup (CI, the AppImages' containers;
  F-Droid's recipe through rustup's srclib).
* **CMake ↔ Cargo** (`cmake/BrulionRust.cmake`): one custom target runs Cargo for the target CMake
  builds (picked from CMake's: the Android ABI, MSVC, Emscripten) and always runs (Cargo decides
  what is out of date); the static library is the imported target `brulion_rust`, linked through
  `brulion_core_bridge` (`src/core/bridge`). `brulion_add_core_module(… RUST)` links the bridge into
  a module; `brulion_add_rust_test(<crate>)` makes one crate's `cargo test` the ctest entry
  `rust_<crate>`; originally ctest also ran `rust_clippy`, `rust_fmt`, `rust_deny`,
  `rust_bridge_rules`, and `rust_tr`. Following Phase 10's removal of CMake/ctest, those checks run
  directly in GitHub Actions: `rustfmt`, `clippy -D warnings`, `cargo test`,
  `scripts/rust-bridge-check.py`, and four-workspace `cargo deny --config <path-to>/rust/deny.toml
  --workspace check advisories licenses bans sources` across `rust/`, `src-tauri/`, `src-wasm/`, and
  `plugins/` (`.github/workflows/{rust,tauri,wasm-shell,plugins}.yml`; `rust/deny.toml` allows
  `CDLA-Permissive-2.0` for `webpki-roots`), alongside `.github/workflows/fastlane-metadata.yml` for
  Android store metadata. `BRULION_RUST_CHECKS=ON` makes a missing tool an error, `BRULION_RUST_OFFLINE=ON`
  runs Cargo without the network. Every crate of `rust/crates/brulion-*` (but the bridge, which
  `tst_bridge` tests) gets its `rust_<crate>` by itself, on each platform whose ctest runs (Linux,
  the Nix checks, Windows; Android's and the browser's builds cross-compile only the bridge's
  library, which links the crates it uses). The Cargo runs take turns (one target folder); on
  Windows each takes two cores (`CARGO_BUILD_JOBS`, `RUST_TEST_THREADS`, ctest's `PROCESSORS`),
  since one compiling on all four of CI's beside the Qt tests made timing tests fail there.
* **The toolkit** (`src/core/bridge`, C++, and the crates): `bridge/qstring.h` (QString ↔ `&str`,
  bytes ↔ `&[u8]`), `bridge/text.h` (`Utf8Text`: a text's positions both ways, brulion-text-offsets),
  `bridge/dates.h` (QDate ↔ `rs::Date` ↔ `jiff::civil::Date`), `bridge/status.h` (`rs::Status`),
  Rust's `log` records into the event log (`bridge/logsink.h`), `tr!` (`brulion-tr`, translated by
  `bridge/translate.h`), the host's `Clock`, `Http` and `Spawner` (`brulion-host`'s traits;
  `bridge/host.h`), `bridge::installRust()` (`bridge/runtime.h`) and the differential-test
  harness `tests/common/differential.h`. ctest `tst_bridge` checks all of it from C++.
* **The first function in Rust:** `crypto::digest`, `crypto::digestSize` and `crypto::Hasher`
  (SHA-256, SHA-512) are a facade over `brulion-crypto` (RustCrypto's `sha2`; the crate ported
  before the bridge, which keeps `sha2` 0.10 with its `hmac`/`hkdf`/`pbkdf2` 0.12 — 0.10 has no
  `zeroize`, so a `Hasher`'s state is not wiped, as its documentation says);
  `tst_crypto_differential` ran BearSSL and Rust on tst_crypto's rows and 600 generated inputs
  before the facade replaced BearSSL's hashing, and keeps running them (BearSSL stays for HMAC,
  PBKDF2, HKDF and AES until the module moves). Every binary calls Rust at start:
  `bridge::installRust()` in the app (all platforms; the log's session line names Rust's version),
  `brulion-cli` and Android's background processes.

| # | Decision | Why |
|---|---|---|
| P1 | **No Corrosion:** a custom target calling Cargo (`cmake/BrulionRust.cmake`). | One way for every target — Corrosion falls short with Emscripten — and nothing to fetch or vendor besides cargo and rustc. |
| P2 | **cxx's C++ is generated by brulion-bridge's `build.rs` (cxx-gen) into `<build>/rust/cxxbridge` and compiled by CMake** with the build's compiler and flags (sanitizers, the NDK's, em++, cl.exe); cxx's own `cxx.cc` is compiled by `cc` with the build's compiler, passed as `CXX_<target>`. A bridge is a file directly in `brulion-bridge/src` with a line starting `#[cxx::bridge`; CMake and `build.rs` find the same files. | The generated code meets the same compiler as the C++ that calls it; the versions of cxx, cxx-gen and the code generator come from one lock (no separate `cxxbridge` binary to match). |
| P3 | **The flake wraps rust-overlay's toolchain without the GCC wrapper it propagates.** | It came first on the dev shell's PATH: `cc` was GCC there, and linking build scripts failed (E2BIG). |
| P4 | **Debug builds use Cargo's dev profile, all others the release one** (thin LTO, `panic = "abort"` in both). | The release profile's single codegen unit and LTO cost seconds, not minutes; a debug build stays debuggable. |
| P5 | **`tr!` asks the process's translator, which the shell keeps in the interface's language** (updated 2026-12-14; R12). `brulion_tr::translate` reads one process-wide slot (`set_translator`); a host that sets none (the CLI, a tool, a test) gets English. A test that sets it — or starts a shell, which does — beside the other tests of its binary takes `brulion_tr::isolate_thread()`: its thread then sets and asks a translator of its own. While Qt was in the process the slot held `QCoreApplication::translate`. | Rust's texts follow the language the app shows on every thread (an import downloads on a worker thread), and the parallel tests of one binary do not change each other's texts. |
| P6 | **A text reaches the catalog as a row written beside its `tr!`'s exact key** (updated 2026-12-14; R12): context, English text, disambiguation, Polish, German, in `brulion-tr/src/catalog.rs`. `brulion_tr::source_keys` reads the `tr!` calls of a source for the tests that hold the two together; the generator of the Qt era (a C++ file of the texts for Qt's extraction tool) was removed with Qt. | A row that differs from its `tr!` by one byte is never found, so the tests compare them rather than a person. |
| P7 | **A QString's lone surrogate crosses as U+FFFD** (`bridge::utf8Of`). | `QString::toUtf8()` drops it, which would shift every position after it by one (found by tst_bridge's round trips). |
| P8 | **The first function: crypto's SHA-2** (one-shot and in pieces). | Small, stateless enough, used by the app (Meld's oldest notes) and checkable against BearSSL, which stays in the build for the module's other primitives. |
| P9 | **Log levels:** error → critical, warn → warning, info → info, debug/trace → debug; **categories:** `brulion_<module>[::…]` → `brulion.<module>`, a target already named `brulion.…` as it is, other crates → `brulion.rust`. A panic is logged (critical, `brulion.rust`) and the log written before the abort. | One event log with its redaction, verbosity and filters for both languages; a crash report says what panicked. |
| P10 | **The host's callbacks are always queued** to its main thread, also when asked there: never inside `send`, `cancel`, `spawn` or `kill`. | A Rust caller holding a lock while it sends cannot deadlock on its own callback. |
| P11 | **Rust outside Nix comes from rustup** pinned by `rust/rust-toolchain.toml` (`scripts/rust-setup.sh`, rustup-init's SHA-256 pinned); F-Droid's recipe uses rustup's srclib and fetches crates during the build. | The runners have rustup; one file pins the version for Nix, CI, F-Droid and people. |
| P12 | **Android CI builds the bridge for all three ABIs** (NDK r27c's Clang for cxx's C++); the APK stays arm64-v8a, `nix build .#brulion-android-x86_64` the emulator's. | Every ABI proven without three Qt-for-Android downloads per run. |
| P13 | **jiff without its time-zone database** for now (`default-features = false`, civil dates). | Reminders are local wall-clock time; zones come with the module that needs them (and their size is measured then). |
| P14 | **`cargo-deny` enforces `advisories`, `licenses`, `bans`, and `sources` (`yanked = "deny"`) across all four active workspaces (`rust/`, `src-tauri/`, `src-wasm/`, `plugins/`)** using the single shared `rust/deny.toml` in `.github/workflows/{rust,tauri,wasm-shell,plugins}.yml` (superseded the earlier Phase 0 split where advisories only warned). Allowed licenses include `CDLA-Permissive-2.0` (`webpki-roots` root CA bundle via `tauri-plugin-http` → `reqwest` → `hyper-rustls`); unfixed upstream Tauri/GTK3/zbus advisories are explicitly justified in `rust/deny.toml`'s `[advisories].ignore`. | Keeps every shipped workspace under one enforced license and RustSec security policy without silently dropping new advisories. |
| P16 | **Separate Cargo workspaces** (originally two on 2026-12-04: `rust/` for Brulion's crates and `rust/atrament/` for `atrament-rs`; now four active workspaces — `rust/`, `src-tauri/`, `src-wasm/`, `plugins/` — plus the archived `rust/atrament/`). The superseded `atrament-rs` crates stay in `rust/crates/atrament-*` under `rust/atrament` as a historical record only (its CI jobs and `.github/workflows/atrament-rs-windows.yml` were removed after Tauri v2 superseded `atrament-rs` on 2026-12-07). All four active workspaces share `rust/deny.toml` in CI (`.github/workflows/{rust,tauri,wasm-shell,plugins}.yml`); Nix builds take `rust/` without `atrament-rs` (`nix/rust-sources.nix`). | Vendored, one lock was 575 MB of sources (77 MB compressed) — wgpu, winit, the `windows*` crates with their import libraries, AccessKit, zbus — for an app that links none of it: every Nix build (`importCargoLock`), the release's `rust-vendor` tarball (Flathub, distributions) and the Nix checks' compile would carry it. Apart: Brulion's 108 MB (18 MB compressed), atrament-rs's 468 MB (59 MB). Moving the crates into `rust/atrament/crates` would break their 30 paths to the repository's fonts, goldens and shaders (and every running stream's patches): `package.workspace` keeps them. |
| P17 | **jiff is civil-only in `[workspace.dependencies]`** (`std`, `alloc`); the crates that need zones (`brulion-dates`, `-schedule`, `-markdown`, `-log`, `-comments`, `-vault`) name `tz-system`, `tzdb-zoneinfo`, `tzdb-bundle-platform` themselves. | Keeps P13 for the bridge, so for every binary, while the ported crates keep their zones: Cargo unifies features over the packages it builds, and the app builds only `brulion-bridge`'s. |
| P18 | **clippy's `needless_range_loop` stays an error** like every other lint (`-D warnings`): a loop flagged by it becomes an iterator over the slice; where the index walks several arrays in step, the function says so with its own `#[allow]` and the reason. | Rust 1.100's clippy flagged loops in crates ported before CI ran clippy; a workspace-wide allow (tried first) hid the next ones too. The six in brulion-markdown (`pageprops.rs`) and brulion-diagram were plain walks over one slice, rewritten without changing what they do. |
| P15 | **Linux programs that link Rust lose Intel CET's mark (IBT, SHSTK)**: the linker marks a program only when every object is marked, and stable Rust has no option to mark its code (`-Zcf-protection` is unstable) nor a marked standard library. Windows keeps Control Flow Guard (`-Ccontrol-flow-guard=checks` for Rust's code) and `/CETCOMPAT`; ARM64's branch protection and every other hardening option are unaffected. Back when Rust stabilises `cf-protection` (and ships its standard library with it). | Forcing the mark (`-z force-ibt`) would be a lie the hardware could enforce one day: Rust's code has no `endbr64` at indirect-call targets. (Linux does not enforce user-space IBT today; the loss is the shadow stack glibc could turn on for a fully marked program.) |

### Phase 1 — the leaves (≈ 26 k lines)

Modules other core modules do not depend on, with narrow APIs: `crypto` + `applock`, `fsrsfit`,
`syntax`, `diagram`, `docscan`, `webhook`, `uilayout`, `vim` (checked against Vim itself,
`scripts/vim-oracle.py`), `term` (the terminal's VT engine), `gitcli` (through `Spawner`),
`tailscale`, `appupdate`.

**Gate (every phase from here on, per module):** its C++ is a facade (R3), its differential tests
passed before the C++ implementation went, its tests run under `cargo test`, nothing slower in
`tests/bench`.

### Phase 2 — text, dates, the calculator, Markdown (≈ 42 k lines)

`util` and `text` (in both languages, R3), `dates` (natural-language dates in every language of
`languages.h`, recurrence), `periodic`, `schedule`, `calc`, `codefiles`, then **`markdown`** — the
widest API (3.3 k lines of headers, 170 including files). Its facade builds the C++ structures
from one flat buffer per parse and converts offsets once; the editor's per-keystroke path is
benchmarked before and after, and the facade does not land if typing gets slower.

**Gate:** docs/SYNTAX.md unchanged (the dialect does not move); `tst_markdown*`, the editor's tests
and self-tests green; the journal's benchmarks no slower.

### Phase 3 — the notebook on disk (≈ 58 k lines)

`vault` (with `LocalStore` and the version history), `index` (and its cache, R8), `canvas`,
`drawing`, `comments`, `reminders`, `dataview`, `views`, `stats`, `spell`, `qr`, `media`,
`attachments`, `encryption` (Meld), `chart`, `chat`, `codethreads`.

**Gate:** a notebook and its device state written by the previous release open in the new one and
the other way round; only the index cache is rebuilt, once.

### Phase 4 — the network and sync (≈ 41 k lines)

`sync` (WebDAV, the folder transport, the 3-way merge, end-to-end encryption) over the `Http`
trait, `github`, `mstodo`, `webpicture`, `secretdrop`, `ai`, `semantic`, `speech`, `writing`,
`aireport`, `codeai`, `acp`, `agentlimits`, `agentusage`.

**Gate:** two devices, one on the previous release and one on the new, sync both ways (the
end-to-end tests' setup); docs/SYNC-ENCRYPTION.md's vectors pass in Rust.

### Phase 5 — the top of the core (≈ 72 k lines)

`notebook`, `automation`, `backup`, `extensions` (Luau through `mlua`, Analysis through its shim;
`tst_extensions_docs` runs every ```` ```luau ```` example of the documentation), `io` (imports,
exports; the paper documents leave QtGui), `caldav`, `publish`, `clipper`, `pdfoutline`,
`cloudimport`.

**Gate:** `src/core` holds facades and the three helpers only; the core's crates build for every
target with no Qt.

### Phase 6 — the binaries without an interface (≈ 30 k lines)

* `brulion-cli` in Rust: the command registry, arguments, help and JSON Schema, the MCP server
  with its HTTPS sign-in, ACP's agent and host, the remote control's client, the settings'
  INI reader. The CLI's tests run against the Rust binary; its JSON does not change (R8).
* Android's headless processes (`src/app/background`: the reminder check and its Nextcloud sync,
  `brulion://` automation) become Rust called from Kotlin, without QtService.

**Gate:** `brulion-cli` links no Qt and no Brulion C++; `nix/cli.nix` builds it with Cargo alone.
The first Brulion binary in Rust only.

#### The CLI's framework (`brulion-cli`) — the phase's first area

Started 2026-12-06 (branch `t3/rust-cli-framework`), ahead of `brulion-notebook`: the crate
`rust/crates/brulion-cli` (a library and the binary `brulion-cli-rs`, named so beside the C++
`brulion-cli` that ships; `#![forbid(unsafe_code)]`, no Qt, no async runtime) holds everything around
the commands. The C++ stays the source of truth until the commands are ported.

* **What exists** (C++ file → Rust module): `args.cpp` → `args` (global options, the command's words
  with the default subcommands `journal`/`week`/`month`/`app`, options anywhere, `--`, `--flag=value`,
  the errors with the C++'s texts and `bad_*`/`missing_*`/`extra_arguments` codes, exit 2;
  `checkArguments` for the MCP path); `registry.cpp`, `cli_p.h` → `registry` (descriptors, usage
  lines, `help` byte for byte, the JSON Schema per command and `schema`'s document, the shell
  completion scripts); `output.cpp` → `output` (the envelope, the text for people, the terminal's
  safe text, unified diffs over `brulion-sync`'s line diff); `context.cpp` → `context` and `execute`
  (the run's context, one call's helpers for arguments, warnings and dates, the read-only and
  destructive policy, exit codes); `run.cpp` → `run` (the program: output formats, `--help`, the
  language of messages); `mcp.cpp`, `mcp_p.h` → `mcp` (JSON-RPC over stdio, the handshake and the
  per-request protocols, `initialize`/`ping`/`tools/list`/`tools/call`/`server/discover`, the error
  shapes, the 16 MiB line limit, the policy of which tools are offered, the agent's instructions);
  of `commands_meta.cpp` and `commands_tools.cpp`: `version`, `help` (also `--json`), `schema`,
  `completion`, `init`, `date parse`, `calc`.
* **The registry's 183 descriptors** are generated from the C++ by
  `rust/crates/brulion-cli/tools/gen_registry.py` (a small interpreter of the C++ subset the
  `add<Family>Commands()` functions use) into `registry/defs.rs`, in `registry.cpp`'s order; a test
  checks them against docs/CLI.md's command table, as `tst_cli_args` does the C++'s. A command
  whose handler is not ported answers `not_ported` (exit 1). Once the C++ is gone `defs.rs` is the
  source of truth and the script goes.
* **The seams** for what has not moved: the notebook (filled by part 1, below; first it was behind
  `NotebookOpener`/`Notebook`), the app's settings behind `Settings` (QSettings' INI: `brulion-qsettings`, on
  branch `t3/rust-port-ipc-settings`, is not merged; without it the app's language, current
  notebook and recent notebooks are unknown to the Rust binary, marked `TODO(Phase 6)` in
  `context.rs`), the environment and standard input as functions, so tests need no process state.
* **Tests:** all ten test functions of `tst_cli_args` (every row: 44 command lines, 11 argument
  checks, 15 terminal strings, the diffs, the registry's invariants, the schema, the docs table; the
  translated help in its own test file, as the translator is global), plus the help of three commands
  worked out by hand from `registry.cpp`, the envelope and the text output as tables, the program end
  to end over in-memory streams (policy before notebook, exit codes, `help`, `schema`,
  `completion`, `date parse`, `calc`, `init`), and the MCP protocol layer through `serve` and the
  dispatcher (both protocol eras, every error shape, the policies' effect on `tools/list`), and six
  property tests (the parser, the terminal's text, diffs, the envelope, MCP lines). 46 tests in all. Not ported: `tst_cli_process` (4.5 k lines: it runs the binary over notebooks), which comes
  with the commands, and the other `tst_cli_*` (HTTP, remote MCP, ACP, clip).
* **Differences from the C++** (each pinned by a test): `version` has no Qt — `qt` is "" and the
  plugins over llama.cpp are `found: false`; positions the C++ counts in UTF-16 units (`date parse`'s
  `matched`) are converted from bytes where they leave the program (R5); `--profile` stands for
  `BRULION_PROFILE` inside the context, the process's environment is not changed; the texts are
  English — the CLI sets no translator and the built-in catalog has no rows of `brulion::cli` yet
  (R12, P5) —, though every text goes through `tr!` in the C++'s context `brulion::cli` with its
  exact source.
* **What remains for the commands:** every command that opens the notebook (about 150 of the 183;
  they need `brulion-notebook`), `uri parse|build|run` (`automation`), `import` (`io`), `clip …`
  (`clipper`), the commands that drive the running app and the remote control (`ipc`), `mcp serve`,
  `acp serve|agent|…`, `app hooks serve` (the HTTPS servers, OAuth), `-v`'s diagnostics, and the
  Android headless processes. Then the CLI's process tests run against the Rust binary, and
  `nix/cli.nix` builds it with Cargo alone (the phase's gate).

#### The CLI's commands, part 1 (`t3/rust-cli-commands-1`)

Started 2026-12-06 on top of the framework, once `brulion-notebook` was on `main`. The notebook seam
is filled: `Context::notebook()` opens `brulion_notebook::Notebook` over `StdFs` the way
`context.cpp` does — `--vault`, `BRULION_VAULT`, the app's current notebook (once the settings
exist), the documentation notebook refused (`no_vault`), the device's state folder
(`--state-dir`, `--no-history`, else `device_state_path` kept private), the History reason `cli`,
the index cache (`BRULION_NO_INDEX_CACHE`), `vaults/followOutsideLinks`, `--now` as the vault's
clock; a refusal is `vault_missing` / `vault_not_a_folder` / `vault_unavailable` (exit 5). `Call`
gets what `context.cpp` gives it (module `notes`): `page()` (the five steps of a reference, with
`ref_also_a_date`, `ambiguous_ref`, suggestions), `vault_path()`, `lock()` (10 s, `lock_timeout`),
`edit()` (compare-and-swap with the stale-ref refusal: `stale_ref` and `hash_mismatch` are exit 4)
and `write_json()`. The C++ edit lambda sets errors and warnings on the call; in Rust the notebook
is borrowed while it runs, so the lambda gets a `Diag` and the call takes it over after the edit.
`Notebook::vault_and_index()` (new in `brulion-notebook`) hands out the vault and the index
together, as the C++'s two pointers.

* **Run in Rust now (49 commands; part 2 adds eight):** `page list|read|create|append|write|rename|move|delete`,
  `file delete`, `folder list|create|move|rename|delete` (`commands_pages.cpp`); `journal
  read|path|append`, `week`/`month read|path|append`, `capture` (`commands_journal.cpp`); `info`,
  `query` (and its views), `base`, `search` (the search field's filters, attachments from the app's
  text cache), `tags`, `tag`, `backlinks`, `links`, `unlinked`, `calendar` (`commands_index.cpp`);
  `task list|add|set|start|stop|time|depend`, `task done|doing|todo|cancel|defer`, `remind
  add|list|snooze` (`commands_tasks.cpp`). The JSON, warnings, error codes and exit codes are the
  C++'s (`brulion-qtjson` writes it).
* **Still `not_ported`:** the rest of the notebook's commands — `calendar` events and invites,
  cards, comments, habits, gym, `block link`, `history`, `calc page`, `clip`, `import`, `publish`,
  `extension …`, `uri …`, `app …`, `mcp serve`, `acp …`.
* **Differences from the C++:** the index is read on the calling thread (`workers` is 0 in `info`;
  the C++ parses on up to four threads); `info`'s `gui.running` is always false (the single-instance
  lock is `brulion-ipc`'s); `search --semantic` answers `semantic_unavailable` (no model plugin);
  the app's recent notebooks are not read, so a documentation notebook as the app's current one
  gives `no_vault` where the C++ takes the last other recent (the settings file, `brulion-qsettings`);
  the index cache's identity carries no Qt version.
* **Tests:** `tests/commands.rs` runs `brulion-cli-rs` as a process on private homes and notebooks
  (Polish text, byte-exact files): the rows of `tst_cli_process.cpp` `missingNotebook`,
  `indexCacheAcrossCalls`, `weeklyAndMonthlyNotes`, `captureAndJournals`, `tasks`, `viewsAndBases`,
  `taskDependenciesAndClock`, `reminders`, `pagesAndSafety`, `foldersAndSettings`, `indexCommands`,
  `moreCommands`, `pageNamesWinOverDatePhrases`, `dryRunsShowTheRealChange`, `fileDelete`,
  `pageWriteCanEmptyAPage`, `polishArgvAndStdin`, `twoProcessesAppendingLoseNothing`,
  `noReminderStateAndSettingsUntouched`, and the environment half of
  `notebookFromTheEnvironmentAndTheAppSettings`; table tests of the helpers (`insert_under`,
  `clean_item_text`, `vault_path_of`, `line_ref`, `task_query`, `status_word`, problem errors).
  Left for later parts (part 2 ported `comments`, `cardFit`, `blockLinkAndHistory`,
  `blockLinkSameNames`; `calendars`, `calendarInvites`, `calendarChanges*` wait for `brulion-caldav`,
  `cardNotes`, `habits`, `gym` for `brulion-extensions`): `obsidianVaultSettings`,
  `searchAttachments`, `searchSemantic`, `notebookAndLanguageAsTheApp`,
  `outsideFolderLinksAsTheApp`, `documentationOfEitherLanguageIsNoNotebook`, `extensions*`,
  `messagesInTheSystemLanguage`, `polishMessagesKeepTheMachineFieldsEnglish`, the `app*` and `mcp`
  rows, `uriCommands`, `publishing`, `protectedPublishing`.

#### The CLI's commands, part 2 (`t3/rust-cli-commands-2`)

Started 2026-12-06 on top of part 1 (the same notebook seam: `Call::page()`, `lock()`, `edit()`,
`write_json()`).

* **Run in Rust now (8 more, 57 in all):** `comment list|add` (`commands_comments.cpp`, over
  `brulion-comments`' `CommentStore` on the notebook's vault: one file each under
  `.brulion/comments`, `--dry-run` writes nothing); `card fit [--save] [--from-defaults]`
  (`commands_cards.cpp`, over `brulion-fsrsfit` and the notebook's `review_log`; the weights are saved
  through `Vault::save_config` under the lock); `calc page`, `block link`, `history list|show|restore`
  (`commands_tools.cpp`). `block link` takes the ids of every block of the index before the edit
  (the C++ asks the index from inside the edit's lambda; here the notebook is borrowed by the edit),
  and the closure refuses as the C++ does (`stale_ref`, `line_not_found`, `no_block`); the page's
  link is `page_link_target_in` over the index. `history` reads `Vault::history()` (`no_history`, exit 5,
  without a device state folder or with `--no-history`); a version's time is shown in the system's zone.
* **Still `not_ported`, and why** (found reading the C++, not the plan's guess): the **calendar**
  commands (`list`, `events`, `add`, `edit`, `delete`, `answer`) read and write `caldav::CalendarStore`,
  the pending-change inbox and the expanded events — all of `brulion-caldav`, on branch
  `t3/rust-port-caldav`, not on `main`; the **cards** commands but `fit` (`list`, `due`, `show`, `review`,
  `grade`, `notes`, `review-note`, `stats`), **`habit …`** and **`gym …`** run the built-in Luau
  extensions `fiszki.luau`, `nawyki.luau` and `silownia.luau` on an engine over a dry-run
  `NotebookHost` — `brulion-extensions` (branch `t3/rust-port-extensions`, not on `main`) is their one
  implementation: the extension is the source of truth (users copy and change it), so the commands
  are not rewritten natively beside it. They come when the crate is on `main`.
* **Tests:** `tests/commands.rs` adds the rows of `tst_cli_process.cpp` `comments`, `cardFit`,
  `blockLinkAndHistory`, `blockLinkSameNames` and the `calc page` row of `indexCommands` as process
  tests, plus the shapes of the JSON and the text for people (comments' threads and replies,
  `calc page`'s blocks with the page's line numbers and inline spans, `block link`'s ids and links,
  a deleted page's history and its restore, `no_history`); table tests of the inline-calculation
  scan, the comment's line and the stamps.

#### The CLI's commands, part 4 (`t3/rust-cli-commands-4`)

Ported 2026-12-07 on top of `brulion-io`, `brulion-cloudimport`, `brulion-publish`,
`brulion-caldav`, `brulion-ipc`, `brulion-extensions`, `brulion-acp` and `brulion-qsettings`:

* **Run in Rust now (70 more commands):** `import`, `import formats` (`commands_import.cpp`, over
  `brulion-io`'s `builtin_registry` / `analyze_csv` / `run_import` and `brulion-cloudimport` via
  `Context::with_http`); all 10 `publish` commands (`targets`, `add`, `set`, `include`, `exclude`,
  `secret`, `remove`, `preview`, `run`, `unpublish`, `commands_publish.cpp`, over `brulion-publish`);
  all 6 `calendar` commands (`list`, `events`, `add`, `edit`, `delete`, `answer`,
  `commands_calendar.cpp`, over `brulion-caldav`); and all 52 `app` commands (`open`, `today`,
  `capture`, remote control, live changes, AI chat and `app hooks serve`, `commands_app.cpp`, over
  `brulion-ipc`, `brulion-extensions::appapi` and `brulion-acp::appchats`).
* **Real settings & IPC wiring:** `Context` reads and writes real QSettings INI files by default
  through `IniSettings` (`brulion-qsettings`) without touching disk on reads — resolving
  `ui/language`, `vaults/current`, `vaults/recent` documentation-notebook fallback and
  `vaults/followOutsideLinks`; `info` populates `gui.running` from `brulion-ipc`'s single-instance
  probe; `mcp.rs` attaches base64-encoded PNG image content (<= 8 MiB) on `app screenshot`.
* **Differences from the C++:** network commands (`publish` to remote backends and cloud `import`
  for Todoist/Airtable/CSV attachment downloads) use an injectable `HttpDriver`
  (`Context::with_http`); the binary installs `http_driver::default_driver` (`ureq` over rustls,
  redirects only to the same server), while `Context::new()` stays offline for tests and library
  users; local `import` and `folder` publishing targets run without one. `app.*` IPC transports use `brulion-ipc::transport`
  Unix sockets (`cfg(unix)`).
* **Tests:** `tests/commands_import_publish.rs` (all scenarios of `tst_cli_import.cpp`,
  `tst_cli_process.cpp`'s `publishing` and `protectedPublishing`, in-process Todoist/Airtable
  downloads over `FakeHttp`, + 2 `proptest` properties) and `tests/commands_calendar_app.rs`
  (`tst_cli_process.cpp`'s settings, calendar and app suites — including Unix stand-in
  `SingleInstance` / `ControlSocketServer` / tunnel / chat grant / MCP screenshot PNG tests — + 2
  `proptest` properties), plus 11 unit tests in `context.rs` and the 4 new command modules.

#### The CLI's server & ACP commands, final wiring (`t3/rust-cli-serve-wire`)

Completed 2026-12-07 on top of `brulion-cli-serve`, finishing **183/183 registered CLI commands**
(zero commands left on `not_ported`):

* **Run in Rust now (the final 11 commands):** `mcp password|clients|revoke` and `mcp serve`
  (`commands::serve`, over `brulion-cli-serve::mcpremote` wired to `DispatcherBackend` and a
  non-blocking `TcpListener` loop); `acp pair|clients|grant|revoke` and `acp serve` (over
  `brulion-cli-serve::acp::host`); `acp agent` (over `brulion-cli-serve::acp::agent`'s `AcpAgent`
  on stdin/stdout); and `acp usage` (over `brulion-cli-serve::acp::usage`).
* **Dependency layering:** `brulion-cli-serve` moved its `brulion-cli` dependency to
  `[dev-dependencies]` (keeping shared CLI error/result and MCP policy types in `cli_types` /
  `mcpremote`), allowing `brulion-cli` to depend directly on `brulion-cli-serve` without a Cargo
  cycle while preserving all `brulion-cli-serve` integration tests.
* **Tests:** `tests/commands_serve.rs` exercises every one of the 11 commands end to end through
  `brulion_cli::run` (OAuth password/clients/revoke files, ACP pair/QR/clients/grant/revoke files,
  seeded `acp usage` logs, argument validation, live loopback HTTP smoke tests for `mcp serve` and
  `acp serve`, piped JSON-RPC `initialize` + `session/new` for `acp agent`) and verifies 183/183
  registry completeness (`find_handler` maps every command, zero `not_ported`).

#### The headless background processes (`brulion-app-background`)

Ported 2026-12-07 (branch `t3/rust-app-background`) into `rust/crates/brulion-app-background`
(`#![forbid(unsafe_code)]`, no Qt, no async runtime):

* **What moved** (`src/app/background/`): `target` (`Target`, `NextcloudTarget`, `FolderTarget`,
  `normalized_interval`, interval/timeout/CLI argument constants), `payload`
  (`android_reminder_item`, `android_reminder_payload` from `src/app/notify/androidpayload`),
  `host` (narrow R7 traits — `BackgroundTimer`, `FolderOpener`, `CalendarSyncProvider`,
  `CalendarAlarmProvider`, `KeyLookup`/`FsKeyLookup`, `BackgroundCheckHost`, `AutomationHost` —
  plus Nextcloud/CalDAV secret readers and `calendars.json` `syncTasks` gating), `caldav`
  (`VaultCalendarFiles`, `CaldavSyncProvider`, `CaldavAlarmProvider` backed directly by
  `brulion-caldav` over the lent `VaultFs`), `check` (`upcoming_for`, `CheckEnv` with
  `with_caldav_providers`, and the `Check` state machine with `use_caldav_providers`: vault
  validation/open, Nextcloud WebDAV and linked device-folder sync over `brulion-sync`, CalDAV task
  sync, `VaultIndex` + index cache, reminder payload), `automation` (`AutomationRunner` over
  `brulion-automation` and `brulion-notebook`), and `entry` (`BackgroundCheckSession` and
  `AutomationSession`, replacing `QAndroidService` + `QTimer` glue).
* **Tests:** all 16 test functions of `tst_background.cpp` (with all 9 `normalizedInterval_data`
  rows and both `upcomingIsTheSetTheAppHandsAndroid_data` rows, plus Nextcloud WebDAV, device
  folder via `LocalFolderStorage`, busy lock, missing password, auth failure, CalDAV event alarms,
  and CalDAV task sync), all 3 test functions of `tst_automation_run.cpp` (with all 7
  `refuses_data` rows, Polish diacritics, and `KeyStore` real-disk interop), 7 direct
  `brulion-caldav` integration tests (`VaultCalendarFiles`, `CaldavAlarmProvider` over cached
  CalDAV + ICS feeds in Polish/English, `CaldavSyncProvider` VTODO sync/upload/auth/cancel/timeout/busy-lock,
  and `BackgroundCheckSession` default CalDAV wiring), plus 6 edge/session tests and 5 property
  tests (`tests/background.rs`, `tests/caldav.rs`, `tests/automation_run.rs`, `tests/proptests.rs`).
* **Differences from the C++:** no `QObject`/`QAndroidService`/`QTimer`/`QLockFile` (event loop,
  timers, filesystem, clock, HTTP transport, device-folder opener, and store lock are lent by the
  host, R7); `brulion-caldav` is wired directly via `CaldavSyncProvider` and `CaldavAlarmProvider`
  (over `VaultCalendarFiles`, default on `BackgroundCheckHost`, and one-line opt-in on `CheckEnv`
  / `Check`) while keeping `CalendarSyncProvider` and `CalendarAlarmProvider` traits intact for
  custom hosts and test doubles; `AutomationRunner` reads `secrets/automation-keys.json` via
  `VaultFs` (`FsKeyLookup`); `Check::setFolderSynchronous` has no counterpart since
  `FolderDavTransport` always dispatches through `Post`.

### Phase 7 — the app's logic under the interface (≈ 100 k lines)

What `src/app` holds besides drawing moves into UI-free crates (`brulion-app-*`): the shell's
`Workspace*` and `AppSettings`, the controllers (io, export, gitpanel, codefiles, canvas, drawing,
pdf, terminal, media, …), the models' logic (content, planning, the editor's `BlockListModel` and
`PageController*`), notifications' scheduling, the widgets' snapshot. These crates have no Qt and
no UI framework dependency, so they form the shared Rust backend for **Tauri v2** (and WebAssembly
in the browser) in Phase 9. While the Qt app still ships, the QObjects QML sees (2,247 `Q_PROPERTY`,
2,159 `Q_INVOKABLE`, 39 models, all registered through `QML_FOREIGN`) can wrap these crates as
strictly transitional C++ facades where useful (preferring minimal hand-written wrappers over
introducing Qt-only generators like CXX-Qt, since Qt leaves in Phase 9).

**Gate:** every screen's app logic lives in UI-free `brulion-app-*` crates covered by unit,
property and differential tests, ready to be exposed directly to Tauri v2 commands/events (and,
for any transitional Qt facades wired during the move, the Qt self-tests stay green).

#### The editor's logic (`brulion-app-editor`) — the phase's first area

Ported before the bridge (2026-12-04/05), the C++ still the source of truth: `rust/crates/brulion-app-editor`,
`#![forbid(unsafe_code)]`, no Qt, no I/O, no clock of its own.

* **What moved** (from `src/app/editor`, 23 of its 48 `.cpp` files): `PageController` with all its
  parts (`pagecontroller*.cpp`: loading, saving and conflicts with the three-way merge, the command
  machinery and the undo stack, typing, the structure commands, zoom and folds, tasks, tokens and
  their chips, completions and slash commands, links and block references, page properties and the
  look, tables with CSV in and out, attachments, pictures from the internet, drawings, PDFs, the
  selection with the clipboard, find and replace, source mode with its text sync, note mode, Vim),
  `BlockListModel` (every QML role as a field of `RowData`, `hiddenCount` included, transclusions, margin ticks), the pure
  helpers (`blocktext`, `blockmargin`, `blockmove`, `inputrules`, `sourceinputrules`,
  `sourcetextsync`, `undostack`, `taskhelpers`, `dayclock`, `picturesize`), `NoteFind`,
  `StreamSelection`, `StreamFind`, the suggestion list, Vim's page and source buffers and its session,
  `LazyHtmlMimeData` (`clipboard::MimeData`) and the test host `FakeEditorHost`. What stays C++
  until Phase 9: the Qt Quick items and drawing (`blockviews`, `pageitem`, `pagerows`,
  `renderedtextitem`, `richtextlinks`/`pills`, `rowheighttree`, `scrollanchor`, `journaldayitem`,
  `chartview`, `mermaidview`, `linkpreview`, `markdownhighlighter`/`styles`, `editorinput`,
  `hostedrow`, `spellmarks`), and the models over modules not in Rust yet (`queryresultmodel`,
  `viewresultmodel`: dataview; `spellcheck`: the spell worker).
* **`EditorHost`** (`host.rs`, = `editorhost.h` + `queryhost.h`, 84 methods, all `&self` — the
  host is shared as `Rc<dyn EditorHost>` and answers from inside the renderer's callbacks): pages
  (`read`, `write_if_unchanged`, the asynchronous write as a ticket taken back with
  `take_write_result`), link resolution and the index's answers **as plain data** (link targets
  and parts, block ids, tags, property keys, the task index's questions, query results), files
  outside the notebook (a table's CSV, the browser's picker and download), the clock (`now`),
  settings, navigation (`open_route`). Modules not in Rust (`index` until its facade, `notebook`,
  `dataview`, `sync`, `io`) are never called from the crate: the shell's host asks them. So the
  move of `brulion-index` (`set_time_zone`, the zone as `parse_note`'s 4th argument) changed
  nothing here. `FakeEditorHost` is `fakeeditorhost.cpp` in memory (its documentation lists where
  it differs: no index of its own — link parts and query answers are test data).
* **Events instead of signals.** The host's signals are `HostEvent`s (10) that the owner hands to
  each editor (`handle_host_event`); the controller's 42 signals are `ControllerEvent`s (41: the
  property-change signals are one variant each, `editTextReset(row, text, cursor)` carries its
  values) taken with `take_events()`; the model's `rowsInserted/Removed/Moved` and `dataChanged`
  with their roles are `ModelEvent`s (`take_model_events()`). Timers are state the host drives
  (`save_timer_active` / `fire_save_timer`, the retry timer, `run_queued` for the C++'s queued
  calls). A facade turns each call's events into the signals in the order the C++ emits them.
* **Differences** (each pinned by a test): positions are UTF-8 byte offsets (R5) — the C++'s
  UTF-16 positions are mapped only by the facade (`brulion-text-offsets`), and a position inside a
  character stands before it where the C++ could cut a surrogate pair; the links of rendered text,
  Vim's marks and jumps and the limits the C++ counts in UTF-16 units stay in units, so they match
  the C++'s to the unit; `QVariantMap` results are typed structs (`CaretResult`, `CopyResult`,
  `LinkAction`, `ChipInfo`, `PropertyEditResult` …: the map's keys in snake_case; -1 / an empty
  map is `None` where nothing compares it); the clipboard is a `Clipboard` trait set per thread
  (`platform::clipboard()`), `MemoryClipboard` in the tests; translations are the English source
  text unless a translator is given.
* **Tests.** 513 of the 519 test functions of the 20 `tst_editor_*` files of this logic
  (controller 210, selection 52, blocktext 45, notemode 28, vim 26, pageprops 17, streamselection
  17, suggestions 16, inputrules 14, sourceinputrules 12, streamfind 12, noteoptions 12, look 11,
  tables 11, undostack 8, sourcesync 8, margin 6, blockmove 5, readonly 5, typing 4), every row,
  with the C++'s `QAbstractItemModelTester` + `ViewMirror` as the fixture's `ViewMirror` (every
  model event checked against the rows a view knows). Not ported: `linkPartMaps`,
  `malformedLinkPartMaps`, `linkPartRoutes` (they test `editorhost.h`'s host side, which the shell
  keeps), `chartData` and `chartView` (the model's chart role and its drawing: with `brulion-chart`'s
  facade), `aRealTextEdit` (QtQuick's `TextEdit`); in part: `keystrokeCostsTheEditNotThePage`
  (its outcome, not its timing), `listViewWhileTyping` (its rows, not the QML `ListView`). Property
  tests over random edits (the editing core, saving with outside writes, selections, tables, Vim,
  page properties, blocktext). Differential tests (R6) against the real C++ classes over the C++
  `FakeEditorHost` (`tests/oracle/*.cpp`, answers committed): 2500 edit scripts (44 022 steps:
  every step's page and file bytes, caret, selection, model events and every row's roles), 2000
  selection and clipboard scripts, 3000 Vim key scripts (the page and source mode), 4100 blocktext
  and 9600 helper inputs — no difference but those the tests list. In 20 edit, 5 selection and 2
  Vim scripts (`WRONG_OUTLINES`) and 64 block moves (`WRONG_MOVES`) the C++ gave a note that reads
  back as another outline than the one shown, refused a move that is possible or planned a step
  that does nothing: tabs and spaces mixed, lists indented unalike on the two sides of a heading,
  or an item's code left open that took in the items after it. In 13 edit, 7 selection and 4 Vim
  scripts (`WRONG_PLACES`) and 27 more moves only the outline still showed the note as it was: a
  first child stood before its parent's text, or so far behind it that it is code to other Markdown
  readers, or an item's lines without indentation became the text of the item it was put under. In
  8 blocktext inputs (`FLAT_CODE`) it showed an item's code without the indentation it has behind
  the line that opens it. In 12 Vim scripts `O` `Esc` left its unused indentation behind. (The
  recorded scripts predate the C++'s `hiddenCount` role of a collapsed block: the two script
  oracles leave its name out of the events' roles until they are written again by a build of the
  C++.)

**CXX-Qt or hand-written wrappers** (the open question below; a comparison on this area's shape,
not yet a trial build): the editor's QML-facing surface is `PageController` (49 properties, 212
invokables, 42 signals), `BlockListModel` (a `QAbstractListModel` with 41 roles), `NoteFind`,
`StreamSelection`, `StreamFind`, `VimSession` and the suggestion model (60 properties, 41
invokables, 40 signals together).

| | CXX-Qt (`#[cxx_qt::bridge]`, the QObject defined in Rust) | Hand-written C++ QObject over a `cxx` bridge |
|---|---|---|
| Per member | a `#[qproperty]` / `#[qinvokable]` / `#[qsignal]` line; the moc runs on generated C++ | a `Q_PROPERTY`/`Q_INVOKABLE` forwarding to one bridge function (the existing header kept, so QML and `QML_FOREIGN` change nothing) |
| The crate | must hold `Pin<&mut>` QObject state and the CXX-Qt types: the logic would depend on the bridge, against R7/R9 (one bridge crate) — or a second, wrapping layer anyway | unchanged: the wrapper owns `rust::Box<PageController>` and keeps the host as a C++ `EditorHost` behind a Rust trait object |
| Events → signals | `qsignal`s emitted from Rust inside each call | after each forwarded call the wrapper drains `take_events()` / `take_model_events()` and emits in order — one loop, 41 + 4 cases |
| UTF-16 positions | in Rust, per invokable | in the wrapper, per invokable (`brulion-text-offsets` through the bridge) |
| The model | `QAbstractListModel` subclassing through CXX-Qt's inheritance support; `data()` per role through the bridge | a C++ `QAbstractListModel` whose `data()` reads `RowData` fields (one bridge call per row, cached) and replays `ModelEvent`s as `begin…/end…` |
| Build | `cxx-qt-build` must find Qt 6.12 and its moc in the Nix dev shell, the Android and WebAssembly builds and Windows; it pins its own Qt support | plain `cxx`, already the plan's bridge (R9); CMake unchanged beyond linking the bridge library |
| Size | ~400 attribute lines for the editor, no C++ | ~400 forwarding members + the event loop and the model (≈ 1.5–2 k lines of C++, mechanical) |

Leaning: hand-written wrappers for Phase 7 (the logic stays free of the bridge, QML and the C++
headers stay as they are, no second code generator in four build targets), with the forwarding
members generated from the header by a script if their number makes it worth it. To be settled
by the trial the phase's start calls for — this area is ready for it (its facade is the next step).

#### The planning area's logic (`brulion-app-planning`) — the second area

Ported before the bridge (2026-12-06), the C++ still the source of truth:
`rust/crates/brulion-app-planning`, `#![forbid(unsafe_code)]`, no Qt, no I/O, no clock of its own,
the editor's shape.

* **What moved** (from `src/app/planning`, 13 of its 19 `.cpp` files): `planningutil` (`util`:
  plain text and rich text of a task, the renderer's palette, `taskLine` / `reminderLine` /
  `appendBlock`, quick add, query values, names' collation), `eventsource.h` (`EventSource`,
  `ExternalEvent`), `CalendarModel` (`calendar`: months, weeks, the agenda, entries per day with
  the merged reminders, overdue, marks, row heights, the grids' lists, the caches), `TaskListModel`
  (`tasks`: sections, the filters as a query, sorting by the page titles' collation, subtasks and
  folds, dependencies and time, choices, the time summary, incremental rows), `PlanningActions`
  (`actions`: toggles, statuses, clocks, dependencies, undo, token edits, dates, deletes,
  reminders, snoozing, the link menu), and the graph (`graph`): `ForceLayout` (the numbers of the
  C++: d3's LCG, the seeded start, Barnes–Hut), `GraphSimulation` (the worker as a state machine:
  commands, pacing, fast cooling, frames), `graphgeometry` (the meshes of the scene-graph renderer,
  the label rule), `graphframe` (camera, frame, hit test, labels), `GraphModel` (kinds, toggles,
  the local graph read from the focus's neighbourhood, the cap, positions carried over, dragging).
  What stays C++ until Phase 9: `GraphItem` (input, painting with the scene graph and with
  `QPainter`: `graphitem.cpp`), `GraphSceneNode` (`graphscene.cpp`: the scene-graph nodes that hold
  the meshes), `planningqml.h` and the `PlanningContext` singleton, and the QObject shells of every
  class above.
* **`PlanningHost`** (`host.rs`): the open vault's index (`with_index`: a closure over
  `Option<&VaultIndex>` — the models read the **ported** `brulion-index` directly, never through
  copies), the clock (`now`, `today`, `monotonic_ns`), what the shell computes for the views
  (`macro_view` / `renders_macros`, `has_app_icon`, `templates_folder`, `tasks_label`).
  `PlanningActions` also takes the editor's `EditorHost` (files, links, navigation, the history
  setting). `FakePlanningHost` is `planningtest.h`'s `makeIndex` in memory with a clock the test
  moves.
* **Events instead of signals.** Each model collects `CalendarEvent` / `TaskListEvent` /
  `GraphEvent` / `ActionsEvent` (the property signals one variant each, `Model(ModelEvent<Role>)`
  for the rows' `rowsInserted` / `Removed` / `Moved` / `dataChanged` with their roles) and the
  owner takes them with `take_events()`. Timers are state the host drives
  (`refresh_timer_active()` / `fire_refresh_timer()`, `midnight_timer_ms()` / `fire_midnight()`,
  `run_timer_interval_ms()` / `fire_run_timer()`); `class_begin()` / `component_complete()` are
  `QQmlParserStatus`'s. `index_changed()` is `VaultIndex::changed`, `vault_index_changed()` a new
  index. An entry (`QVariantMap`) is a struct with a field per key; a row's roles are the fields of
  `CalendarRow` / `TaskListRow`.
* **Differences** (each pinned by a test or named in the module): no queue between the owner and a
  worker thread — a `SimCommand` applies at once; the simulation's clock is the host's; the
  QML palette is a map of colour texts; "not shown" is `None` where the C++ gives -1; the plural
  "%n tasks" is the host's `tasks_label`; the model's own midnight delay counts wall-clock time;
  the random sequences of the tests are the tests' (the C++ uses `QRandomGenerator`).
* **Tests.** The C++'s 33 `tst_planning_calendar`, 24 `tst_planning_tasks`, 2 `tst_planning_macros`
  and 25 `tst_planning_actions` test functions, every row (the calendar's DST days are the civil
  dates' arithmetic: a month grid of 42 consecutive days on both change days); of
  `tst_planning_graph` the ForceLayout's 7 and GraphModel's 10 functions, the simulation's runs
  against manual steps, pause and resume, dragging and rebuilds during a run, reduced motion, the
  geometry's discs, rings, segments, lines, chunks and label placement and the frame's camera and
  hit test; plus pinned numbers of the layout (the LCG, the hash and the start positions computed
  independently) and property tests (the layout never gives NaN, stays bounded and repeats bit
  for bit for a seed; zooming keeps the point under the pointer; every mesh is finite and its
  indices in range). Not ported: `tst_planning_graph_sg` and, of `tst_planning_graph`, what tests
  `GraphItem` (`softwareCanvasIsPaintedAllOver`, `movingRepaintInterval`,
  `slowFramesLeaveOutLabelsWhileMoving`, `labelsElideLongTitles`, `painterLabelsUseTheSharedRule`,
  `meshOfTheGraph`, `selectionFollowsRebuilds`, `paintsNodesEdgesAndLabels`,
  `bigGraphPerformance`), what needs a thread or the wall clock (`framesCoalesceWhenTheGuiIsBusy`,
  `destroyWhileRunning`, `frameIntervalReachesTheRunningLayout`, `pacingUnfoldsSmallGraphs`,
  `reducedMotionSettlesThroughRebuilds`), `tst_planning_qml`'s smoke run, and the shell parts of
  `deleteTask` (a `PlanningActions` without a host) and `changeNamingManyNotesStaysCheap` (its
  timing). Differential tests against the C++ (R6) are not made yet.
#### The content area's logic (`brulion-app-content`) — the third area

Ported before the bridge (2026-12-06), the C++ still the source of truth: `rust/crates/brulion-app-content`,
`#![forbid(unsafe_code)]`, no Qt, no I/O, no clock of its own. Built on the editor's model (rows as
structs with every QML role a field, events instead of signals, timers as state the host drives).

* **What moved** (from `src/app/content`, 20 of its 31 files): `WorkspaceListModel`'s logic
  (`listcore.rs`: the refresh coalesced after a delay, `active` / stale rows of a hidden view, the
  index-change filter `affectedBy`, and `applyRows`' diff into removals, moves, insertions and
  `dataChanged`), `PageListModel` (All pages: listing, sorting by a key with Polish collation,
  filter, folders, journals, backlink counts), `JournalListModel`, `TagListModel`, `OutlineModel`
  (over an `OutlineSource` trait the block editor's model implements), `SearchResultModel` (scopes,
  folders, the query's own filters, attachments merged with notes, search by meaning, the excerpts
  rendered, "+N more" lines), `BacklinksModel` / `TagBlocksModel` (`GroupedRefsModel`: groups and
  refs, collapsing, the limit, the render reads that decide whether another note's change touches
  the rows, macros, task checkboxes written through the host, unlinked mentions turned into links),
  `HistoryModel` (device-local, GitHub and server versions), `ChatListModel` / `ChatMessageModel`
  (sections, search, what needs the user, Code mode's threads, the messages with days, pictures,
  flags) with the live answer's `split_live_tail` / `shown_tail`, `PageTools` (rename impact, title
  checks, the summary and the header's chips following only what they show, wiki links, `openLink`,
  calendar marks, tag suggestions, exports) and `contentutil` (`util.rs`: mentions turned into
  links, search terms and highlight positions, plain text of inline Markdown, the render context,
  sizes and ages, tags and names). What stays C++ until Phase 9: the QObject shells and
  `contentqml.h`, `workspacemodel`'s Qt plumbing (`QTimer`, signals), the rich text of a chat
  message (`renderParts`: QTextDocument HTML with tables, charts, diagrams and formulas as
  segments — the model asks a `MessageRenderer` the host gives), and what lives in the shell's
  `Workspace` (turns, the attachments' text, the semantic index, the exporters, GitHub and
  Nextcloud, extensions' macros).
* **`ContentHost`** (`host.rs`, `&self` throughout, shared as `Rc<dyn ContentHost>`): the open
  notebook's `VaultIndex` (`index() -> Option<Ref<VaultIndex>>`: `brulion-index` is in Rust, so the
  models read the real index and its change log), the clock and local times, files (`read`,
  `write_file`, `stat`, `markdown_files`), the daily note's path, task status writes, history and
  its remote versions, navigation, the calendar's entries, the attachments' search and the
  semantic fusion (`SemanticAnswer`), the chats' state (`chat_asking`, `chat_unread` …), the
  exporters and the clipboard. `FakeContentHost` is the C++ tests' `Workspace` on a temporary
  folder in memory over a real `VaultIndex` (files with times, history, a calendar, what the models
  asked the app to do).
* **Events instead of signals.** A model's `QAbstractItemModel` signals are `ModelEvent`s
  (`events()`, read through the `ListView` trait: row count, role names, a role's value as text),
  its property signals `ModelEvent::Signal("totalCountChanged")`, `countChanged` follows each
  insertion, removal and reset as in the C++. The workspace's signals are calls (`on_open_changed`,
  `on_revision_changed`, `on_index_changed`, `on_ready`), the timers state the host drives
  (`pending_refresh_ms()` / `fire_timer()`, the search's meaning wait, the chat list's wake and
  state timers, `PageTools`' posted refresh).
* **Differences** (each pinned by a test): highlight positions (`titleMatches`, `excerptMatches`,
  `matches` …) are byte offsets of the matched characters (R5; the C++'s UTF-16 units are mapped by
  the facade, a character outside the BMP is one position); `QVariantMap` results are typed
  structs (`RefRow`, `SearchRow`, `PageSummary` …); a remote history version arrives with the
  refresh (the host answers at once, the C++ asked and refreshed again); `modifiedLabel`, `day` and
  the ages use the host's local time; `humanSize` keeps the C++'s Polish decimal comma for German too; interface texts
  are `tr!("brulion::content::<Class>", …)` with the C++'s contexts, English unless a translator
  is set.
* **Tests.** 55 of the 90 test functions of `tests/app/content` that test this logic — the 10 of
  `tst_content_util` (every row), 34 of the 38 of `tst_content_models` and 11 of the 42 of
  `tst_content_chat` (8 whole, 3 in the part that does not need a turn) — in the crate's
  `tests/*.rs` (`util`, `journal`, `pages`, `refs`, `tools`, `chat`), each model's events
  followed by a `ViewMirror` that checks every role of every row against the model after every
  refresh; property tests (`props`) over random changes of the notebook and of the models'
  properties: the page list, the journal's days, the tags, the backlinks and the conversations'
  list keep unique rows, sorted by the key asked for, equal to a fresh build. Not ported: from
  `tst_content_models` `referencesShowMacros` (extensions' Luau), `searchAttachments`,
  `searchDocuments` (the attachments' text index, a PDF) and `manyNotes` (timing of 3 700 files);
  from `tst_content_chat` the 31 that drive `WorkspaceChats` (turns against a played model server,
  stop, failure, pictures from the browser's picker, partners, wake-ups of side chats and
  sub-conversations, notifications, reports) and the rendering ones (`segments`, `answerTypography`,
  `filePathLinks`, the chart and conversation segments: the host's `renderParts`);
  `tst_content_codethreads`, `tst_content_computerchats` and `tst_content_semantic` (the
  workspace's chats, computers and semantic index; the sections' rules are `brulion-codethreads`'
  own tests). In part: `renameImpactCountsQueries` (`PageTools`' impact; `Workspace::renameImpact`
  and the rename stay in the shell), `pageTools` (the HTML export is the host's exporter),
  `calendarMarksAndEntries` (the entries are the host's), `journalsShowTheCompleteIndexAtOnce`
  (`on_ready`), `backlinksOfABusyPage` (a smaller notebook, no timings).
#### Code mode's logic (`brulion-app-code`) — the fourth area

Ported before the bridge (2026-12-06, completed 2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-code`, `#![forbid(unsafe_code)]`, no Qt, no I/O, no processes, no clock
of its own. Covers both the project's files (`src/app/codefiles`), the changes panel's full
asynchronous controller and diff rows (`src/app/gitpanel`), and the complete `gitcli::Client`
(`src/core/gitcli`: `brulion-gitcli` holds the pure parsers and this crate holds the client's
asynchronous calls over the same `Runner`).

* **What moved.**
  * from `gitpanel`: `gitdiffrows` whole (`diffrows`: `diff_rows` with hunks, headers, the lines
    each hunk changes, "skip" rows, word changes, `find_rows`, `longest_line`, `line_html` with the
    syntax colours of `brulion-codefiles`, `tree_rows`, `review_comment`, `selected_ranges`,
    `language_of`), the Myers diff it stands on (`diff`, from `ui/diffhelper.cpp`: `diffSequences`
    only — the ui area has the rest of `DiffHelper`), and `CodeGit` whole (`codegit`: the pure
    rules — `change_rows`, `branch_row`, `turn_rows`, `branch_name_for`, `when_text`, `PanelState`'s
    `primary_action`, `unavailable_reason`, `commit_mode_for` — and the full asynchronous
    controller `CodeGit` in `codegit/controller.rs`: coalesced refreshes, FIFO action queue with
    folder-change cancellation, diff / patch / AI pull-request questions and waiting flow,
    comparisons and merge-base resolution, branches, worktrees, checkpoints and turn diffs,
    files/hunks/lines, merges/rebases/cherry-picks, stashes, quiet periodic fetch, and watcher /
    timer `CodeGitEvent`s);
  * from `codefiles`: `FileIndexCache` and `CodeFileIndex` (`index`: builds from `git ls-files` or
    a walk, the watch and poll protocol, at most 8 folders, rows with their markup, recent files
    first, queries of big indexes in the background), `CodeFileDocument` (`document`: read, lexed,
    rows with segments and StyledText, the find bar, editing and saving as the file was read,
    archives, PDFs, rendered Markdown and HTML), `CodeFileTable` (`table`), `CodeSearch` (`search`:
    ripgrep, `git grep`, Brulion's own search, grouped rows), `CodeFiles`' helpers (`files`: links
    of answers, paths inside a folder, recent files, icons), and `CodeHighlighter`'s logic
    (`highlighter`: the language of a fence, the palette's formats, a growing text appended and
    only its new lines lexed, the diff's tints) — `codefilesbackground_p.h` is `runtime::Background`.
  * from `gitcli::Client`: the whole client across four sibling modules on `GitClient` —
    `gitclient` (`repository`, `status` including temp-index intent-to-add line counts for
    untracked files, `branches`, `worktrees`, `commit_all`, `push`, `pull`, `fetch`,
    `create_branch`, `checkout`, `add_worktree`, `remove_worktree`, `create_pull_request`, `log`,
    `merge_base`, `default_branch`, `remotes`, `pull_request_target`, `pull_request_for`,
    `init_repository`, `publish`, timeouts, `running`, `stop`), `gitfiles` (`file_texts`, `stage`,
    `unstage`, `discard`, `resolve`, `apply_hunk`, `revert_hunk`, `stage_hunk_of`, `apply_lines`,
    `conflict_markers`, `commit`), `gitcheckpoints` (`new_checkpoint_id`, `checkpoint_ref`,
    `checkpoint`, `changes_since`, `changes_between`, `revert_between`, `restore`,
    `drop_checkpoints`, `checkpoints`), and `gitops` (`operation_in`, `abort_operation`,
    `continue_operation`, `skip_operation`, `stashes`, `stash_push`, `stash_apply`, `stash_drop`,
    `clone_repository`, `repository_list`) — each as the C++ runs it (the commands, the
    environment, the messages in the `GitMessages` context), over `brulion-gitcli`'s parsers.
  * `brulion-codefiles` gained `language_for_fence` (the C++ had it, the crate did not).
* **What stays C++ until Phase 9.** The `QObject` shells of every class above (`Q_PROPERTY`s, the
  models' `data()`, `CodeGit`'s QML facade), `CodeHighlighter`'s `QSyntaxHighlighter` and
  `QTextDocument` writes, the clipboard (`CodeFiles::copyText`) and `QLocale::formattedDataSize`
  (`sizeText`), the OS folder watchers and timers, `gitpanelqml.h` / `codefilesqml.h`
  (registration).
* **Host traits and what drives what.** Files: `CodeFs` (`ViewerFs` + the walk's folder lists,
  modification times, `read_small`, `read_all`, the atomic write, the ZIP listing, symlinks,
  `canonical_path`, `home_dir`, `make_temp_dir`, `copy_with_mtime`, `remove_file`, `move_to_trash`,
  `create_dir_all`, `remove_empty_dir`, `remove_dir_all` — `Send + Sync`, called from the host's
  background threads) and `DocServices` (the `io` conversions the viewer needs while `io` is C++:
  Markdown to rich text, HTML to Markdown, CSV). Processes: `Runner` over `brulion-host`'s
  `Spawner`: its callback (which is `Send`) only drops the output into an inbox, the host calls
  `Runner::poll()` on its main thread and the continuations run there (so the state stays
  `Rc`/`RefCell`); `tick()` kills what ran past its limit, `stop(tag)` ends a named run.
  `git_command` / `gh_command` build the command and its environment as the client does. Work off
  the main thread: `Background::run(work, done)` and `on_background`, `work` `Send`, `done` on the
  main thread, never before `run` returns (`codefilesbackground_p.h`'s `onPool`; on the web the
  host runs it from the event loop). Both `FileIndexCache` and `CodeGit` ask the host for what
  `QFileSystemWatcher` and `QTimer` did: `CacheEvent::Watch` / `StartWatchTimer` / `StartPollTimer`
  / `Updated` (driven via `changed_on_disk`, `fire_watch_timer`, `poll`, `cache_updated`), and
  `CodeGitEvent::Watch` / `StartDebounceTimer` / `SetPollTimer` / `SetFetchTimer` /
  `StartPrWaitTimer` / `StopPrWaitTimer` (driven via `changed_on_disk`, `fire_debounce`,
  `fire_poll`, `fire_fetch_timer`, `fire_pr_wait_timeout`).
* **Events instead of signals.** `CodeGitEvent`, `DocEvent`, `IndexEvent`, `SearchEvent`,
  `TableEvent` and `CacheEvent` are the signals, taken with `take_events()` in the order the C++
  emits them; the models' changes are `runtime::ModelEvent`s (`Reset`, `Inserted`, `Changed` with
  the role names). Every QML role is a field of a row struct (`DocRow`, `FileRow`, `SearchRow`,
  `ChangeRow`, `DiffRow`, `TreeRow`, `LineSegment`, `BranchRow`, `WorktreeRow`, `CommitRow`,
  `StashRow`, `TurnRow`).
* **Differences** (each pinned by a test or listed in the module): positions are UTF-8 byte offsets
  (R5) — spans, matches and the matched letters of the index's rows — and the facade maps them to
  UTF-16; the diff view's word changes walk characters, not UTF-16 units (two emoji sharing a high
  surrogate share no "prefix" of half a character); ripgrep's matches and `clone_repository`'s
  progress are read when the process ends, not per stderr chunk (`Spawner` reports a process once
  it has ended; the 30 s and 32 MiB limits and the cut at `max_matches` are the same); `commit` in
  `paths` mode passes the message with `-m` and the pathspecs on stdin (instead of a temp file);
  `GitClient` is `Rc`-cloned into callbacks (use `stop(tag)` or drop the owning `CodeGit` to cancel
  pending work); the palette is `{token: colour text}`; the archive's size is written as
  `QLocale::c().formattedDataSize(…, DataSizeTraditionalFormat)` writes it; "… and more files (%n
  listed)" is one text with `%n` replaced; texts for the user go through `tr!` in the C++'s
  contexts, so the catalogs' translations are found. The cache is an object the facade owns and
  passes to the views (the C++ had a singleton).
* **Tests.** 12/12 of `tst_gitdiffrows`, 18/18 of `tst_codefiles_app` over files in memory
  (`testing::FakeFs`), processes answered by a function (`FakeSpawner`: `git ls-files`, `git grep`,
  `rg --json`, a failing rg and git, a crashing program) and work finished when the test says
  (`FakeBackground`) — the watcher and the poll as events, eight folders kept, a refresh during a
  build followed by one more, a big index queried in the background with only the newest query's
  rows kept, a QSyntaxHighlighter simulated over blocks — and, of `tst_uihelpers`, the four
  `diffSequences` tests. For the git side: 37/37 of `tst_codegit` (`tests/codegit.rs`) and 63/63 of
  `tst_gitcli_repo` (`tests/gitcli_repo.rs`) running over real `git` in isolated temporary
  repositories (`RealFs` + `TestEnv`, with `copy_with_mtime` tested on racily-clean files, host
  watcher/timers driven directly and `gh` answered in-process), plus the pure panel-rules tests
  (`tests/codegit_rules.rs`), the 30 scripted client tests (`tests/gitclient.rs`) and the runner
  tests (`tests/runner.rs`). The tests of the files side that used the real disk, watcher, git and
  ripgrep (their "no git on PATH" skips) are not repeated against the real programs; that is the
  facade's.

#### The diagnostics area's logic (`brulion-app-diag`)

Ported before the bridge (2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-diag`, `#![forbid(unsafe_code)]`, no Qt, no GUI, no async runtime, no I/O
or clock of its own (R7).

* **What moved** (from `src/app/diag`, 4 of its 5 `.cpp`/`.h` units): `logexport` (`export`:
  `LocalTime`, `ExportInfo`, `export_header`, `suggested_file_name`, `cap_for_clipboard` keeping
  the header up to `\n----\n` and never cutting mid-entry or at a `\t` continuation line),
  `LogModel` (`model`: filtering by group, minimum level, diacritic-insensitive `brulion-text`
  search, time window and `include_earlier`, live appends with `RowsInserted`, repeat updates
  with `DataChanged { roles: [Repeat] }`, ring-wrap reloads, `line_at`, `visible_text`),
  `LogController` (`controller`: Desktop/Android/WebAssembly `actions` and `location`, detailed
  mode 3 MiB / 1 MiB + verbosity persistence, redacted export, clipboard copy of whole or
  filtered model, Android share and MediaStore / Android 9 Downloads save, `save_to`, browser
  download, `open_folder`, `clear`), and the UI-free state machines and report builders of
  `webselftest` (`selftest`: `parse_self_test_args`, `stroke_facts`, `WebPicturesSelfTest` over
  `brulion-io::exporter::web_picture_targets`, `PenSelfTest`, `PdfSelfTest`, `LinkPartsSelfTest`
  + `sample_link_boxes`, `ChatSelfTest`, `MediaSelfTest` + `generate_test_tone_wav` over
  `brulion-media`). What stays in the Qt / Tauri host shell: `diagqml.h` (`LogsForeign`,
  `LogModelForeign`), the `QObject` / `QAbstractListModel` wrappers, `webselftest.cpp`'s
  `QQuickItem` visual-tree traversal (`walk`, `largestCanvas`, `richTextHolding`, `shownTexts`
  over `QQuickText`, `DrawingCanvas` item, `QTimer`, `QQmlApplicationEngine` wiring), and the
  platform actions behind `DiagHost` (clipboard, share sheet, MediaStore, file save, browser
  download, `openUrl`).
* **Host traits & events.** `LogSource` (with `LoggerSource<F>` wrapping `brulion-log::Logger<F>`)
  and `DiagHost` (`&self`, shared via `Rc`) lend the logger, clock (`LocalTime`), standard
  folders, clipboard, file writes, sharing, downloads and folder opening; `WebPicturesHost` and
  `MediaSelfTestHost` lend workspace/export/media hooks to the self-test machines. Signals become
  `LogModelEvent`, `LogControllerEvent` and `SelfTestEvent` drained with `take_events()`.
  Interface texts go through `tr!` in the exact C++ contexts `brulion::diag::LogExport` and
  `brulion::diag::LogController`.
* **Tests.** All 6 functions of `tst_diag_logexport` (including Polish translations via
  `brulion-tr` in `tests/tr_polish.rs`), all 8 functions and 7 `_data()` rows of
  `tst_diag_logmodel` verified with a `ViewMirror` checking every `LogModelEvent`, all UI-free
  cases of `tst_webselftest` (`strokeFacts` all 5 `_data()` rows, web pictures settle/export /
  timeout / editor messages / missing page / refused / local network, pen, pdf, link parts, chat,
  media tone), plus Desktop/Android/Wasm controller edge cases and 6 `proptest` property tests.
  Not ported: `shownTextsFindsVisibleOnly` and the `QQuickWindow`/`QQmlComponent`/`MiniHttpServer`
  integration parts of `tst_webselftest`.

#### The app entry's logic (`brulion-app-entry`)

Ported before the bridge (2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-entry`, `#![forbid(unsafe_code)]`, no Qt, no GUI, no async runtime, no
direct I/O (R7).

* **What moved** (from `src/app/entry`): desktop startup (`start`: `AppStart`, `linux_start`
  taking the last `--vault` not at index 0, `fonts_folder` precedence `BRULION_ATRAMENT_FONTS` →
  `<bin>/../share/brulion/fonts` → source tree, `font_search_dirs`, `collect_font_files`
  scanning `<dir>/ui` and `<dir>` non-recursively for `.ttf`/`.otf`/`.ttc`, `android_start`
  paths + `touch: true`, `FALLBACK_FONT_FAMILIES`), saved journal scroll-state codec and deferred
  restoration (`state`: `JournalViewState`, `encode_saved_state` / `decode_saved_state` via
  `brulion-qtjson` matching Qt's compact JSON byte for byte, `PendingRestore` where user scroll
  wins over a delayed listing), localized journal labels and column geometry (`journal`:
  `journal_look` via `tr!` in context `ContentJournalDay`, `journal_metrics` / `text_column`,
  `format_journal_date` over `brulion-dates`), platform bridges (`bridges`:
  `PlatformClipboardBridge` keeping rich HTML while system text matches and isolating primary
  selection, `PlatformUrlBridge` with `brulion-qurl` `FullyEncoded` + local `file://` URLs,
  `PlatformPictureCodecBridge` over `brulion-util::pixels::encoded_png` + `parse_svg_size`), and
  the `AppSession` lifecycle (`session`: `make_app` using `brulion-qt::clean_path` +
  `brulion-notebook::device_state_path`, `open_window`, `on_days_listed`, `on_active_changed`,
  `save_state`, reverse-order `release` / `Drop`). What stays in the Qt / Tauri / native host
  shell: `linux/main.cpp` (Wayland/X11, `QtLoopHost`/`QtDispatcher`, `signalfd`,
  `exposeAccessibility`), `windows/main.cpp` (`Win32Platform`, `SetConsoleCtrlHandler`, UI
  Automation, `tst_app_entry_windows.cpp`), `android/brulionprogram.cpp` + `android/apk/*`
  (`ensureQt`, `Looper`, `AAssetManager`, `BrulionActivity.kt`, Gradle), and GUI rendering
  (`JournalView`, `FontCollection`, `Window`, `AccessibilityTree`).
* **Tests.** All 3 functions and 7 `_data()` rows of `tst_app_entry_linux`, Android start paths,
  all UI-free logic covered by `tst_app_entry` (session open/release order, saved-state
  round-trip & restore, saved today + user-scroll-wins, all 4 unusable saved-state `_data()`
  rows, desktop/touch Polish prompts in `tests/tr_polish.rs` + Polish long dates + column
  geometry, failed notebook open, clipboard bridge, picture codec bridge, URL opener bridge), and
  6 `proptest` property tests. Not ported: `tst_app_entry_windows` (spawns the Windows binary and
  inspects HWNDs/DLLs/memory) and the Atrament accessibility-tree rendering checks of
  `tst_app_entry`.

#### The terminal panel's logic (`brulion-app-terminal`)

Ported before the bridge (2026-12-07), the C++ still the source of truth: `rust/crates/brulion-app-terminal`,
`#![forbid(unsafe_code)]`, no Qt, no async runtime, no drawing, and no direct PTY / filesystem /
clipboard / clock I/O.

* **What moved** (from `src/app/terminal`, all UI-free logic across `shelllaunch`, `terminalsession`,
  `terminalgroup`, `terminalthread`, `terminalregistry`, `terminalview`, and `terminalpicture`):
  * `shell` (`shelllaunch.{h,cpp}`): `ShellKind`, `ShellLaunch`, `shell_kind`, `shell_launch`
    (PowerShell `-NoLogo -EncodedCommand` UTF-16LE base64 + exit-code script, `cmd.exe` `/d /s /c`,
    POSIX `-lc` / `-i -l`), `is_appimage_variable`;
  * `colors` (`terminalpicture.h`, `terminalview.cpp`): `RgbColor`, dark/light default ANSI 16-colour
    palettes, xterm 256-colour cube and greys, WCAG `luminance` / `contrast_ratio` / `readable_on`,
    `resolve_color` / `resolve_cell_colors`, `TerminalCellMetrics` and `TerminalPicture` frame
    snapshots;
  * `shortcuts`: portable Qt key-sequence parser (`parse_key_combo`, `KeyCombo`, `qt_key`);
  * `session` (`terminalsession.{h,cpp}`): `TerminalSession` over `brulion-term::Terminal`,
    `PtyTransport`, and `brulion-acp::RemoteTerminal` (`RemotePlace`) — start/stop/restart, write,
    paste, resize, clear, `type_when_ready`, quiet-start activity and bell marks, foreground job
    busy checks and polling timers, OSC 0/2/7/reply/bell forwarding, Windows label-over-title and
    raw NTSTATUS exit code handling;
  * `group` (`terminalgroup.{h,cpp}`): `TerminalGroup`, `Orientation`, `SessionRow`, `moved_edge`
    split dividers, share redistribution, focus tracking;
  * `thread` (`terminalthread.{h,cpp}`): `TerminalThread`, `TabRow`, `Restored`, `open_tab`,
    `split`, `restore_tab`, `close_session`, `close_tab`, `focus_next`, `close_idle`, `close_all`,
    `auto_open` and error messages;
  * `registry` (`terminalregistry.{h,cpp}`): `TerminalRegistry`, `SettleScript` serial execution
    queue, LRU thread/session limits that never evict busy sessions, `rekey` / `path_renamed` /
    `path_removed` / `archived`, remote resolver, and compact Qt JSON layout persistence
    (`brulion-qtjson`) with debounced saving and malformed-input sanitization;
  * `view` (`terminalview.{h,cpp}`): `TerminalView` controller — grid layout & resizing, palette &
    cached contrast resolution, key/shortcut/IME/focus/mouse/hover/wheel handling (including macOS
    Command/Control/Option rules and `shortcut_override`), drag/double-click/triple-click/wrapped
    selection and clipboard/primary selection, Ctrl-hover OSC 8 and text/file link detection and
    activation, scrollback & debounced find bar, synchronized output (`?2026`), cursor blink and
    accessible text timers, `chat_block` / `chat_text`, and `TerminalPicture` snapshots.
* **What stays in the host.** Platform PTY syscalls (`src/platform/pty*`: POSIX `openpty`, Windows
  ConPTY), pure QtQuick / QPainter / Atrament painting (`TerminalView::paint*`,
  `terminalatrament.{h,cpp}`), QML registration (`terminalqml.h`), and notebook/`AppSettings`
  wiring (`terminalwiring.cpp`).
* **Host traits and events (R7).** `TerminalHost` (`&self`, shared as `Rc<dyn TerminalHost>`) lends
  platform kind (`TerminalPlatform`: Unix/Windows/MacOs), PTY availability and factory
  (`PtyTransport`), user shell, default environment, home dir, `is_dir`/`is_file`, monotonic clock
  (`ClockHandle`), double-click interval, accessibility active flag, clipboard & primary selection;
  `testing::FakeTerminalHost` and `FakePty` provide full in-memory doubles. Signals become
  `SessionEvent`, `GroupEvent`, `ThreadEvent`, `RegistryEvent`, and `ViewEvent` (drained via
  `take_events()`); timers are host-driven via `next_timer_ms()` / `run_timers()`.
* **Differences.** `None` stands for C++ `-1` in `focus_index`, `current_index`, and `find_index`
  (`exit_code` stays `-1` before exit); platform-specific behaviour (Windows shells/titles/exit
  codes, macOS shortcuts) is selected via `TerminalHost::platform()` so every platform is testable
  everywhere; `chat_block` takes `home` explicitly; interface texts use `tr!` in the exact C++
  contexts (`brulion::terminal::TerminalSession`, `TerminalThread`, `TerminalView`), with `%n`
  replaced directly on plural error strings (matching `brulion-app-code`).
* **Tests.** 5/5 of `tst_terminal_shell` (every row) + 1 helper test (`tests/shell.rs`); 38/40
  functions of `tst_terminal` over `FakeTerminalHost`/`FakePty`/`FakeHttp` (`tests/session.rs` 15,
  `tests/registry.rs` 8, `tests/view.rs` 17 — all POSIX, Windows ConPTY logic, remote, registry,
  layout, settle, keys, links, find, selection, scrollback, mouse, colors, contrast, and layout
  cases with Polish diacritics; not ported: `tst_terminal_atrament` pixel tests and the real
  `QPainter`/`QQuickWindow` painting/PTY flood timing parts of `viewPaintsAtOddSizes` and
  `viewFlood`); + 7 `proptest` properties (`tests/props.rs`).

#### QR sharing, document scan, and home-screen widgets (`brulion-app-qr`, `brulion-app-scan`, `brulion-app-widgets`)

Ported before the bridge (2026-12-07), `#![forbid(unsafe_code)]`, no Qt, no direct I/O or async runtime (R7):

* **`brulion-app-qr`** (from `src/app/qr`): `QrShare` (`share`: note Markdown or plain text via
  `brulion-qr`, optional title detection, multi-code chunking up to `MAX_CODES`, clamped code
  navigation, `((id))` block resolution via narrow `QrHost` / `MapQrHost`) and `QrCodeView` (`view`:
  encoding, whole-device-pixel module sizing `pixels_per_module`, grayscale `picture`, device-pixel
  run-merged `PaintPlan` and sharp RGBA rasterizer); signals as `ShareEvent` / `ViewEvent`
  (`take_events()`). Tests: 8/8 functions of `tst_qrview` (every `_data()` row, decoded back via
  Reed-Solomon `qrdecode`) + 2 extra unit tests + 3 property tests.
* **`brulion-app-scan`** (from `src/app/scan`): pure image helpers (`image`: `MAX_PHOTO_SIDE`,
  `PAGE_QUALITY`, `is_all_gray`, `rgba_over_white`, `rgb_to_rgba`, `shrink_rgb`, 90° rotations,
  perspective-projected `render_sample_photo`, `local_path` / `local_file_url`) and `ScanSession`
  (`session`: multi-page scan folders in cache, `folder_of` / `page_of` / `waiting_for`, corner
  detection via `brulion-docscan`, corner clamping and convexity/area validation, perspective
  straightening, `original`/`document`/`blackwhite` looks, PDF export via `brulion-docscan::scan_pdf`,
  resume across restarts, `ScanEvent` via `take_events()`, `tr!` in context
  `brulion::scan::ScanSession`) over `ScanHost` (with in-memory `FakeScanHost` and synthetic JPEG
  codec). Tests: 6/6 functions of `tst_scansession` + 1 extra unit test + 6 property tests.
* **`brulion-app-widgets`** (from `src/app/widgets`): quick-add actions (`actions`: `WidgetAction`
  JSON codec matching `WidgetInbox.kt`, deduplication, Markdown block generation matching
  `JournalAppend.kt`, `tr!` toasts in context `brulion::widgets::WidgetActions`), v1 widget snapshot
  builder (`snapshot`: `build_snapshot` over `brulion-app-planning`'s `TaskListModel` and
  `CalendarModel` with shared incremental `SnapshotCaches`, `empty_snapshot`, app-lock
  `locked_snapshot`, `capture_days` over `Vault` + `brulion-notebook`, byte-exact `brulion-qtjson`
  formatting), and `WidgetPublisher` (`publisher`: debounced 2 s publishing, foreground→background
  flush, midnight timer re-arming, app-lock redaction, onboarding empty snapshot, queued action
  draining/requeuing, reminder resend) over `WidgetHost` / `FakeWidgetHost`. Tests: 15/15 functions
  of `tst_widgets` (including byte-for-byte comparison against `tests/data/widgets/snapshot-v1.json`
  and all rows of `refile-cases.json` and `journal-cases.json`) + 3 `WidgetPublisher` tests + 3
  property tests.

#### The attachments indexer's logic (`brulion-app-attachments`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-attachments`, `#![forbid(unsafe_code)]`, no Qt, no threads, no async
runtime, no direct I/O or clock of its own (R7).

* **What moved** (from `src/app/attachments/attachmentindexer.{h,cpp}`, the pure parts of
  `src/platform/{ocrdata,pdfsearch}.{h,cpp}` it calls, and `src/app/qml/attachments/AttachmentSettings.qml`'s
  UI-free helpers): `AttachmentIndexer` (`indexer`: attachment lifecycle, manifest loading/saving,
  settings, lazy OCR engine probing, vault change handling, search with excerpts, `page` /
  `page_of_file` / outliving weak `PageLookup`, `match_rects`, `recognized_text`, `clear_cache`),
  `AttachmentWorker` (`worker`: steppable text-first + per-page OCR queue, 24-page chunked posts,
  16-page PDF reader leases with guaranteed `forget_pdf` release, 8-page periodic OCR record saves,
  pause/sync waiting, preemption by new text jobs, and multi-notebook cache pruning), `PageCache`
  (`cache`: cost-weighted LRU matching `QCache{64}` and `select_records_to_prune`), pure helpers
  (`helpers`: `is_searchable_attachment`, `ImageTransformation`, `oriented_box`, `upgraded_record`,
  `pictures_on`, `document_page_from_ocr`, `ocr_page_pixels`, `page_from_ocr`, `language_names`,
  `format_cache_size`), OCR language discovery (`ocrdata`), PDF/OCR text search and line-merged
  highlight boxes (`pdfsearch`), and settings copy/language toggles (`settings`, using `tr!` in
  context `AttachmentSettings` matching `i18n/*.ts`).
* **What stays in the host / UI layer:** `attachqml.h` (QML foreign registration) and QObject /
  Tauri v2 command/event wrappers, low-priority worker and probe threads (`QThread::IdlePriority` /
  `SCHED_IDLE`), `PdfReaderPool` / PDFium / Android `PdfRenderer`, Tesseract dynamic loading
  (`ocr_tesseract.cpp`), image decoding (`QImageReader` / `image` crate), real cache/vault file-system
  I/O, and external viewer launches.
* **`AttachmentHost`** (`host.rs`, `Send + Sync`, shared as `Arc<dyn AttachmentHost>`): monotonic
  clock, capabilities (`pdf_text_available`, `document_text_available`, `pdf_idle_suspended`,
  `ocr_backend`, `probe_ocr_engine`, `create_ocr_engine`), vault access (`vault_files`, `vault_stat`,
  `vault_reaches`, `vault_absolute_path`, `is_symlink`, `file_size`, `read_file_bytes`), device cache
  files, PDF leases (`open_pdf` / `forget_pdf`), image decoding & EXIF, and document text/picture
  extraction (defaulting to `brulion_attachments::extract_document_text` for RTF/DOC/PPT).
  `FakeAttachmentHost` (`fake_host.rs`) models all of these deterministically in memory.
* **Events and timers.** Signals and host requests are `IndexerEvent`s (`take_events()`); timers
  (`Start`, `Content` 250 ms, `Manifest` 2000 ms) are driven by the host (`fire_start_timer`,
  `fire_content_timer`, `fire_manifest_timer`). `AttachmentWorker::step` produces `WorkerMessage`s
  applied on the main thread via `apply_worker_message` (or synchronously via `step_worker` /
  `run_until_idle`).
* **Differences** (each pinned by a test): no threads or `QTimer` inside the crate (R7);
  `PdfTextRange` and `PageCache` costs keep UTF-16 code units so ranges index
  `brulion_attachments::ocr_char_boxes` and match `.bat` records (R5/R8); `language_names` uses a
  built-in ISO 639-2 native-name table (unknown codes stay verbatim) and `format_cache_size` formats
  traditional 1024-base units with locale decimal commas without `QLocale`; ZIP-based document
  extraction comes through `AttachmentHost` until `brulion-attachments` ports it.
* **Tests.** 15 of the 16 test functions of `tst_attachmentindexer` (`helpers`, `orientations`
  1..=8, `olderRecordsUpgraded`, `documents` including real `tests/data/office/{stary.doc,slajdy.ppt}`,
  `textLayer`, `reusedAfterRestart`, `followsChanges`, `turnedOff`, `ocrLibraryLookedForWhenAsked`,
  `ocr`, `sidewaysPhoto`, `documentPictures`, `olderRecordOfSidewaysPhotoTurned` using real
  `tests/data/attachments/obrocone.jpg`, `ocrInterruptedGoesOn`, `clearCache`; omitted:
  `largePdf`, the opt-in `BRULION_ATTACHMENT_BENCH=1` RSS/timing benchmark), plus tests for cache
  pruning across multiple notebooks' manifests, sync suspension (`waiting`), `unavailable` state,
  chunked posting/leases/periodic OCR saves, `PageCache`, `ocrdata`, `pdfsearch`, `settings`, and 9
  `proptest` property tests.

#### Extension views' logic (`brulion-app-extensionviews`) — the sixth area

Ported before the bridge (2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-extensionviews`, `#![forbid(unsafe_code)]`, no Qt, no Atrament widgets,
no async runtime, no I/O of its own (R7).

* **What moved** (from `src/app/extensionviews/atrament`: `extensionpageview.h`/`.cpp`,
  `extensionfields.cpp`, `extensioncharts.cpp`, `extensionparts.cpp`, `extensionpictures.cpp`):
  UI-free colours and geometry (`color`), `ExtensionPageLook` (`from_map`, all colour/size/flag
  tokens, `button_ink`, `button_colors`, `tone_color`, `progress_fill`, `day_ink`, QML-twin
  palettes `tabs_look`/`slider_look`/`switch_look`, and `chart_palette` over `brulion-diagram`),
  part addressing (`part_named`, `PartRecorder`), focus traversal (`focus_order` skipping empty
  selects and inactive timers/pictures, adding text-field submit stops), keyboard shortcuts
  (`shortcut_name`, `key_caption`), layout measurements (`line_width`, `row_room`, `button_width`,
  `touch_target_needed`), interactive field state (`FieldState` preserving edits while focused,
  stepper `enterValue`/`step`, slider drag vs immediate keyboard commit via `viewtree::snapped`),
  tables/charts/heatmaps/months (`table_column_widths`, `chart_from_view`, `ChartCache`,
  `heat_columns`, `heat_header_named`, `HeatTipState`, `month_grid` with `week_start`), pictures
  (`picture_name`, `picture_problem`, `picture_grid_layout`, `picture_waiting_button`, spinner
  cadence and reduced-motion phase), Markdown block preparation and link extraction (`markdown_blocks`,
  `RenderedTextCache`, `view_markdown_links` skipping `task:`), the `ExtensionPageController`
  state machine with its `ViewSnapshot` ARIA/style tree, and `ExtensionViewState` (Luau-backed
  `ExtensionViewSource` with `same_view_shape` in-place diffing).
* **What stays in the host:** Atrament / QtQuick element construction and painting (`div`, `text`,
  `canvas`, `img`, `DiagramElement`, `iconElement`, `taskBoxShape`, `paintSpinner`) or the Phase 9
  Tauri v2 web frontend components, native focus/text-input handles, `PictureCache` worker decoding
  threads, and QML shells (`ExtensionAtramentLines.qml`, `ExtensionAtramentSelfTest.qml`).
* **Host traits and events:** `ExtensionViewSource` and `DateFormatter` supply the view tree and
  actions; zero-delay model calls queue in `DeferredModelCall` (`flush_deferred`); host actions
  (`menu`, `link`, `date`, `tip`), embedded height updates, focus/reveal changes, redraws, and
  spinner tick cadence drain through `take_events()` (`ViewEvent`). All interface texts use `tr!`
  with the C++ contexts `"ShellExtensionView"` and `"BSpinner"`.
* **Differences:** text offsets in `RenderedLink` are UTF-8 byte offsets (R5); `ExtensionPageLook::from_map`
  reads CSS/Qt colour strings via `brulion-util`'s `parse_color` plus `rgb(...)`/`rgba(...)`;
  zero-delay `QTimer::singleShot(0, ...)` callbacks flush explicitly via `flush_deferred`;
  `ChartCache` uses `approximate_metrics` when no host `Metrics` is provided.
* **Tests:** all 18 test functions of `tests/app/extensionviews/tst_atrament_extensionview.cpp`
  (every `_data()` row, Polish diacritics, running the real Luau view through
  `brulion-extensions::Engine`) in `tests/extensionview.rs`, 16 unit tests across modules, plus 13
  property tests in `tests/props.rs`. Not ported: `tst_extensionviews_qml_atrament*` (in-app QML
  self-tests).

#### Workspace calendars' logic (`brulion-app-calendars`)

Ported 2026-12-07 (branch `t3/rust-app-calendars`) into `rust/crates/brulion-app-calendars`
(`#![forbid(unsafe_code)]`, no Qt, no async runtime, no C++/Qt facade):

* **What moved** (`src/app/shell/workspacecalendars.{h,cpp}`): `WorkspaceCalendars` (ICS
  subscriptions, CalDAV account discovery and lifecycle, sync orchestration over
  `brulion-caldav::CalendarSync` and `brulion-sync::SyncScheduler`, `EventSource` implementation
  with 800-day span guard and range cache, cached VALARM event alarm scheduling and `ExtraSource`
  adapter for `brulion-reminders`, event creation/editing/deletion across single occurrences and
  series, invitation replies with RFC 6638 outbox detection, free/busy queries, task-page and
  tracked-block change notifications, CLI inbox watching with 100 ms debounce, and translated
  account/calendar/subscription/log/detail rows via `tr!` under
  `"brulion::shell::WorkspaceCalendars"` matching existing `i18n/*.ts` entries).
* **Host traits and events (R7):** `CalendarsHost` lends `CalendarFiles` (with `VaultCalendarFiles`
  adapting any `VaultFs`), `Post`, `SchedulerTimers` + wall clock, default time zone, `HttpTransport`
  defaults, `StoreLocker`, network reachability, secret file I/O (`password_file_path`,
  `read_secret_file`, `write_secret_file`), and directory watching (`WatchHandle`). Qt signals drain
  as `CalendarsEvent` via `take_events()`, diagnostics via `take_diagnostics()`. Deterministic
  in-memory doubles (`FakeClockTimers`, `NotifyingCalendarFiles`, `FakeLocker`,
  `FakeFeedTransport`, `FakeCalendarsHost`) live in `fake_host`.
* **Differences:** `QVariantMap` / `QVariantList` inputs and outputs are typed structs (`CalendarRow`,
  `AccountRow`, `WritableCalendarRow`, `DiscoveredCalendarRow`, `LogRow`, `EventDetails`,
  `SubscriptionUpdate`, `AccountUpdate`, `CalendarUpdate`, `EventSaveInput`) with `brulion-qtjson`
  `to_json()`/`from_json()` codecs; invalid `QTimeZone` is `None`, instants are `jiff::Timestamp`,
  and local wall-clock alarm windows are `jiff::ZonedDateTime`; plural log templates substitute `%n`
  directly until the catalog plural evaluator moves to Rust; `teardown()` clears `last_run` and
  `last_error` when switching notebooks.
* **Tests:** all 10 test functions of `tests/app/shell/tst_workspace_calendars.cpp`
  (`subscription`, `busy_in_the_event_dialog`, `answer_one_occurrence`,
  `answer_without_scheduling`, `invite_people`, `account_tasks_and_events`,
  `changes_from_the_command_line`, `inbox_of_the_open_notebook`, `no_notebook`,
  `discovery_and_accounts`) plus 7 additional integration tests (automatic sync timer and
  `notify_changes`/`set_app_active`, account/calendar updates, mass-deletion guard confirmation,
  conflicts, offline/browser CORS and language switching, `CalendarModel` + `as_alarm_source`
  integration, `VaultCalendarFiles` and JSON codecs) in `tests/workspace_calendars.rs`, an isolated
  Polish `tr!` catalog test (`tests/tr_polish.rs`), and 8 `proptest` properties (`tests/props.rs`),
  for 26 tests total.

#### The drawing editor's logic (`brulion-app-drawing`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth: `rust/crates/brulion-app-drawing`,
`#![forbid(unsafe_code)]`, no Qt, no `QPainter`, no `QtSvg`, no I/O or clock of its own.

* **What moved.**
  * from `drawingcanvas.{h,cpp}` and `drawingcanvas_tools.cpp` (`canvas`): `DrawingCanvas` whole —
    properties (`tool`, `color`, `pen_width`, `font_size`, `background`, `theme`, `paper`,
    `app_dark`, `finger_draws`, `stylus_seen`, `pan_mode`, `interactive`, `layer_elsewhere`,
    `select_mode`, `selection_color`), document loading (`LoadStatus`), external three-way merges
    (`take_external`), saving in SVG / `.excalidraw` / `.excalidraw.md` (`file_bytes`, `svg`,
    `mark_saved`, `is_known_file`, `svg_options` with dark backdrop re-encoding, Obsidian embedded
    picture resolution), undo/redo (`MAX_UNDO_STEPS`), viewport (`scene_to_item`, `to_scene`,
    `to_item`, `fit_all`, `zoom_by`, `pan_by`, `ensure_visible`, settle timer state), full input
    state machine (mouse, stylus/tablet with pressure, browser `Extra3` and Android Qt 5 eraser
    codes, Windows synthesized-mouse suppression, touch, two-finger pinch, wheel/Shift/Ctrl+wheel,
    native zoom, palm rejection and pen takeover), strokes, shapes, all 11 polygon tools, lasso/box
    and tap selection, transform frame and handles (resize, rotate with 15° Shift snap, multi-select
    proportional scale, wide touch/stylus reach, small-element inner move, rotate handle flip below
    when clipped, hover cursor shapes), selection styling and actions (fill, fill style, thickness,
    stroke style, opacity, roundness, font size, arrowheads, rotate, flip, group/ungroup, delete,
    duplicate, recolor, reorder, align, distribute, nudge, copy/cut/paste of Excalidraw clipboard
    and plain text), text & shape/polygon label editing (`TextEditRequest`, `commit_text`,
    `cancel_text`), backdrops (`set_backdrop`, `remove_backdrop`, picture cache pruning), and
    backend-agnostic frame snapshots (`CanvasSnapshot`, `CacheRenderPlan`, `LayerState`).
  * from `drawingrender.{h,cpp}` (`render`): `Color` (CSS hex, Qt strings, `Ink`, Qt 6 HSL → RGB),
    `Affine2D` (`QTransform` row-vector semantics), `outline_path` / `stroke_path` / `translate_path`
    / `path_bounds`, `TextFontConfig`, `Prepared` / `prepare`, `paper_plan` (DPR-snapped lines/grid),
    `element_draw_commands`, `plan_drawing_render` (respecting `DRAWING_HATCH_LINES`),
    `decode_picture_data_url`, `dark_picture_key` / `file_id_of_picture_key`, and
    `dark_straight_rgba` / `dark_image` matching `brulion_drawing::palette::dark_rgba`.
  * from `drawingimageprovider.{h,cpp}` and `pdfpageimageprovider.{h,cpp}` (`preview`): URL building
    and parsing (`drawing_preview_url`, `pdf_page_url`, `provider_id_from_url`,
    `parse_drawing_provider_id`, `parse_pdf_provider_id`), path safety (`safe_absolute_path`,
    `is_drawing_path`, `is_pdf_preview_path`), `fitted_preview_size`, `frame_around`, `looks_dark`,
    `drawing_export_candidates`, `add_embedded_pictures`, and `plan_drawing_preview`.
  * from `backdropimage.{h,cpp}` and `backdrops.{h,cpp}` (`backdrops`): `BackdropError`,
    `PreparedBackdrop`, `backdrop_name_of`, `encode_backdrop`, `prepare_backdrop_picture`,
    `prepare_backdrop_pdf_page`, and `DrawingBackdrops` (cancellable step/batch job queue,
    page-range parsing/formatting/picking helpers, browser attachment pick state machine, translated
    file-picker filters and error texts in the `brulion::drawingview::DrawingBackdrops` context).
  * `host`: `DrawingHost`, `BackdropHost`, `FakeDrawingHost`, `FakeBackdropHost`.
* **What stays C++ until Phase 9.** The `QQuickPaintedItem` / `QObject` wrappers (`DrawingCanvas`,
  `DrawingBackdrops`), `QQuickImageProvider` adapters (`DrawingImageProvider`,
  `PdfPageImageProvider`), `QPainter` / `QtSvg` / `QImageReader` / `QImageWriter` JPEG encoding,
  platform PDF rasterization, window event filter (`onTop` QQuickItem hit-testing), `drawingqml.h`.
* **Differences.** `QVariantMap` inputs and outputs are typed structs (`TextEditRequest`,
  `SelectionStyleInfo`, `StylePatch`, `PasteResult`, `PdfInfoResult`, `PreparedBackdrop`); Qt
  signals are returned events (`CanvasEvent`, `BackdropEvent`) drained with `take_events()`; the
  160 ms view settle timer is host-driven (`settle_timer_active()` / `fire_settle_timer()`);
  `DrawingBackdrops` exposes work units (`next_step` / `complete_step` plus synchronous `step_job` /
  `run_job`) so hosts can run raster/PDF work on a worker pool or event loop; `MAX_PASTED_TEXT`
  stays measured in UTF-16 code units while text strings are UTF-8 (R5).
* **Tests.** Integration tests porting the UI-free logic of `tests/app/drawing/tst_drawingcanvas.cpp`
  over `FakeDrawingHost` and `FakeBackdropHost` using the shared `tests/data/drawing/` fixtures
  (`canvas_input`, `canvas_document`, `canvas_tools`, `render_and_preview`, `backdrops`) plus 6
  `proptest` property tests (`props`: viewport roundtrip, `Affine2D` inverse, `dark_straight_rgba`
  vs `dark_rgba`, `fitted_preview_size` bounds, preview URL roundtrip & path traversal rejection,
  and undo/redo over random edit sequences). QQuickWindow overlay/popup item-tree checks, `QPainter`
  / `QtSvg` pixel-rasterization assertions and wall-clock benchmarks stay on the Qt test side.

#### Navigation, tabs, command palette, shortcuts, views and the folder tree (`brulion-app-navigation`)

The UI-free shell logic of `src/app/shell/` (Phase 7 — shared backend for Tauri v2 and Qt):

* **What moved.**
  * `navigation` (`navigation.h/.cpp` + `AppController::folderChain`): `Route` (`BTreeMap<String, brulion_markdown::Value>`), `ROUTE_VIEWS`, `normalize_route`, `same_route`, `folder_chain`, `RouteHistory` (back/forward, bounded depth 100, `restore`, `transform`, `remove_if`).
  * `tabs` (`tabs.h/.cpp`): `Tab` and `TabSet` (bar, split pane, detached windows, view state, `brulion-qtjson` compact JSON `save` / `restore`, `transform`, `remove_if`).
  * `keys` & `shortcutmap` (`shortcutmap.h/.cpp`): pure-Rust Qt 6 `QKeySequence::PortableText` parser/formatter (`Meta+Ctrl+Alt+Shift+<Key>`), `ShortcutMap` (action registry, `ShortcutSettings` trait + `MemoryShortcutSettings`, reserved areas, Windows AltGr letters, `"code"` scope shadowing, `check` / `check_in`, conflict takeover, `shell_bindings`, `entries`, `sequence_for_key`).
  * `commandmodel` (`commandmodel.h/.cpp`): `CommandModel` over `CommandHost` (palette commands, keywords, start groups, `shortcut_actions` with extension/script deduplication, `new_thread_project`, `argument_rows`, and command dispatch via `run`).
  * `viewtraits` (`viewtraits.h/.cpp`) & `viewkeeper` (`viewkeeper.h/.cpp`): `ViewTraits` over `Weak<RefCell<dyn ViewObject>>` (strict property types, pending `viewState()` restore, `end_editing` / `step_back` / `take_focus`) and `ViewKeeper` over `Weak<RefCell<dyn ViewLoader>>` (LRU limit, host-driven idle timer, saved scroll states).
  * `fuzzy` (`ui/texthelper.cpp`): `fuzzy_match` (UTF-8 byte offsets, R5), `fuzzy_rank_list`, `shortcut_keys`.
  * `folderchoices` (`folderchoices.h/.cpp`) & `foldertreemodel` (`foldertreemodel.h/.cpp`): `folder_choices` ("Move to…" / folder picker) and `FolderTreeModel` over `FolderTreeHost` + `FakeFolderTreeHost` (lazy flat tree, Polish `compare_name_keys` + pinned journals newest first, encrypted notes, incremental row diffs without resets, 80 ms host-driven refresh debounce, persisted expanded folders rebased on folder renames).
* **What stays C++ until Phase 9.** `AppController`'s `QObject` facade, QML registration and view wiring, `ShortcutMap`'s `QSettings` adapter, `CommandModel`'s `QAbstractListModel` wrapper, `ViewTraits`'s `QMetaObject` reflection, `ViewKeeper`'s `QTimer` / `MemoryPolicy` hookup, and `FolderTreeModel`'s `QAbstractListModel` wrapper.
* **Events and host traits (R7).** Settings (`ShortcutSettings`), commands/app state (`CommandHost`), views (`ViewObject`), loaders (`ViewLoader`) and workspace files (`FolderTreeHost`) come through narrow traits; signals and model diffs become `take_events()` queues (`ShortcutMapEvent`, `CommandModelEvent`, `ViewTraitsEvent`, `ViewKeeperEvent`, `FolderTreeEvent`); timers (`ViewKeeper` idle timeout, `FolderTreeModel` 80 ms debounce) are driven by the host. Interface texts go through `tr!` in the exact C++ contexts (`"brulion::shell::ShortcutMap"`, `"brulion::shell::CommandModel"`).
* **Tests.** 74 tests (65 unit/integration + 9 `proptest` property tests): 20/20 of `tst_tabs`, 12/12 of `tst_shortcutmap`, 4/4 of `tst_viewtraits` (including `folderChoices`), 11/11 of `tst_viewkeeper`, the UI-free route, `RouteHistory`, `folderChain` and `CommandModel` tests from `tst_navigation`, and all `FolderTreeModel` tests from `tst_workspace`.

#### The canvas view's logic (`brulion-app-canvas`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-canvas`, `#![forbid(unsafe_code)]`, no Qt, no drawing, no filesystem I/O,
no clock of its own (R7), built on `brulion-canvas` and `brulion-app-editor`'s `EditorHost` and
`BlockListModel`.

* **What moved** (from `src/app/canvas`, all UI-free logic of its 4 classes + `CanvasImageProvider`'s
  pure helpers): `CanvasEditor` (`editor`: load/save/`mark_saved`, three-way external merge via
  `brulion-canvas::merge` with gesture deferral, 200-step undo/redo stack, viewport pan/zoom/fit/
  animated camera interpolation, screen↔canvas coordinate transforms, hit testing of side handles,
  resize edges/corners, nodes, groups and edges, single/multi/additive/marquee selection, full
  mouse/hover/wheel/native-gesture/multi-touch pinch/long-press/double-tap state machine, all CRUD,
  align/distribute/reorder/nudge/group/ungroup/duplicate/arrow edits, clipboard copy/cut/paste for
  fragments, files, pictures, links and text, and SVG export with host picture/note callbacks);
  `CanvasNodeModel` and `CanvasEdgeModel` (`models`: viewport + half-screen margin culling,
  Advanced Canvas style/outline roles, cached file-kind classification, stable row diffing into
  `Inserted`/`Removed`/`Changed`/`Reset`/`CountChanged` events, `arrows_path`, `title_of`);
  `CanvasCards`, `CanvasColors` and `CanvasCardContent` (`cards`: cached Markdown and note/section/
  block previews via `BlockListModel`, list-item bullet extraction, link/file/node navigation,
  PDF/picture/drawing/canvas URLs, and the pure URL/request-parsing/target-sizing helpers of
  `CanvasImageProvider`).
* **What stays host-side / C++ until Phase 9.** Qt SVG → `QImage`/PNG rasterization
  (`QSvgRenderer` + `QPainter` in `CanvasEditor::exportPicture` for PNG and
  `CanvasImageProvider::picture`/`requestImage`: this crate supplies the SVG text and target pixel
  dimensions via `export_svg`, `export_png_size` and `canvas_image_layout`), `QQuickItem`'s
  scene-to-item mapping (`canvasAtScene`/`containsScene` → `to_canvas`/`contains_local`),
  filesystem `mtime`/size stamping for `image://canvas/...` (`CanvasCards::set_file_stamp`), the
  QObject/QAbstractListModel/QML registration shells (`canvasqml.h`), and driving the 500 ms
  long-press timer, 220 ms `OutCubic` camera animation, and monotonic touch timestamps.
* **Differences.** `QVariantMap` results are typed structs (`NodeData`, `EdgeData`, `PasteResult`,
  `CardPreview`, `CardRow`); load statuses and paste kinds are enums (`LoadStatus`, `PasteKind`);
  Qt signals are value events drained with `take_events()`; positions/text limits use UTF-8 byte
  offsets (R5) while matching C++ UTF-16 code-unit limits (`MAX_PASTED_TEXT`, `text_card_size`,
  `title_of`, note preview truncation); pasted-image filenames use `tr!` in
  `brulion::canvasview::CanvasEditor`.
* **Tests.** All 9 test functions of `tests/app/canvas/tst_canvaseditor.cpp` (`advancedCanvasShapes`,
  `loadAndWriteBack`, `editsAndUndo`, `viewAndVisibleCards`, `mouseGestures`, `wheel`,
  `externalVersions`, `pastes`, `exportAndPictures` — the PNG rasterization step verified by its
  computed pixel dimensions and SVG output) plus 12 unit tests (undo cap & gesture blocking,
  `ViewMirror` verification of every node/edge model event, align/distribute/reorder/nudge, pan
  mode, cancel/hover/cursors/double-click/`editingNode`, Shift-wheel/scrollable card/native
  gestures, touch tap/double-tap/long-press/`selectMode`/pinch, deferred external merge, clipboard
  copy/cut/paste of fragments/files/pictures, file-kind classification, `CanvasCards`/`CanvasColors`/
  `CanvasCardContent`, host SVG picture & note callbacks) and 4 `proptest` property suites in
  `tests/canvas_editor.rs`.

#### The notification adapters' logic (`brulion-app-notify`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth: `rust/crates/brulion-app-notify`,
`#![forbid(unsafe_code)]`, no Qt, no async runtime, no OS I/O or clock of its own (R7).

* **What moved** (from `src/app/notify`, all 10 logic pairs — everything except `notifyqml.h` and
  the QML self-test `notifyselftest.cpp`): `soundchoice` (`SoundKind`, `SoundMode`, `SoundChoice`,
  typed `HintValue`/`Hints`, key & JSON codecs, sound file detection and path decoding via
  `brulion-qurl` and `brulion-qt::clean_path`, freedesktop sound hints), `notifier`
  (`MESSAGE_ID_PREFIX`, `is_message`, `SoundText`/`sound_text` via `tr!` in
  `brulion::notify::Notifier`, `NotifierEvent`, `NotifierState`, `Notifier` extending
  `brulion_reminders::NotificationSink`), `desktop` (`DesktopNotification`,
  `build_desktop_notification`, `build_sound_preview`, `NotificationBus`, `NotifyOutcome`,
  `BusEvent`, `DesktopNotifier` with replacement, action dispatch, tray fallback, activation
  tokens, sound previews, and host-driven alarm ringing), `toastxml` (`ToastSetting`,
  `ToastActivation`, `toasts_allowed`, `windows_toast_sounds`, `windows_toast_sound_for`,
  `toast_arguments`, `parse_toast_arguments`, `toast_loops_its_sound`, `build_toast_xml` over
  `brulion-qxml::Writer`), `androidpayload` (`android_reminder_item`, `android_timer_item`,
  `android_message_item`, `android_reminder_payload`, `AndroidDoneRequest`,
  `android_done_requests` in local wall-clock time, sound JSON helpers), `remindersounds`
  (`SoundStorage`, `ReminderSoundsEvent`, `ReminderSounds`), and the OS adapter state machines
  behind narrow host traits: `android` (`AndroidBridge` + `AndroidNotifier`), `dbus`
  (`DBusTransport` + `DBusNotificationBus`), `wintoast` (`WinToastHost` + `WindowsToastBus`), and
  `web` (`WebNotificationHost` + `WebNotifierSink`), plus in-memory fakes in `testing`.
* **Events and timers.** Signals become `NotifierEvent` / `ReminderSoundsEvent` / `BusEvent`
  drained via `take_events()`; `DesktopNotifier`'s alarm ring timer is state the host drives
  (`ring_timer_active()`, `ring_interval_ms()`, `fire_ring_timer()`). Wayland activation tokens are
  emitted as `NotifierEvent::ActivationToken` rather than mutating process environment variables
  (`#![forbid(unsafe_code)]`, R11).
* **Differences** (each pinned by a test): `DesktopNotification::hints` uses typed `HintValue`
  instead of `QVariantMap`; `ScheduledNotification::at` is always valid (`jiff::ZonedDateTime`),
  and invalid `QDate()` is `Option<Date>`; Rust `&str` holds no lone UTF-16 surrogates (R5);
  `"Snooze %n min"` replaces `%n` directly (no catalog plural selection yet); `ReminderSounds` has
  no global singleton; `is_sound_file` recognises both Unix `/` and Windows drive/UNC absolute
  paths on every OS.
* **Tests.** All 43 UI-free test functions of `tests/app/notify` (30/30 of `tst_notify`, every
  `_data()` row including Polish diacritics and `Europe/Warsaw` DST spring-forward/fall-back;
  10/10 of `tst_notify_sounds`; 3/3 of `tst_windowstoastbus` over `FakeWinToastHost`), plus
  adapter tests for `AndroidNotifier`, `DBusNotificationBus`, `WebNotifierSink`, async bus
  replies, Polish translation verification (`tests/translations.rs`), and 7 `proptest` property
  tests (`tests/props.rs`). Not ported: `notifyselftest.cpp` (`tst_notify_sounds_qml*`: QML UI
  self-test).

#### The PDF viewer's logic (`brulion-app-pdf`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth: `rust/crates/brulion-app-pdf`,
`#![forbid(unsafe_code)]`, no Qt, no async runtime, no GUI/rendering dependencies, no threads or
clock of its own.

* **What moved** (all UI-free logic of `src/app/pdf`, 7 of its 8 `.cpp` files, plus the pure PDF
  text/search helpers from `src/platform/pdfsearch.{h,cpp}` and `pdftext.{h,cpp}`):
  `PdfPageLayout` (`layout`: single-column and two-up spread geometry with `cover_alone`, aspect
  clamping, fit-width scaling, binary-search hit testing and ranges, zoom anchors), `textLayerOf`
  (`textlayer`: OCR `brulion-attachments` pages sliced by UTF-16 ranges into `brulion-pdfoutline`
  `PageText`), `annotations` (outline reading with cleaned titles, annotation persistence and OCR
  text-layer embedding over `brulion-pdfoutline`), `pdfpicture` (`picture`: `image://pdfview/<id>`
  parsing with path-traversal/scheme guards, pixel and clip bounds against `MAX_PDF_FULL_SIDE` and
  `MAX_PDF_CLIP_PIXELS`, rendering with the 16×16 light-grey failure placeholder), `PdfReaderPool`
  and `RenderPriority` (`pool`: RAII `ReaderLease`, LRU idle pooling capped per file and globally,
  counted in-memory password holds, sync suspension, monotonic expiry, `PageFailed` events),
  `PdfPagePictures` (`pagepictures`: slot-keyed base/detail picture cache with cancellation and
  retaining previous images while resizing), `PdfThumbnails` (`thumbnails`: SHA-1 cache keys,
  PNG `tEXt` metadata chunk reading/writing without decoding pixels, compact JSON `.err` cache via
  `brulion-qtjson`, 512-entry memory LRU, 24 h touch, cache pruning), and `PdfViewModel` +
  `PdfVisiblePages` (`viewmodel`: opening, incremental size chunks, edge-updating visible rows,
  40 % current-page tracking and pinning, zoom anchoring, memory-capped base sizes and settled
  snapped detail tiles, case-/diacritics-insensitive search with OCR fallback, text/word/page
  selection and clipboard copy, outline and viewport-scoped links, spreads, password unlock).
  What stays in the host until Phase 9: `pdfqml.h` (QML registration), `PdfViewImageProvider`
  (`pdfviewimageprovider.{h,cpp}`: Qt Quick `QQuickAsyncImageProvider`), native PDF rasterizers
  (PDFium / Android `PdfRenderer` / browser), the OS worker thread pool (`MAX_RENDER_THREADS = 2`),
  timers, real filesystem, and clipboard.
* **Host traits and jobs.** Rendering and text extraction come through `PdfBackend` / `PdfReader`
  (`backend`), file existence, clipboard and clocks through `PdfHost` / `MonotonicClock` /
  `UtcClock`, and thumbnail storage through `ThumbnailCacheFs` (`MemoryCacheFs` in memory for
  tests). Background work is emitted as `Send` jobs (`ViewJob`, `PagePictureJob`, `ThumbnailJob`,
  `PruneJob`) tagged with `RenderPriority` so native hosts run them on worker threads while WASM
  and tests can step or drain them synchronously. Interface texts go through `tr!` in the exact
  C++ context `"brulion::pdfview::PdfViewModel"`.
* **Differences** (each pinned by a test): string positions in search (`find_pdf_text`,
  `pdf_word_at`, `PdfTextHit`, `PdfTextSelection`) are UTF-8 byte offsets (R5), while persisted
  OCR records (`brulion_attachments::Word`, `ocr_char_boxes`, `OcrText::boxes`) and title/URL
  length caps stay in UTF-16 code units (R8; `text_layer_of` and `OcrText` convert at the edge);
  `-1` sentinels and `(NaN, NaN)` points are `Option<_>`; `QVariantMap` results are typed structs;
  `PdfReaderPool` is an explicit `Arc`-backed value rather than a singleton and `OcrLookup` is set
  per `PdfViewModel`; signals become `take_events()` / `take_visible_page_events()` and timers
  become explicit host-driven state.
* **Tests.** All 53 UI-free test functions across `tests/app/pdf` (`tst_pdflayout` 13/13,
  `tst_pdftextlayer` 1/1 + astral/fixture tests, `tst_pdfthumbnails` 11/11 + LRU test,
  `tst_pdfviewmodel` 28/28 + OCR fallback & text-helper tests, every data row), reading real
  fixtures from `tests/data/pdf/` (`spis.pdf`, `wyklad.pdf`, `zaszyfrowany.pdf`), plus 5 `proptest`
  suites (layout/anchor invariants, picture ID/pixel bounds, UTF-8 safety of text/search helpers,
  PNG `tEXt` metadata round-trip and truncation rejection, random anchors). Not ported: wall-clock
  timings of `timingsOfALongPdf` (its 300-page layout/chunking/search behaviour is tested
  deterministically) and the native PDFium/QtPdf pixel draw inside `realRenderer` (tested over
  `FakePdfBackend` + real PNG encoding/decoding).

#### UI theme tokens, theme pages, helpers and memory policy (`brulion-app-ui`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth: `rust/crates/brulion-app-ui`,
`#![forbid(unsafe_code)]`, no Qt, no QML, no async runtime, no I/O or system clock of its own (R7),
shared by Tauri v2 CSS custom properties, the browser WASM build, and transitional Qt facades:

* **What moved.**
  * `palette` (`src/app/ui/themepalette.{h,cpp}`): `Rgb`, `parse_color` / `to_hex` / `to_hex_argb`,
    WCAG 2 `relative_luminance`, `contrast`, `over`; classic surfaces (`paper`, `white`, `graphite`,
    `ink`, `black`, `slate`) and Nocny 2 (`nocny2`, `papier2`); WCAG 2 `derive_accent` and preset
    accents (`coral`, `red`, `blue`, `green`, `teal`, `violet`, `graphite`, `custom`); `text_colors`,
    `roles`, `syntax_colors`, `new_look_tokens`, `modal_scrim`, `palette_map`, `accent_swatch`,
    `normalize_color`, `contrast_ratio`, `color_text`; Polish-sorted `filter_font_families`;
    `ThemeOverrides`, `pick_number` / `pick_text`, `ThemeColors` with `ThemeColorsEvent`s, and
    `ThemeColors::css_variables` (`--brulion-*` custom properties with `#aarrggbb` → `#rrggbbaa`).
  * `themepages` (`src/app/shell/themepages.{h,cpp}`): `ThemePages` controller over
    `ThemePagesHost` (plus `themepages::testing::FakeThemePagesHost` over a real `VaultIndex`):
    `#motyw`/`#theme` listing with Polish title collation and swatches, notebook vs device-only pick,
    missing/rename tracking, live apply, Polish/English `export_current`, and `issue_text` via `tr!`
    in `"brulion::shell::ThemePages"` (exact C++ source strings).
  * `diff` (`src/app/ui/diffhelper.{h,cpp}`): Myers O(ND) `diff_sequences` with cost cap,
    `diff_lines`, `DiffHelper` (with one-entry cache), `unified_rows` / `split_rows` / `view_rows`
    with context collapsing and word-level segments, `stats`, two-way `conflict_hunks`,
    EOL-preserving `resolve_hunks` / `resolve_hunks_with` / `conflict_indexes`, and `segments_html`.
  * `text` (`src/app/ui/texthelper.{h,cpp}`): `fold`, fzf-like `fuzzy_match` / `fuzzy_score` /
    `fuzzy_rank_list` / `fuzzy_rank_texts`, `mark_matches_html`, `escape_html`, `shortcut_keys` /
    `shortcut_keys_of`, `hovered_link_html`, `find_highlighted_html`, `set_highlight`, `page_icon`,
    and `highlight_colors`.
  * `dates` (`src/app/ui/dateshelper.{h,cpp}`): `DatesHelper` over a host-supplied `Now` / clock
    closure (`parse_natural`, `format_human` / `format_short` / `format_long`, `month_title`,
    `format_rule` / `rule_label` / `canonical_rule` / `parse_rule`, `next_occurrences_*`,
    `weekday_names` / `weekday_names_from` / `month_names`, 42-cell `month_grid`, `add_days` /
    `add_months` / `add_minutes`, `day_of_week`, `iso_week`, `start_of_week`, `is_valid_date`,
    `normalize_time`, `split_spec`, `compare`, `repeat_kind`, `toggled_weekday`, and
    `midnight_delay_ms`).
  * `memory` (`src/app/ui/memorypolicy.{h,cpp}`, `memoryhost.h`): `MemoryPolicy` state machine
    (`Presence`, `MemoryPolicyConfig::from_env`, `MemoryPolicyEvent`, explicit monotonic ms
    deadlines via `next_deadline_ms` and `advance(now_ms)`, low-memory rising edge, idle/away/release
    timers).
  * `js` (`src/app/ui/jshelper.{h,cpp}`): pure string, number (`to_number`, `parse_int`,
    `parse_float`, `number_to_string`, `to_fixed`, `atan2`), regular expression (`fancy-regex` with
    JS `\uXXXX`/`\u{X}` escapes and `$` replacements), list, map, and compact JSON `stringify`
    (`brulion-qtjson`) helpers.
* **What stays C++ until Phase 9.** The QML singletons/gadgets (`Q_OBJECT` wrappers, `QFontDatabase`
  enumeration, `QQuickWindow` cache clearing in `MemoryHost`, `MemoryKeeper` OS allocator trimming,
  `QTimer` wiring in `DatesHelper`/`MemoryPolicy`, `JsHelper::dateNow` and `QJSEngine`-specific
  helpers).
* **Differences** (each pinned by a test): positions in `text::fuzzy_match`, `mark_matches_html`,
  `set_highlight`, `dates::NaturalDateResult`, and `js::index_of` / `search` are UTF-8 byte offsets
  (R5); JS character-indexed slicing (`slice`, `substring`, `char_at`, `pad_start`, `pad_end`)
  counts Unicode scalar values; no global singletons, clocks, or timers (R7: `ThemeOverrides`,
  `DatesHelper`'s clock/now, `MemoryPolicy`'s monotonic ms deadlines, `ThemePagesHost`); `issue_text`
  goes through `tr!` in `"brulion::shell::ThemePages"` (R12).
* **Tests.** 98 unit/integration tests + 9 `proptest` property tests (107 total): all 20 tests of
  `tst_themepalette` + CSS variable export (`tests/palette.rs`); 2/2 ThemePages tests from
  `tst_scripting` + 3 extra covering device-only rename, English export & missing font, and all 10
  issue texts (`tests/themepages.rs`); all 17 `DiffHelper`, 12 `TextHelper`, and 10 `DatesHelper`
  tests of `tst_uihelpers` + 2 extra (`tests/diff.rs`, `tests/text.rs`, `tests/dates.rs`); all 15
  UI-free tests of `tst_memory_policy` + env/presence test (`tests/memory.rs`); 15/16 tests of
  `tst_jshelper` (omitting `dateNow`; `tests/js.rs`); and 9 property tests (`tests/props.rs`).

#### The media area's logic (`brulion-app-media`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-media`, `#![forbid(unsafe_code)]`, no Qt, no async runtime, no threads
or timers of its own (R7).

* **What moved** (from `src/app/media`): `htmlmedia` (`HtmlMediaState`, `HtmlMediaChanges`,
  `position_ms`, `duration_ms`, `is_loading`, `is_playing`, `has_picture`, `error_text`,
  `changes_between`, `media_mime_type`, `recording_type_of`), `engine` (`MediaEngine`,
  `MediaProber`, `NoMediaEngine`, `NoMediaProber`, `ProberQueue`, `MediaInfo`, `SurfaceId`,
  `decode_wav_bytes` / `decode_wav_only` from `decodewav.cpp` and `mediaengine_none.cpp`),
  `playback` (`MediaPlayback`: single-player orchestration, remembered positions, `#t=` time
  fragments and fragment end pausing, `play_at`, seeking/skipping, rate/volume/mute, video surface
  stacking and pause-when-unseen, view counts, background probing and SHA-1 poster caching, lazy
  engine/prober construction), `recorder` (`VoiceRecorder`: state machine, level ring buffer,
  frame-based duration and `MAX_RECORDING_MS` auto-stop, unique recording naming,
  `system_records`, `test_voice_chunk`, post-recording WAV-to-M4A encoding via `WavEncoder`,
  cancelled-file retry removals, `NoRecorderBackend`, plus a pure-Rust `WavRecorderBackend` over
  `MediaFs`), `transcriber` (`Transcriber` + `TranscriberWorker`: Whisper model catalog and
  downloads via `brulion-ai`'s `LocalModelFiles`, settings `speech/*`, FIFO transcription queue for
  note attachments and standalone files, cancellation, progress throttling, live windows with
  `LiveGuard` liveness suppression, model idle unloading), `livetranscript` (`LiveTranscript`:
  streaming windows over `brulion-speech`'s `LiveWindows`, auto-language lock-in, slow-device
  detection after two late windows, `samples_wanted` coordination), and `dictation` (`Dictation`:
  WAV recording with `MAX_MS` limit, leftover cleanup, live `Partial` preview, full-pass
  `Recognized`/`Failed` lifecycle and file cleanup). What stays in the host until Phase 9: Qt
  Multimedia (`mediaengine_qt.cpp`, `voicerecorder_qt.cpp`), browser DOM/MediaRecorder bindings
  (`mediaengine_wasm.cpp`, `voicerecorder_wasm.cpp`), `mediaqml.h` QML foreign registration and
  QML views, and worker thread / timer ownership.
* **Host traits and events.** Files (`MediaFs`, with `StdMediaFs` and in-memory `MemoryMediaFs`),
  settings (`SpeechSettings`, with `InMemorySettings`/`SharedSettings`), playback (`MediaEngine`,
  `MediaProber`), recording (`RecorderBackend`, `WavEncoder`), downloads (`FileTransport`),
  speech runner/decoder (`SpeechOpener`, `AudioDecoder`), and clocks (`brulion_host::Clock`) are
  injected; signals become typed events (`PlaybackEvent`, `RecorderEvent`, `TranscriberEvent`,
  `LiveEvent`, `DictationEvent`) drained via `take_events()`, and background transcription work is
  queued as `WorkerCommand`s executed by the host's worker owning `TranscriberWorker`. Interface
  texts use `tr!` in the exact C++ contexts (`brulion::media::VoiceRecorder`,
  `brulion::media::Transcriber`, `brulion::media::Dictation`).
* **Differences.** Positions, durations, and fragment bounds are `i64` ms (`Option<i64>` for
  optional fragment bounds); line numbers are `Option<usize>`; video surfaces are opaque
  `SurfaceId`s and posters are PNG byte buffers (`Option<Vec<u8>>`); `info()` returns typed
  `MediaInfoView`; `rate_text` and `format_data_size` use `QLocale::c()` formatting.
* **Tests.** 49 integration tests plus 6 property tests (`proptest`) in `tests/` (`html.rs`,
  `playback.rs`, `recorder.rs`, `transcriber.rs`, `live.rs`, `dictation.rs`, `props.rs`): 4/4 of
  `tst_media_html`, 11/11 of `tst_media_playback` (+ 2 extra), 8/8 of `tst_media_transcriber`
  (+ 1 extra), 7/7 of `tst_media_live`, 7/7 of `tst_media_dictation`, and the UI-free parts of
  `tst_media_engine` (WAV decoding with DFT pitch check, `ProberQueue` deduplication, WAV
  recording with pause and pitch check, `systemRecords` 5 rows, `encodedAfterwards` 4 rows,
  `cancelledWhileEncoding`, `cancels` with locked-file retry, `nothingRecorded`,
  `NoRecorderBackend`, permission denial, test voice). Not ported: `tst_media_engine`'s Qt
  Multimedia playback/probing/microphone/samples tests (`probesWav`, `probesBrokenFile`,
  `playsToTheEnd`, `fromTheMicrophone`, `samples`).

#### Shell settings, recent notebooks, demo vault, app lock, updates and web clipper (`brulion-app-settings`, removed) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-settings`, `#![forbid(unsafe_code)]`, no Qt, no async runtime.
Removed after `scripts/ux-bench` and `tests/scripts/tst_design_tokens.py` were decoupled from it;
the English UX benchmark sample texts now live in `scripts/ux-bench/lib/sample-notebook-en.json`.

* **What moved** (from `src/app/shell`, 6 modules + helpers):
  * `appsettings.{h,cpp}` (`appsettings`, `store`, `uiscale`, `nextcloud`, `agents`): all device
    settings, exact keys, defaults, validation and migrations (`editor/maxWidth` 760→680 / 640→600,
    4-slot to 5-slot `bottomNavTabs` and `navPillTabs`, Atrament paused guard), layout language
    (`layout_text` / `apply_layout_text` over `brulion-uilayout`), ACP agent configs and presets,
    MCP server settings, per-notebook Nextcloud sync (including 0.3.0 shared migration, 0.3.1–0.3.5
    legacy path-hash migration, symlink/relative-path canonicalization, proposed folders, conflict
    detection, encrypted notebook keys, and `disable_nextcloud_everywhere`), Android device folder
    links, owner-only secret files with `brulion-log::redact::ScopedSecret` redaction, recent
    notebooks/searches/commands, shortcut overrides, and generic typed `value()` / `set_value()`.
  * `recentnotebooks.{h,cpp}` (`recentnotebooks`): `RecentNotebooks` list model with `~` path
    display (`display_path`), localized relative last-opened labels (`last_opened_text`),
    temporary-folder detection (`is_under`, `default_temporary_roots`), incremental row removals,
    host-driven off-thread folder probing (`RecentProbeRequest` / `answer` / `timed_out`), and
    automatic pruning of vanished temporary folders.
  * `demovault.{h,cpp}` (`demovault`, `demovault_content`): byte-for-byte Polish, English and
    German sample notebook content (`demo_vault_files`, `seed_demo_vault`, `demo_vault_config`),
    documentation guide loader (`docs_vault_files_from_dir`), and non-destructive documentation
    updates (`update_docs_vault` with the 19 0.3.0–0.3.5 Polish legacy hashes).
  * `applockcontroller.{h,cpp}` (`applock`): `AppLockController` over `brulion-applock` — PIN and
    device auth setup/change/turn-off, synchronous and deferred (`PinCheckJob`) verification,
    persistent wrong-PIN backoff, background and idle lockouts, input activity resets, secure
    window flags, and notification/widget hiding.
  * `appupdates.{h,cpp}` (`appupdates`): `AppUpdates` over `brulion-appupdate` — daily GitHub
    release checks, offline caching, per-version dismissal, clock rollback recovery, store-build
    opt-out (`check_built_in`), and `--update-available` manual override.
  * `webclippersetup.{h,cpp}` (`webclippersetup`): `WebClipperSetup` over `brulion-clipper` —
    desktop native messaging host inspection, user-only connection and disconnection (leaving
    system manifests untouched), broken-manifest reporting, and `resolve_host_program`.
* **Persistence and host traits (R7).** Key-value persistence lives behind `SettingsStore`
  (`MemorySettings` and `SharedSettings` in-memory implementations for tests, ready for
  `brulion-qsettings`, Tauri v2 store, or browser storage). Secrets, filesystem/environment queries,
  and device lock/clocks live behind `SecretsStore` (`MemorySecrets`, `StdSecrets`), `SettingsEnv`
  (`MemoryEnv`, `SharedEnv`), and `AppLockHost` (`MemoryLockHost`). Signals and timers become
  plain event enums drained with `take_events()`. Interface texts use `tr!` in the exact C++
  contexts (`brulion::shell::AppSettings`, `AppLockController`, `WebClipperSetup`).
* **Tests.** Full UI-free ports of `tst_settings.cpp` (46 tests), `tst_recentnotebooks.cpp`
  (12 tests), `tst_demovault.cpp` (18 tests including live calc/table/query/diagram/chart/template
  verification and 0.3.0–0.3.5 legacy hashes from `olddocs.h`), `tst_appupdates.cpp` (10 tests),
  `tst_webclippersetup.cpp` (3 tests), plus 6 unit tests for `AppLockController` and 13 `proptest`
  property tests (`tests/props.rs`) — 108 tests total.

#### Code mode's projects, worktrees, clones, threads and remote projects (`brulion-app-projects`) — the fifth area

All UI-free project, worktree, clone, script, `t3.json` configuration, editor, thread
settling/snoozing and remote-project logic of `src/app/shell/` (`codeprojects.{h,cpp}`,
`codeworktrees.cpp`, `codeclones.cpp`, `codeconfig.cpp`, `codeeditors.cpp`,
`codescriptsmodel.{h,cpp}`, `codethreads.{h,cpp}`, `remoteprojects.{h,cpp}`) in one crate
(`rust/crates/brulion-app-projects`), `#![forbid(unsafe_code)]`, with no Qt and no async runtime
(R7):

* **Host traits (`host.rs`).** Filesystem (`ProjectsFs` — with an internal adapter to
  `brulion_app_code::host::CodeFs`), detached editor and folder launching (`Launcher`), optional AI
  branch naming (`BranchNamer`), deleted-thread trash restoration (`Restorer`), and vault/chat
  thread access (`ThreadsHost`) come through narrow traits; git and `gh` run through
  `brulion_app_code::runtime::Runner` and `GitClient` over `brulion_host::Spawner` and `Clock`, and
  remote hosts use `brulion_host::Http` via `brulion_acp`'s `codehost`.
* **Events and timers.** Qt signals (`changed`, `worktreeCreated`, `worktreesListed`,
  `branchesListed`, `branchSwitched`, `pullRequestCheckedOut`, `worktreeChecked`,
  `submodulesFailed`, `worktreeRemoved`, `worktreeRestored`, `clonesChanged`, `cloned`,
  `repositoriesListed`, `threadDropped`, `editorsChanged`, `CodeScriptsModel` row events,
  `RemoteProjects` git/changes/diff events, `CodeThreads` settle/snooze/tidy events) become typed
  `take_events()` queues. File-watcher notifications (`notify_config_path`), debounced config
  reloads (`fire_config_timer`, `poll_configs`), clone progress updates (`report_clone_stderr`,
  `fire_clone_timer`), AI branch-namer timeouts (`fire_namer_timeouts`), and hourly thread tidying
  (`fire_hourly_timer`) are driven explicitly by the host.
* **Differences from C++.** `CodeProjects`, `RemoteProjects`, and `CodeThreads` are single-threaded
  `Rc<RefCell<...>>` handles (matching Qt's main-thread ownership); `CodeProjects::set_remote`
  wires a `Weak`-backed event forwarder and `taken_here` predicate with no reference cycles.
  `git clone --progress` stderr progress is fed via `report_clone_stderr`/`report_clone_progress`
  (since `brulion_host::Spawner` delivers output on process exit). User-facing strings go through
  `tr!` in the exact C++ contexts (`brulion::shell::CodeProjects`, `brulion::shell::CodeThreads`,
  `brulion::shell::RemoteProjects`, `GitMessages`).
* **Tests.** 22/22 test groups from `tst_codeprojects.cpp` (`parseConfig` 11 rows,
  `parseConfigFields`, `parseConfigSettleAndPreview`, `previewUrlOf` 8 rows, `iconPath` 8 rows,
  `dropOnThread`, `scratchProject`, `configInProject`, `configPolled`, `mergeIds`, `scriptsModel`,
  `projectsList`, `editorArguments` 12 rows, `editorsFound`, `pullRequestNumber` 11 rows,
  `branchRows`, `worktreeName` 10 rows + semantic mode, `worktreeNamedByTheAi`,
  `worktreesAndBranches`, `worktreeSubmodules`, `worktreeSparse`, `pullRequestWithGh`, `cloneRows`,
  `cloneFolders`, `cloneRepository`, `cloneStoppedAndRetriedOverHttps`), 1/1 from
  `tst_remoteprojects.cpp` (`sameIdOnTwoComputers`), plus new tests for `RemoteProjects` git
  actions/changes/diff/errors/storage/forwarding, `CodeThreads` settling/snoozing/promotion/tidying,
  Windows command/batch quoting, and 11 `proptest` property tests over `FakeProjectsFs`,
  `FakeLauncher`, `FakeThreadsHost`, `FakeSpawner`, `FakeHttp`, and `FixedClock`.

#### AI chat & agent shell controllers (`brulion-app-chats`) — the fifth area

Ported (2026-12-07) targeting Tauri v2, WASM, and CLI hosts: `rust/crates/brulion-app-chats`,
`#![forbid(unsafe_code)]`, no Qt, no direct disk/network/process I/O, and no ambient system clock
(R7).

* **What moved** (from `src/app/shell/`):
  * `tools` (`chattools.{h,cpp}`): `ToolStep`, `tool_summary`, `tool_calls_summary`, `tools_answer`,
    `ended_tools`, `done_count` (exact `"ChatTools"` catalog strings with English `(s)` and
    Polish 3-form plural handling);
  * `lineage` (`chatlineage.{h,cpp}`): `ChatLineage` (`MAX_DEPTH`, `MAX_RUNNING_CHILDREN`, lazy
    cache of `parent:` and `side:` frontmatter links, cycle-safe depth/descendant queries,
    `ChildRow` / `SideChatRow` builders);
  * `secrets` (`chatsecrets.{h,cpp}`): `ChatSecrets<F: SecretFs>` over `brulion-secretdrop`
    (0600 file or inline redaction-tracked delivery, URL validation, timeouts, rename/turn-end
    cleanup, `"brulion::shell::ChatSecrets"` texts);
  * `schedules` (`chatschedules.{h,cpp}`): `ChatSchedules` over `brulion-schedule` and
    `brulion-webhook` (validation, previews, due-run dispatch, constant-time webhook lookup with
    1/min rate limit, log redaction via `ScopedSecret`, `"brulion::shell::ChatSchedules"` texts);
  * `titles` (`chattitles.cpp`): `TitleRegenerator` over `brulion-codeai` (`title_context`,
    `thread_title`, `read_title`, rename conflict handling);
  * `agents` (`workspaceagents.{h,cpp}`): `WorkspaceAgents` over `brulion-acp` (`Client`,
    `RemoteStream`, `pair_remote`, `fetch_remote_info`, `fetch_remote_turn`,
    `answer_remote_question`, `cancel_remote_turn`, `_brulion/app` tunnel, `fs/*` & `terminal/*`
    handlers, approvals `"ask"`/`"edits"`/`"all"`, per-turn snapshots & undo, session options &
    model picker, and all pure helpers);
  * `chats` (`workspacechats.{h,cpp}`): `WorkspaceChats` (`ChatTurn`, built-in AI / ACP agent /
    extension backends, queue/steer/held-queue, rewind & undo-rewind, fork, `/btw` side chats,
    wake-parent with hourly rate limit & archived hold, auto-archive, unread tracking, drafts &
    pictures, `@`/`[[` mentions, Code threads & git checkpoints, bounded work logs, and
    `RemoteChats` live snapshots);
  * `control` (`chatcontrol.{h,cpp}`): `ChatControl` dispatching all 18 remote-control / MCP
    methods (`chats`, `chatRead`, `chatStart`, `chatSend`, `chatWait`, `chatStop`, `chatPartners`,
    `chatSchedules`, `chatScheduleAdd`, `chatScheduleSet`, `chatScheduleRemove`,
    `chatScheduleRun`, `chatRequestSecret`, `chatNotify`, `chatLive`, `chatAnswer`, `chatOption`,
    `chatResume`) with `Caller` scoping, async `chatWait`/`chatLive`/`chatRequestSecret`, and
    `chatNotify` rate limiting;
  * `host` & `testing`: narrow host traits (`NotebookHost`, `AiCompletionHost`, `ExtensionHost`,
    `CodeProjectHost`, `AgentHost`, `NotificationHost`, `ChatHost`) and deterministic in-memory
    doubles (`FakeChatHost`, `FakeAcpAgent` modeled on `fakeacpagent.cpp`, `FakeSecretFs`).
* **Tests.** `tests/chattools.rs` (all 19 summary rows + 6 answer cases in English and Polish,
  plus `ended_tools`/`done_count`), `tests/agents.rs` (18 end-to-end and unit tests covering
  local & remote agents, permissions/plans/sign-in, `fs/*` & undo, options/model picker/check,
  stop/crash/queue/steer/rewind/fork, `/btw` side chats, delegation depth & wake rate limit,
  Code threads/checkpoints/title regeneration, schedules & webhooks, secrets & redaction,
  all 18 `ChatControl` methods, auto-archive, and pure helpers), and `tests/props.rs` (11
  `proptest` property tests).

#### Workspace operations logic (`brulion-app-workspace-ops`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth:
`rust/crates/brulion-app-workspace-ops`, `#![forbid(unsafe_code)]`, no Qt, no async runtime, no
threads of its own (R7). Built over the existing pure-Rust core crates (`brulion-backup`,
`brulion-encryption`, `brulion-reminders`, `brulion-automation`, `brulion-notebook`,
`brulion-writing`, `brulion-comments`, `brulion-aireport`, `brulion-ai`, `brulion-vault`,
`brulion-index`, `brulion-markdown`, `brulion-dates`, `brulion-qt`, `brulion-qtjson`,
`brulion-qurl`, `brulion-tr`).

* **What moved** (from `src/app/shell`, 11 controllers/sessions):
  * `workspacebackups.h/.cpp` → `workspacebackups` (`WorkspaceBackups`: device-local `backup/*`
    settings, daily/weekly schedule, pruning only own copies, folder choices, unplugged drives,
    restore planning + sync hold + safety backup + sliced `RestoreApplier`, interrupted-restore
    recovery, browser deferred-storage protocol via `storage_flushed`/`storage_refused`);
  * `workspaceencryption.h/.cpp` + `encryptedpagehost.h/.cpp` → `workspaceencryption` and
    `encryptedpagehost` (`WorkspaceEncryption`, `EncryptedPageHost`: Meld v1/v2/v3 `.mdenc`
    unlocking, inactivity timeout and keyring remembering, transparent CAS read/write with
    foreign-change lockout, encrypt/rekey/decrypt with History cleanup and link relocation,
    encrypted fragments);
  * `workspacereminders.h/.cpp` → `workspacereminders` (`WorkspaceReminders`: scheduler lifecycle,
    missed/upcoming rows, snooze and complete with CAS writes, hide-note-text privacy mode,
    countdown formatting, calendar VALARM routing);
  * `appautomation.cpp` → `automation` (`AutomationController`, `VaultWriter`, `callback_allowed`,
    `automation_error_text`: `brulion://` and `web+brulion://` dispatch, waiting queue,
    confirmation flow, per-notebook keys, policy enforcement, vault switching, prompt links);
  * `replacesession.h/.cpp` → `replacesession` (`ReplaceSession`: debounced `ReplaceScan`, flat
    preview rows, file/hit ticks with `keep_ticks`, sliced CAS apply, token-gated undo);
  * `writingsession.h/.cpp` → `writingsession` (`WritingSession`: inline/block/source AI rewrite,
    summarize, and continue, preset selection, streaming partials with 100 ms coalescing timer,
    word-level diff HTML);
  * `workspacecomments.h/.cpp` → `workspacecomments` (`WorkspaceComments`: margin comment threads,
    author settings, resolving, author-restricted removal, rename tracking);
  * `notebookdictionary.h/.cpp` → `notebookdictionary` (`NotebookDictionary`: per-notebook
    `.brulion/dictionary.txt` synced word set falling back to device settings);
  * `cleanupselection.h/.cpp` → `cleanupselection` (`CleanupSelection`: kind filtering, tick state,
    work counts, route tick filtering);
  * `aireportdraft.h/.cpp` → `aireportdraft` (`AiReportDraft`: abuse report reasons, body assembly,
    length truncation, email/GitHub URL building).
* **Host traits, jobs, and events.** Each module takes narrow host/settings/platform traits
  (`BackupPlatform`, `EncryptionHost`/`EncryptionSettings`/`PageFileHost`, `RemindersEnv`,
  `AutomationHost`, `WritingHost`, `CommentsSettings`, `DictionarySettings`), queues off-thread
  work as `Send` job enums (`BackupWorkJob`, `EncryptionJob`, or `WorkerPool` for `ReplaceScan`)
  with synchronous helpers (`drive_all_sync`, `run_pending_sync`) for single-threaded hosts and
  tests, and returns Qt signals as typed events via `take_events()`.
* **Differences** (each pinned by tests): byte offsets everywhere (R5), including `WritingSession`
  selection/edit ranges; `tr!` in the exact C++ contexts (`brulion::shell::WorkspaceBackups`,
  `WorkspaceEncryption`, `WorkspaceReminders`, `AppController`, `WritingSession`, `AiReportDraft`)
  with `%n` plural replacement matching the catalogs; `EncryptedPageHost` takes a single
  `&mut dyn PageFileHost` to avoid aliasing borrows; `format_data_size` matches
  `QLocale::c().formattedDataSize(..., DataSizeTraditionalFormat)`.
* **Tests.** 72 tests across 7 test files: 30 in `tests/backups.rs` (29/29 UI-free tests of
  `tst_workspace_backups` plus sync-hold/paused coordination), 6/6 of `tst_workspace_encryption`
  using `meldfixtures.h` with UTF-8/UTF-16 plaintext-nowhere-on-disk checks (`tests/encryption.rs`),
  12 in `tests/automation.rs` (11/11 of `tst_automation` + callback and error helpers), 5/5
  `WritingSession` tests of `tst_writingsession` (`tests/writing.rs`, leaving
  `AiAsk`/`CodeProjects`/`WorkspaceChats` out of scope), 3/3 of `tst_workspace_comments` + 5/5 of
  `tst_notebook_dictionary` (`tests/comments_and_dictionary.rs`), 4 unit tests covering
  `WorkspaceReminders`, `ReplaceSession`, `CleanupSelection`, and `AiReportDraft`
  (`tests/reminders_replace_cleanup_report.rs`), plus 7 `proptest` property tests (`tests/props.rs`).

#### AI & linked-devices shell controllers (`brulion-app-ai-devices`) — the fifth area

Ported for the Tauri v2 + WASM + CLI architecture (2026-12-07): `rust/crates/brulion-app-ai-devices`,
`#![forbid(unsafe_code)]`, `[lints] workspace = true`, no Qt, no drawing, no hidden event loop.
Every HTTP request, subprocess, clock, file download, and host supervision call goes through
`brulion-host` and narrow traits (`AgentsSource`, `AiAskHost`, `AgentShareHost`, `FileTransport`,
`LocalRunner`, `SemanticRunner`), reusing `brulion-agentlimits`, `brulion-agentusage`, `brulion-ai`,
`brulion-aireport`, `brulion-semantic`, `brulion-acp`, `brulion-tailscale`, `brulion-chat`,
`brulion-index`, `brulion-qt`, `brulion-qtjson`, `brulion-qurl`, `brulion-tr`, and `brulion-util`.

* **What moved.** All 12 UI-free AI & linked-devices controllers from `src/app/shell/`:
  * `agentlimits` (`agentlimits.{h,cpp}`): `AgentLimits`, `LimitsState`, `WindowRow`, `account_of`,
    `describe`, `reset_text` over `brulion_agentlimits::LimitsReader`.
  * `agentusage` (`agentusage.{h,cpp}`): `AgentUsage`, `UsageState`, `UsageDetails`, `UsageBar`,
    `UsageModelRow`, `source_of`, `describe`, `describe_details`, `tokens_text`, `tokens_words`,
    `cost_text` over `brulion_agentusage::UsageReader` (host runs `ReadJob` off-thread).
  * `agentshare` (`agentshare.{h,cpp}`): `AgentShare`, `AgentShareHost`, `Launch`, `AppGrant`,
    `OwnHost`, `TailnetComputer`, `HostOfferRow`, `PairedDevice`, `serve_arguments`, `lan_address`,
    `offers_from`, `tailnet_computers`, pairing/revoke/grant/clients CLI commands via `Spawner`.
  * `localai` (`localai.{h,cpp}`): `LocalAi` implementing `brulion_ai::LocalBackend`,
    `LocalAiOptions`, `Notice`, `ModelChoice`, `OwnModelRow`, `image_tokens_for`, `safe_name`,
    catalog downloads via `LocalModelFiles`, picture fallback to a vision model, own GGUF models
    and vision projectors (`own-models.json`), idle unload, and Android foreground notice text.
  * `semanticsearch` (`semanticsearch.{h,cpp}`): `SemanticSearch`, `SemanticOptions`,
    `SemanticJob`, `SemanticJobOutcome`, `PendingWrite`, state machine (`unavailable` / `off` /
    `noModel` / `idle` / `loading` / `indexing` / `ready` / `failed`), `VaultIndex` reconciliation
    and incremental batching, calibration, and 32-entry query-vector LRU cache.
  * `aiask` (`aiask.{h,cpp}`): `AiAsk`, `AiAskHost`, `cleaned` fence stripping, stale-reply guard.
  * `aireportdraft` (`aireportdraft.{h,cpp}`): `AiReportDraft`, `BuildInfo`, `reason_label` over
    `brulion-aireport`.
  * `deviceaccess` (`deviceaccess.{h,cpp}`): `DeviceAccess`, `PairedClient`, `paired_access`,
    `allowed_access`, `with_scope`, `allow_for`, `allow_json`, `allow_from_json`.
  * `devicethreads` (`devicethreads.{h,cpp}`): `DeviceSnapshot`, `DeviceRow`, `device_rows`,
    `DeviceThreads`, `DeviceThreadsRow`, `ActiveThreads`.
  * `computerchats` (`computerchats.{h,cpp}`): `ComputerChats`, `Computer`, `Chat`, multi-host
    `GET chats` long-poll + quick-poll on `watch`, page fetch, steering (`send`/`send_to`/`stop`/
    `answer`/`set_option`/`resume`/`start`), exponential backoff & stale drop, `error_text`,
    `scope_text`.
  * `devicepublisher` (`devicepublisher.{h,cpp}`): `DevicePublisher`, `PublisherHost`, `Answer`,
    `method_for`, `POST devices/publish`, `GET devices/inbox`, `POST devices/done`, watched
    conversation details, per-host `allow_for`, and 404 old-host backoff.
  * `devicedirectory` (`devicedirectory.{h,cpp}`): `DeviceDirectory`, `DirectoryHost`, `Offer`,
    `Heard`, `snapshots`, `address_of`, tailnet 401 probing, `GET devices` polling, persistent
    known-devices storage, `another_in_use`, `show_sample`.
* **Events, timers, and background jobs.** Qt signals are drained as typed event enums
  (`take_events()`); `QTimer`s are monotonic deadlines driven by `next_timer_ms()` / `run_timers()`;
  blocking work (`ReadJob`, `SemanticJob`, `LocalAi::step_work` / `drain_work`) is explicit so
  desktop/CLI hosts can offload it to worker threads and tests can drive every step deterministically.
  Every user-facing text uses `tr!` in the exact C++ `brulion::shell::*` context.
* **Tests.** 12 integration test files in `rust/crates/brulion-app-ai-devices/tests/` porting the
  test suites from `tests/app/shell/tst_{agentlimits,agentusage,agentshare,localai,deviceaccess,devicedirectory,devicepublisher,devicethreads}.cpp`
  plus UI-free coverage of `AiAsk`, `AiReportDraft`, `ComputerChats`, and `SemanticSearch`, and 12
  `proptest` property tests in `tests/props.rs`.

#### Workspace sync, encryption and GitHub sync (`brulion-app-sync`) — the fifth area

Ported before the bridge (2026-12-07), the C++ still the source of truth: `rust/crates/brulion-app-sync`,
`#![forbid(unsafe_code)]`, no Qt, no async runtime, no OS I/O of its own (R7).

* **What moved.**
  * from `src/app/shell/workspacesync.{h,cpp}` (`workspace_sync`, `config`, `types`): `WorkspaceSync`
    (Nextcloud WebDAV, device-folder sync with precedence over Nextcloud, Syncthing REST status &
    `.stfolder` detection, conflict listing / details / merge / discard, mass-deletion confirmation,
    empty-local download recovery, server version history, `test_connection` with encrypted-folder
    detection, shared-folder guard, hold/release, cancel & PDF reader suspension), plus the pure
    helpers (`NextcloudSettings`, `DeviceFolderSettings`, `SyncthingSettings`, `default_folder`,
    `same_nextcloud_account`, `nextcloud_remote`, `nextcloud_remote_folder`, `dav_url_for`,
    `is_loopback_url`, `parse_syncthing_config`, `discover_syncthing_config`);
  * from `src/app/shell/workspacesyncruns.cpp` (`runs`): run history persistence & quiet-run folding,
    throttled `LiveSyncView`, `RunDetailsView`, `run_details_text`, `history_lines`, and translated
    count / move / trigger / file-error / duration / byte formatters;
  * from `src/app/shell/workspacesyncencryption.cpp` (`encryption`): `set_up_encryption`,
    `change_encryption_password`, off-thread PBKDF2/HKDF key creation, unlock & re-seal with
    `If-Match`, `README.txt` and moved-notebook notice in the old plain folder;
  * from `src/app/shell/devicefolderfirstsync.{h,cpp}` (`first_sync`): `DeviceFolderFirstSync`
    initial pull from a picked device folder before opening the notebook;
  * from `src/app/shell/workspacegithub.{h,cpp}` (`github`, `host`): `WorkspaceGitHub` (GitHub,
    Forgejo/Codeberg and GitLab link/pull/commit/propose/auto-commit, host API auto-detection,
    per-server token storage, `open_repository`, `suggested_folder`, `parse_address`, `account_for`,
    and `write_secret_file` / `read_secret_file`).
* **Host traits and events.** Event loop, timers and clocks via `SyncRuntime`; off-thread PBKDF2
  via `BackgroundRunner` (with `PostedBackgroundRunner` for single-threaded / WASM / test hosts);
  platform queries & PDF suspension via `SyncPlatform`; `AppSettings` via `SettingsStore` (with
  `MemorySettingsStore`); secret files via `SecretStore` (with `FsSecretStore`); device folders via
  `FolderOpener`; WebDAV/Syncthing HTTP via `brulion_sync::HttpTransport` and GitHub/Forgejo/GitLab
  HTTP via `brulion_host::Http`. Qt signals become `SyncEvent`, `FirstSyncEvent`, and `GitHubEvent`
  drained via `take_events()`. Interface texts use `brulion_tr::tr!` in the exact C++ contexts
  (`"brulion::shell::WorkspaceSync"`, `"brulion::shell::WorkspaceGitHub"`).
* **Tests.** 48 integration & property tests across 5 test binaries over in-memory `MemFs`,
  deterministic `TestRuntime`, and in-memory WebDAV / Syncthing / GitHub / Forgejo / GitLab doubles:
  `workspace_sync` (20 tests covering `tst_workspace_sync.cpp`), `workspace_sync_encryption`
  (7 tests covering all 7 tests & rows of `tst_workspace_sync_encryption.cpp`), `workspace_github`
  (9 tests covering `tst_workspace_github.cpp`), `nextcloud` (5 UI-free tests covering
  `tst_nextcloud.cpp`), and `proptests` (7 `proptest` properties).

#### App-level services & desktop-integration shell controllers (`brulion-app-services`)

Ported as pure UI-free Rust (2026-12-07; no Qt/C++ facade added), ready for Tauri v2, WASM and
CLI: `rust/crates/brulion-app-services`, `#![forbid(unsafe_code)]`, `[lints] workspace = true`.

* **What moved** (from `src/app/shell`):
  * `notificationcenter.{h,cpp}` (`notificationcenter.rs`): `NotificationCenter` with `LocalStore`
    persistence (`notify/log`), 200-entry / 30-day pruning, hourly per-source rate limit
    (`MAX_PER_HOUR = 10`), UTF-16 surrogate-safe `clean()`, day sections, and `NotificationEvent`s;
  * `traypopup.{h,cpp}` (`traypopup.rs`): pure `tray_edge`, `tray_popup_position`,
    `tray_popup_position_on_screen`, and `tray_popup_should_reopen` (short guard, held-click guard,
    click slop);
  * `navigation.{h,cpp}` and `tabs.{h,cpp}` (`navigation.rs`, `tabs.rs`): `normalize_route`
    (all 28 `ROUTE_VIEWS`, canvas redirect, ISO journal date validation), `RouteHistory`, and
    `TabSet` (tab bar, split pane, detached windows, compact JSON save/restore);
  * `serverprocess.{h,cpp}` (`serverprocess.rs`): `ServerProcess` over a streaming `ProcessHost`
    trait (`FakeProcessHost` for tests), single-line and multi-line refusal parsing, exit-code 2/7
    permanent failures, exponential retry schedule reset after stable runs, and
    `close_stdin` → `terminate` → `kill` stop escalation with deferred restarts;
  * `mcpserversupervisor.{h,cpp}` (`mcpserver.rs`): `McpServerSupervisor`, `mcp_arguments`,
    `restart_delay_ms`, 50-line bounded stderr log, refusal detection, and 5-failure give-up;
  * `hookserver.{h,cpp}` (`hookserver.rs`): `HookServer` wrapping `ServerProcess`, scoped grant
    allocation/revocation passed via `BRULION_APP_HOOK_TOKEN`, and serial-checked Tailscale status
    resolution;
  * `themepages.{h,cpp}` (`themepages.rs`): `ThemePages` over `ThemePagesHost`, theme-page scan,
    per-notebook vs device-only selection, rename following, translated issue messages, swatch
    previews, and theme page export;
  * `appshare.cpp` (`appshare.rs`): `ShareManager` over `ShareFs` / `ShareWorkspace`, bounded
    file validation and reading, UTF-16 surrogate-safe previews, `--open` merging and existing
    notebook-page detection, journal/page saving, and inbox-scoped copy cleanup;
  * `remotecontrol.{h,cpp}` (`remotecontrol.rs`): transport-agnostic `RemoteControl` over
    `ControlTransport` + `RemoteControlHost` (independent of `brulion-ipc` until wired), protocol
    v1 wire parsing/encoding, `Full`/`Chat`/`Hook`/`Share` grant scopes, stable `HandleTable`,
    password/secret field redaction, topmost-first selectors, 5-step `open` resolution, serialized
    input queue, polled `waitFor`, 500-event ring buffer with long-polling, live-change attribution,
    in-process `dispatch` (inline base64 PNG screenshots, `quit` blocked), and `chatHook`
    truncation via `brulion-webhook`;
  * `appcontroller.{h,cpp}` (`appcontroller.rs`): `AppController` over `AppHost`, vault lifecycle
    (user, recent, demo, docs), launch option parsing (`parse_launch_options`), tabs/navigation,
    side panel, toasts, close-to-tray handling, sync seam, and single-instance message handling
    (stripping untrusted `"dir"` on `"share"`).
  * *(Note: `webclippersetup.{h,cpp}` was ported in the since-removed `brulion-app-settings` crate.)*
* **Tests.** 7 integration test suites under `rust/crates/brulion-app-services/tests/`
  (`notificationcenter.rs`, `traypopup.rs`, `serverprocess.rs`, `mcpserver.rs`, `share.rs`,
  `remotecontrol.rs`, `services.rs`): 33 unit tests + 11 `proptest` property tests (44 tests total) covering
  cleaning/bounds, tray geometry & reopen monotonicity, process supervision, MCP backoff, share
  validation & inbox safety, remote-control protocol/handles/redaction/grants/hooks, HookServer,
  ThemePages, AppController, navigation, and TabSet invariants.

#### The workspace & shell logic (`brulion-app-workspace`)

100% pure Rust (no C++/Qt facade — the target interface is Tauri v2 + WebAssembly and the CLI):
ports the UI-free coordinator and vault-view controllers of `src/app/shell/` into one crate with
`#![forbid(unsafe_code)]`, `[lints] workspace = true`, and narrow host/subsystem traits so it runs
over in-memory files, clocks, HTTP transports, and process spawners:

* **What moved.** `Workspace` and `SharedWorkspace` (implementing `brulion_app_editor::host::EditorHost`)
  from `workspace.{h,cpp}`; folder validation, creation, renames, moves, and incremental
  `RelocationPlanner` impact slices from `workspacefolders.cpp`; version history, trash, and
  unreferenced-file cleanup from `workspacehistory.cpp`; cached calendar ranges, day plans, search,
  backlinks, tags, queries, Dataview, Views, and task status/clock helpers from `workspacequery.cpp`;
  remote web-picture consent/cache/fetcher state machine and AI picture preparation from
  `workspacepictures.cpp`; the external-file magic-byte allow-list (`src/platform/externalfiles.cpp`),
  OCR text-layer conversion (`src/app/pdf/pdftextlayer.cpp`), PDF thumbnails, annotations, and
  drawings on/beside PDFs from `workspacepdf.cpp`; clipboard HTML export and paste conversion from
  `workspaceclipboard.cpp`; camera photo and scan-page capture orchestration from
  `workspacecamera.{h,cpp}`; five-step Git sync over `brulion_app_code::gitclient::GitClient` from
  `workspacegit.{h,cpp}`; app-level integration settings, Syncthing key migration, and Android
  background-check targets from `workspaceintegration.{h,cpp}`; `brulion.app` UI contributions,
  view replacements, route hooks, live code loading, and live console evaluation from
  `workspaceapp.cpp`; `CleanupSelection` from `cleanupselection.{h,cpp}`; and `ReplaceSession` from
  `replacesession.{h,cpp}`.
* **Skipped on purpose.** `folderchoices.{h,cpp}` and `foldertreemodel.{h,cpp}` are owned by sibling
  crate `brulion-app-navigation` and are not duplicated here.
* **Host traits & events.** Platform services cross `WorkspacePlatform`; sibling sub-controllers
  (sync, reminders, extensions, backups, calendars, chats, GitHub, comments, attachments, semantic
  search, notifications, Code threads, encryption) cross narrow hook traits bundled in
  `WorkspaceSubsystems` (defaulting to `NullHook`). Qt signals and timers become `WorkspaceEvent`,
  `CameraEvent`, `GitEvent`, `AppExtensionsEvent`, `CleanupEvent`, and `ReplaceEvent` queues drained
  with `take_events()`. User-facing strings go through `tr!` in the existing C++ contexts.
* **Tests.** 45 integration tests across `tests/{workspace,editor,camera,git,pdf,pictures,wiring}.rs`
  (covering the UI-free cases of `tst_workspace`, `tst_workspace_editor`, `tst_workspace_camera`,
  `tst_workspace_git`, `tst_workspace_pdf`, `tst_workspace_pictures`, and `tst_workspace_wiring`
  over `MemFs`, `FakeClock`, `FakeSpawner`, and fake platform/camera/HTTP hooks) plus 7 `proptest`
  property suites in `tests/props.rs` (`utf8_complete_prefix`, `external_file_type`,
  `CleanupSelection`, `ReplaceSession` apply/undo roundtrip, folder create/move, history/trash
  roundtrip, and bounded calendar cache).

### Phase 8 — `atrament-rs`, the framework *(superseded 2026-12-07)*

> **Superseded (2026-12-07):** the user chose **Tauri v2** as Brulion's target UI layer instead of
> `atrament-rs` (`docs/DECISIONS.md`). Phase 8 receives no further work toward shipping Brulion's
> interface; the `rust/crates/atrament-*` crates remain in their separate Cargo workspace
> (`rust/atrament`, P16) and the measurements below stay as a historical record (and a reference if
> any standalone piece such as text or layout is ever reused).

Atrament's Qt-free parts became crates (`atrament-base`, `-layout`, `-text`, `-scene`, `-raster`,
`-gpu`, `-ui`); the GPU path moved onto `wgpu`, the platforms onto `winit` and Atrament's own code
where `winit` fell short, accessibility onto AccessKit, text onto harfrust (each choice recorded
below with its measurements). Atrament's tests and goldens were the oracle: the gallery's
pixels within the existing tolerance (2 levels per channel), `bench_atrament_*` no slower.

**Original gate (no longer required for Brulion):** the gallery from Rust on Wayland, X11, Windows,
Android and the web, with input methods (Polish diacritics, Gboard's composition), touch and a
screen reader on each.

#### Phase 8's choices, measured

Each crate is a port checked against the C++ as the oracle: a small C++ program in the crate's
`oracle/` (built by its `run.sh` from `src/atrament`'s own sources, outside CMake) writes the C++
engine's results and times, and the Rust tests and examples read them. Times are the best of five
rounds on one P-core (`taskset`) at `-O2` / `--release`; where the machine was loaded, user-space
instructions and cycles counted by `perf stat` stand in for time.

**The frame arena** (`atrament-base`'s `FrameArena`) is [`bumpalo`](https://docs.rs/bumpalo):
a pointer bump per allocation, reset at the frame's end into one chunk of the frame's high-water
size, as `base/arena.h` does. What the C++ arena keeps in a destructor list Rust drops through
ownership (`ArenaBox`, `ArenaVec`).

**The CPU renderer** (`atrament-raster`) is a port operation for operation — the same `f32`
arithmetic (no fused multiply-add; `std::max`/`std::min`'s NaN rules kept in `fmax`/`fmin`), the
8-bit blending exact, the vector paths' SIMD through [`wide`](https://docs.rs/wide) (safe) — so the
tolerance is 0, not 2: the 34 scenes the GPU renderers are checked with (`gpucases.h`), whole and
within a damage rectangle, are the C++ renderer's bytes, and so is the synthetic UI frame of
`tst_atrament_raster` (1280×800, 7013 primitives, 6124 drawn): first 4.19–4.22 ms against the
C++'s 3.93–3.99 ms (+6 %), now level ("The two benchmarks" below). The four SVG goldens in
`tests/atrament/raster/goldens` are within 2 levels.

**Layout: a port of `layout/flexbox.cpp`, not Taffy.** D9 kept Taffy out for being Rust; that
reason is gone, so Taffy 0.15 was tried first behind the C++ engine's API (commit `54d48a8c3`):

| | Chromium's 54 browser scenes | 33 unit tests | a frame of 10 001 nodes | measure calls |
|---|---|---|---|---|
| C++ engine | 54 | 33 | 1.92 ms (1.35 compute) | 5 000 |
| Taffy 0.15 | 50 | 23 | 13.6 ms (11.5 compute) | 25 000 |
| port | 54 | 33 | 2.26 ms (1.62 compute) | 5 000 |

Taffy differs where Chromium and the C++ engine agree: an auto-sized root over `flex-basis: 0`
texts (Taffy sizes it by CSS 9.9.1, Chromium by the sum of max-content contributions), a
percentage basis in an auto row, text stretched to a max-width, a `display: none` root, a
fit-content row in a column, a wrapping column under a max-height, margins in the content size,
huge flex factors; and its cache lives across computes while Atrament's tree is rebuilt every
frame, so a keyed root's memo across frames (`memo.cpp`) has no place in it. The port keeps all
of it; the five memo tests pass. Its 18 % over the C++ was in building the nodes (the fingerprint)
and in building each container's flex algorithm twice; both are gone ("The two benchmarks" below).

**Text: HarfRust and skrifa under Atrament's own paragraph layout, not parley.** The oracle lays
out 1000 paragraphs of Polish text with numbers, URLs and emoji (Inter, Brulion Emoji and Math as
fallbacks, 15 px) at 320 px and rewraps them at 180; per round of 1000 (user-space, `perf stat`):

| | instructions | cycles |
|---|---|---|
| C++ `layoutParagraph` (itemize, shape, break) | 447 M | 120 M |
| C++ `rewrapParagraph` | 79 M | 23 M |
| HarfBuzz alone on the same runs | 304 M | 86 M |
| [parley](https://github.com/linebender/parley) 0.14 layout | 551 M | 161 M (+34 %) |
| parley re-break | 36 M | 9 M |
| [HarfRust](https://github.com/harfbuzz/harfrust) 0.16 alone on the same runs | 238 M | 74 M (−14 %) |

parley breaks all 400 layouts (200 paragraphs at both widths) into the C++ engine's lines, and
HarfRust gives HarfBuzz's 176 002 glyphs with the same advances. parley is the slower layout by a
third, and as a whole it takes the paragraph model too: its styles, its font context
(fontique) and its cursor; Atrament's tests pin what it does not have in the same shape — the caret
x of every offset with ligatures shared out by grapheme, invisible controls, tabs as four spaces,
inline boxes, baseline shifts, `maxLines` with an ellipsis, min- and max-content widths. So
`atrament-text` ports `text/` onto HarfRust (shaping, a plan cached per face and script —
HarfRust's default builds one per call, twice the time), skrifa's font model (fonts, metrics,
outlines for the coverage rasterizer, as `hb-draw` gave them; since read-fonts 0.47 the model
lives in read-fonts itself, the same `Font` HarfRust shapes, so the crate depends on read-fonts
and not on skrifa's thin layer above it) and the own UAX #14 / #29 subset (D8). Positions are
UTF-8 byte offsets (R5). parley's re-break, 2.5 times faster than `rewrapParagraph`, shows what
the rewrap can still gain; bidirectional text comes later through
[`unicode-bidi`](https://docs.rs/unicode-bidi), not through a different engine. (parley's
example is in commit `42d5e64f7`; it left the workspace with the decision.)

The port, measured the same way: the 200 oracle paragraphs at both widths give the C++ engine's
lines in all 400 layouts and 200 rewraps — every line's start, end and next, width, baseline,
height, glyph count and the sum of its glyphs' x (`tests/corpus.rs`) — and a round of 1000
takes 405 M instructions / 118 M cycles to lay out (C++ 447 M / 115 M, +3 % cycles) and
56 M / 18 M to rewrap (C++ 79 M / 21 M).

**The interface: GPUI's ownership in Rust, the C++'s behaviour.** `atrament-ui` is a port of
`ui/` with the C++ tests as the oracle, but its ownership follows GPUI rather than the C++'s
pointers: the `App` owns every entity in a slot map (generational ids, counted `Entity<T>`
handles, `WeakEntity`); an update leases the entity out of its slot, so `Context<T>` derefs to the
`App` and `cx.listener(|this, event, window, cx| …)` borrows nothing across a callback; notify,
emit, observe/subscribe, defer and released entities are effects flushed when the outermost update
ends; a `Subscription` is a guard. Listeners are `Rc<dyn Fn>` cloned per dispatch; element state
(`Rc<RefCell<S>>`) is keyed by the element-id path and its type and dropped when a frame does not
use it, as the C++'s. The platform holds no reference into the app: it posts task ids
(`Platform::post`, `post_delayed`, `now`, the clipboard and the primary selection) that the host
gives back to `App::run_task`; a window's platform half (`PlatformWindow`: present, frames, the
cursor, accessibility, drags, maximize) belongs to its `Window`. `InputHandler` (the input method's
side) takes UTF-8 byte offsets and a `Selection { anchor, focus }` (R5); the hosts convert at their
edge. Beyond the C++: overlays (`anchored`, menus) and tooltips are deferred draws (`defer_draw`)
over everything, so a popup is never clipped by its parent.

**Windows: winit 0.30 on wgpu 30, AccessKit 0.25 through `accesskit_winit` 0.34.**
`atrament-winit` is the desktop host: winit's event loop drives the `App` (`run_task`, input,
frames), wgpu presents the GPU renderer's frames, keys become keystrokes through winit's logical
key and text (dead keys, compose and AltGr give `ą`, `ł`, `ż` as text; the binding sees the
keystroke), `Ime` events become the input handler's calls (preedit as marked text, commit, the
cursor area from `bounds_for_range`), and the semantic tree goes to AccessKit's adapter as tree
updates diffed per frame (`accesskit_bridge.rs`: roles, names, values, text runs and the text
selection of fields; actions back as clicks, focus and selection). AccessKit is the one adapter for
AT-SPI, UIA and NSAccessibility, so the C++'s own AT-SPI bridge is not ported. The IME is tested
by streams of winit `Ime` events (`tests/ime.rs`: Polish composition, a preedit replaced, a
commit over a selection, the cursor area), and through a real compositor by `tests/sway.rs`
(`check-ime.sh`): a headless sway (wlroots has `text-input-v3`, `input-method-v2` and a seat;
weston has `text-input-v1` and, headless, no seat) and the test as the seat's input method.
The clipboard and the primary selection in this host are the system's (`src/clipboard.rs`:
smithay-clipboard on Wayland, x11-clipboard on X11; the app's memory only with no display), and
`check-services.sh` checks both ways on X11 (xclip) and on a headless sway (wl-clipboard).

**Bidirectional text: unicode-bidi levels under the same layout.** A paragraph with a
right-to-left character (R, AL, RLE, RLO, RLI) gets UAX #9 levels from
[`unicode-bidi`](https://docs.rs/unicode-bidi) 0.3; items split at level changes, right-to-left
items shaped right to left by HarfRust (without the cached left-to-right plan), the glyphs kept in
the text's order, lines broken in the text's order as before; then each line's runs are put in
visual order (`visual_runs`) and a right-to-left run's glyphs mirrored in its place. Carets, hit
tests, selection and background rectangles go through the runs, so a selection across a direction
change is several rectangles. A paragraph without such characters takes none of it (no levels, no
runs: the same layout and the same cost as before). Left approximate: a right-to-left mark's
x offset (a few hundredths of a pixel), and the advances of a truncated bidi line.

**Colour glyphs: read-fonts' colour model, Atrament's own painter.** `atrament-text/src/color.rs`
paints a `COLR` glyph through read-fonts' `PaintSink` — version 0's layers and version 1's graph:
transforms, glyph and box clips, layers composited by Porter-Duff, plus, screen and multiply, and
solid, linear, two-point radial and sweep brushes with pad, repeat and reflect — onto premultiplied
RGBA with the coverage rasterizer, palette 0 (the foreground colour as black: a tile is shared by
every text). `CBDT` and `sbix` glyphs are PNGs (read-fonts' `bitmap_strikes`, the `png` crate)
scaled to the size and placed by their outer and inner bearings. `TextSystem::glyph` puts a colour
face's glyphs into the atlas's Color pages, which the window already draws as colour sprites.
Brulion's bundled emoji font is monochrome, so this serves fonts the user adds; the tests use a
generated COLR font (`tests/data/make-color-fonts.py`) and Noto Color Emoji's CBDT through
`ATRAMENT_CBDT_FONT`.

**The two benchmarks** — the UI frame's raster and the 10 001-node layout — are level with the C++
or better. Counted with `perf stat` (user space, one P-core) as each frame's share: 40 frames less
10 frames (or builds, or computes), the lowest cycles of 7–11 interleaved runs, while the machine
also ran other builds (the raster's counts at a quiet moment, the layout's under load, so compare
within a block)
(`examples/uiframe.rs` and `oracle/dump.cpp` take `ATRAMENT_UIFRAME_FRAMES=n`; the layout bench and
`oracle/bench.cpp` take `build n` or `compute n`):

| | instructions | cycles | fastest frame (quiet moment) |
|---|---|---|---|
| raster, C++ | 59.1 M | 18.4 M | 4.05–4.15 ms |
| raster, Rust before | 62.1 M | 19.4 M (+6 %) | 4.19–4.22 ms |
| raster, Rust now | 56.7 M | 18.3 M (−0.6 %) | 4.05–4.09 ms |
| layout build, C++ | 11.2 M | 4.4 M | 0.58–0.63 ms |
| layout build, Rust before | 11.6 M | 4.7 M (+7 %) | |
| layout build, Rust now | 4.6 M | 1.7 M (−60 %) | 0.25 ms |
| layout compute, C++ | 32.8 M | 13.4 M | 1.46 ms |
| layout compute, Rust before | 33.7 M | 15.3 M (+14 %) | 1.62 ms |
| layout compute, Rust now | 31.2 M | 14.4 M (+7 %) | 1.67 ms |
| layout frame (build + compute), C++ | | | 2.06–2.14 ms |
| layout frame, Rust before / now | | | 2.26 ms / 1.99–2.00 ms |

The raster was spending its extra cycles where `wide` has no name for a shuffle: each pixel's
alpha spread to its lanes by five 64-bit shifts, and a glyph's coverages made into lanes through an
eight-lane literal (eight stores and a load that stalls). On x86-64 both are now the C++'s
`pshuflw`/`pshufhw` and `punpck` sequences through `safe_arch` (wide's own safe wrappers, already
in the lock; other targets keep the portable code); a glyph row's last pixels are blended in pairs
as the C++ does. The bytes are the same (the 34 scenes and the UI frame). The layout was building
each container's flex algorithm twice (the C++ once) and hashed every style into the memo's
fingerprint while building; the fingerprint is now made when a root asks the memo for it, and
only for a root the memo may keep (its measured leaves all have keys), so a frame the memo cannot
keep hashes nothing and building is 2.5 times faster than the C++. Laying out alone still takes
7 % more cycles (14 % more time at a quiet moment) with 5 % fewer instructions: the profiles match
function for function, and the difference is in the front end (instruction fetch, `perf stat`'s
top-down slots), not in the work.

#### Phase 8's state (2026-12-04, branch `t3/atrament-rs-ui-text-input-ime`)

| Crate | What | Its tests |
|---|---|---|
| `atrament-base` | geometry with C++'s `std::max`/`min` NaN rules, colours (sRGB, OKLCH), coverage rasterizer, hashes, text diffs, the frame arena on bumpalo | 21 |
| `atrament-scene` | the flat scene and its damage, the atlas, vector paths, SVG icons and documents, the ATSC scene file of the oracles | 33 + 2 |
| `atrament-raster` | the CPU renderer, byte-exact against the C++ (`oracle/`: 34 scenes + their damage variants, the 1280×800 UI frame) | 39 + 18 + goldens |
| `atrament-layout` | `flexbox.cpp`, `layout.cpp`, `memo.cpp` | 33 + 5 + 54 browser scenes |
| `atrament-text` | segmentation, fonts, paragraph layout (bidirectional through unicode-bidi), the TextSystem's caches, the glyph rasterizer, colour glyphs (COLRv0/v1, CBDT/sbix) | 108: all of `tst_atrament_text_*` but lone surrogates and negative offsets, 6 bidi, 6 colour |
| `atrament-gpu` | `gpuframe.cpp` and a wgpu 30 renderer with the C++'s `atrament.wgsl` | the 17 gpucases scenes offscreen within 2 per channel of the C++ CPU renderer (largest 2; lavapipe and the Intel iGPU) |
| `atrament-ui` | `ui/`: the App and its entities (notify, events, observers, timers, subscriptions), views, the Window (frames, hitboxes, element state, focus handles and traversal, actions and keymaps in key contexts, the input handler, touch gestures and flings, drag and drop, scroll frames, the semantic tree and its diff), `div` (styles, listeners, tooltips, scroll bars), text (spans, links, inline objects), `uniform_list` and measured `list()` with anchors, edge scrolling, `anchored` overlays, `TextInput` (editing, selection, undo grouping, clipboard and primary selection, passwords, the input method), the gallery's controls (switch, check box, segmented choice, slider, title bar, window edges, spinner), the AccessKit tree update, the gallery | 124 (ui 37, list 14, touch 17, scroll bars 10, drag 9, text input 23, controls 10, the gallery 1, 3 inside): the gallery's four sections against the C++ gallery's frames at 1280×800, largest difference 0 (the statistics footer left out) |
| `atrament-winit` | the desktop host on winit 0.30 and wgpu: the event loop, keys (dead keys, compose, AltGr), the input method (`Ime` → `InputHandler`), AccessKit through `accesskit_winit` 0.34; the gallery and a demo as examples | 9 (IME streams, keystrokes); `check-window.sh` presents the gallery on X11 (Xvfb) and Wayland (headless weston), GPU against CPU largest difference 1; `check-atspi.sh` reads its tree over AT-SPI with pyatspi on a private bus, clicks "Zapisz" and focuses "Szukaj" through it |

Layout compute alone is 7 % over the C++ in cycles (a frame, build and compute, is faster: "The two
benchmarks"). Every C++ Atrament test function against its Rust counterpart, or why it has none:
[ATRAMENT-RS-TESTS.md](ATRAMENT-RS-TESTS.md).

#### Phase 8's wave 3: the platforms (2026-12-04, branch `t3/atrament-rs-platforms`)

The winit host (`atrament-winit`) runs on Linux, the web, Windows and Android; each is checked
by a script that never touches anyone's screen or phone.

| Platform | What | Checked by |
|---|---|---|
| Linux (Wayland, X11) | the system clipboard and primary selection (smithay-clipboard on winit's own `wl_display`, x11-clipboard); decorations — on Wayland the app's own title bar and edges when the compositor offers no `zxdg_decoration_manager_v1` (GNOME, weston), moves and resizes through winit; xdg-open for a URL (`atrament-freedesktop`, a detached child reaped by a thread); the portal's appearance and GNOME's button layout over zbus; `CursorStyle::None` hides the pointer; pictures decoded by `atrament-image` | `check-window.sh` (the gallery GPU against CPU on Xvfb and weston, largest difference 1), `check-services.sh` (copy and paste and the primary selection both ways with xclip on Xvfb and wl-clipboard on a headless sway, xdg-open, the decoder, the decorations on sway and weston), `check-ime.sh` (`tests/sway.rs`: an input-method-v2 composes and commits Polish into the field), `check-atspi.sh` |
| The web (wasm32) | winit's web backend (`spawn_app`), wgpu on WebGPU or else WebGL2 (`?renderer=webgl2`), the device asked for without blocking; a hidden textarea while an element takes text (winit's web backend has none): its keys as keystrokes, its `input` and composition events as edits of the field through a mirror of the text around the caret (`webinput.rs`, the pure part of `web/webinput.cpp`), `paste` events, copies to the async Clipboard API, the page's media queries as the appearance | `web/check-web.sh` in headless Chromium: the four sections on WebGPU (SwiftShader's Vulkan) and WebGL2 against the C++ gallery's frames — largest difference 2, no pixel over 2; a click focusing the field, keys, `insertText`, an IME composition and its commit, Backspace and a paste; `tests/webinput.rs` (12) natively |
| Windows | the clipboard (clipboard-win), ShellExecuteW for a URL (a file: URL as its path), the appearance from the registry and SystemParametersInfo, the double-click time (`windows.rs`; the pure parts in `winpure.rs`, `tests/windows.rs`); AccessKit's UIA adapter and winit's IMM32 input method build | `check-windows.sh`: cross-built for `x86_64-pc-windows-gnu` (mingw-w64 from Nix) and run under Wine — the framework's tests (471), the gallery on Vulkan (winevulkan on lavapipe) and on D3D12 (vkd3d) GPU against CPU largest difference 1, the clipboard round trip (the manual MSVC workflow for `atrament-rs` was removed after Tauri v2 superseded it) |
| Android | winit's NativeActivity backend (android-activity, no Java), wgpu on Vulkan or GLES, the surface dropped on `suspended` and made again on `resumed`; the APK built without Gradle (`android/build-apk.sh`: the NDK r27c's clang, aapt2, zipalign, apksigner) | `android/check-emulator.sh` on a headless emulator (API 36, a private AVD and port): the first frame on Vulkan (SwiftShader) at 1080×2400, scale 2.625, GPU against CPU largest difference 2; a drawn gallery, a tap changing the section, no crash. The APK (x86_64) is 4.1 MB |

The pictures decoder (`atrament-image`) is PNG, JPEG and WebP in safe Rust for every platform (the
C++ took the system's libraries): PNG and WebP decode exactly as libpng and libwebp do, JPEG within
2 levels of libjpeg-turbo (`tests/decode.rs`, references from Pillow through those libraries).
The platform's services the app asks for (`Platform::image_decoder`, `pick_files`,
`open_media`, `probe_media`) answer later through `Answer<T>` (the app's task, posted) and wake
the app through `Waker`s (a player's callbacks: none once the waker is gone). A COLR glyph's
foreground is the text's colour (its tile keyed by the colour only when it uses it).

Left for wave 4 then: on Android AccessKit, the input method, the clipboard, a URL and the share
sheet; on the web accessibility, a file picker and `createImageBitmap`; winit 0.30's input method
without surrounding text; drag and drop between applications; pickers on the desktop; a CPU-only
fallback; Windows' input method and UIA on Windows itself. Wave 4 below.

#### Phase 8's wave 4: every platform complete (2026-12-04, branch `t3/atrament-rs-platforms-2`)

| Platform | What | Checked by |
|---|---|---|
| Android | **NativeActivity with a Java subclass of our own, not GameActivity** (below): `AtramentActivity` (`android/java/`, plain `android.*`, compiled by javac and dexed by d8 in `build-apk.sh`, still no Gradle) adds a view over NativeActivity's that carries AccessKit's `InjectingAdapter` (`accesskit_android` with its embedded dex: TalkBack's virtual node tree) and the input method's connection; the clipboard, ACTION_VIEW for a URL, the share sheet (ACTION_SEND in the chooser) and the Storage Access Framework picker through JNI (`src/android.rs`, the activity's methods called from the app's thread, `nativeEdited`/`nativeKey`/`nativePicked` registered back) | `android/check-emulator.sh` — 19 checks, twice in a row: the tree in `uiautomator dump` (the window named, tabs, buttons, a switch, a slider with "100 %", the fields); a test input method of the check's own (`android/testime/`, an InputMethodService driven by broadcasts) composing "zażółć" letter by letter, Gboard's two autocorrections ("gęś" → "gęślą" by a delete and a commit in one batch, "jazn" → "jaźń" by a composing region), no restart of the input method while typing, the text before the caret read back, select all and copy to the system clipboard (read by the input method), a paste from it, a key event typing its letter; the clipboard read back through ClipboardManager, a URL started (ACTION_VIEW in the log), the chooser shown |
| Android's input method | The Java `AtramentInputConnection` is BaseInputConnection in full-editor mode over an Editable holding the field's text around the selection (all of it up to 4096 bytes on each side, the window kept while the selection stays inside): the input method reads it on the UI thread at once and edits it; each edit (each batch's end) comes to the app's thread as the editable's state, and `androidime.rs` applies what differs (`text_difference`; marked when it lies in the composing region) through the `InputHandler`; the app sends the field back only when it differs (`sync`: a restart when the text is another, `updateSelection` when only the selection or composition moved), numbered so that an edit crossing the app's own change loses to the field instead of corrupting it. The input method's keys with a character become commits (winit maps a key through its device's KeyCharacterMap, and the input method's virtual device has none), Ctrl with a letter and the context menu's cut, copy, paste and select all the app's shortcuts (winit 0.30 has no modifiers on Android) | `tests/androidime.rs` (8, natively: an Editable as BaseInputConnection changes it driving a real TextInput) |
| The web | the semantic tree as a hidden DOM behind an "Enable accessibility" button (`webaccessibility.rs`, the C++'s `web/webaccessibility` ported: ARIA roles, names, states, values, placed over the canvas; a click and a focus on a node's element come back as actions; the focused node the canvas's active descendant and the textarea's name); the file picker (`<input type=file>`: blob: URLs named by their fragment, no file system); pictures through `createImageBitmap` and an OffscreenCanvas (premultiplied, within a side; atrament-image where the browser cannot) | `web/check-web.sh` — 41 checks in headless Chromium: the four sections on WebGPU and WebGL2 within 2 of the C++ gallery, the textarea's input, the browser's accessibility tree through CDP (button "Zapisz", switch, slider and its value, textboxes, the selected tab), a click on "Zapisz"'s element saving, a focus on "Szukaj"'s focusing the field; the services page (`?check=services`): PNG exactly as atrament-image, translucent PNG and JPEG within 2, a GIF only the browser reads, two files chosen through CDP's file chooser read back from their URLs; `tests/webaccessibility.rs` (3), `tests/webinput.rs` (+3) |
| Linux, Windows | a CPU-only presenter where wgpu finds no adapter (or `ATRAMENT_RENDERER=cpu`): atrament-raster's frames (the C++'s bytes) through softbuffer 0.4.8; the portal's FileChooser for the file picker (`atrament-freedesktop::filechooser`, on a thread of its own, where a portal runs or is activatable); Windows' IFileOpenDialog / IFileSaveDialog (the `windows` crate wgpu already brings); files dragged in from other apps through winit's drops (X11's XDND, Windows' OLE: one drop of all the files, their paths and a `text/uri-list`) | `check-window.sh` (the CPU presenter asked for and with no Vulkan driver at all on Xvfb, read back from the window: largest difference 0; presented on weston); `tests/filechooser.rs` (4: a fake FileChooser on a private bus); `check-services.sh` with `tests/x11dnd.rs` (a file manager's XDND source dropping two files with Polish names); `check-windows.sh` step 4 with `tests/windows_dialog.rs` (Wine's dialogs driven by their title: a file chosen, a cancel, a save) |
| Wayland's input method | **the host's own text-input-v3** (below): `textinput.rs` on winit's connection, `imeedit.rs` (the C++'s `freedesktop/imeedit` ported): the surrounding text without the preedit within 4000 bytes, the content type, the caret's rectangle; a done's edits in the protocol's order (the preedit removed, the surrounding text deleted, the commit, the new preedit) | `tests/imeedit.rs` (14: tst_atrament_imeedit's 13 rows and one more); `check-ime.sh`: on a headless sway the input method reads "żółw" with the caret at 7, deletes the "w" and commits "ć": "żółć" |

**GameActivity or NativeActivity.** `accesskit_winit`'s Android adapter reads GameActivity's
`mSurfaceView`, and android-activity's GameActivity backend carries GameTextInput (an input method
with composition). But GameActivity's Java side extends AndroidX's AppCompatActivity: the APK would
need appcompat, core, lifecycle and their resources merged — Gradle in practice, megabytes of dex —
and winit 0.30's GameActivity backend still drops the text events (it handles keys and motion only).
AccessKit's own `InjectingAdapter` works on any `View`, so wave 4 keeps NativeActivity and adds
three small classes of its own (about 15 KB of dex): the view for the adapter and the input method,
the connection, the services. The cost: our Java to keep (javac and d8 in the build), and the
input method's thread crossing written by hand (above) where GameTextInput would have given it.

**winit's surrounding text.** winit 0.30.13 is the latest release; 0.31 is in beta (beta.4 of
2026-10-24) and `accesskit_winit` 0.34 needs 0.30, so no upgrade. On Wayland the host makes its
own `zwp_text_input_v3` on winit's connection (winit's display taken as a foreign one, as
smithay-clipboard does; a queue of its own that libwayland fills when winit reads the socket,
dispatched each turn) and never enables winit's. `ATRAMENT_WINIT_IME=1` keeps winit's. X11 (XIM)
and Windows (IMM32) stay winit's: XIM has no surrounding text, IMM32's reconversion is left.

Left after wave 4:

* Android: TalkBack's explore by touch (hover events reach the native input queue, which winit
  0.30 marks handled and drops; swiping and double taps work through the virtual nodes) and a
  TalkBack run itself (the emulator image has none); a hardware keyboard's modifiers and the
  pinch (winit 0.30's Android backend gives neither); the picker answered but not checked on the
  emulator (DocumentsUI's screens); drags.
* The web: drag and drop through the DOM, the touchpad's and two fingers' pinches, the
  composition over a word the input method takes back (`mirrorCompositionOverAWord`).
* The desktop: drags out of the app and texts dragged in (winit has file drops only; Wayland has
  none at all: its `wl_data_device` and X11's XDND as a source are to write, as the text input
  was); the share sheet (no desktop portal for it: the caller copies); a Wayland picker's parent
  window (xdg-foreign); IMM32's reconversion; Windows' input method and UIA checked on Windows
  itself (the MSVC workflow, by hand).

### Phase 9 — the interface on Tauri v2, Qt out

*(Updated 2026-12-07: target UI layer switched from `atrament-rs` to **Tauri v2**, `docs/DECISIONS.md`.)*

A **Tauri v2** application shell (Linux, Windows, Android) plus the same web frontend running in the
browser (with the Rust backend compiled to `wasm32-unknown-unknown`) opens the notebook through the
Rust core (`brulion-*`) and the Phase 7 logic (`brulion-app-*`) and renders the UI in a standard
WebView / browser. Heavy logic stays in Rust (exposed via Tauri commands, channels and events, or
`wasm-bindgen` on the web); the web frontend stays a thin view layer implementing the Nocny 2 design
system (`DESIGN.md`, `docs/REDESIGN.md`). Branch `archive/web-v1` holds Brulion's earlier
TypeScript/Tauri v2 shell and Android Kotlin plugin as a reference for packaging, SAF/permissions,
and native integration — with the key architectural difference that core parsing, indexing, sync,
editor state, views and controllers now live in Rust rather than TypeScript.

It grows screen by screen: the shell, navigation and tabs, the block/source editor, journals,
calendar and tasks, search and backlinks, views and bases, drawings and canvas, PDF and media, the
AI chat and Code mode, extensions, settings and the start screen. From the phase's start the QML
interface gets fixes only; new screens are written once, in the Tauri v2 web frontend. The platform
integrations move with it: notifications and alarms (through Tauri plugins and the existing Kotlin
on Android), the tray, widgets, sharing, pickers, printing, media, PDF, and the PWA shell. When the
Tauri v2 app covers the whole journey on a platform, it becomes that platform's `brulion` and the
Qt build there is dropped; when it is dropped everywhere, Qt leaves the flake.

**Gate:** every desktop, Android and browser user journey (and Playwright / Android emulator tests)
green on the Tauri v2 + WASM app; no Qt library in any artifact.

## Risks

| Risk | What answers it |
|---|---|
| The interface is half of the code (142 k QML plus Qt Quick items) and must be rebuilt as a web frontend for Tauri v2. | Phase 9 runs on a Rust core and Phase 7 `brulion-app-*` logic already ported and tested, so the web frontend only renders state and forwards actions; `archive/web-v1` gives a reference for Tauri v2 packaging and Android plugins. |
| UTF-16 offsets on one side, UTF-8 on the other: an off-by-one in a C++/Qt facade or JS/DOM boundary corrupts a note. | Offset maps in one place (`brulion-text-offsets`); property tests over random Polish, emoji and combining text; the editor's tests through every boundary. |
| Facades cost time on hot paths (parsing at every keystroke, the index's queries) while Qt stays, and IPC serialization overhead in Tauri v2. | Benchmarks before and after each heart module; batching/diff events and Tauri channels (binary/JSON) for large models, keeping `PageController` and `VaultIndex` incremental. |
| Qt behaviour the tests do not pin: regex flavours, JSON key order and number format, QSettings' INI escaping, date edge cases, `QLocale`'s formats. | Differential tests on generated input as well as the rows; the notebooks of `tests/data` and a real settings file read by both. |
| Rust inside Qt for WebAssembly (`wasm32-unknown-emscripten` against emsdk), Android (NDK r27c) and MSVC while Qt ships, then `wasm32-unknown-unknown` and Tauri v2 Android/WebKitGTK/WebView2. | Phase 0's gate proves the transitional Qt targets; Phase 9 tests WebKitGTK (Linux), WebView2 (Windows), Android WebView and Chromium/Firefox. |
| F-Droid and Nix build from source without network. | Vendored crates (R13), vendored frontend dependencies and F-Droid's recipe checked in CI. |
| A second compiler: build time and size on CI's runners. | sccache for Rust, few crates, the numbers in docs/PERFORMANCE.md from Phase 0 on. |
| The streams keep changing C++ that is moving. | R4; a module's move announced before it starts. |
| Media, PDF, printing and WebView quirks across Linux WebKitGTK, Windows WebView2 and Android WebView. | Per-platform Tauri plugins and Kotlin bridges on Android where WebView APIs fall short; automated tests on each target. |
| Transitional C++/Qt facades can become throwaway work once Tauri v2 takes over. | Keep C++/Qt facades minimal and thin, prioritizing pure Rust crates (Phases 1–7) that directly power `brulion-cli` and Tauri v2 without Qt. |

## The workspace

`rust/` is Brulion's Cargo workspace (`rust/Cargo.toml`, members `crates/brulion-*`), its Rust
pinned by `rust/rust-toolchain.toml` (the flake reads it through rust-overlay); atrament-rs's crates
sit beside them in `rust/crates/atrament-*` but form a workspace of their own, `rust/atrament` (P16):

| Crate | Holds |
|---|---|
| `brulion-<module>` | the core module `src/core/<module>`, UI-free, `#![forbid(unsafe_code)]` (R11) |
| `brulion-text-offsets` | UTF-16 ↔ UTF-8 positions for facades (R5) |
| `brulion-qt`, `brulion-qxml`, `brulion-qtjson`, `brulion-qurl` | the Qt behaviours the ports share, one home each — `brulion-qt`: `QString`/`QByteArray` conversions and number readers, `QString::number`, base64, percent-encoding, case-insensitive comparisons, `QDir::cleanPath`, `QHostAddress`, `QPointF`/`QRectF` (with `brulion-util`'s `QChar` classes, case mappings and UTF-16 lengths underneath); `brulion-qxml`: `QXmlStreamReader`/`Writer`; `brulion-qtjson`: `QJsonDocument` and `QJsonValue`'s equalities; `brulion-qurl`: `QUrl`. A crate uses these and keeps no copy of its own |
| `brulion-tr` | `tr!`: interface texts translated through the process's translator, which `brulion-app-shell` sets from the built-in Polish and German catalog (`catalog.rs`, `catalog_translator`); `source_keys` (the `tr!` calls of a source, for the catalog's tests) and `isolate_thread` (a thread's own translator, for tests) (R12, P5, P6) |
| `brulion-host` | the traits the host lends the core — `Clock`, `Http`, `Spawner` — and test doubles (R7) |
| `brulion-bridge` | every `#[cxx::bridge]`; the one static library a binary links (R9) |
| `atrament-<part>` | `atrament-rs` (Phase 8, superseded 2026-12-07 by Tauri v2): `base`, `scene`, `layout`, `text`, `raster`, `gpu`, `ui`, platforms — archived in workspace `rust/atrament` (P16) |
| `brulion-app-<area>` | the app's logic under the interface (Phase 7) |

A Qt behaviour a second crate needs moves to the shared crate it belongs to (above) instead of
being copied: copies drift (the 2026-12-04 consolidation found four that had drifted from Qt —
see `brulion-qt`'s row).

Every crate takes its workspace's package fields and lints (`[lints] workspace = true`); shared
dependencies are pinned once in its `[workspace.dependencies]`. A module's tests port its QtTest rows
as tables (the same Polish text, edge cases and malformed input), `insta` for snapshots,
`proptest` for parsers.

### Before the bridge

A module whose dependencies are all ported (or are leaves) may be ported as a pure crate with its
tests before Phase 0's bridge exists. It is not "moved" (Progress) until its facade replaces the
C++ implementation behind the differential tests (R6); until then the C++ stays the source of
truth, and a C++ fix to it is mirrored in the crate.

#### Ported before the bridge

One row per crate (keep it a plain table: several streams add rows). "Tests" counts the C++
test functions (not `_data()`) whose rows the crate's tests carry (ported / total); "known
differences" are the places where the Rust gives another result than the C++, each pinned by a
test and listed in the crate's documentation.

| Crate | Ports | Tests | Known differences |
|---|---|---|---|
| `brulion-util` | `util`: paths, strings (+ UTF-16 length and order), unicode, colors, picture headers, pixels | 41/41 (tst_paths 13, tst_unicode 4, tst_strings 4, tst_colors 4, tst_pictureheader 7, tst_pixels 9) + proptests; the Qt comparisons of the last two through pictures Qt wrote (`tests/pictures/`) and the C++'s own outputs (hashes: bit for bit, PNG included) | lone surrogates cannot reach Rust; `cut_length` returns a byte offset; Unicode tables of the Rust crates (16/17); picture headers read from bytes, not a `QIODevice`; sides are `u32`; `case_fold_char` now keeps Cherokee capitals (Qt folds ꭰ to Ꭰ; it had folded Ꭰ to ꭰ, found by `brulion-qt`'s oracle); `brulion-qt` builds on its `QChar` classes, case mappings and UTF-16 lengths |
| `brulion-text` | `text`: folding, find, words, lines, names, hashing, decoding | 36/36 (tst_text 29, tst_text_find 7) | byte offsets (R5); regexes are `fancy-regex` (`$` without PCRE's final-newline match); Qt's UTF-16 decoder keeps a lone surrogate (here U+FFFD) |
| `brulion-dates` | `dates`: calendar (`local.h`, `DateSpec`), names, languages, natural-language dates (Polish, English, German), recurrence, query expressions, formats; `qt_format`: `QLocale`'s date formats (C, `pl_PL`) for file names | 107/107 (tst_dates 32, tst_dates_natural 47, tst_dates_recurrence 28) + proptests | `jiff` dates are always valid (the C++'s invalid `QDate` is `None`); `now` is a `Now` (wall-clock date-time + zone), not a `ZonedDateTime` (jiff's instants end hours before year 10000); byte offsets; no rule with an unknown frequency |
| `brulion-periodic` | `periodic`: ISO weeks, weekly and monthly file names both ways, labels, typed phrases | 14/14 (tst_periodic) + proptests | settings as `PeriodicSettings` (VaultConfig's six fields) until the vault moves; monthly names read by `qt_format` (accepts what formats back, as Qt's callers do) |
| `brulion-schedule` | `schedule`: scheduled conversations' rules in words (PL/EN/DE), next runs in wall-clock time, the kept JSON | 9/9 (tst_schedule) + proptests | `parse_when` returns `Result`; `When` is an enum; the local zone is passed in (`Now`, a `TimeZone`), not the system's; JSON through `serde_json` (sorted keys, compact, as `QJsonDocument`); `simplified`/`left` are `brulion-qt`'s |
| `brulion-calc` | `calc`: the expression engine (lexer, Pratt parser, evaluator, units, money, percentages, PL/EN/DE words), calc blocks and inline calculations, page scopes, GFM tables (parse, write, find, edit rows and columns with references following), table formulas, sorting and filtering | 211/211 (tst_calc_numbers 14, tst_calc_engine 40, tst_calc_blocks 54, tst_calc_pagescope 22, tst_calc_table 37, tst_calc_tableeval 33, tst_calc_tablesort 11) + proptests | byte offsets in table spans; `None` for the C++'s -1 / null strings / invalid dates; `usize` columns; `sort_table_text` takes the scope; debug builds compile the crate at `opt-level = 1` (depth limits sized for optimised frames, as in C++); `QString::number`/`toDouble` are `brulion-qt`'s (its own copy wrote −0 as "-0.00" where Qt writes "0.00" and refused "inf"; no caller passed either) |
| `brulion-vim` | `vim`: the engine (modes, motions, operators, text objects, sentences, numbers, macros, registers, marks, the jump list, visual block, the command line and Ex commands), `Pattern` (the Pike VM), `TextBuffer` | 32/32 (tst_vim 26 with its 883 rows — 754 key rows —, tst_vim_pattern 6 with 126) + proptests; `scripts/vim-oracle.py` reads the Rust rows too (Vim's verdict: the same 41 rows as the C++'s); `scripts/vim-differential.py`: 500 000 generated rows, no difference; every row and random streams the same through a facade that counts in UTF-16 and converts each position with `brulion-text-offsets` (`tests/bridge.rs`: every position the engine gives is a character boundary) | byte offsets (R5), but the wanted column, `'<` `'>`, TextBuffer's marks and redo caret, the insert's start and a block's start are kept in UTF-16 units as the C++ keeps them (a caret carried to another line, or over an edit of the bytes before it, lands where it did); lone surrogates cannot reach Rust (U+FFFD at the bridge); C++'s `gi` after an edit before the insert's end can put its caret inside a surrogate pair (a C++ bug: the Rust stands before the character); the engine owns neither the buffer nor `Shared` (each call is given them), marks are `Anchor([u64; 3])` instead of a `QVariant` |
| `brulion-term` | `term`: the parser, the screen with its scrollback and reflow, the sequences' meaning, keys / paste / mouse / focus encodings, logical lines and the search, links | 51/51 (tst_term 28 with 159 rows, tst_term_keys 5 with 104, tst_term_text 15 with 45, tst_term_fuzz 3: 10 MB of random bytes and of random sequences with resizes) + proptests; `scripts/term-differential.py`: 50 000 generated streams, the whole state (every cell, the scrollback, cursor, modes, title, replies) the same | no I/O: the signals are `Event`s the host takes, `resolve_path` asks the host whether a file is there; positions in text are bytes (a logical line maps each byte to its cell; `index_at` on a wide character's right half gives its first byte, the C++ an astral character's low surrogate); OSC 7's URL is read by an own parser that does what `QUrl`'s strict mode does with shells' URLs (no difference on 50 000 streams); a title cut at 256 UTF-16 units never splits a surrogate pair; `clean_path` is `brulion-qt`'s `QDir::cleanPath` (its own copy turned "/.." into "/" where Qt keeps "/..") |
| `brulion-vault` | `vault`: the whole module — `Vault` (the listing and its cache, atomic writes with the folder's stamps around their steps and the echo of an own save known without a listing, the folder clock's probe, compare-and-swap writes and their async form on the host's writer, staged writes, create with free names, rename and case-only rename, the trash and restore, the watcher's batches and rescans with renames paired by content, the scan's safety: a missing root, another storage, unreadable folders; symlinks, NFD spellings, case-insensitive storage, leftovers of interrupted writes), `ContentCache`, `vaultutil`, `.brulion/config.json` (`VaultConfig`, flashcards, dictionary), Obsidian's settings, the settings note, `History`, `LocalStore`. The file system lent as `VaultFs` (defined here: Phase 0's `brulion-host` has none; `StdFs` over `std::fs` behind the feature `std-fs`, `MemFs` in memory for the tests), the watcher as `VaultWatcher`, the clock as `VaultClock`; signals, `done` and timers are `VaultEvent`s | every test function of the 13 files of `tests/core/vault` (258: tst_vault 82, watch 37, history 23, localstore 22, edge 19, paths 13, async 12, obsidian 12, safety 10, settingsnote 9, coarse 8, contentcache 6, leftovers 5 — counted without `_data()`) with every row, over `MemFs`, + 8 on the real disk over `StdFs`, + 39 proptests; differential tests against the C++ module: 3000 whole scenarios on the real disk (`tests/qt_vault_scenarios.txt.gz`: each operation's result and reported changes, then files, folders, trash, the disk's bytes, History's versions, the trash's metadata), 1400 History/LocalStore sequences (`store.json` and index bytes), 18 229 inputs of the settings' pure functions and the path helpers — no difference | an async write merged by a read or query is reported at once into the event queue (the C++ leaves `done` and `changed()` to the event loop) and reloads the config there; where the C++ takes `QHash`'s first entry (`existingCase`, a stored case variant) the first in path order; times are ms since the epoch, trash stamps and History in the clock's time zone; the fallback without a sync of its own writes a `.brulion-tmp-` file, not `QSaveFile`'s; History ids' random part from `rand`; a moment.js `\` escape of a character beyond the BMP takes the whole character; an invalid `QTime` or `NoteMode` cannot be represented; `MemFs` permissions gate listing, reading and creating only; lone surrogates cannot reach Rust |
| `brulion-comments` | `comments`: a shared notebook's comments — one file each (`.brulion/comments/<id>.md`), `parse_comment`, `serialize_comment` (unknown keys kept), `new_comment_id`, `threads_of`, and `CommentStore` over `CommentFiles` (the five `Vault` calls the C++ store makes: list the folder, `readText`, `writeText`, `exists`, `remove`) | 6/6 (tst_comments, 4 of 4 rows; the store over an in-memory notebook) + its edges + proptests; 11 975 inputs (generated comment files and their mutations, serialisations over previous files, ids, threads) answered as the C++ module answers them (`tests/qt_oracle.txt.gz`, TZ=UTC) | `created` is a civil date-time plus the offset the file named, its local zone a parameter (the C++: a `QDateTime` in the system's zone; equality by fields, not instants); a local time in a daylight-saving gap stays as written; "9999-12-31T24:00" is no time (Qt: "+10000-01-01"); hidden files are names starting with "."; ids' randomness from `set_random`. Found while porting, kept: quoted values are escaped when written but not unescaped when read (`"Ania"` grows backslashes); a key-less frontmatter line of the previous file is kept as an unknown key; "X.MD" is listed but read as "X.md" |
| `brulion-markdown` | `markdown`: the whole module — the data model of `types.h` (`ParsedNote`, blocks sharing the note's text through `SharedText`), `QVariant` as `Value`, the block structure parser and `parse_note` (`PARSER_VERSION` 3), inline links and tags, tokens, tasks, logbook, YAML frontmatter, properties and typed page properties with verified edits, pure edits (tasks, ids, dependencies, renames, token edits), journals, templates, note modes and options, heading links, highlights, clozes, encrypted fragments, macros, formulas (`find_math_spans`, `render_math`), inline expressions, page looks, tag styles, `BlockDocument` with the block clipboard, the `InlineRenderer` and `RenderedText` | 506/507 (all 24 `tst_markdown_*` files with every row: blockclipboard 9, blockdoc 83, edit 70, frontmatter 27, highlight 11, inline 29, linkformat 10, logbook 11, macros 12, math 7, mathsafety 9, model 10/11 — `taskListOwnTasks` tests the C++'s `TaskList`, a `Vec<Arc<Task>>` here —, notemode 15, noteoptions 7, pagelook 8, pageprops 17, parse 59, render 40, renderedtext 9, richtext 6 — the C++'s HTML as rows, Qt's own reading of it not —, tagstyle 2, taskdeps 6, tokenedit 9, tokens 40; renderparity's check in every render test) + 149 proptests; `tst_model`'s golden parse digest reproduced; C++ oracles (scratchpad programs linked against `brulion_core_markdown`) on generated input: parse 68 000 notes, BlockDocument 116 000 operation steps, the renderer 300 000 inputs, render_math 400 000 formulas, the rest 27 000–2 000 000 each — no difference but those listed | byte offsets (R5), the renderer's hrefs keep the C++'s UTF-16 ranges (the HTML is the same); a masked multi-byte character is one space per byte (shows only in a 🔁 rule that does not parse and runs over masked text); `QMap` order by UTF-8 bytes; clocks measured in a time zone the caller passes (`parse_note`'s fourth argument, `ParseOptions::time_zone`, `read_logbook_in`: the crate reads no system zone, R7); token shifts outside years 1–9999 change nothing (`QDate` writes `-0001-12-29`); a `%%comment%%` opening in a line's indentation, where the C++ asserts, gives a defined result; template letter `t` writes nothing; renderer atoms with exactly the same range keep the first found (the C++'s unstable sort); `is_web_url` approximates UTS #46; `Delta::size` in bytes; lone surrogates cannot reach Rust; the module docs list the rest; since 2026-12-04 its Qt helpers are `brulion-qt`'s (`simplified`, `toHtmlEscaped` ×3, `QUrl::toPercentEncoding`/`fromPercentEncoding`, `toUInt` ×2, `toDouble` ×3, `parseIp4`, the grapheme finder ×2). Copies that had drifted from Qt, fixed then: `parse_link_part_url` decoded with `String::from_utf8_lossy` (one U+FFFD for a cut sequence, a byte order mark kept; Qt: one per byte, the mark dropped), a cover's link kept a `%` before two non-hex bytes (Qt decodes "%zz" to the byte 0xFF), the entity reader's `toUInt` trimmed Unicode white space (Qt: ASCII only) — pinned in `tests/qt_shared.rs`; `qt_number` (`QString::number(d, 'g', FloatingPointShortest)`) stays here until `brulion-qt` has the shortest form (`brulion-qtjson::format_double` holds a JSON variant of it) |
| `brulion-encryption` | `encryption`: Meld Encrypt's inline payloads (v0, α, β read; γ read and written) and `.mdenc` notes (1.0, 2.0 read; 3.0 read and written byte for byte as the plugin's `JSON.stringify(…, null, 2)`), keys of open notes, the fragments' edits (encrypt, re-encrypt, change the password, decrypt in place), the session's `Keyring` | 32/32 (tst_encryption: 28 here, the 4 on the fragments' syntax in `brulion-markdown`), every row (66 here), the plugin's own fixtures and its deterministic output to the byte, + property tests; 5986 inputs answered as the C++ module answers them (`tests/qt_oracle.txt.gz`: 2108 hostile `.mdenc` files read, 1505 opened with keys, 400 written with keys and counted random bytes, 991 payloads of every version decrypted, 700 rounds read, fragments re-keyed and decrypted in place; 137 rows with a key derivation) | `Result`s instead of `Failure::None` and out-parameters, decrypted text a `Zeroizing<String>`; `None` for the C++'s empty strings and -1; byte offsets (R5) — a span off a character boundary is `Malformed`, `replace_range` moves a position inside a character to its start; lone surrogates cannot reach Rust (a hint's `\uD800` from `JSON.stringify` has no counterpart); `.mdenc` JSON read by `brulion-qtjson`, sizes in UTF-16 units as `QString::size()`; `failure_message` the English source text |
| `brulion-chart` | `chart`: the ```` ```chart ```` block read (keys in Polish and English), its numbers from a table (formulas, summary rows, labels as they show), a calc block or a query's groups, the layout as a `brulion-diagram` scene (bars, lines, pie, axes, legend, elision), the text alternative | 16/16 (tst_chart: spec 9 rows, specErrors 10, columns 4, dataErrors 10, the rest whole), + property tests; 5903 inputs answered as the C++ module answers them (`tests/qt_oracle.txt.gz`: 1500 blocks read; 4003 pages and 400 query results drawn at widths 1–5000 and infinite, three locales and font sizes — the spec, the data, the description at several bounds, every item of the scene to the last bit and its SVG) | messages through a `Translate` function (the app's translator) with `brulion_qt::arg`'s markers, instead of `tr()`; `usize` lines and indexes; callbacks are boxed closures. Found while porting, kept: an elided label's search can measure a prefix ending in half a surrogate pair (measured here with U+FFFD, the same width for emoji with the approximate metrics), and the description cut at its bound can keep a lone high surrogate (U+FFFD here, as the bridge gives) |
| `brulion-media` | `media`: file kinds, W3C `#t=` fragments read and written, the player's times, voice notes' names; WAV files (RIFF, RF64, extensible; 8/16/24/32-bit integers, 32/64-bit floats) read and written, the mix to mono, the windowed-sinc resampler, the meter; transcripts (text, sentences, paragraphs, moment links) placed under the block that embeds their recording | 24/24 (tst_media 5, tst_media_pcm 9, tst_media_transcript 10), every row, + property tests; 5512 inputs answered as the C++ module answers them, samples to the bit (`tests/qt_oracle.txt.gz`: 1500 fragments, 702 WAV files of every format, cut and damaged, read, mixed, metered, resampled to 16 kHz and written again, 500 floats and resamplings, 1700 transcripts made, split and placed) | open times are `None` (the C++'s -1), lines `usize`/`Option` ("not placed" is `None`); the two `placeTranscript`s and `meterLevel`s have names of their own; `read_wav` returns `Result` with the C++'s English reason; `recording_name` takes a civil `DateTime`; a C++ build that fuses multiply-adds (clang on aarch64) can differ from the resampler's samples in the last bit, Rust never fuses |
| `brulion-qr` | `qr`: one code of a text's UTF-8 (the `qrcodegen` crate, the Rust port of the vendored C++ by the same author), the text of a note's codes (Markdown with its title after the frontmatter, plain text), the text cut into codes | 13/13 (tst_qr), every row but the three lone-surrogate rows of `utf8Size` (no counterpart; the bridge's U+FFFD is what the C++ code holds); the test's own ISO/IEC 18004 reader (`qrdecode.h`) ported to read every code back, + property tests; 2015 inputs answered as the C++ module answers them, every module of every code (`tests/qt_oracle.txt.gz`: bytes and texts of every length to 5000, notes in both formats, 600 texts cut at 10 bounds) | no code is `None`; parts cut at byte offsets; clusters are `brulion_qt::graphemes` (Qt's pairing of regional indicators after an emoji copied: "☕🇵🇱" is three). Found while porting, not copied (a Qt bug a `&str` cannot show: the C++ cuts a character in half and exceeds the bound): in a text with a Devanagari consonant Qt 6.12's `QTextBoundaryFinder::Grapheme` breaks inside surrogate pairs ("😀क": 1, 2, 3) and between CR and LF; the oracle's cut texts leave out Devanagari |
| `brulion-spell` | `spell`: the words of a line of Markdown worth checking (syntax masked, acronyms, mixed case, numbers, paths skipped), the checker over the host's dictionaries (`SpellBackend`, R7) with the personal and ignored words, hyphenated words and "np.", merged suggestions, the edit distance, the languages of a setting, Hunspell dictionaries' 8-bit encodings | 22/22 (tst_spell_words 9, tst_spell_checker 13), every row but `wordAt`'s negative position (positions are `usize`), + property tests; 4532 inputs answered as the C++ module answers them (`tests/qt_oracle.txt.gz`, 68 checks of the app's name dropped until it is written again: 2500 generated lines — every word, its dot, what a backend is asked, the word at every position —, 600 checks with suggestions, edit distances, language settings, encodings both ways) | byte offsets (R5), the syntax masked one space per byte; `SpellBackend` a trait with `&mut self`; `QChar`'s classes by general category (a character above U+FFFF is no letter where the C++ looks at one UTF-16 unit); PCRE2's ASCII `\s`/`\d` and the keyword lookahead matched by hand; the shortcut patterns (Unicode `\s`, look-arounds) through `brulion_text::unicode_regex` |
| `brulion-stats` | `stats`: the readable text of a page or a selection (block and inline syntax, tokens, comments over lines, fences, formulas, embeds left out), words by Polish-aware rules (grouping spaces between digits), grapheme clusters, reading minutes | 7/7 (tst_stats), every row (lone surrogates as the bridge's U+FFFD; the negative word count has no counterpart), + property tests; 4200 inputs answered as the C++ module answers them (`tests/qt_oracle.txt.gz`: 3000 generated pages and selections — readable text and counts —, 1200 plain texts) | counts are `usize`; `QChar`'s classes by general category; the rule's backreference matched by hand. clusters are `brulion_qt::graphemes`. Found while porting, not copied: Qt 6.12's grapheme finder cuts characters next to Devanagari (see `brulion-qr`), so the C++ counts more characters there |
| `brulion-codethreads` | `codethreads`: a Code mode thread's state in its page's frontmatter (settled, snoozed, auto-settle) read and edited byte for byte (`brulion-chat`'s `set_field`), the sidebar's sections, snooze presets and phrases (`brulion-dates`), settling from inactivity and pull requests, worktree cleanup | 19/19 (tst_codethreads), every row, + property tests; 5033 inputs answered as the C++ module answers them in UTC (`tests/qt_oracle.txt.gz`: 1200 pages' states, 800 pages edited, sections, 900 snooze presets and phrases at ten moments, 1500 rule mixes, times in every spelling Qt reads or refuses) | times are civil `DateTime`s compared as wall-clock times, the zone the caller's (`Now`: "1h" is elapsed time); `None` for no time; times read as Qt 6.12 reads the three formats (a sign, Qt's year -n = 1 - n, no year 0), pinned by probes. Found while porting: nothing past year 9999 (the C++ snoozes into year 10000 from its last days); Qt's `QDate::addDays` wraps beyond Julian day 2^31 (`addDays(2147483647)` lands in year -968607, so such a day count settles at once in the C++) — not copied |
| `brulion-canvas` | `canvas`: the whole module — the model (`Canvas`, `Node`, `Edge` with their origins and the file's `Layout`), `read_canvas` / `write_canvas` byte for byte (unknown keys, key order, duplicates, every layout: Obsidian's, pretty-printed, compact, a BOM with CRLF; limits), the span-keeping JSON reader with JSON.stringify's strings and numbers, fragments, `node_style`, geometry (rectangles, sides, Bézier edges with arrowheads, hit tests, groups' contents, colours), the pure edits, the merge (three-way, union, counts, `merge_canvas_files`), the index text (`index_text`, `index_note`, `node_at_line`, `file_link`, `rewrite_canvas`) and the SVG picture | 63/63 (tst_canvas 25, tst_canvas_edit 16, tst_canvas_merge 10, tst_canvas_index 12), 75 of 75 rows (`jsonStrings`' lone-surrogate assertion has no counterpart) + 5 beyond them + 9 proptests (byte-for-byte round trips in four layouts, edits that keep every other node's bytes, merges, JSON strings and numbers, index segments, no panic on any or broken text); C++ oracle (`tests/oracle/`: `oracle.cpp` linked against `brulion_core_canvas`, `generate.py`, `run.sh`) on 7986 generated inputs — 933 canvases read (model, written text, geometry and hit tests, index text and its ParsedNote, a fragment) and rewritten, 720 drawn in both themes, 1440 edit scripts (24 kinds of seeded edits drawn from one LCG in both) and 349 three-way merges written back, 300 file merges, 1165 mutated (mostly broken) files, 720 fragments, 400 card-line wraps, 718 JSON numbers, 200 strings, 108 paths and colours — every answer the C++'s, byte for byte | byte offsets (R5); a lone surrogate written as a `\u` escape reads as U+FFFD (the C++ keeps the lone unit, writes it back as `\udXXX` when the node changes and Qt's `toUtf8()` drops it); out-parameters returned (`connect_nodes`/`group` the new id, `duplicate`/`paste` the copies, `rewrite_canvas` the paths changed, `plain_lines` each line's heading level), `None` for −1; an id source is `&mut dyn FnMut() -> String`; `regex`'s `\s` takes U+0085 where PCRE2's does not; `QLocale::toDouble`, `QString::number` ('f' 0, 'f' 2 and the shortest forms, through `brulion-qt`'s new `shortest_digits`: double-conversion's tie to the even digit, where Rust's formatter takes the upper one), `QRectF`'s `contains(QRectF)`/`intersects` (added to `brulion-qt`), `QUrl` and `QJsonDocument` are the shared crates' |
| `brulion-index` | `index`: the whole module — `VaultIndex` (incremental upkeep, the change log, link resolution with `NameTable`/`ResolvePlan`, backlinks, unlinked references, block ids, tags as page links, tasks and their dependencies, reminders, journals, attachments, page properties, the graph, suggestions, the full-text index's upkeep driven by the host), the relocation planner, `SearchIndex` (BM25+, prefix and fuzzy), the query language (parser, key tokens, names in query blocks, `run_query`, `QueryCache`), `IndexFollower`/`NoteCache`, task time summaries, the index cache (note codec, header, directory, footer, the stepped `Writer`, `Reader`, snapshots) | every test function of the 15 `tst_index_*` files (235) with every `_data()` row — but `cacheDigest`'s search half (two corpus notes hold lone surrogates, whose content keys the section stores) — in 275 Rust tests, + 15 property tests; C++ oracles: the parser and the full-text index 23 861 inputs (generated queries PL/EN with mutations, notes with query blocks and their edits, 700 search sessions with scores bit for bit and the cache's search section, 1 250 broken sections); the index cache 10 151 inputs (4 000 notes and 150 whole files written byte for byte, 6 000 mutated records) and the frozen corpus; the whole `VaultIndex` (`tests/qt_oracle_vault.txt.gz`): 600 sessions of generated vaults (Polish, NFD and case-variant names, emoji, every link and tag form, tasks with dependencies and clocks, reminders, journals, query blocks, properties, canvases, attachments, ignored paths) and operations (updates, removes, renames in `Now`/`AtEnd` batches, config changes, prepared notes), 4 445 checkpoints each comparing every list, per-note view, resolution probe, suggestion, search, graph, `changes_since`, `describe_state`, 3 600 queries through `run_query` and a `QueryCache` kept across the checkpoints, and 1 500 relocation plans — no difference (25 000 checkpoints of other seeds checked too) | byte offsets (R5); `None` for the C++'s -1; `Tr` for translated texts (a group's label: English text + `Tr`); time zones passed in; no QObject, timers or threads — the notification, the full-text upkeep, the planner, the snapshot and the writer are driven by the host (API decisions below); `NoteCache` values in UTF-8 order; lone surrogates cannot reach Rust; the cache: one empty string for Qt's null and empty (a record no parse made re-encodes in the parser's form), positions inside surrogate pairs, dates beyond jiff's years and invalid dates/times refused (the note is parsed instead), `Identity::current` takes the versions as arguments; `retarget_query_names` sorts its edits stably; a `Document`'s terms and `ids()` sorted (nothing observable). Found while porting (kept): `firstUnclosedQuote` finds the last `"` itself, so a query body with an unclosed „ is cut there and its names after it are not found |
| `brulion-app-editor` | `src/app/editor`'s logic (Phase 7's first area): `PageController` whole (loading, saving, conflicts and the three-way merge, undo, typing, structure, zoom and folds, tasks, tokens and chips, completions and slash commands, links, page properties and the look, tables and CSV, attachments, pictures from the internet, drawings, PDFs, selection and clipboard, find and replace, source mode and its sync, note mode, Vim), `BlockListModel` with every role, `NoteFind`, `StreamSelection`, `StreamFind`, suggestions, the pure helpers, `FakeEditorHost`; the host as the `EditorHost` trait (R7), signals as events | 513/519 of 20 `tst_editor_*` files, every row (not ported: `editorhost.h`'s three link-part tests, `chartData`/`chartView`, `aRealTextEdit`), + property tests; differential (R6) against the real C++ classes: 2500 edit scripts (44 022 steps), 2000 selection/clipboard scripts, 3000 Vim scripts, 4100 blocktext and 9600 helper inputs, no difference but those the tests list with their reasons (19 edit, 5 selection and 14 Vim scripts, 64 block moves) | byte offsets (R5; the facade maps UTF-16), never inside a character; rendered links, Vim's marks and jumps and UTF-16 limits stay in units; typed results for `QVariantMap`s; the clipboard a per-thread trait; events instead of signals, timers driven by the host. Not copied: an edit that moves blocks can leave the note reading back as another outline than the one shown (`BlockDocument`'s `keep_outline`; in the C++ a block move's plan could so end with a step that changes nothing, 8 of the oracle's 1903 plans). Nor (UTF-8 cannot hold it): `plainTextOf` cut at its limit can keep a lone high surrogate before the "…" |
| `brulion-app-content` | `src/app/content`'s logic (Phase 7's second area): the list models of the content views — journal days, All pages, tags, search (notes and attachments, by meaning), grouped references (backlinks, tag blocks, unlinked mentions turned into links), history (local, GitHub, server), the AI conversations' list and messages, the outline —, `PageTools` and `contentutil`; the notebook as the `ContentHost` trait over the real `VaultIndex`, signals as `ModelEvent`s, timers driven by the host | 53 of the 90 test functions of this logic of `tests/app/content` (`util` 10/10 with every row, `models` 34/38, `chat` 9/42), each model's events followed by a `ViewMirror`, + property tests (unique, sorted, equal to a fresh build); not ported: the workspace's turns, attachments' text, semantic index, extensions' macros, `renderParts` | highlight positions are byte offsets of characters (R5); a remote history version arrives with the refresh; chat messages' rich text is the host's `MessageRenderer` |
| `brulion-app-code` | `src/app/gitpanel`, `src/app/codefiles` and `src/core/gitcli`'s `Client` (Phase 7's fourth area, complete): `gitdiffrows`, the Myers diff, `CodeGit` whole (pure rules + full async controller: coalesced refreshes, FIFO action queue, diffs/patches/AI PR questions, comparisons, branches, worktrees, checkpoints, files/hunks/lines, merges/rebases/stashes, quiet fetch, watcher/timer `CodeGitEvent`s); complete `GitClient` (`gitclient` including temp-index untracked line counts, `gitfiles` with `discard`/`resolve`/hunks/lines, `gitcheckpoints` with `checkpoint`/`restore`/`revert_between`, `gitops` with operations/stashes/`clone_repository`/`repository_list`); `FileIndexCache` / `CodeFileIndex`, `CodeFileDocument`, `CodeFileTable`, `CodeSearch`, `CodeFiles`' helpers and `CodeHighlighter`'s logic; host via `CodeFs` / `DocServices` / `Background` and `Runner` over `brulion-host`'s `Spawner` (R7), signals as events | 12/12 of `tst_gitdiffrows`, 18/18 of `tst_codefiles_app` (over fakes), 4 of `tst_uihelpers`' diff tests, 37/37 of `tst_codegit` (`tests/codegit.rs`) and 63/63 of `tst_gitcli_repo` (`tests/gitcli_repo.rs`) over real `git` in isolated temporary repositories (`RealFs` + `TestEnv`, `gh` in-process), + pure panel-rules tests (`codegit_rules.rs`), 30 scripted client tests (`gitclient.rs`) and runner tests (`runner.rs`) | byte offsets (R5); word changes walk characters; ripgrep's matches and clone progress read when the process ends; `commit` `paths` mode passes `-m` and pathspecs on stdin; `GitClient` is `Rc`-cloned (`stop(tag)` or dropping `CodeGit` cancels pending work); the palette as colour text; `tr!` in the C++'s contexts. `brulion-codefiles` gained `language_for_fence` |
| `brulion-app-attachments` | `src/app/attachments` (Phase 7's fifth area): `AttachmentIndexer`, steppable `AttachmentWorker` (text-first + per-page OCR queue, 24-page posts, 16-page PDF leases, 8-page OCR saves, multi-notebook cache pruning), `PageCache` (`QCache{64}`), `PageLookup`, pure helpers (`is_searchable_attachment`, `oriented_box`, `upgraded_record`, `pictures_on`, `document_page_from_ocr`, `ocr_page_pixels`, `page_from_ocr`, `language_names`, `format_cache_size`), `ocrdata`, `pdfsearch` (`match_rects`), `AttachmentSettings` helpers via `tr!`, `AttachmentHost` and `FakeAttachmentHost` | 15/16 of `tst_attachmentindexer` (every UI-free scenario + real `stary.doc`, `slajdy.ppt`, `obrocone.jpg`; omitted: `largePdf` opt-in benchmark), + cache pruning, sync waiting, chunked posting/leases/saves, `PageCache`, `ocrdata`, `pdfsearch`, `settings`, + 9 proptests | no threads or `QTimer` (R7: host-driven timers & `AttachmentWorker::step`); `PdfTextRange` and `PageCache` cost stay in UTF-16 units to match `ocr_char_boxes` and `.bat` records; built-in ISO 639-2 language names and 1024-base cache size formatting without `QLocale`; ZIP-based document extraction delegated to `AttachmentHost` until `brulion-attachments` ports it |
| `brulion-app-extensionviews` | `src/app/extensionviews`'s UI-free logic (Phase 7's sixth area): `ExtensionPageLook` (`from_map`, button/tone/day/QML-twin/chart palettes), part addressing (`part_named`, `PartRecorder`), focus order, keyboard shortcuts (`shortcut_name`, `key_caption`), interactive fields/steppers/sliders/selects/dates/toggles, table/chart/heatmap/month/picture layout and tooltip models, Markdown block/link extraction, `ExtensionPageController` state machine + ARIA snapshot, and Luau-backed `ExtensionViewState` (`same_view_shape`); host through `ExtensionViewSource` / `DateFormatter` (R7), actions and timers as `ViewEvent` / `DeferredModelCall` | 18/18 of `tst_atrament_extensionview` (every `_data()` row, Polish diacritics, real Luau view via `brulion-extensions::Engine`) + 16 unit tests + 13 property tests; not ported: `tst_extensionviews_qml_atrament*` (in-app QML self-tests) | UTF-8 byte offsets in `RenderedLink` (R5); colours parsed from CSS/Qt strings (`parse_color` + `rgb`/`rgba`); zero-delay callbacks flushed via `flush_deferred`; `tr!` in `"ShellExtensionView"` and `"BSpinner"` contexts |
| `brulion-app-terminal` | `src/app/terminal`'s UI-free logic: `shell` (`shelllaunch`), `colors` (palettes, xterm 256, WCAG contrast & `readable_on`, `TerminalPicture`), `shortcuts` (portable key chords), `TerminalSession` (over `brulion-term`, `PtyTransport`, and `brulion-acp::RemoteTerminal`), `TerminalGroup` (`moved_edge`, shares, focus), `TerminalThread` (tabs, splits, restore, focus cycling), `TerminalRegistry` (LRU limits, rekey/notebook events, serial settle queue, Qt JSON layout persistence), and `TerminalView` (grid layout, input/IME/mouse/wheel, selection & clipboard, Ctrl links, find bar, scrollback, `?2026` sync, `chat_block`, frame snapshots); host as `TerminalHost` / `PtyTransport` (`FakeTerminalHost` / `FakePty` in `testing`), signals as events, timers host-driven (R7) | 5/5 of `tst_terminal_shell` (every row) + 1; 38/40 of `tst_terminal` over fakes (`session` 15, `registry` 8, `view` 17; not ported: `tst_terminal_atrament` pixel tests and real QPainter/PTY timing in `viewPaintsAtOddSizes`/`viewFlood`); + 7 `proptest` properties (53 tests total) | `None` for C++ `-1` in `focus_index`/`current_index`/`find_index`; platform rules selected via `TerminalHost::platform()` (Unix/Windows/MacOs); `chat_block` takes `home` explicitly; signals as `take_events()` and timers via `next_timer_ms()`/`run_timers()`; `tr!` in the exact C++ contexts (`%n` replaced directly) |
| `brulion-app-drawing` | `src/app/drawing`'s logic: `DrawingCanvas` whole (tools, input state machine for mouse/stylus/touch/wheel/pinch/palm rejection, strokes, shapes, 11 polygon tools, lasso/box selection, transform handles, styling and selection actions, text & labels, undo/redo, viewport, external three-way merge, snapshots, backdrops), `render` (`Color`, `Affine2D`, `Prepared`, `paper_plan`, `element_draw_commands`, `plan_drawing_render`, `dark_image`), `preview` (drawing & PDF URLs, path safety, fitting, `looks_dark`, `plan_drawing_preview`), `backdrops` (`encode_backdrop`, picture/PDF prep, `DrawingBackdrops` job queue and page helpers), `DrawingHost` / `BackdropHost` and fakes | UI-free logic of `tst_drawingcanvas.cpp` across 5 integration test suites (`canvas_input`, `canvas_document`, `canvas_tools`, `render_and_preview`, `backdrops`) over the `tests/data/drawing/` fixtures and fake hosts, + 6 property tests (`props`); Qt Quick overlay/popup, `QPainter`/`QtSvg` rasterization and timing benchmarks stay C++ | typed structs for `QVariantMap`s (`TextEditRequest`, `SelectionStyleInfo`, `StylePatch`, `PasteResult`, `PdfInfoResult`, `PreparedBackdrop`); signals as events (`CanvasEvent`, `BackdropEvent`); host-driven settle timer and stepped backdrop jobs; `MAX_PASTED_TEXT` in UTF-16 units (R5); `tr!` in `brulion::drawingview::DrawingBackdrops` |
| `brulion-app-navigation` | `src/app/shell`'s UI-free navigation, tabs, command palette, shortcuts, view traits/keeper, folder choices and folder tree (Phase 7 — shared backend for Tauri v2 and Qt): `navigation` (`Route`, `normalize_route`, `same_route`, `folder_chain`, `RouteHistory`), `tabs` (`TabSet` with bar, split pane, detached windows, view state, `brulion-qtjson` `save`/`restore`), `keys` & `shortcutmap` (Qt 6 PortableText chord codec, `ShortcutMap` with scopes, reserved keys, AltGr, conflicts), `commandmodel` (`CommandModel` over `CommandHost`), `viewtraits` (`ViewTraits` over `ViewObject`), `viewkeeper` (`ViewKeeper` over `ViewLoader` with host-driven idle timer), `fuzzy` (`fuzzy_match`, `fuzzy_rank_list`, `shortcut_keys`), `folderchoices`, `foldertreemodel` (`FolderTreeModel` over `FolderTreeHost` with incremental diffs and 80 ms debounce) | 74 tests (65 unit/integration + 9 `proptest`): 20/20 of `tst_tabs`, 12/12 of `tst_shortcutmap`, 4/4 of `tst_viewtraits` (incl. `folderChoices`), 11/11 of `tst_viewkeeper`, UI-free route/history/command-palette tests of `tst_navigation`, and all `FolderTreeModel` tests of `tst_workspace` | routes and view states use `brulion_markdown::Value`; `fuzzy_match` positions are UTF-8 byte offsets (R5); `QKeySequence::PortableText` parsed/formatted in pure Rust; `ViewTraits`/`ViewKeeper` use `Weak<RefCell<dyn ViewObject/ViewLoader>>`; timers and signals are host-driven events (`take_events()`); `tr!` in the C++'s contexts |
| `brulion-app-ui` | `src/app/ui` and `src/app/shell/themepages.*` (Phase 7's fifth area): `palette` (Nocny 2 & classic surfaces, WCAG 2 accent derivation, roles, syntax colours, modal scrim, overrides, `ThemeColors`, CSS custom properties `--brulion-*`, Polish font filter), `themepages` (`ThemePages` over `ThemePagesHost`, `#motyw`/`#theme` listing, swatches, pick/rename/export, `tr!` issues in `"brulion::shell::ThemePages"`), `diff` (Myers diff, unified/split/view rows, word segments, stats, conflict hunks & EOL-preserving resolution, HTML markup), `text` (diacritic folding, fuzzy match/rank, match markup, shortcut caps, hover/find/highlight/icon helpers), `dates` (`DatesHelper` over host clock, natural dates, formatting, recurrence, 42-cell month grids, time normalisation), `memory` (`MemoryPolicy` state machine with explicit monotonic deadlines), `js` (pure string/number/regex/list/map/JSON helpers) | 98 unit/integration tests + 9 property tests (107 total): 20/20 `tst_themepalette` + CSS export; 2/2 `tst_scripting` ThemePages + 3 extra; 39/39 `tst_uihelpers` (17 diff, 12 text, 10 dates) + 2 extra; 15/15 UI-free `tst_memory_policy` + 1 extra; 15/16 `tst_jshelper` (omitting `dateNow`) | byte offsets (R5); JS character slicing counts Unicode scalar values; no global singletons, clocks, or timers (R7); `issue_text` via `tr!` in `"brulion::shell::ThemePages"` (R12) |
| `brulion-app-workspace-ops` | `src/app/shell`'s UI-free workspace operations (Phase 7): `WorkspaceBackups` (schedule, pruning, folder choices, restore plan + safety backup + sliced apply, browser deferred storage), `WorkspaceEncryption` + `EncryptedPageHost` (Meld v1–v3 `.mdenc`, keyring/timeout, CAS + foreign lockout, encrypt/rekey/decrypt, fragments), `WorkspaceReminders` (scheduler lifecycle, missed/upcoming, snooze/complete, hide note text, countdowns, calendar VALARMs), `AutomationController` (`brulion://` dispatch, waiting queue, confirmation, per-notebook keys, prompt links), `ReplaceSession` (debounced scan, rows, ticks, sliced CAS apply, undo), `WritingSession` (inline/block/source AI rewrite/summarize/continue, streaming partials, word diff HTML), `WorkspaceComments`, `NotebookDictionary`, `CleanupSelection`, `AiReportDraft`; narrow host traits, `Send` background jobs, and signals as events (`take_events()`, R7) | 72 tests: 30 in `tests/backups.rs` (29/29 UI-free of `tst_workspace_backups` + sync-hold/paused), 6/6 of `tst_workspace_encryption` (with `meldfixtures.h` and UTF-8/UTF-16 leak checks), 12 in `tests/automation.rs` (11/11 of `tst_automation` + helpers), 5/5 `WritingSession` tests of `tst_writingsession`, 3/3 of `tst_workspace_comments`, 5/5 of `tst_notebook_dictionary`, 4 unit tests of reminders/replace/cleanup/report draft, + 7 `proptest` property tests | UTF-8 byte offsets (R5); `tr!` in exact C++ `brulion::shell::*` contexts with `%n` plural substitution; `EncryptedPageHost` takes a single `&mut dyn PageFileHost`; background crypto and backup I/O handed to the host as `Send` job enums (`EncryptionJob`, `BackupWorkJob`) with synchronous test helpers |
| `brulion-app-calendars` | `src/app/shell/workspacecalendars`'s UI-free logic: `WorkspaceCalendars` over `brulion-caldav`, `brulion-sync`, `brulion-app-planning`, `brulion-reminders`, `brulion-vault`, `brulion-index` — ICS subscriptions, CalDAV accounts/discovery, sync orchestration, `EventSource` + cached `event_alarms_between` (`as_alarm_source`), event CRUD (single occurrence & series), invitation replies & free/busy, task-page change tracking, CLI inbox watching, `VaultCalendarFiles`, typed row/update/detail structs with `brulion-qtjson` codecs, `tr!` under `"brulion::shell::WorkspaceCalendars"`; host as `CalendarsHost` with in-memory doubles in `fake_host` (R7), signals as `CalendarsEvent` | 10/10 of `tst_workspace_calendars` + 7 integration tests (`automatic`/`notify_changes`/`set_app_active`, account/calendar updates, mass-deletion guard, conflicts, offline/browser CORS/language, `CalendarModel` + `ExtraSource`, `VaultCalendarFiles`/JSON) + Polish `tr!` test + 8 `proptest` properties (26 tests total) | typed structs for `QVariantMap`s (`to_json`/`from_json`); invalid `QTimeZone` is `None`, instants `jiff::Timestamp`, local alarm windows `jiff::ZonedDateTime`; `%n` replaced directly in plural log strings; `teardown()` resets `last_run` and `last_error` |
| `brulion-app-sync` | `src/app/shell`'s sync controllers (Phase 7): `WorkspaceSync` (Nextcloud WebDAV, device-folder sync, Syncthing status & XML discovery, conflicts, mass-deletion & empty-local guards, server versions, hold/release, cancel, shared-folder guard), run history & throttled `LiveSyncView` (`workspacesyncruns.cpp`), E2EE setup / unlock / password change (`workspacesyncencryption.cpp`), `DeviceFolderFirstSync`, and `WorkspaceGitHub` (GitHub, Forgejo/Codeberg, GitLab pull/commit/propose/auto-commit, host API auto-detection, per-server tokens, `open_repository`); host traits `SyncRuntime`, `BackgroundRunner`, `SyncPlatform`, `SettingsStore`, `SecretStore`, `FolderOpener` (R7), signals as events (`take_events()`) | 41 UI-free integration tests porting `tst_workspace_sync` (20), `tst_workspace_sync_encryption` (7, every row), `tst_workspace_github` (9, every host & row), and `tst_nextcloud` (5, every row) over `MemFs` and in-memory WebDAV / Syncthing / GitHub / Forgejo / GitLab servers + 7 `proptest` properties | typed view structs replace `QVariantMap`/`QVariantList`; signals become `SyncEvent` / `FirstSyncEvent` / `GitHubEvent`; `Vault::changed` forwarded explicitly via `on_vault_changed`; `tr!` in `"brulion::shell::WorkspaceSync"` and `"brulion::shell::WorkspaceGitHub"` |
| `brulion-app-workspace` | `src/app/shell/`'s UI-free coordinator and vault-view controllers (Phase 7, 100% pure Rust, no Qt/C++ facade): `Workspace` + `SharedWorkspace` (`EditorHost`), folders/moves/incremental relocation impact, version history/trash/cleanup, cached calendars/day plan/search/backlinks/tags/queries/Dataview/Views/task status & clocks, web pictures + AI picture prep, PDF thumbnails/annotations/drawings/OCR text layer + external-file allow-list, clipboard HTML/Markdown, `WorkspaceCamera`, `WorkspaceGit`, `WorkspaceIntegration`, `WorkspaceAppExtensions`, `CleanupSelection`, and `ReplaceSession`. Skips `folderchoices`/`foldertreemodel` (in `brulion-app-navigation`). Platform services via `WorkspacePlatform`, sibling sub-controllers via `WorkspaceSubsystems`, signals/timers via event enums | 45 integration tests across `tests/{workspace,editor,camera,git,pdf,pictures,wiring}.rs` (UI-free cases of `tst_workspace`, `tst_workspace_editor`, `tst_workspace_camera` 6/6, `tst_workspace_git` 5/5, `tst_workspace_pdf` 8/8, `tst_workspace_pictures` 6/6, `tst_workspace_wiring`) + 7 `proptest` suites in `tests/props.rs` | pure Rust targeting Tauri v2 + WASM + CLI (no Qt facade); `WorkspacePlatform` + 13 narrow subsystem hook traits (`WorkspaceSubsystems`); events drained via `take_events()`; `tr!` in existing C++ contexts; `utf8_complete_prefix` and byte offsets (R5) |
| `brulion-app-extensions` | `src/app/shell`'s extensions, scripting, macros, flashcards, and extension models (Phase 7's fifth area): `WorkspaceExtensions` (built-ins, notebook extension pages & device-local trust/approval, editor-save trust, commands, views, hooks, questions, AI/chat partners, countdown timers & alarms, extension settings, console, `copy_to_notebook`, live code, `brulion.app`), `macros` (cached deferred macro views, export & clipboard substitution, suggestions, template variables, panels, embeddable views), `models` (`ExtensionListModel`, `ExtensionConsoleModel`, `ExtensionFormModel`), `viewmodel` (`ExtensionViewModel`, `ExtensionControlsModel`, Markdown rich/plain rendering, pictures), `scripting` (`AppScripting`, device/notebook settings validation, theme layering, slot activation, live change revert), and `flashcards` (`FlashcardFitter` / `FlashcardFitJob`); host traits (`Clock`, `PictureHost`, `AiPictureLoader`, `NotebookOpener`, `ScriptingHost`) and plain events (R7) | 58 tests across 6 test files: `tst_flashcards` (4/4), `tst_workspace_flashcards` (3/3), `tst_habits` (5/5), `tst_macros` (9/9), `tst_scripting` (12/14 — all UI-free tests), `tst_extensions` (18 consolidated tests covering all UI-free tests over the real sample notebook & 11 sample extensions on `MemFs`), + 7 `proptest` property tests | no Qt/QML/async runtime (R7): timers (`ExtensionTimer`), signals (`take_events()`), AI polling (`poll_ai()`), and FSRS background jobs (`FlashcardFitJob`) are host-driven; plain text from Markdown HTML uses `brulion_markdown::rendered_text_from_html` instead of `QTextDocumentFragment`; `tr!` uses exact C++ contexts |
| `brulion-app-io` | `src/app/io`: all UI-free IO controllers and helpers — `ConflictResolver` (`pick_merge_base`, `merge_hunks_for_view`, text/Excalidraw/JSON Canvas/binary conflicts), `ExportController` (`select_export_files`, all formats + password-protected HTML, web pictures, saving, printing), `FileGatherer` + `DocumentProvider`/`PickCollector`, `ImportController` + `importtexts` (19 importers) + `importcsv`, `MsTodoImport`, `TokenImport` + `ImportAttachments`, `PublishController`, `NextcloudSetup` + `SyncthingSetup` (validation, WebDAV probes, `.stignore`), `SyncRunInfo` + `IoLists`, and UI-free `IoSelfTest` over R7 host traits; `tr!` in `brulion::ioviews::*` contexts | ports of `tst_appio_conflicts`, `tst_appio_export`, `tst_appio_pageexport`, `tst_appio_import`, `tst_appio_mstodo`, `tst_appio_cloudimport`, `tst_appio_publish`, `tst_appio_syncsetup`, `tst_appio_syncviews`, `IoSelfTest`, + 10 property tests across 8 integration test files (`tests/*.rs`) | `ioqml.h`, `QObject` wrappers, native/SAF file pickers, OS print dialogs, and QML visual-tree self-test steps stay in the host shell; async work runs over lent `Http`/`HttpTransport`/`Post`/`Clock` with `poll()`/`step()`/`take_events()` |
| `brulion-dataview` | `dataview`: the whole module — the Dataview Query Language (lexer, parser with its depth and nesting limits, `parse_query`), `run_query` (FROM sources, WHERE, SORT, GROUP BY, FLATTEN, LIMIT, the four query types, the result's cells as Markdown), the expression evaluator with Dataview's ordering, equality and truthiness, its 60 functions, the page / file / attachment / task objects (frontmatter and `key:: value` fields), standalone expressions (`parse_expression`, `Evaluator`) in Dataview and in Obsidian Bases' syntax (its parser and 70 `b:` built-ins), inline queries (`evaluate_inline`, `is_calendar_query`), the value, step and result limits | every test function of the 3 `tst_dataview*` files (45) with every `_data()` row, in 45 Rust tests, + 3 property tests (the parsers and the evaluator on any text); C++ oracle (`tests/qt_oracle.txt.gz`, Europe/Warsaw): 300 sessions of generated notebooks (Polish, emoji, frontmatter of every kind, inline fields, tasks, links, journals, attachments) asking 15 447 things — 3 929 queries (some mutated), 7 942 Dataview and Bases expressions (value, Markdown, plain text, property, formulas), 1 964 inline queries, 602 CALENDAR tests, and the edge cases (DST gaps and overlaps, limits, odd numbers, surrogate pairs) — no difference; 8 000 sessions of other seeds (380 000 items) differ only in `date(text, format)` (below) | byte offsets (R5) with Qt's UTF-16 lengths kept for `length()` and the limits; objects are handed the run's `Context` instead of holding it; errors are values (`Msg`, translated through the host's `Translate`: R12); `Options::now`, `time_zone` and `random` come from the host (R7); dates are a wall-clock time or an instant, resolved in the run's zone when read (as a local `QDateTime` does when made); lone surrogates cannot reach Rust (a cut or reversal inside a pair drops the half, as `toUtf8()` shows the C++'s); dates beyond jiff's ±9999 years are null; `date(text, format)` reads date-only formats with `brulion-dates`' `parse_date` (either name form for `MMM`/`MMMM`, no sign before a year — `QLocale::toDateTime` differs on such texts) and time fields strictly; sorts with a comparator that is no order (a lambda's) and lambdas' order by address may differ; steps of comparisons differ |
| `brulion-views` | `views`: the whole module — views of a query's results (`build_query_view`: default and written columns with their edit types and sort keys, cells of built-ins, page and block properties and Dataview formulas, covers, boards with their groups and drops, calendars with their grid, summaries, the new row), `summarize`, the pure edits (`apply_row_edit` of page and block properties and task fields, `move_edit`, `date_edit`, `new_page_content`, `new_task_lines`, `set_query_option`, `query_list`, `column_names`), Obsidian Bases (`parse_base` with its filters, formulas in dependency order, display names, custom summaries and views; `run_base`; `set_base_view_order` / `set_base_view_sort` writing the YAML back byte for byte, verified by reading it) | 35/35 (tst_views 13, tst_views_edits 7 with every `_data()` row, tst_views_bases 12 over the same `.base` fixtures, tst_views_perf 3) + 6 property tests (write-backs read back as asked and leave the other views, an option set is the query's one, an edit that changes nothing or is refused keeps the note byte for byte, no panic on any base, edit or summary); C++ oracle (`tests/oracle/`, `tests/qt_oracle.txt.gz`, Europe/Warsaw): 300 sessions of generated notebooks (Polish, emoji, YAML and Logseq properties, tasks with every date and priority, block properties, covers, journals, attachments, CRLF) asking 5 251 things — 1 062 query views (some mutated; 680 built: every column, row, cell value, group and new row, with ~5 900 board moves and calendar days applied to the notes and ~10 200 new pages and tasks), 594 bases (the base read and its view run, with their edits), 1 188 `.base` write-backs, 608 summaries, 1 044 row edits, 455 query-text options, 300 query lists — no difference; 5 000 sessions of other seeds (88 000 items, 79 500 rows) no difference either. `tst_views_perf` (x86-64, medians; C++ Release, Rust release): three property filters and a property sort over 4 000 notes 5 ms C++ / 8 ms Rust (`brulion-index`'s `run_query`), a `QueryCache` after one edit 1.0 ms / 0.035 ms (a full run 6–7 / 5–6 ms), a board of 4 000 notes 15 / 14 ms, a base over 4 000 notes 60 / 30 ms | indices `Option<usize>` for the C++'s -1, dates `Option<Date>` for an invalid `QDate`, a query's offsets in bytes (R5); a cell's `QVariant` is `brulion_markdown::Value`; texts translated through the host's `Translate` (`ViewOptions::translate`, a parameter of `apply_row_edit` and `parse_base`: R12) and local times read in `ViewOptions::time_zone` (R7); maps of a base's YAML and a note's properties iterate in UTF-8 order (the C++'s `QMap` in UTF-16: different only between keys with U+E000…U+FFFF and keys above U+FFFF); where the C++'s `Value::map` / `Value::list` throws past Dataview's value limits out of `runBase` (an uncaught exception: formulas of a row together too large, a custom summary's values too large), the value is null here; lone surrogates cannot reach Rust (a base's list read from a string with a character above U+FFFF: two nulls for its two halves) |
| `brulion-cli` | `cli`'s framework (Phase 6): `args` (the parser, `checkArguments`), `registry` (183 descriptors generated from the C++ by `tools/gen_registry.py`, usage, help, JSON Schema, completion), `output` (envelope, text, terminal-safe text, unified diffs), `context` and `execute` (the run's context, a call's helpers, the policy, exit codes), `run`, `mcp` (JSON-RPC over stdio, both protocol eras, the tools offered by policy), the commands that need no notebook (`version`, `help`, `schema`, `completion`, `init`, `date parse`, `calc`), part 1 (`commands_pages`, `commands_journal`, `commands_index`, `commands_tasks`), part 2 (`comment list|add`, `card fit`, `calc page`, `block link`, `history list|show|restore`), and part 3 (33 commands: extension-backed `card list|due|show|review|grade|notes|review-note|stats`, `habit list|set|tick|skip`, `gym volume|weights|weigh|exercises|exercise`, `extension docs|list|show|check|run|eval|write|diff|settings|copy` over `brulion-extensions`; `uri build|parse|run|open` over `brulion-automation`; `clip save|host|install|uninstall|status|manifest` and the native messaging host over `brulion-clipper` with a synchronous `std::net::TcpStream` HTTP/1.1 `PictureHttp` driver); the settings file behind a trait (`Settings`, including `recent_vaults`); binary `brulion-cli-rs` | 10/10 of `tst_cli_args` (every row) + 38 tests of the envelope, text output, the run, MCP, the context (including `documentation_of_either_language_is_no_notebook` and `outside_folder_links_as_the_app`) and six properties + 37 process tests of `tst_cli_process`'s rows (including `card_notes`, `cards_list_due_show_review_stats`, `habits`, `gym`, `obsidian_vault_settings`, `search_attachments`, `search_semantic`, `extensions_for_agents`, `extension_macros`, `extensions_approved_settings_and_copies`, `uri_commands`) + 10 tests of `tst_cli_clip` (`tests/clip.rs`) + table tests of the commands' helpers | no Qt: `version`'s `qt` is "" and its plugins `found: false`; UTF-16 positions of `date parse` converted from bytes; `--profile` through the context, not the process's environment; texts English: the CLI sets no translator and the built-in catalog has no rows of `brulion::cli` yet (R12); the index is read on one thread; `info`'s `gui.running` is false and `uri open` answers `app_not_running` until `brulion-ipc` lands; `search --semantic` unavailable; `clip save` picture download supports `http://` and `data:` (`https://` awaits a TLS transport); remaining `not_ported`: `calendar …` (`brulion-caldav`), `import` (`brulion-io` full merge), `publish` (`brulion-publish`), `app …` (`brulion-ipc`) and the HTTPS servers (`mcp serve`, `acp …`) |
| `brulion-cli-serve` | `cli`'s server, daemon, OAuth, webhook, sync and ACP remote host subsystems (Phase 6): `host` (narrow R7 `StateFs`/`StdStateFs`/`MemStateFs`, `SystemClock`, `LogSink`), `http` (strict RFC 9112 HTTP/1.1 `RequestParser`, `Headers`, `Response`, pure byte-level `Server` state machine with limits/timeouts/keep-alive/100-continue), `oauth` (PBKDF2-HMAC-SHA256, PKCE S256, `base64url`, constant-time comparisons, atomic `Store`), `authserver` (OAuth 2.1 + RFC 9728/8414/7591/8707/9207/7009 + Client ID Metadata Documents + SSRF/public-IP guards + owner sign-in/consent HTML pages), `mcpremote` (Streamable HTTP + OAuth remote MCP server across both protocol eras, TLS hot-reload seam `TlsLoader`, `DispatcherBackend`, companion `set_remote_password`/`list_remote_clients`/`revoke_remote_clients`), `hooks` (`brulion-webhook` HTTP relay `HookRelay` + grant validation), `hostsync` (periodic/coalesced Nextcloud sync scheduler `HostSync` + `SyncRunner`), `acp::trust` (`TailnetTrust` + `WhoisLookup`/`LocalApiWhois`), `acp::devices` (`AcpDevices` multi-device snapshot/watch/inbox/relay), `acp::terminals` (`AcpTerminals` + `PtyFactory`/`PtyProcess`), `acp::usage` (`run_acp_usage` over `brulion-agentusage`/`brulion-agentlimits`), `acp::agent` (`AcpAgent` running `asystent.luau` over `brulion-extensions::Engine`, `brulion-ai::Client`, `brulion-acp::Connection`, `ai_settings_of_app`/`ai_problem_for_cli`), and `acp::host` (`AcpHost` pairing/QR, streams, kept turns, waiting permission questions, `fs/*`, `terminal/*`, browser CORS/PNA, `SyncHook`, `_brulion/app` `ControlServer` tunnel, `chats/*` relay via `AsyncControlClient`, Code mode projects/worktrees/git/terminals/checkpoints + `acp_pair`/`acp_clients`/`acp_grant`/`acp_revoke`); user texts through `tr!` in context `brulion::cli` | 65 tests across 8 integration test files (`http_and_oauth` 14, `remote_mcp` 13, `hooks_and_sync` 3, `acp_trust` 8, `acp_usage` 2, `acp_agent` 6, `acp_host` 10, `props` 9) porting `tst_cli_http`, `tst_cli_remote_mcp`, `tst_cli_process::appHooks`, `tst_cli_acp_trust`, `tst_cli_acp_usage`, `tst_cli_acp_agent`, and `tst_cli_acp_host` (including `cancel_while_checkpointing`, TLS hot-reload, codeless tailnet pairing, and companion commands) + 9 `proptest` property tests | pure R7 state machines with zero Qt and zero async runtime: OS TCP/TLS sockets, child processes (`AgentSpawner`/`CommandSpawner`), PTYs (`PtyFactory`), git/gh (`GitBackend`), Nextcloud sync (`SyncHook`/`SyncRunner`), Tailscale LocalAPI (`WhoisLookup`), metadata fetch (`MetadataFetcher`), and IPC sockets (`brulion-ipc`) sit behind narrow traits; single-threaded `FsHandle` (`Rc<RefCell<dyn StateFs>>`) and `ClockHandle` (`Arc<dyn Clock>`); `tr!` in context `brulion::cli` |

| `brulion-reminders` | `reminders`: the whole module — `upcoming_notifications` / `notifications_between` (one-off reminders, 🔁 series and a recurring task's reminders at their distance to its due date, bare bullets taking their parent's text and task, titles as plain text elided to 120 UTF-16 units, bodies with the due date, ids and native ids), `NotificationCache`, `merge_notifications`, `without_note_text`, `calendar_items` and `CalendarCache` (linear in the reminders of one block: the items share the block's title, `SharedText`, as `QString` does, and the reminders are borrowed, never copied with the block's text), `day_plan`, `snooze_reminder` (the token rewritten in place or a one-off child bullet under a series, byte for byte), and `ReminderScheduler`'s logic without its timers (R7: the host keeps the debounce, the hourly re-plan, the precise fire timer at `next_fire_time()` and the heartbeat, calling `refresh` / `check_now` / `heartbeat(monotonic ms)`; the scheduler says what goes to the sink, what fires, what was missed, and keeps `reminders/lastSeen`, `handled`, `missed` in the `LocalStore` as the C++ writes them) | 92/92 test functions of the 6 `tst_reminders_*` files (notifications 34, calendar 12, day plan 3, snooze 8, caches 4, scheduler 31 — the Qt timers played by the test as the host) with every `_data()` row but the 7 of an invalid `QDate`/`QDateTime` or a negative line (no counterpart), + 3 property tests; C++ oracle (`tests/oracle/`, `tests/qt_oracle.txt.gz`, Europe/Warsaw): 400 sessions of generated notebooks (tasks of every status, alarms, `(@…)`, series with valid and invalid rules, bare and nested bullets, Logseq planning, links, emphasis, code, CRLF) asking 1 223 things around the changes of time (2026-03-29, 2026-10-25), month ends and leap days — upcoming notifications and windows (every field, instants to the millisecond), calendars, day plans, snoozes, plain-text titles and 190 scheduler runs (clock steps over nights of a change of time, checks, refreshes, restarts, edits, settings, dismissals; the sink's sets, shown and missed notifications, next fire times, signals and the store's JSON) — no difference; 20 000 sessions of other seeds (59 997 items) no difference either | times are `jiff::ZonedDateTime`s in the local zone, the index's (`VaultIndex::time_zone`; equality by instant, as `QDateTime`); a wall-clock time resolves as a local `QDateTime` does (a gap: later, an overlap: the earlier; `addDays` back relative to after the change, as Qt's `massageAdjustedDateTime`); `None` for the C++'s -1 task line; the clock injected, signals as events taken after a call — so a host cannot stop the scheduler inside `fired()` half-way through a batch (the C++'s `stopFromFiredSlot`): it stops after it; the index, sink and store lent to every call (`SchedulerEnv`; no index: the C++'s destroyed one); the host calls `stop` before dropping it (the C++ destructor does) |
| `brulion-attachments` | `attachments`: the whole module — `record` (the cache's `.bat` file written and read byte for byte, one page or the header alone through `Read + Seek`, `ocr_char_boxes`, `join_ocr_words`), `manifest` (the `.manifest` file, SHA-256 of a file in 1 MiB chunks, the file names), `AttachmentSearch` (a page per document and one for the name over `brulion-index`'s `SearchIndex`, one hit per file, excerpts and the viewer's search text measured in UTF-16 units as the C++), `parse_search_filters`, the formats and `document_record`, the extractors without an archive (RTF, the compound file / OLE2 reader, DOC and PPT), and the ZIP-based document formats (`zipdoc`: DOCX, PPTX, XLSX, ODT, ODS, ODP, EPUB over `flate2` / `miniz_oxide` and `brulion-qxml` with central directory, deflate ratio, per-part / total-unpacked / text / picture budgets and DTD entity guards) plus `read_document_picture`; `brulion-qxml` gained attribute local names and namespace URIs (`Attribute::name`, `Attribute::namespace_uri`), `set_entity_expansion_limit` and `has_entity_declarations` | 81 of 81 `tst_attachments` + `tst_documenttext` functions (`tst_attachments` 19/19 with every row; `tst_documenttext` 62/62 — 11 of names, RTF, DOC and PPT in `tests/binary.rs` + all 51 ZIP format, picture, limit, hostile archive / entity, record and search tests in `tests/zipdoc.rs`, every row) + 5 property tests over untrusted bytes (records, manifests, RTF under its limit, random compound files, damaged DOC files in bounded time, excerpts); C++ oracle (`tests/oracle/`, `tests/qt_oracle.txt.gz`): 400 sessions asking 1 580 things — records encoded from generated specs byte for byte and decoded after random damage and cuts (whole, header, pages 1–3, a page through a reader), manifests the same, filters, excerpts, the viewer's search text, searches of generated notebooks with every hit's fields, and the text of generated and damaged RTF, DOC and PPT files (compound files built by the generator, LibreOffice's fixtures, cut and damaged, under random limits) — no difference; 5 000 sessions of other seeds (20 056 items: 2 455 manifests, 4 729 records, 2 431 searches, 4 573 documents) no difference either | texts are UTF-8; an OCR word's range and every limit stay in UTF-16 units as the files keep them and the C++ counts them; a lone surrogate (a `\uN` of RTF, a cut pair) is dropped when text leaves a function, as Qt's `toUtf8` drops it — RTF's pages are counted with them first (the oracle found it); the device is `Read + Seek`; `Scopes` is a `u8` of bits; `AttachmentSearch::paths` sorted (the C++'s `QHash` order); hits' page texts through `Option<&dyn Fn>` |
| `brulion-sync` (parts 1–3: the pure parts, the engine, the WebDAV client over an HTTP seam and the transports; what is Qt's — the network stack, a worker thread, `QLockFile`, the logger's lines — is the host's) | `sync`: `diff` (Myers with the work budget, diff3 regions), `merge` (`merge3` with the union, beside-a-change and card rules, `mergeJson3`, `mergeWordSet3`), `cardmerge`, `conflicts` (Brulion's and Syncthing's conflict copies), `errors`, `synctypes` (`SyncFileState`'s JSON), `url`, `davxml` (multistatus read on `brulion-qxml` and written, HTTP dates), `synchistory` (its JSON byte for byte; `SyncHistory` owns its `LocalStore`), `encryption`, `encryptionkeys` (the key file, byte for byte with the same random bytes) and `encryptingtransport`'s framing (request URLs, Destination, listings, bodies, `StreamedDownload`; the HTTP transport around it is the host's); part 2: the engine with no I/O of its own — `syncengine` (`plan_sync`, `group_by_case`, the state/base/folder/rename keys in the `LocalStore`, the rename journal from the vault's changes), `syncrun` (the run's phases, the empty-side and mass-deletion guards, per-path sync, staged downloads above `stream_above`, uploads read as they are sent, merges of notes, drawings, canvases, the config and the dictionary, conflict copies), `syncfolders` (folder moves and renames both ways), `pool` (the bounded job pool), `scheduler` (`SyncScheduler` over the host's `SchedulerTimers`, back-off, the stall watchdog, holds, confirmations), over the `Remote` trait (the WebDAV client's operations, answered by callbacks never inside the call) and the host's posted event loop and clocks; part 3 (R7: the network is lent, answered by callbacks the host posts): `http` (`HttpTransport` — requests with a body read as it is sent and an answer handed to a sink in pieces, `HttpAbort`, `is_same_server`, `HostTransport` over `brulion-host`'s `Http`), `request` (`send_request`: once, from the loop, the answer's size limit), `webdavclient` (`WebDavClient` implementing `Remote`: list with the pool and its limits, stat, get into a sink, put with the parents made and retried, put from a source, delete, MOVE, one folder's listing, mkdirs, the base, versions, the connection test, the server's NFD spellings kept, exchanges and the log lines of `brulion.net` through sinks), `folderstorage` (`FolderStorage`, `LocalFolderStorage` over `std::fs` writing through a temporary file) and `foldertransport` (`FolderDavTransport`: a folder of the device answering as a WebDAV server), `syncthing` (the REST client and `normalize_fs_path`, `guess_home`, `find_folder_for_path`, the `.stignore`), and `EncryptingTransport` (the encrypted layer as a transport) | 122/137 of the files it covers (tst_sync_diff 12, tst_sync_merge 22, tst_sync_cardmerge 7, tst_sync_url 23 of 29 — the 6 of the job pool wait for the engine —, tst_sync_xml 16, tst_sync_history 12, tst_sync_encryption 15, tst_sync_encryption_keys 11, tst_sync_encrypted 13 of 13: 4 on the framing here, the rest over the layer as a transport and devices in `tests/encrypted_devices.rs`); Part 2 over an in-memory server and `MemFs` devices (`tests/common/engine.rs`): tst_sync_engine 60 of 62, tst_sync_folders 60 of 63 (the four rows of the client's own requests — MOVE, one folder's listing, mkdirs, an entry the client cannot name — and the NFD folder's move are in `tests/client_rows.rs`; `caseOnlyFolderRenamedOnBothSides` needs case-insensitive storage, `renameHereRefusedFallsBack` real permissions and `folderChangesReachTheEventLog` the C++ log: not ported), tst_sync_massdelete 9/9, tst_sync_devices 37 of 37 (the NFD-spelled folder's in `tests/client_rows.rs`), tst_sync_scheduler 39 of 40 (`worksWithTheDefaultTimers`: the timers are the host's) + the log sink, tst_sync_streamed 8/8 (the full disk is `MemFs` failing its syncs), tst_sync_secrets' engine part (reports, the history's JSON, the scheduler's status) and the client's lines (`the_clients_log_lines_carry_no_password_typed_into_the_address`; the ring, the files and stderr of the logger wait for the logger's bridge and the engine's log lines), the url file's 6 job-pool rows. Part 3 over the fake WebDAV server as an `HttpTransport` (`tests/common/fakeserver.rs`; answers after a number of loop turns, a time limit met by a method's virtual milliseconds) and real folders (`TempDir`): tst_sync_webdav 59 of 71 (the 12 `NetworkHttpTransport…` rows are Qt's network stack: the host's; its pure parts — `is_same_server`'s 17 rows, the body limit and the oversized answer — and the client over the host's `Http` are ported) + 8 Rust-only rows (the host transport's mapping, `send_request`'s size limit, `HttpAbort`, no transport, an upload read whole where the transport does not stream, the log without the password, and two properties: a Polish name and bytes put are got, listed and sized — 300 cases —, an address is its own server); tst_sync_folder 30 of 34 (the four rows of the worker thread are the host's) + 3 Rust-only (the loop's order, a transport without a folder, a property: any name and bytes put to a folder are got with the same ETag — 100 cases); tst_sync_syncthing 18/18 + 3 properties (a normalised path is normal, a completion is a percentage, the folder found contains the path — 2000 cases each); tst_sync_processes 3 of 4 (the lock of a dead process is taken over by `QLockFile`: the host's; a lock that cannot be made is its row) + 1; tst_sync_encrypted's 9 device rows and the layer's 4 over a canned inner transport. Engine property tests: 600 cases per run (20 000 checked once) of two devices with random writes, appends, deletions and binary files on both and on the server — both converge on the server's files, no written line or binary is lost, a further sync changes nothing — and the mass-deletion guard on 12–30 files. Property tests (3000 cases each: merge3(base, a, a) = a and one-sided changes taken, a clean merge drops no added line and makes none up, a conflict keeps local's side, unions keep every line, encrypted names/paths/files round-trip in pieces). Oracle: 16 048 records (part 2 added 1200 engine plans — generated local/remote/known/changed facts of case-clashing Polish paths sorted, grouped by case and planned as the run does —, 344 syncable/text paths, 312 strict UTF-8 decodings; before it 14 192 (`tests/qt_oracle.txt.gz`; 4000 merges of generated Polish notes with LF/CRLF/lone CR/no final newline and flashcards, 800 each of diff3/union/card states/card keys, 400 JSON, word-set and history/state JSON, 800 conflict names, 1200 multistatus documents (malformed too), 300 each of HTTP dates, status lines, ETags, URL/href/relative paths, Nextcloud URLs, request URLs and listings of the encrypted layer, 200 encrypted names and files, 12 key files) answered as the C++ answers them, seeds 2026 and 7) | byte offsets (R5); a flashcard review time without a zone is read as UTC (the C++: the system's zone; Spaced Repetition and Logseq write "Z"); `conflict_stamp` takes the local wall-clock time; `parse_multistatus`'s error text names the XML error's kind, not Qt's message; times are `IsoDateTime` (wall clock as written), `SyncHistory` owns its store and `clear()` says whether anything changed (no Qt signal); `http_date` for years 1 … 9999; the engine: listeners instead of signals, the host calls `dependency_destroyed()` where a QPointer would turn null and `on_vault_changed()` with the vault's changes; the engine and the scheduler write no log lines but the scheduler's (a sink, `on_log`), the per-run log lines of `syncrun` wait for the logger's bridge; part 3: the time limit of a request is the transport's (`timeout_ms` of the host's request), where the C++ also armed a timer of its own; `NetworkHttpTransport` (redirects only to the same server, proxies, certificates, the body limit while the body arrives), the folder transport's worker thread and `QLockFile` are the host's; `brulion-host`'s `HttpCallback` is not `Send` (the core's state lives on the host's main thread) and `Http` has no streaming — `HostTransport` sends whole bodies, a host that streams implements `HttpTransport` itself; an upload source's size is checked while it is read (Cancelled, "changed its size"), not by `size()` beforehand; the clients log through sinks and read a monotonic clock in ms (no `QLoggingCategory`, no `QElapsedTimer`); `brulion-qurl` has `Url::to_string_removing`; `EncryptingTransport` hands pieces of the transport's size (256 KiB) to a sink where `encryptingtransport::STREAM_PIECE_BYTES` (the framing's) is 64 KiB; `SyncStatus` times are ms of the host's clock (`last_sync` the clock at the run's end, the C++ the report's finish time); the scheduler's online check is injected or reported (`network_online`/`network_offline`), no `QNetworkInformation` |
| `brulion-acp` | `acp`: the whole module — the Agent Client Protocol's client (`acp.h`: prompt blocks, session options, `Connection` (JSON-RPC over lines), `TurnState`, `SessionInfo`, questions with their diffs and plans, tool input in words, `Client` with its handshake, sessions, turns, cancel, sign-in, resume, options, extension methods), `models` (the model picker's rows), `remote` (the host's API over HTTP: address, pairing, info, turns, `RemoteStream` with its batches, retries and end), `hostoffer` (the agents a computer offers in `config.json`), `apptunnel` (`_brulion/app` calls), `codehost` (projects, worktrees, `_meta` of a thread's session, checkpoints, changes, diffs, git requests), `appchats` (the app's conversations followed from a device), `remoteterminal` (the host's `TerminalBacklog`, `RemoteTerminal`), `devices` (scopes, connections, publications, inbox); the HTTP over `brulion-host`'s `Http` and `Clock` (the agent's process stays the app's); `brulion-qurl` grew `QUrl`'s setters of the path, query and fragment and a small `QUrlQuery` (with `encode_query_value`, moved from `brulion-tailscale`) | 125/125 of the 9 `tst_acp*` files with every `_data()` row (tst_acp 28, appchats 19, apptunnel 8, codehost 14, devices 16, hostoffer 6, models 8, remote 18, remoteterminal 8; two adapted where a signal's handler acted inside the signal), + 5 differences tests + 9 property tests (readers never panic and keep their bounds, lines read the same however cut) + tests of `text_lines` and `keep_last` (the C++ has none) | signals are events (`take_events`) and timers state the host drives (`run_timers`; `Client`'s look at the agent's own turns too, its clock lent by `set_clock`); callbacks of requests are tags (`Connection`); one thread (R7: the host's callbacks run on its main thread): `HttpHandle` is an `Rc<dyn Http>`, a stream's and a terminal's state a `RefCell` behind an `Rc`, the requests' callbacks are not `Send`; requests that wait when a connection closes, options a turn asks for and sessions are in the order of their ids/keys (the C++'s `QHash`es have none); an address in a request is the encoded text, no limit of the answer's size; a device's time is ms since the epoch and a text without a zone is UTC; `isAbsolutePath` is "starts with `/`", `QDir::home()` is `$HOME`; a consumer that stops a stream while it takes events finds the next poll on its way; lone surrogates cannot reach Rust (the crate's documentation lists the rest) |
| `brulion-notebook` | `notebook`: the whole module — `capture` (`build_capture_line`), `journals` and `periodicnotes` (where a day's, a week's or a month's note is, its text from the template, created once and never over a note another program wrote; `append_block`, `block_from_text`), `embeds`, `itemref` (`ItemRef`, `resolve`), `links` (`page_link_target`, `copied_link`, `block_links`), `cleanup` (`unreferenced_files`), `tasktools`, `reviewlog`, `pages` (new pages and folders, `relocate` with the index's plan: every link and tag keeps its target, special folders rebase `.brulion/config.json`, `rename_*`, `move_path`, `delete_path`), `replace` (`plan_replace`, `ReplaceScan` on the host's threads, `apply_replace`, `undo_replaced_file`), `share` (the platform's JSON, the share target's query, `compose_shared_text`, `page_for_opened_file`, decoding, titles), `json` (the CLI's and the app's JSON of tasks, blocks, query results, hits, calendar items, notifications, settings), `views` (`run_view`, `view_text`), `indexloader` (`IndexLoader`: workers on the host's `WorkerPool`, merged in slices, notes from the index cache), `indexcachekeeper` (`IndexCacheKeeper`, `index_cache_budget`), `searchpump` and `session` (`Notebook`: lazy index following the vault, the device's lock file, compare-and-swap `edit` with History, `device_state_path`, the documentation notebooks' folders) | 129/129 test functions of the 15 `tst_notebook_*` files with every `_data()` row but those of an invalid `QDate` (journalFileFor / ensureJournal / periodic notes: a `Date` is always valid), over `MemFs` (the loader's, the keeper's and the session's on threads of `std::thread`, the keeper's timers played by the test), + property tests (the parsers and the pure edits on any text: no panic, round trips) | one `VaultConfig` of the C++ is two here (`brulion_vault::config::VaultConfig` for the settings, `brulion_markdown::VaultConfig` for the dialect: `dialect_config`); `-1` lines are `None` (the JSON still writes -1 for a title-only hit); a `QDate` that may be invalid is a valid `Date`, a missing `now` of `build_capture_line` is `None`; `now` is a `Now`, and the zone `resolve`, `ViewRequest` and `Notebook` need is passed in (R7); the vault is `&mut` where the C++'s is `const` (`exists`, `stat` settle writes); positions are bytes but a replace hit's context is cut at the C++'s 40 and 70 UTF-16 units; signals are events (`LoaderEvent`, `KeeperEvent`, the vault's events through `Notebook::take_host_events`) and the timers are the host's; the loader's and the scan's workers are jobs the host's `WorkerPool` runs, told to the owner through a `Waker`; the full-text index of a threaded load is assembled on the owner's thread at the end (the C++'s builder thread), and the index's own background upkeep is a `SearchPump` the host calls; `QLockFile` is a lock file made through `VaultFs` with the process id (a dead process's is taken over: `std_process_alive` reads `/proc`, other platforms assume alive); the cache's identity takes the Unicode tables' and the app's versions as options; the keeper's two log lines are its `Saved` / `SaveFailed` events; `openedFilesShare` takes a Windows drive path as absolute everywhere and keeps Unix's `toLocalFile`; `keep_device_state_private` is `std::fs` (mode 0700 on Unix); lone surrogates cannot reach Rust |
| `brulion-automation` | `automation`: the whole module — `uri` (`parse_uri`, `build_uri`, `redacted_uri`, `with_query`, the limits), `policy` (`access_of`, `decide`, `key_matches` in constant time, `KeyStore` over `secrets/automation-keys.json` written like `QSaveFile`, owner-only), `edits` (`insert_block` at the end or the start of a page, a heading's section or a block's children with every other byte kept; `build_task`, `day_of`), `plan` (`plan` → `Plan` for a notebook's `Vault` and `VaultIndex`, `planned`, `execute` through a `Writer` — `NotebookWriter` over the headless `Notebook` —, `Outcome` JSON and callback parameters, `match_notebook`), `chatlink` (`clean_prompt`, `chat_link_uri`) | 39/39 test functions of the 5 `tst_automation_*` files (uri 10, policy 8, edits 5, plan 10, chatlink 6) with every `_data()` row, plan's over a notebook in `MemFs`, + property tests (any address parses without a panic, built addresses read back, a prompt cleaned once is clean, a key matches in any spelling, the end of a page keeps every line) | lines and invalid days are `None` (the C++'s -1 and invalid `QDate`/`DateSpec`); `planned` returns a `Result`; `Context::now` is a `Now`; `plan` takes `&mut Vault` + `&VaultIndex` (`Notebook::vault_and_index()` added for it); an empty `folder=` is the root; the Unicode category of hidden characters is the `unicode-properties` crate's (Unicode 16, Qt 6.12's is 17); `QDir::homePath()` is `HOME`/`USERPROFILE`; the key file is written through a temporary file next to it |
| `brulion-backup` | `backup`: the whole module — `backup` (names `Brulion-<notebook>-yyyy-MM-dd-HHmmss.zip` and their time back, the manifest in the ZIP's comment, `list_backups`, `backups_to_prune` / `prune_backups`, `remove_stale_partials`, `is_inside_folder`, the folder probes, `collect_sources`, `fingerprint`, `is_due` / `decide`), `zipwriter` (`ZipWriter`: streamed, deflated in pieces, sizes in the local header, ZIP64 where needed, the manifest as the comment), `archive` (`BackupWriter`: a `Task` the host steps, files re-read while they change, a temporary file renamed on success; `ArchiveReader`: its own strict ZIP reader — central directory, ZIP64, limits, ZIP bombs, hostile names —, `Extraction` in steps, `check_entry_path`), `restore` (`plan_restore`, `RestoreChecker` a `Task`, `RestoreApplier` stepped with the owner's `Vault`: History snapshots, staging files, the trash), `task` (`Task`, `run_to_end`) | 74/75 test functions of the 5 `tst_backup*` files with every `_data()` row (backup 17, zipwriter 6, archive 26, restore 24 + 1 own, large 1 — its 1 GiB run is `#[ignore]`, the same path runs every time with a 6 MiB file over the 4 MiB a restore streams), threaded and sliced modes both; the one not ported is `aMassDeletionByARestoreIsHeldBackBySync` (it runs the whole sync engine against a fake server: the guard is `brulion-sync`'s `massdelete` rows), replaced by a test that a restore's deletions reach the vault's events as ordinary `Deleted` changes of source `Import`; + property tests (any bytes as an archive, accepted names pass `check_entry_path`) | no threads: the C++'s `TaskRunner`/`FolderWork` are the host's (`Task::step`, plain functions), `RestoreApplier` reads and writes on the caller's thread one file at a time, its `aboutToRemove` and log warnings are `take_events()` / `take_warnings()`; `QDateTime` is a civil date-time (wall clock) and `remove_stale_partials` takes ms since the epoch; no year 0 in names; `collect_sources` / `notebook_files` take `&mut Vault`; the ZIP reader is the crate's own (miniz's checks of the directory, not its code: other damaged headers may differ), entries inflate in 64 KiB pieces; a leading byte order mark of an entry's name is dropped as Qt's decoder drops it; deflated bytes are `miniz_oxide`'s (flate2), the Rust port of the miniz the C++ links |
| `brulion-extensions` | `extensions`: `host` (`Host`: what an extension may ask of Brulion, over `Rc<RefCell<dyn Host>>`; `Variant` is `brulion_markdown::Value`), `engine` (`Engine` over `mlua` with Luau: one sandboxed VM, an environment and a read-only `brulion` of each extension, commands, views and their actions, hooks, macros and template variables, settings, `brulion.require`, the questions that suspend a call, the time and memory limits a script cannot catch, data files — also built into the program), `selftest` (`hostile_self_test`), `blockedit` (pure edits of blocks and lines, `plain_words`), `events` (`ChangeBatch`, `task_states`, `changed_tasks`), `viewtree` (`parse_view`, `parse_number`, `step_number`), `pageextension` (extension pages: fences, code with the page's lines, permissions, hash, ids, new pages, `code_diff`, a built-in's source as a page), `builtin` (the four built-in extensions, `include_str!`), `macros` (`macro_view_from`, `MacroCache`), `share` (`required_names`, `copy_extension`, approvals in the device state), `typecheck` (the `TypeChecker` seam for Luau's Analysis, which has no Rust binding: a later C++ shim behind cxx, R2), `appapi` (the theme's tokens, UI slots and their limits, input rules, tag styles, replaced views, the notebook's own settings; `brulion.app`'s functions are `engine/app.rs`, the app's state `Engine::themes()`, `contributions()`, `input_rules()`, `tag_styles()`, `view_replacements()`, `app_revision()`), `notebookhost` (`NotebookHost`: the `Host` over `Rc<RefCell<Vault>>` and `Rc<RefCell<VaultIndex>>`: reads from the index, content-preserving writes, the dry run, settings in the device state, `brulion.app` without an app), `sandbox` (`check_extension`, `check_extension_page`: a page loaded in an engine of its own, never nested), `themepage` (the ```` ```theme ```` blocks) | 333/340 test functions of the 19 `tst_extensions_*` files (every file complete except `tst_extensions_types` 0/7, which needs Luau's Analysis): `_engine` (30/30), `_hostile` (2/2), `_blockedit` (2/2 + 2 unit tests), `_events` (8/8), `_viewtree` (18/18), `_pages` (15/15), `_host` (5/5), `_api` (8/8), `_app` (45/45), `_shared` (15/15), `_themes` (11/11), `_docs` (5/5, `everyExampleRuns` and `theExamplesShowEverything` merged into `every_example_runs`: every ```` ```luau ```` example of `docs/EXTENSIONS.md`, `docs/SYNTAX.md` and the documentation notebook in en, pl, de runs through the Rust engine; the references name every function of `brulion` and every hook event), `_macros` (14/14, including `cache` and `per_page_bound`), `_gym` (25/25), `_habits` (30/30), `_flashcards` (31/31), `_assistant` (46/46: the model played by the test, `brulion-ai`'s `request_from` / `http_request` as a dev-dependency) and `_samples` (23/23: the ten sample extensions and their shared page on a notebook of their own, every view's tree checked against the documentation) over `MemFs` / `Nb` (plus 30 unit tests in `src/`); the tests' time bounds are wall clocks, five times the C++'s CPU-time bounds | stock Luau 0.748 (mlua) instead of the patched 0.743: the plain `string.find` is a linear search (`search`), no locale patch needed (`numbersWhateverTheLocale` runs without a decimal-comma locale); `_G` is cleared on the root globals and `safeenv` stays off on root globals and extension/module environments so `GETIMPORT` resolves `_G` in the extension's environment and `FASTPCALL` does not bypass `base.luau`'s `pcall`/`xpcall` out-of-memory wrappers; the memory limit is mlua's allocator, a memory error a script catches is noticed by the wrappers of `pcall`, `xpcall` and `coroutine.resume`; the functions of the API are Rust functions under a Luau wrapper that raises their error at the script's line (`error(msg, 2)`); `Host` writes return `Result`; `getfenv` / `setfenv` of an extension give its own environment / refuse; `brulion.app`'s notebook settings of a dry run come from `vault_config_json`; a contribution's `id` has no newline (the C++'s `$` accepted a trailing one) and a theme colour's digits are ASCII (`QChar::isDigit` took every Unicode digit): both pinned by `appapi`'s tests |
| `brulion-caldav` | `caldav`: the whole module — `rrule` (RFC 5545 §3.3.10 recurrence parser, formatter and bounded expander), `zones` (`ZoneTable`, VTIMEZONEs, IANA and Windows names), `events` (bounded VEVENT parsing, occurrence expansion, participants, colours), `freebusy` (RFC 4791 / RFC 6638 free/busy queries, responses and merging), `davxml` (WebDAV/CalDAV XML bodies and tolerant 207 Multi-Status reader on `brulion-qxml`), `client` (`CalDavClient` over `brulion-sync`'s `HttpTransport` with discovery, `sync-collection`, `calendar-multiget`, conditional PUT/DELETE, Basic and Digest auth, `may_carry_credentials`), `feed` (`feed_url`, `looks_like_calendar`, `FeedFetcher` with conditional GET, hand-followed redirects, size limit, CORS flag; `tr!` in `CalDavMessages`), `taskmap` (`TaskFields` ↔ task lines and VTODOs), `eventedit` and `eventchange` (event edits, invitation answers, `EventIntent`, `planned_change`, the CLI inbox), `eventalarms` (VALARMs as reminder notifications), `store` / `files` (`CalendarStore` over lent `CalendarFiles`), `tasksync` (`TaskReconciler` three-way per-field reconciliation, subtask nesting, mass-deletion guard) and `calendarsync` (`CalendarSync` implementing `SyncRunner` over `HttpTransport`, `Post` and `StoreLocker`, `CalendarRunReport`, `BusyCheck`) | 111/111 test functions of all 10 `tst_caldav_*` files with every `_data()` row (`alarms` 8, `client` 12, `eventchange` 26, `events` 12, `feed` 7, `freebusy` 6, `rrule` 7, `taskmap` 11, `tasks` 20, `radicale` 2 — both Radicale scenarios played over `FakeCalDav`; the live Radicale server check stays with `scripts/caldav-radicale-test.sh` and host HTTP), + `davxml`/URL/`SyncRunner`/digest/edge tests + 13 property tests; `FakeCalDav` ported in `tests/common/` | dates are `jiff::civil::Date` (years 1–9999, no year 0) and zones `jiff::tz::TimeZone` (fixed-offset ids like `"UTC+01:00"` are unknown; invalid `QTimeZone` is `None`); instants are `jiff::Timestamp` (no zone read as UTC); problems return `Result` instead of out-parameters; `BusyPeriod::kind` is an enum; positions are UTF-8 byte offsets (R5); `FeedHttpTransport` (`QNetworkAccessManager`) and `QLockFile` stay with the host — `FeedFetcher`, `CalDavClient` and `CalendarSync` run single-threaded over `brulion-sync`'s `HttpTransport`, `Post` and `StoreLocker` (R7), with listeners in place of Qt signals; `CalendarRunReport::to_sync_report` takes the device's `TimeZone` for `IsoDateTime` report stamps |

Found while porting `sync`, kept as the C++ has it: `QRegularExpression` sets no UCP, so the `\d`, `\s` and `\b` of `parseBrulionConflict`, `parseStatusLine` and `parseHttpDate` are ASCII's (a conflict copy named with Arabic-Indic or mathematical digits is no conflict copy); the port's first take read them as Unicode's and the oracle refused it. A note that is one empty line ("\n") merged with the other side's final newline taken away becomes "": `merge3` joins its lines without the newline, so an empty last line and a final newline blur into each other (the property tests compare lines with trailing empty ones trimmed). For it `brulion-qxml` gained `readNextStartElement`, `skipCurrentElement` and `readElementText`, `brulion-qurl` `path(FullyEncoded)` and `adjusted(NormalizePathSegments).path(FullyEncoded)` (`qt_normalizePathSegments` in URL mode).

Part 2's decision (R7): the engine talks to a `Remote` trait at the level of the WebDAV client's operations (list, stat, get with a sink, put, put from a source read as it is sent, delete, move, mkdirs), each answered through a callback the implementation posts to the host's event loop, never inside the call; the engine posts its own continuations through the host's `Post`, reads two lent clocks (wall clock and monotonic) and an optional `StoreLocker`. No async runtime and no threads: the same code runs in the tests' in-memory loop, under Qt's event loop and in the browser. The WebDAV client and the transports came with part 3 (below). Found while porting the engine: the property tests' only failures were the harness's (a device's `MemFs` clock standing still made an edit of the same size and millisecond look unchanged — the "settled" rule needs real time to pass, as it does on a disk) and the empty-side guard refusing on purpose (its recheck of a side that looks empty runs after the first pass, which runs non-deletion transfers — downloads, uploads and merges of newly created paths, the C++ too — before refusing pass 2's deletions, so the property asserts zero deletions on either side and that no existing file disappears; CI runs 47675497247 and 47679878001).

Part 3's decision (R7): the network is lent as an `HttpTransport` in `brulion-sync`'s own style (`http.rs`: a request is a value with its body or a reader of it, an answer a value with its status, its headers in lower case and its failure; callbacks answered by the host's loop, never inside the call), not as `brulion-host`'s `Http` directly: that trait's callback had to be `Send`, which the engine's `Rc` state cannot be, and it has no streaming — `HostTransport` adapts one to the other for a host that sends whole bodies (its `HttpCallback` lost `Send`: the host's main thread is where the core lives), and a host that streams (Qt's `NetworkHttpTransport` reading a body device, writing into a sink) implements `HttpTransport`. The WebDAV client, the Syncthing client, the encrypting layer and the folder transport all stand on it, each as the C++ stands on `HttpTransport`, so the tests run them over an in-memory server, a canned answer or a real folder. A time limit is the transport's: `TransportRequest::timeout_ms`, which the host's request carries. What stays with the host: Qt's network stack, a worker thread for a blocking storage, `QLockFile`, the logger. The next step is the bridge's adapters (`QtHttp` → `HostTransport`, a streaming transport over `QNetworkAccessManager`, a locker over `QLockFile`, the sinks into the logger) and `brulion-sync`'s facade.

Found while porting `dataview`, kept as the C++ has it: a duration of more than 2^31 days (`dur(999999999 weeks)`) shows as "%n day(s)" — `formatDuration` passes `int(n)`, which wraps negative, and Qt's `replacePercentN` leaves `%n` for a negative number; `substring("🦕ab", 1, 3)` is "a" and `reverse("🦕")` is "" (the cut and the reversal split the surrogate pair, `toUtf8()` drops the halves); `QLocale::c()`'s narrow day names (Bases' `dd`) are the digits "1" … "7".

Found while porting `views`, kept as the C++ has it: where a base expects a list (`order`,
`sort`, `groupOrder`, `views`) a YAML string reads as its characters — Qt 6's `QVariant::toList()`
iterates a `QString` as `QChar`s — so `order: abc` shows the columns "a", "b" and "c" and
`views: abc` three tables (the oracle found it in a mutated `order: [[file.links, …]`). A base's
`type: calendar` view is a calendar without a month: its rows have no days and none can be put on one.

Found while porting `reminders`, kept as the C++ has it: `withoutNoteText` hides a reminder as
"Przypomnienie" in German too (only English gets "Reminder"), and a body's due date reads
" · due …" in German. The oracle found how Qt's `QDateTime::addDays` resolves a wall-clock time
that a change of time makes ambiguous: going back it takes the side after the change (the later
02:30 of 2026-10-25, the earlier side of the 2026-03-29 gap), so the scheduler's seven-day
look-back from 02:00 on 2026-11-01 starts at 02:00 CET, after the 02:30 CEST reminders of
2026-10-25; ported as Qt does it (`support.rs`'s `add_local_days`).

Found while porting `canvas`, kept as the C++ has it: a number that underflows (`1e-999`) is no number to `QLocale::c().toDouble()`, and the reader takes any such failure for an overflow, so it reads as +infinity (−infinity with a `-`; drawn clamped). Qt 6.12's `QString::toUtf8()` drops a lone surrogate (its error handler writes '?' through a copy of the output pointer, which the next character overwrites): a ported module whose C++ output passes through `toUtf8()` drops them too (the canvas's SVG does). `brulion-qtjson`'s `format_double` (and `brulion-markdown`'s copy of it in `frontmatter.rs`) take Rust's shortest digits, which break an exact tie between two shortest forms upwards where Qt's double-conversion takes the even digit (`-1926970321485366.25` → Qt "-1926970321485366.2"): `brulion-qt::shortest_digits` has the rule; they do not use it yet.

Found while porting, kept as the C++ has it (the C++ is the source of truth until the facade): `%`
and the bracket text objects (`i(` `a{` …) count a bracket in column 0 of a following line twice,
so `%` on the first `(` of `(`, `  (`, `)`, `)` (four lines) stops on the third line where Vim goes
to the fourth.

Found while porting `markdown` and later fixed in Rust (PRs #290 and #345): the C++
`setBlockProperty` read a lone `"\r"` as a line ending (as `text::splitLines` does) and removed a
property line (a duplicate key or an empty value) without checking its neighbours, so removing a
line between a lone `"\r"` ending and an empty line ending in `"\n"` left `"\r\n"` and merged two
lines into one. After C++ removal, `set_block_property` (`remove_line` in
`rust/crates/brulion-markdown/src/blockprops.rs`) fixes this: when removing a property line would
place a lone `"\r"` before an empty `"\n"` line, the preceding line takes over the removed line's
ending (`"\n"`), and if a run of empty lines above it also ends in lone `"\r"` (for example
`"- zadanie żółw\r\r  ilość:: 3\n\n"`), their lone `"\r"` endings and the line above the run turn
to `"\n"` as well, up to the first non-empty line, keeping lines apart without touching lines below
or inventing a line ending (`tests/blockprops.rs`, `tests/proptests_tokens.rs`
`set_block_property_keeps_other_bytes`).

The terminal's throughput, C++ -O2 against Rust's release profile on the same workloads (fed to a
120 × 40 terminal with a 5000-line scrollback in 4 KB reads; `scripts/term-bench.py`, medians of
15 runs in rounds alternating the two, 2026-12-04 on the x86_64 desktop shared with other sessions):

| Workload | MB | C++ ms | Rust ms | C++ MB/s | Rust MB/s | Rust / C++ |
|---|---|---|---|---|---|---|
| random bytes | 10.0 | 327.0 | 209.1 | 31 | 48 | 0.64 |
| random sequences (tst_term_fuzz's mix) | 10.0 | 539.9 | 194.3 | 19 | 51 | 0.36 |
| `yes`, 100 000 lines | 0.3 | 55.2 | 26.3 | 5 | 11 | 0.48 |
| coloured Polish output | 10.0 | 152.6 | 89.3 | 66 | 112 | 0.59 |
| full-screen redraws | 10.0 | 113.6 | 78.1 | 88 | 128 | 0.69 |
| plain ASCII log | 10.0 | 149.0 | 76.9 | 67 | 130 | 0.52 |
Ported before the bridge (tests: the C++ test functions and `_data()` rows ported, of all; every
crate's documentation lists where it matches Qt's behaviour on purpose and how it differs):

| Crate | Tests ported | Known differences |
|---|---|---|
| `brulion-crypto` | 25 of 26 functions, 84 of 84 rows, + property tests | RustCrypto instead of BearSSL (GCM composed from `aes` + `ghash` for IVs of any length); text is UTF-8, so a lone surrogate is the facade's U+FFFD; SHA-2/HMAC states inside RustCrypto are not wiped; `wipe(QString &)`/`wipe(QByteArray &)` and their test have no counterpart |
| `brulion-applock` | 13 of 13 functions, 14 of 14 rows, + property tests | none |
| `brulion-fsrsfit` | 19 of 19 functions, 14 of 14 rows, + property tests (the simulations use the same mt19937 streams) | none; PCRE2's ASCII `\s`/`\d`, its `$` before a final newline and `QDate`'s Julian days matched and pinned |
| `brulion-syntax` | 6 of 6 functions, 41 of 41 rows, + property tests | positions are UTF-8 byte offsets (R5); a lone surrogate is the facade's U+FFFD |
| `brulion-uilayout` | 6 of 6 functions, 8 of 8 rows, + property tests | none (`QString::trimmed()` = `str::trim()`, pinned) |
| `brulion-qtjson` (shared: `QJsonDocument`'s reader and writer; `QJsonValue(double)`'s storage and Qt's two equalities, moved from `brulion-drawing`) | 1236 documents read and written byte for byte as Qt 6.12 does (a fixture from `rust/tools/qt-oracle`), + API and property tests; the equalities through `brulion-drawing`'s differential tests | `QJsonParseError::offset` kept as `ParseError::offset` since 2026-12-04 (the vault config's warnings quote it; `tests/api.rs` `error_offsets`); `QString::fromUtf8()` drops a string's leading U+FEFF, matched |
| `brulion-qt` (shared: the Qt value-type behaviours the ports had each copied — `QString::fromUtf8`/`fromLatin1`/`toLatin1`/`simplified`/`left`/`arg` (strings, one or several)/`toHtmlEscaped`, `QTextBoundaryFinder::Grapheme` (with Qt's pairing of regional indicators after an emoji; moved from `brulion-markdown`), `QDate`/`QDateTime::fromString(Qt::ISODate)`, `toInt`/`toLongLong`/`toUInt`/`toDouble` of `QString` and `QByteArray`, `qstrntoull`, `QString::number` 'f'/'e'/'g' and the shortest 'f'/'e' (double-conversion's digits, ties to the even digit; added for `brulion-canvas`), base64, percent-encoding, the case-insensitive `compare`/`startsWith`/`endsWith`/`contains`, `QDir::cleanPath`, `QHostAddress` and `parseIp4`, `QPointF`/`QSizeF`/`QRectF`/`QLineF`, `QRectF::contains(QRectF)`/`intersects`/`adjust` added for `brulion-canvas`) | 12 068 rows answered as Qt 6.12 answers them (`tests/qt_oracle.txt` from `rust/tools/qt-oracle`, `tests/oracle/generate.py`), 372 addresses (`qt_hostaddress.txt`, moved from `brulion-tailscale`); 5121 texts read by `QDateTime::fromString`/`QDate::fromString` with `Qt::ISODate` (`qt_isodatetime.txt`, `tests/oracle/isodatetime.py`, added for `brulion-comments`); rows of `tst_qstring` (toDouble, fromUtf8), `tst_qdir` (cleanPath), `tst_qrect` (QRectF: united, contains, fuzzy and strict comparison, isNull/isEmpty/isValid) and the rows `brulion-diagram`, `brulion-calc` and `brulion-gitcli` had | none known. Copies that had drifted from Qt, fixed when they were merged (2026-12-04): `QString::toInt` in `brulion-diagram` and `brulion-log` trimmed Unicode white space (Qt converts to Latin-1 and skips ASCII white space only: "\u00a042" is no number), in `brulion-gitcli` it refused any non-ASCII text (Qt reads "42\0ż" as 42); the case folding of `brulion-gitcli` and `brulion-tailscale` missed U+1C80–U+1C88 and Cherokee, and `brulion-util`'s folded Cherokee capitals to small letters (Qt folds both to the capitals: Ꭰ equals ꭰ); `brulion-calc`'s `QString::number` wrote −0 with its sign ("-0.00"; Qt writes "0.00") and its `toDouble` refused "inf" (no caller passes either); `brulion-term`'s `cleanPath` lost a ".." above the root ("/.." is "/.." in Qt) |
| `brulion-qxml` (shared: `QXmlStreamReader` and `QXmlStreamWriter` on bytes or UTF-16, ported from Qt 6.12's `qxmlstream.cpp` with its LALR tables; moved from `brulion-drawing`'s `xml`; the writer's auto-formatting added by `brulion-io`'s OPML export, from Qt's source as remembered, pinned by a unit test but not by the oracle) | through `brulion-drawing`'s 19 451 XML inputs (`darkSvg`, the first start tag, `svgWithScene`) answered as the C++ answers them; rows of `tst_qxmlstream` (testFalsePrematureError, test_fastScanName, invalidStringCharacters, entitiesAndWhitespace, writeCharacters, writeAttribute, writeWithUtf8Codec) and the decoder's, names' and writer's own | encodings only ICU decodes are refused (ASCII-compatible ones read when the bytes are ASCII); no entity resolver, devices, `addData` after an error, line and column numbers, namespace/DTD accessors; the writer drops characters XML cannot hold where Qt 6.12 also flags an encoding error, and has no auto-formatting |
| `brulion-appupdate` | 7 of 7 functions, 35 of 35 rows (the checker's three as its I/O-free state machine fed the server's replies, R7), + property tests | the check is a state machine (request out, reply in) instead of a `QNetworkAccessManager` |
| `brulion-webhook` | 11 of 11 functions, 39 of 39 rows, + Qt-specific and property tests | none: the JSON body indented by `brulion-qtjson`, `QStringDecoder`'s skipped byte order mark and `QString::fromUtf8()`'s matched (checked against the Qt oracle) |
| `brulion-tailscale` | 18 of 19 functions, 49 of 49 rows (the LocalAPI client over a fake tailscaled behind the lent socket and a fake program), + 372 addresses read as `QHostAddress` reads them (Qt oracle fixture), + property tests | the LocalAPI client is blocking over lent `LocalSocket`/`Spawner`/`Environment` traits (R7) instead of `QLocalSocket`/`QProcess`; `deletedMidQuestion` has no counterpart (the host owns the thread); `QHostAddress` ported with its `inet_aton` IPv4 and IPv6 form; a cut that would split a surrogate pair drops it; `QHostAddress` and its 372-address fixture moved to `brulion-qt` (re-exported here), the case-insensitive comparisons and number readers are `brulion-qt`'s |
| `brulion-docscan` | 18 of 18 functions, 18 of 18 rows, + property tests; the C++ module run on the same 21 synthetic photos gave the same corners (to 17 digits), straightened pages and looks (pixel hashes), and the same PDF bytes (`tests/qt_scan.pdf`) | none; `QByteArray::number(v, 'f', 2)`'s ties away from zero matched; `order_corners` sorts stably (differs only for a corner given twice) |
| `brulion-diagram` | 30 of 30 functions (21 + 9 of `tst_diagram_layout`), 191 of 191 rows (175 + 16; the 14 shapes of `outlines`), + property tests; kind, error and SVG (both palettes) of 2880 sources (every string of the C++ tests, alone and after each header, and seeded generated diagrams) are the C++ module's to the byte (`tests/qt_oracle.txt`, hashes of the C++ output) | none known; PCRE2's ASCII classes, UTF-16 counts and cuts, `QChar`'s one-unit tests, `QString::number`/`toDouble`/`toInt` matched and pinned; categories from Unicode 16 (Qt's tables may differ for characters assigned since); the layout test's random charts come from another generator; `toLower`/`simplified`/`toInt`/`toDouble`/`number` and UTF-16 counts are `brulion-qt`'s and `brulion-util`'s (its `toInt` had trimmed Unicode white space) |
| `brulion-gitcli` (the parsers of `gitcli.h`; the `QProcess` client, checkpoints and `tst_gitcli_repo` not yet) | 50 of 50 functions, 270 of 270 rows of `tst_gitcli`, + property tests; 5049 inputs (the C++ tests' and mutations of them, garbage included) answered as the C++ module answers them (`tests/qt_oracle.txt`, hashes of the C++ answers) | messages for the user are the English source text (the bridge translates); local clone sources read as on Linux (`QDir`, `QUrl::toLocalFile()`), a file: URL's IPv6/IDN host not normalised as QUrl does; hunk numbers wrap as the C++ ints do; `QString::fromUtf8()`'s one U+FFFD per bad byte, PCRE2's ASCII `\s` and `$` before a final newline matched; its Qt helpers are `brulion-qt`'s and `brulion-util`'s (its case folding had missed U+1C80–U+1C88 and Cherokee, its `QString::toInt` refused any non-ASCII text) |
| `brulion-log` (the logic of `log`; the C++ logger stays the sink at the bridge: Qt's message handler, the categories, the timers, the mutex; the files lent as `LogFiles`) | 32 of 32 functions (tst_log_entry 7, tst_log_redact 10, tst_log_logger 15; of these the Qt handler chain, `QLoggingCategory`'s state and the notification's timer only in what is logic), 93 of 93 rows, + property tests; 3225 inputs (the C++ tests' and generated log files, stamps around the zone's changes and beyond year 9999, texts with secrets, sizes, categories) answered as the C++ module answers them in Europe/Warsaw (`tests/qt_oracle.txt`) | lone surrogates cannot reach Rust (`fixSurrogates` has no counterpart); the redaction's lookarounds are checks around `regex` matches (linear on hostile text); notes of several refilled buckets come in the order of their names (C++: `QHash`'s); time comes as `now` and the zone as a `TimeZone`; the logger owns no thread, timer or mutex; `fromUtf8`, base64, `toPercentEncoding` and `toInt` are `brulion-qt`'s (its `toInt` had trimmed Unicode white space: "\u00a036" is no repeat count in Qt) |
| `brulion-chat` | 37 of 37 functions, 198 of 198 rows of `tst_chat`, + property tests; 5107 inputs (generated conversation pages and mutations of them, their edits — append, fields, flags, marks, cuts, forks, side chats —, titles, pictures, wakes) answered as the C++ module answers them (`tests/qt_oracle.txt`) | a message's time is a civil `DateTime` as written (a time in a zone's gap is not moved on as `QDateTime` would); `history` gives `HistoryMessage`s instead of a `QVariantList`; indexes are `usize` (C++'s negative index is "no such message"); PCRE2's ASCII `\s`/`\d`, `$` before a final newline, `QString::toLower`'s per-character lower case and UTF-16 lengths matched; `simplified`, `toLower` and the case-insensitive comparisons are `brulion-qt`'s and `brulion-util`'s |
| `brulion-secretdrop` (the files, folders and lock files lent as `SecretFs`; the timer the host's) | 7 of 7 functions of `tst_secretdrop`, + `clean_path`'s rows; over an in-memory folder tree (permissions, links, locks of live and gone processes) | the crashed run of `sweepsLeftovers` is a lock of a gone process in the fake (no child process); time comes as `now`, expiries are taken (`take_expired`) instead of a signal; randomness from `brulion-util`'s generator, not `QRandomGenerator::system()`; `clean_path` is `brulion-qt`'s |
| `brulion-webpicture` (with `url`: the part of `QUrl` it needs — parsing strict and tolerant, the recoder's tables, IPv4/IPv6 hosts, IDNA with Qt's whitelist —, ported from Qt 6.12's `qurl.cpp`, `qurlrecode.cpp`, `qurlidna.cpp`; the cache's folder lent as `CacheFs`, the network as `PictureHttp`) | 22 of 22 functions, 120 of 120 rows of `tst_webpicture` (the cache over a folder in memory, the fetcher's tests over a network in memory instead of a local HTTP server), + property tests; 5619 inputs (the tests' URLs, generated URLs of every part and mutations, hosts, redirects, bytes) answered as the C++ module and its QUrl answer them: validity, host, port, decoded path, `toEncoded()`, the cache key, names, privacy, redirects, formats (`tests/qt_oracle.txt`) | UTS #46's mapping table approximated (lower case + NFKC; bidi rules unchecked; a joiner valid only after a virama): Latin, Greek and Cyrillic names as Qt's; an attachment name never cut inside a surrogate pair; the fetcher is a state machine whose events come back as values (a refused URL's failure at once); the cache prunes ties by name; `QHostAddress` and `startsWith(…, Qt::CaseInsensitive)` are `brulion-qt`'s |
| `brulion-qurl` (shared: `QUrl`'s parsing, recoding, hosts and IDNA, `toEncoded`/`toDisplayString`/`toLocalFile`, `QUrl::fromPercentEncoding`, `QDir::cleanPath` — ported from Qt 6.12's `qurl.cpp`, `qurlrecode.cpp`, `qurlidna.cpp`, `qdir.cpp`) | checked through `brulion-webpicture`'s and `brulion-codefiles`' differential tests (5619 and 3625 inputs) | UTS #46's mapping table approximated (lower case + NFKC; bidi rules unchecked; a joiner valid only after a virama); only what the ported modules use; `QDir::cleanPath` and `QHostAddress` are `brulion-qt`'s now (`clean_path` re-exported), `fromPercentEncoding` over its `percent_decoded` |
| `brulion-codefiles` (the walk's folder lent as `WalkFs`, the viewer's file as `ViewerFs`; the programs run by the host) | 39 of 39 functions (tst_codefiles 26, tst_codefiles_search 9 — the real rg and git grep where they are on PATH —, tst_codefiles_highlight 4), 255 of 256 rows (a negative caret has no counterpart), + property tests; 3625 inputs (paths and queries, indexes, rg --json and git grep output, searches, links, shapes, mentions, messages, dropped files, reviews, lines of code in every language) answered as the C++ module answers them (`tests/qt_oracle.txt`) | positions, carets, ranges and spans are byte offsets (one inside a surrogate pair stands at its character's start); regular expressions are fancy-regex's (an error message is fancy-regex's; a pattern invalid on its own may compile under PCRE2 once wrapped for whole words, never here); `relative_inside` takes the folder as absolute; the matcher and lexers walk UTF-16 units with `QChar`'s tests, as the C++; `fromUtf8`, `fromBase64`, `toDouble`, `cleanPath` and `toLower` are `brulion-qt`'s and `brulion-util`'s |
| `brulion-drawing` (all of `drawing`: the model, the Excalidraw scene and its SVG payload, geometry and hit tests, edits and undo diffs, the merge, the SVG Brulion writes and `darkSvg`, the Obsidian plugin's `.excalidraw.md` files, the one API of drawing files, backdrops, the clipboard, LZ-String, the dark theme's colours, the freehand outline; with `xml`: the part of `QXmlStreamReader`/`QXmlStreamWriter` it needs, ported from Qt 6.12's `qxmlstream.cpp` with its LALR tables) | 171 of 171 functions (tst_drawing 41, tst_drawing_elements 62, tst_drawing_exmd 26, tst_drawing_merge 18, tst_drawing_backdrop 16, tst_drawing_clipboard 8), every row; lz-string's own vectors, the golden `auto_theme.svg`; + property tests (scene, SVG, `.excalidraw` and plugin files read back and written again byte for byte, merges deterministic and order-keeping, page ranges, copy-paste); 7677 inputs (strokes, numbers, LZ-String, colours; scenes of every element kind with hostile fields, payloads, SVGs in each theme, the three file formats, geometry, sequences of edits, merges and file merges, plugin files, the clipboard, backdrops) and 19 451 XML inputs (`darkSvg`, the first start tag, `svgWithScene`) answered as the C++ module answers them, written bytes to the byte (`tests/qt_oracle.txt`, `qt_oracle_module.txt.gz`, `qt_oracle_xml.txt.gz`) | a lone surrogate in a scene's string is U+FFFD in the model (an unchanged element keeps it as read); `Result<_, ReadError>` for the C++'s optional and error out-parameter, `None` for index −1, boxed closures for the stamp and the metrics; the random stamp from `rand`; XML in encodings only ICU decodes is refused (ASCII-compatible ones read when the bytes are ASCII); `QJsonValue(double)`'s integer storage and Qt's two JSON equalities, `QPointF`/`QRectF`'s fuzzy `==`, NaN in `std::min`/`max`/`clamp`, x86's `int(double)`, Clang's evaluation order and miniz's raw blocks for ≤ 32 bytes matched and pinned; the XML reader and writer are `brulion-qxml`, `geom` and `base64` `brulion-qt`'s (re-exported), `qjson` folded into `brulion-qtjson`, `fromUtf8`/`toDouble`/`number` `brulion-qt`'s; the C++ oracle's hashes are x86_64 glibc's: the modes that print libm's results (geo, geometry, scene, edit, exmd: 80 of 7677 rows a last bit apart on aarch64, 229 under Windows' UCRT) are compared on x86_64 Linux only, the test is left out on other systems |
| `brulion-qsettings` (shared: Qt 6's `QSettings` INI dialect — `%`-escaped keys, escaped, quoted and listed values, `@Variant(…)` (a `QDataStream` 4.0 reader/writer of the types Brulion stores), `@ByteArray(…)`, `@Invalid()`, `[General]` —; the settings file's place per platform as a pure function; `src/app/shell/appsettings.cpp`, `cli/context.cpp`, `ipc/profile.h`) | no C++ tests (Qt's own code): 35 table tests (11 of the escapes: keys, values and lists as exact bytes, variants as text and as streams; 18 of whole files; 6 of the paths of Linux, Windows, Android, macOS) + 8 property tests (strings, lists, byte arrays, typed variants, keys, whole files written and read back, garbage); + 25 golden cases (`tests/golden.rs` against `tests/data/qsettings/*.ini`: the files a real `QSettings` writes, checked by `tests/ipc/tst_ipc_settings_ini.cpp` in `core.yml`; the golden files were written from memory and are corrected from that test's log — **until its first green run the points below are not settled**) | text is UTF-8 (a lone surrogate is U+FFFD); one file is read (the fallback chain is named, `layered_value` asks several); no locking or atomic write (the host's); dates, rects, floats inside a stream are kept as text. **Open points** (golden cases `order_*`, `rewrite`, `value_unicode`, `bytearray_high`, `double_formats`, `key_backslash`, `general_section`; the rest from memory): key order on write (here: as read, new keys after, in `QString` order), non-ASCII written raw as UTF-8 (Qt 5: `\xhhhh`), a backslash in a key as `/`, `;` inside a line, a section written twice, macOS/Android/system paths |
| `brulion-ipc` (`src/ipc`: the single-instance messages, the remote control's JSON-lines protocol with its server and both clients as state machines fed bytes, the profile names, the single-instance key; the Unix transport — `std::os::unix::net` sockets, `SO_PEERCRED` and `kill(pid, 0)` through `rustix`'s safe API, a `QLockFile`-like lock — behind `cfg(unix)`; the app's settings file's place on `brulion-qsettings`) | 34 of 34 functions (`tst_ipc_control` 21, `tst_ipc_profile` 4, `tst_ipc_singleinstance` 9), every row (checkRequests' 103, parseRequests' 16 + 4 more) in 63 Rust tests: the protocol, the profile and the messages pure; the server's four grant scopes and the asynchronous client end to end over memory; the `QLocalServer`/`QLocalSocket` ones over real Unix sockets (`tests/transport.rs`: serverAndClient, the live server kept, the stale socket replaced, private folders, peers, the single instance's launches, its lock) + 4 property tests; not yet checked against Qt for the point listed below | the server and the clients are state machines (actions out, events in; the handler and the sockets are the host's); the in-process `ControlReply(deliver)` of the app's own dispatch is the app's; `add_grant` takes the 256 random bits from the caller (`transport::random_words`); the process environment is the host's (`apply_profile` gives the choice, `exported()` the value for `BRULION_PROFILE`); a profile name with a trailing newline is refused (the C++'s `^…$` takes it); Windows' named pipes and the SID check are left for later; other Unixes than Linux and Android tell no peer uid and are served as Qt serves them there; no `/tmp/runtime-<user>` fallback without `XDG_RUNTIME_DIR`; the lock file's stale takeover has a small race a `.rmlock` would close; **open point**: the range messages (`line is between 0 and 1e+07`) print `QString::arg(double)` as six `'g'` digits (every limit is a row of `tst_ipc_settings_ini`'s `rangeLimits`, run by `core.yml`; not yet seen green) |
| `brulion-ai` (all of `ai` but the llama.cpp binding: `ai.h` — brulion.ai's requests, Anthropic's and OpenAI-compatible APIs' answers and streams over the lent `Http` (and `StreamingHttp`) —, the local models' catalogue and chat formats (LFM3, ChatML, Llama 3, Gemma, Phi, Mistral, DeepSeek) with their tool-call grammars, `gguf`, `ownmodels`, `localfiles` (downloads over a lent `FileTransport`), `localrunner` (the runner a trait, its plugin lent), `cpus`) | 86 of 105 functions (`tst_ai` 18, `tst_ai_local` 38, `tst_ai_gguf` 13, `tst_ai_cpus` 3, `tst_ai_localfiles` 14 of 15), every `_data()` row of them but one (a lone surrogate), the goldens of `lfm3_goldens.py`, + property tests; not ported: `tst_ai_llama`, `tst_ai_llama_formats`, `tst_ai_localplugin` (they run llama.cpp), `whileTheAppStandsStillTheNetworkWaits` (Qt's read-ahead on a real socket) | a `QVariant` is brulion-markdown's `Value`; a streamed answer needs `StreamingHttp` (the host's `Http` gives whole answers); `QTimer::singleShot(0)` is the host's `Post`; a tool's name `$` before a final newline kept as `QRegularExpression` reads it; a provider's message cut between letters; a tie of tensor types goes to the lowest (the C++'s `QHash` order is unspecified); `LocalModelFiles` is a struct with events over a lent transport, free space and clock; the runner's plugin loading and the Windows code page of a plugin's path are the host's |
| `brulion-writing` (all of `writing`: the request for Rewrite, Continue and Summarize with the presets, what cannot be sent, the answer cleaned — fence, preamble, quotes, list marker, repeated end —, the edit as a pure function, the word diff) | 9 of 9 functions, every `_data()` row of `tst_writing` (problems 6, cleaning 19, edits 18, diffs 8), + byte-offset rows and property tests | positions are UTF-8 byte offsets (R5), `usize` (a negative one has no counterpart), one inside a character moves back to its start; limits and token budgets still counted in UTF-16 units; the `regex` crate's `\w`, `\s`, `\b` for PCRE2's with UCP |
| `brulion-aireport` (all of `aireport`: the reasons and their ids and texts, the report's title and text with the user's and the AI's texts fenced literally, the GitHub issue's and the email's links with every character but the unreserved ones percent-encoded and the long texts cut to the same length to fit, `isEmailAddress`, `place`, `modelDescription`) | 14 of 14 functions (`tst_aireport`), every `_data()` row (reasons 6, fences 7, addresses 12, places 8), + property tests (a link fits its limit and reads back as the report) | the link is `brulion-qurl`'s `Url` and its query is read from `to_encoded()` (no `QUrlQuery`); `where` is `where_`; the limit is `i64` (negative: none); a lowercase of a code's part is `QChar::toLower`'s simple mapping (`İ` → `i`) |
| `brulion-codeai` (all of `codeai`: the questions for a commit message, a pull request's title and description (with the repository's template and the thread's conversation), a worktree's branch name (plain, semantic, the user's rules) and a thread's title with the thread's messages chosen within the budget, their answers read — fences, JSON, headings, labels, quotes, prefixes, CRLF —, `bounded`, `headAndTail`, the template found in `.github/`, the root, `docs/`) | 16 of 16 functions (`tst_codeai`), every `_data()` row (bounded 9, headAndTail 8, pull request answers 20, semantic names 8, names 24, titles 33), + property tests | limits are `usize` (the C++'s negative `bounded` row is 0); `\s` of the heading and label patterns is ASCII's as PCRE2's without UCP; a title needs a letter or a number in the basic plane (the C++ asks each UTF-16 unit; pinned); the template's 6001 characters are UTF-16 units, a pair the cut would split goes whole; a folder named like a template is skipped |
| `brulion-semantic` (all of `semantic` but llama.cpp: the chunker and `looksEnglish`, `Calibration` (apply, estimate, JSON), `VectorIndex` (set, remove with compaction, raw and calibrated search by the best chunk, `score`, `save`/`load` — the C++'s `BRSV` file —), fusion (`fuseConvex`, `hybridSearch`), `noteChunks` with the encrypted fragments blanked, `noteKey`, `passageExcerpt`, `diffIndex`, the e5 model and its query mean, the runner's trait and its plugin's) | 33 of 42 functions (`tst_semantic` 33 of 33, every `_data()` row), + the file's layout byte by byte, every 16-bit half float and property tests; not ported: `tst_semantic_embedder` (5) and `tst_semantic_plugin` (4) — they run llama.cpp and load the plugin (the plugin's `hasSemanticRunner` rows are in `tests/runner.rs` over a fake plugin file) | the vector index's file is the C++'s format by construction (`BRSV` 1, `QDataStream` little-endian; no C++ file was at hand to compare, the bridge's differential test will), half floats round to nearest even (Qt's table fallback truncates), a null model name is written empty; `search`'s limit is `usize`; scores tie by id in UTF-16 order, a NaN by `total_cmp`; encrypted fragments are blanked as long as `brulion-markdown` keeps them (bytes, the C++: UTF-16 units); a letter outside the basic plane is no letter for `looksEnglish`; `QRandomGenerator` is not reproduced (the tests' vectors are another stream); the embedder is the host's `SemanticRunner` trait (`Send + Sync`) |
| `brulion-speech` (all of `speech` but whisper.cpp: the three Whisper models pinned to one revision with their checksums, the languages, `spokenSegments`/`spokenTexts` (notes in brackets, ♪, dots and subtitle credits left out), `LiveWindows` — text while recording: windows due a step at a time, kept, the seam, the loops —, `textTail`, `withoutLoops`, `withoutRepeat`, /proc/stat and /proc/pid/stat read, `othersBusy`, `speechThreads`, the recognizer's trait and its plugin's) | 20 of 24 functions (`tst_speech` 4 of 4, `tst_speech_live` 16 of 16, every `_data()` row), + property tests; not ported: `tst_speech_plugin` (4) — it loads the plugin and whisper.cpp (its `hasSpeechRunner` rows are in `tests/runner.rs` over a fake plugin file) | `SpeechRunner::Result` is `Transcription`, the cancel flag an `Arc<AtomicBool>`, the callbacks `FnMut` boxes, the runner `&mut self` + `Send`; the clock of `sampleCpu` is the host's (`brulion-host`'s `Clock`); `append(nullptr, n)` has no counterpart; a letter outside the basic plane is no letter of a word (the C++ looks at UTF-16 units); the credits' `\s` and `\b` are ASCII's as `QRegularExpression` has them |
| `brulion-github` (all of `github`: addresses and Git's object ids, the GitHub, Forgejo/Gitea and GitLab REST clients over `brulion-host`'s `Http`, the hosted addresses and the kind a server is, `RepoSync`: pull, history, commit, propose; the vault's files and `LocalStore` as in `brulion-sync`, the three-way merge `brulion-sync`'s, drawings' and canvases' `brulion-drawing`'s and `brulion-canvas`') | 42 of 42 functions (tst_github_address 11, tst_github_hosts 5, tst_github_sync 26), 107 of 107 rows, + the client's own tests (headers, URLs, request bodies byte for byte, dates, scopes, the rate limit, cancelling and dropping a client, GitHub Pages) and property tests (addresses, folders, paths, ids, answers); `FakeGitHub`, `FakeForgejo`, `FakeGitLab` and `FakeHost` are test doubles over an `Http` (`tests/common/`) | a `QObject` with signals is a struct with listeners (`on_progress`, `on_state_changed`) and the host's `on_vault_changed`; `QTimer::singleShot` is `RepoSyncEnv`'s `post`/`post_after`, the clocks come in it too; `Http`'s callbacks are `Send` and the clients' are not, so a request's handler waits in a table of the host's main thread (`transport`) and a dropped client answers nothing; `sync::HttpResponse` is `Reply` (a failed request status 0, a cancelled call −1); `QUrl` is `brulion-qurl`'s `Url` (its `user_name`/`password` accessors added), request URLs its `to_encoded()`; `FileCommit::when_ms` is ms since the epoch, a date without a zone read as UTC (the C++: the system's zone); the log lines are not written; `ForgejoClient::create` and `GitLabClient::create` make a `RestHost`; the shortcut of an unchanged folder lists its files sorted (the C++: `QHash` order); `refresh_proposal`'s callback takes the error and the proposal; the scp-like remote's regular expression (no look-ahead in `regex`) is written by hand, `QString::trimmed()` is `str::trim()`; `fromPercentEncoding`, `toPercentEncoding`, base64 and `fromUtf8` are `brulion-qt`'s, NFC `brulion-util`'s |
| `brulion-io` (**all three parts: A foundation, B all 19 importers, C all exporters**): part A: `files`, `zip` (the container read and written over `flate2`: limits, staging folder, CP437 names, `gunzip`), `tar`, `csv`, `tablecsv`, `tablecells`, `ical`, `links`, `logseq`, `htmldom` (the own HTML parser), `htmlutil`, `htmlmath` (MathML/KaTeX/MathJax → TeX), `htmlmarkdown`, the importers' framework (`importer`, `importutil`, `csvimport`'s types) and the exporters' (`exporter` with `web_picture_targets`, `html_site_files` and the inline values of the documents, `exportutil` with `ExportVault` and `ordered_notes`, `rendercommon`, `htmlrender`, `pandocrender`, `clipboardhtml`, and the "pandoc" exporter); part B: `csvmap` (`csvimport.cpp`), `importers` (`builtin_registry`, all 19 importers in presentation order), `import_tree` (Markdown, Obsidian, Bear), `import_logseq`, `import_html`, `import_ics`, `import_csv` (CSV, Airtable), `import_todoist`, `import_notion`, `import_evernote` (with `md5`), `import_keep`, `import_joplin`, `import_simplenote`, `import_roam`, `import_mstodo`, `import_onenote`, `sqlitereader` (read-only SQLite 3 B-tree + WAL reader, no C), `protobuf`, `import_applenotes`, `trilium` (CKEditor HTML and Turndown Markdown → dialect), `import_trilium`, `isotime`, `iomsg`; part C: `exportmarkdown` (Markdown and Obsidian ZIP), `exportlogseq`, `exporthtml` (the site, the single document, `html_site_entries` for `html_site_files`; the style sheet and search script byte for byte in `sitetext`), `exportdata` (JSON `brulion-export` v1, iCalendar, OPML over `brulion-qxml`'s writer — which gets `QXmlStreamWriter`'s auto-formatting —, tasks CSV), `exporters` (the registry), `papersize`, `paperpicture` (the preparer a value), `picturefile` (PNG/JPEG headers, EXIF orientation), `paperhtml`, `docx` (the own DOCX writer, its fixed parts byte for byte in `docxtext`), `exportdocx`, `paperdoc` + `exportpaper` (the paper document and the PDF exporter over the `PaperRenderer` seam: no layout engine or PDF writer yet, see "Open questions") | `tst_io_formats` 34/34, `tst_io_tablecsv` 7/7, `tst_io_tablecells` 12/12, `tst_io_htmldom` 10/10, `tst_io_html` 22/24 (two read the result with `QTextDocument`), `tst_io_pandoc` 15/16 (`throughPandoc` needs `pandoc`), `tst_io_logseq` 15/15 (10 helper + 5 importer), `tst_io_import` 24/24 (registry, detect, framework, tree/Obsidian/Bear/HTML), `tst_io_import_csv` 18/18 (CSV, Airtable, Todoist, detection), `tst_io_import_ics` 8/8, `tst_io_import_mstodo` 18/18, `tst_io_import_apps` 22/22 (Notion, Evernote, Keep, Joplin, Simplenote, Roam), `tst_io_import_notes` 9/9 (gunzip, protobuf, SQLite, Apple Notes fixture, OneNote), `tst_io_import_trilium` 58/58 (all 73 methods incl. `_data()`, real 0.106/0.99/0.63 fixtures, canvases, content conversion, hostile/pathological), `tst_io_export` 41/42 (part A's four framework rows and part C's 37 in `tests/export.rs`, every `_data()` row; `logseqRoundTrip` not yet wired in `tests/export.rs`), `tst_io_docx` 5/5 (every row), `tst_io_paper` 21/25 in `tests/docx.rs` and `tests/paper.rs` (12 whole, 9 by paper-HTML/DOCX/layout rows; not ported: `pdf`, `pdfOfManyNotesHasAPagePerNote`, `printOnAPagedDevice` — PDF backend undecided — and `docxThroughLibreOffice` — needs `soffice`), `tst_io_robust` 9/9 (ZIP/tar, deep render stack, `importersSurviveHostileInput` over all 19 importers, and all three exporter rows in `tests/export_robust.rs`); + property tests (`proptests`, `proptests_import`, `export_proptests`) | no ZIP64; a written archive is the same entries, not miniz's bytes; HTML and Trilium passes match tag names ASCII-insensitively; Windows zone ids go through a hand-written table; `iomsg::plural` substitutes `%n` in English (bridge translates plurals); importers convert times to `ImportOptions::time_zone`; OneNote copies manifest resources once for `'static` HTML callbacks; registries are values, not singletons; `html_site_files` takes the function that writes the pages (see `lib.rs`); part C: `ExportInput::now` is a civil time (JSON `exportedAt` has no offset; DTSTAMP, OPML's `dateCreated` and the DOCX's creation time go through the system's zone), the pictures' preparer is a value the exporters take, `paper_size_for_locale` reads a locale's name, a lone surrogate row of `docxEscapesEverything` is U+FFFD, the PDF and printing are behind `PaperRenderer` (nothing paints yet) |
| `brulion-agentlimits` | `agentlimits`: the whole module — which agents are Claude Code or Codex (command lines, npx packages, what `initialize` says), where their sign-in files are (the command's own `CLAUDE_CONFIG_DIR` / `CODEX_HOME`, the environment's, the home folder's), the sign-in files read (tokens, expiry, plan, an API key's sign-in), the usage answers of both providers as windows, the requests (over `brulion-host`'s `HttpRequest`), and `LimitsReader` (at most every five minutes per account over `brulion-host`'s `Http` and `Clock`, the token registered with `brulion-log`'s redaction while its request is on its way) | 11 of 11 functions, every row of `tst_agentlimits`, + 9 tests of the differences, the edges and the reader's accounts + property tests; `brulion-qt` gained `base64::decode_lenient_url` and `IsoDateTime::utc_ms`, `brulion-util` `to_upper_char` | times are UTC milliseconds (`Option<i64>`), a time the provider wrote without a zone is read as UTC (the C++ takes the system's zone); `HttpRequest` has no body limit, so a body above 1 MiB and any request without a response (`HttpError`) are `Offline` (the C++'s status 0); one thread, the host's main one (R7): the reader's state is an `Rc<RefCell>` its request's callback (not `Send`, like `Http`'s all) reaches through a `Weak`, and the credentials reader a plain `Fn`; the reader has no signal (`take_changed`) and takes the `Http` in `refresh`; log lines through the `log` crate (target `brulion.app`) |
| `brulion-agentusage` | `agentusage`: the whole module — Claude Code's and Codex's session log lines as events (a streamed message once; Codex's cumulative totals, forks' copies, `token_usage_record` responses), the dated price table and its aliases, totals and reports, the folders read with the incremental JSON cache (appended bytes only; rewritten, shrunk and gone files; retention; local days in any zone; no symlink out of a folder), `LogStream` over Codex's zstd-compressed rollouts (`ruzstd`: frames, skippable frames, a window and a text limit, a broken frame ending the text), and `UsageReader` (the five-minute rhythm; the reading is a `ReadJob` the host runs on its own thread) | 48 of 48 functions (every row of `tst_agentusage`, its `.zst` fixtures read in place from `tests/core/agentusage/fixtures`), + tests of the differences, of hand-built zstd frames and of the cache's keys, a hand-written C++-style cache read back, + property tests (a cache changes nothing); `brulion-qt` gained `dir_file_path` | times are UTC milliseconds, a time without a zone is read as UTC (the C++ takes the computer's), the days' zone and "now" are the host's (`ReadOptions`); `ruzstd` does not verify a frame's checksum and lets go of a broken frame's text only up to its last window (libzstd: every block before the break); the cache's buckets are in key order (`QHash`'s in the C++), its JSON otherwise the same; no `waitForDone`, no signal (`take_changed`); a dropped reader cancels without waiting |
| `brulion-mstodo` | `mstodo`: the whole module — `validate_client_id` / `validate_authority` and their normalizing, `describe_auth_error` (the identity platform's answers explained, AADSTS numbers), `DeviceCodeLogin` (the OAuth device-code sign-in: the code, polling with `slow_down`, expiry, a dropped connection tried again, cancel) and `TodoDownload` (Graph's lists, tasks with `$expand` or task by task, steps, links, attachments within the size budget, `@odata.nextLink` paging never to another host, Retry-After on 429 / 503 / 504, the token registered with `brulion-log`'s redaction while in use) — the C++'s `QObject`s as state machines over `brulion-host`'s `Http` and `Clock`; its texts through `tr!` in the context `MsTodoMessages` (the catalogs' translations stay); `brulion-qurl` gained `has_user_info` | 27 of 28 functions (`tst_mstodo_auth` 12 of 12 with every row, `tst_mstodo_download` 15 of 16: `importsTheBundle` needs the io module's importer, so the bundle it reads is pinned instead), + 13 tests of the edges (verification addresses, Retry-After values, timeouts, a second start, the token's redaction) + property tests; `fakemicrosoft` is a Rust double behind `FakeHttp` | no signals, no `QTimer`, no `QPointer`: the machines queue requests that `pump(http)` sends, ask for timers (`take_timer(s)`, `timer_fired(ticket)`) and give events (`take_events`); the machines are not `Send` (the answers' inbox is an `Rc<RefCell>` its callbacks fill on the host's main thread, R7); a cancelled run forgets its requests and timers; a request with no answer is `HttpError` (the C++'s status 0, `Timeout` its `timedOut`); the code's life is the host's monotonic clock, "exported" its UTC time |
| `brulion-publish` (all of `publish`: `selection` (`publish_flag`, `strip_encrypted`, privacy rules), `target`, `site` (over `brulion-io`'s HTML site and single-document exporters), `protect` (PBKDF2-HMAC-SHA256 + AES-256-GCM lock pages and sealed files), `manifest`, `plan`, `ocs` (Nextcloud OCS Share API), `store` (atomic JSON store and owner-only secret files), `messages` (`tr!` in context `PublishMessages`, catalogs kept), and `Publisher` over GitHub Pages, WebDAV, Nextcloud and local folders) | 39 of 39 functions (`tst_publish_selection` 13 of 13, `tst_publish_protect` 8 of 8, `tst_publish_github` 13 of 13, `tst_publish_webdav` 5 of 5), all 57 `_data()` rows (`publishFlag` 10, `stripEncrypted` 12, `selection` 12, `plan` 5, `targets` 11, `namesAndPlaintext` 2, `wrongPassword` 5), + folder cancel, `messages`/`manifest`, direct `OcsShareClient` and 8 property tests over in-memory `FakeGitHub`, `FakeWebDavServer` and `FakeNextcloud` | single-threaded over lent `Http`/`HttpTransport`, `Post` and `Clock` (R7); `progress` is a listener (`on_progress`) rather than a signal and log lines are not written; `select_files` and `prepare_site` take `brulion-vault`'s `VaultConfig` alongside `VaultIndex` for `templates_folder`; timestamps are `IsoDateTime` (`Qt::ISODate` without ms), expiry dates `Option<Date>`, `SiteInput::now` `Option<DateTime>`; `protect_site` uses `brulion-io`'s `mime_for_path` table instead of `QMimeDatabase`; `describe` keeps POSIX `/` for folders and `check_target` treats leading `/` or `:` as absolute; atomic writes use a temp file + `std::fs::rename` instead of `QSaveFile` |
| `brulion-clipper` | `clipper`: the whole module — native messaging frames (`FrameDecoder` over any pieces, `TooLarge` ends the stream, `Truncated`), a clip request read as hostile input (`parse_clip_request`: sizes in UTF-16 units, hidden / `..` / absolute paths refused, control characters and bidi overrides dropped, links limited to http(s), file:, mailto:), the templates (built-in four, `fill_clip_template`: YAML-safe frontmatter, `key::` lines, Markdown text, empty lines left out; `frontmatter_as_block_properties`, `parse_published`), a page's HTML as Markdown with picture tokens (`convert_html` over `brulion-io`'s own parser and `Url::resolved`), `PictureBatch` (limits, private hosts, data: pictures) over `brulion-webpicture`'s fetcher and the host's network, the host manifests of five browsers on three systems with their installation (`install_host`, `uninstall_host`, Windows' registry lent as `Registry`); `brulion-qurl` gained `Url::resolved` / `is_relative`, `brulion-qt` `date_time_from_rfc2822` | 30 of 30 functions (`tst_clipper`: frames, requests, links, templates, pages as Markdown — its two fixtures read in place from `tests/core/clipper/fixtures` —, pictures, manifests, places, installation), every row, + tests of the edges (Windows' registry in memory, cancelling a batch, folders and pages as vault paths) and property tests (frames cut anywhere, hostile requests, templates of any text, HTML and data: URLs of any bytes) | times are wall-clock `jiff` dates, a time inside a daylight-saving gap stays as written; RFC 2822 read from the grammar (Qt's source is not at hand); `QFileInfo::isExecutable` is any execute bit; `default_host_program_in` takes the environment (a test cannot change the process's); the picture batch is a state machine (`start`, `on_finished`, `on_deadline`, `run_posted` for what the C++ posts to its loop); `tests/core/clipper/extension-test.sh` tests the browser extension's scripts under Node, not this module: it stays |
| `brulion-pdfoutline` | `pdfoutline`: the whole module — a PDF's objects without a PDF library (the lexer and parser with their nesting limit, cross-reference tables with /Prev and /XRefStm, cross-reference streams with PNG predictors, objects in object streams, Flate through `brulion-io`'s `gunzip`, a broken or missing table repaired by scanning for "n g obj"), the outline (`read_outline`: every entry once, depth and count limits, destinations by page object or number, /XYZ /FitH /FitBH /FitR, named ones in /Dests and the /Names tree, titles in UTF-16BE, UTF-8 and PDFDocEncoding), annotations written as an incremental update and read back (`add_annotations`, `change_annotations`, `read_annotations`) and a scan's invisible text layer (`add_text_layer`) — the update's bytes as the C++ writes them; `brulion-qt` gained `from_hex` / `to_hex` | 16 of 16 functions (`tst_pdfoutline`: the outline over four kinds of cross-reference, destinations, titles, hostile outlines, depth and length, the real `tests/data/pdf/spis.pdf`, broken streams, destination edges, damaged files — every prefix and every changed byte —, no outline; annotations added, kept, exact bytes, changed, the text layer, refused), every row, + property tests (garbage, valid files with bytes changed or cut, tables and streams claiming too much) and tests of a chain of /Pages nodes 100 000 long and of a Flate bomb | the walks of the page tree, the outline and the name tree are loops over a stack (the C++ recurses: a long chain of /Pages nodes overflows its stack); `QString *error` is `AnnotateError` (its `code()` the C++'s string); a lone surrogate in a title is U+FFFD; `QRectF` is `brulion_qt::geom::Rect`, `QDateTime` a wall-clock `jiff` date; numbers that overflow `int` saturate (C++: undefined); changes of one annotation keep the order given (`std::sort` does not promise it) |
| `brulion-cloudimport` | `cloudimport`: the whole module — `ApiClient` (Bearer tokens registered with `brulion-log`'s redaction while in use, https host/domain guards `is_https_host`/`is_https_domain`, retries on 429/503/504 and dropped connections with numeric or HTTP-date `Retry-After` and request spacing, body size limits), `Download` (`FileBudget`, progress/finished/failed listeners, cancellation), `OneNoteDownload` (Microsoft Graph notebooks, recursive section groups, paged pages with GUIDs/levels/order, page HTML and full-res resources → `OneNote/onenote.json` + `pages/*.html` + `resources/*`), `TodoistDownload` (Sync API POST form + comment files → `todoist.json` + `_attachments/<hash>/<name>`), `AirtableDownload` (bases, tables, 5 req/s spaced paged records, attachments without sending the token to CDN hosts → `airtable.json` + `_attachments/<hash>/<name>`), `UrlFilesDownload` (credential-free https downloads for CSV attachment cells); single-threaded over `brulion-sync`'s `http::HttpTransport` and host timer/clock (`CloudHost`, R7); user texts through `tr!` in context `CloudMessages` | 8 of 8 functions (`tst_cloudimport`: `oneNote`, `oneNoteFailures` all 4 rows, `retryAfter`, `cancel`, `todoist`, `todoistBadToken`, `airtable`, `urlFiles` — checking the emitted manifest/bundle JSON, files, headers, host isolation and warnings over an in-memory `HttpTransport` and virtual clock/timer loop; the importers themselves wait for `brulion-io` part B), + 9 unit/edge tests (host guards, `Retry-After` dates and leap days, refused URLs, no retry on timeout/too-large, token redaction, `@odata.nextLink` host guard, partial errors, Airtable error codes and filename sanitizing, total-bytes budget and cancel from `on_progress`) + 4 property tests | `attachment_input_path` copies `brulion-io` part B's `csvAttachmentInputPath` (SHA-1 prefix pinned by test); `QMimeDatabase`'s preferred suffix is a table of common MIME types; Airtable's attachment fields iterate in schema order (`QSet` in C++); `Retry-After` dates do not check weekday against date; `"%n MB"` replaces `%n` without catalog plural rules; signals are non-`Send` listeners (`on_progress`, `on_finished`, `on_failed`, `on_notebooks_listed`, `on_bases_listed`, `on_tables_listed`) and timers/clock are lent in `CloudHost` (R7) |
| `brulion-app-background` | `app/background`: headless background reminder check, Nextcloud/device-folder/CalDAV sync, Android reminder JSON payload, `brulion://` automation runner, concrete `brulion-caldav` providers (`CaldavSyncProvider`, `CaldavAlarmProvider`, `VaultCalendarFiles`), and headless service session coordinators (`target`, `payload`, `host`, `caldav`, `check`, `automation`, `entry`) over R7 host traits | 19/19 (`tst_background` 16/16 with all 9 `normalizedInterval_data` and 2 `upcomingIsTheSetTheAppHandsAndroid_data` rows, `tst_automation_run` 3/3 with all 7 `refuses_data` rows) + 7 `brulion-caldav` integration tests (`tests/caldav.rs`) + 8 edge/session/disk-interop tests + 5 property tests | no Qt or async runtime (`Post`, `BackgroundTimer`, `VaultFs`, `VaultClock`, `HttpTransport`, `FolderOpener`, `StoreLocker` lent by the host, R7); `brulion-caldav` is wired directly via `CaldavSyncProvider` and `CaldavAlarmProvider` over `VaultCalendarFiles` (with `CalendarSyncProvider` / `CalendarAlarmProvider` traits kept for custom hosts and fakes, `CheckEnv::with_caldav_providers` / `Check::use_caldav_providers`, and default wiring on `BackgroundCheckHost`); `AutomationRunner` reads `secrets/automation-keys.json` via `VaultFs` (`FsKeyLookup`); `Check::setFolderSynchronous` has no counterpart (`FolderDavTransport` always dispatches via `Post`); `src/app/background/` has no `tr()` texts |
| `brulion-app-qr` | `src/app/qr` (`QrShare`, `QrCodeView`): Markdown/plain-text note formatting with optional title and `((id))` block resolution via `QrHost`, multi-code chunking and index clamping, whole-device-pixel module sizing, grayscale picture and run-merged `PaintPlan` / RGBA rasterizer | 8 of 8 functions (`tst_qrview`: all `_data()` rows, decoded back with Reed-Solomon `qrdecode`) + 2 unit tests (host in Markdown mode, fractional DPR) + 3 property tests | `state()` is typed `ShareState` (`as_str()` keeps `"ok"` / `"empty"` / `"tooLong"`); signals are `ShareEvent` / `ViewEvent` drained with `take_events()`; `paint(QPainter *)` becomes `paint_plan()` / `paint_to_buffer()`; `picture()` returns `Option<QrPicture>` |
| `brulion-app-scan` | `src/app/scan` (`scanimage`, `ScanSession`): RGBA↔`Rgb` conversions, gray detection, downscaling, 90° rotations, perspective sample photo renderer, multi-page scan session folders in cache, corner detection/clamping/validation, straightening, looks, PDF export, resume and waiting-scan discovery over `ScanHost`; user texts through `tr!` in context `brulion::scan::ScanSession` | 6 of 6 functions (`tst_scansession`: upright EXIF photos, rasters, JPEG gray/quality, two-page scan + PDF `/MediaBox` proportions, resume across sessions, failures) + 1 unit test (`blackwhite` look and cache write failures) + 6 property tests | static `setFolderRoot`/`setClock` move onto `ScanHost` (no global mutable state); `QUrl` values are UTF-8 URL strings; signals are `ScanEvent` drained via `take_events()`; tests run over in-memory `FakeScanHost` with a synthetic JPEG codec matching `docscan::jpeg_info` |
| `brulion-app-widgets` | `src/app/widgets` (`widgetactions`, `widgetsnapshot`, `widgetpublisher`): quick-add action JSON codec and Markdown block formatter, v1 widget snapshot builder (`TaskListModel`, `CalendarModel`, shared `SnapshotCaches`, empty/locked variants, `capture_days`, byte-exact `brulion-qtjson` output), and `WidgetPublisher` (debounce, inactive flush, midnight timer, app-lock redaction, action draining/requeuing, reminder resend) over `WidgetHost`; user texts through `tr!` in context `brulion::widgets::WidgetActions` | 15 of 15 functions (`tst_widgets`: byte-for-byte match against `tests/data/widgets/snapshot-v1.json`, all rows of `refile-cases.json` and `journal-cases.json`, shared caches, limits, empty, locked, `captureDays`, multiple reminders, queued actions) + 3 `WidgetPublisher` tests + 3 property tests | `build_snapshot` takes `Rc<dyn PlanningHost>` (`IndexPlanningHost` adapts `Rc<RefCell<VaultIndex>>`); `WidgetPublisher` timers are driven by the host (`fire_debounce`, `fire_midnight`) and transitions reported via `take_events()`; `"%n entry(ies)..."` substitutes `%n` directly |
| `brulion-app-diag` | `src/app/diag`: `logexport` (header, file name, clipboard cap), `LogModel` (filters, diacritic-insensitive search, live follow & repeats, earlier sessions), `LogController` (Desktop/Android/Wasm actions, verbosity, redacted export, clipboard/share/save/download/clear), and UI-free `webselftest` state machines (`stroke_facts`, `parse_self_test_args`, `WebPicturesSelfTest`, `PenSelfTest`, `PdfSelfTest`, `LinkPartsSelfTest` + `sample_link_boxes`, `ChatSelfTest`, `MediaSelfTest` + `generate_test_tone_wav`); `LogSource`/`LoggerSource` and `DiagHost` traits (R7); `tr!` in contexts `brulion::diag::LogExport` and `brulion::diag::LogController` | 6 of 6 functions of `tst_diag_logexport`, 8 of 8 functions (7 of 7 `_data()` rows) of `tst_diag_logmodel` with `ViewMirror`, all UI-free cases of `tst_webselftest` (all 5 `strokeFacts` rows, web pictures/pen/pdf/linkparts/chat/media state machines), Android/Wasm edge tests, + 6 property tests | `diagqml.h`, `QObject`/`QAbstractListModel` wrappers, `QQuickItem` visual-tree walking (`shownTextsFindsVisibleOnly`, `QQuickWindow` integration) stay in the host shell; signals are `take_events()`; clock and timers are host-driven |
| `brulion-app-entry` | `src/app/entry`: desktop & Android startup (`AppStart`, `linux_start`, `fonts_folder`, `collect_font_files`, `android_start`), saved journal state codec (`brulion-qtjson`) and deferred restore (`PendingRestore`), localized journal look (`tr!` context `ContentJournalDay`), column metrics (`text_column`) and long dates (`brulion-dates`), platform bridges (`PlatformClipboardBridge`, `PlatformUrlBridge`, `PlatformPictureCodecBridge` + `parse_svg_size`), and `AppSession` lifecycle (`make_app`, `open_window`, `release`); `DesktopEnv`, `EntryFs`, `EntryHost` traits (R7) | 3 of 3 functions (7 of 7 `_data()` rows) of `tst_app_entry_linux`, Android start paths, all UI-free logic of `tst_app_entry` (session lifecycle, saved-state restore & all 4 unusable-state rows, Polish desktop/touch prompts, column geometry, failed open, clipboard/picture/URL bridges), + 6 property tests | `linux/main.cpp`, `windows/main.cpp` (`tst_app_entry_windows`), `android/brulionprogram.cpp` + `android/apk/*` and GUI rendering (`JournalView`, `AccessibilityTree`) stay in the host shell; lifecycle signals are `take_events()` |
| `brulion-app-notify` | `src/app/notify` (Phase 7): `soundchoice`, `notifier`, `desktop` (`DesktopNotifier`, `NotificationBus`), `toastxml` (Windows toast XML over `brulion-qxml::Writer` and activation parser), `androidpayload` (reminders, timers, AI messages, `"Done"` requests in local wall-clock time, sound channels), `remindersounds` (`ReminderSounds` over `SoundStorage`), and the OS adapter state machines `android` (`AndroidNotifier`), `dbus` (`DBusNotificationBus`), `wintoast` (`WindowsToastBus`) and `web` (`WebNotifierSink`) behind narrow host traits, plus fakes (`testing`) | 43 of 43 UI-free functions (`tst_notify` 30/30 with every row, `tst_notify_sounds` 10/10, `tst_windowstoastbus` 3/3 over `FakeWinToastHost`), + 6 adapter/async/DST/translation tests + 7 proptests (56 tests total); not ported: `notifyselftest.cpp` (`tst_notify_sounds_qml*`) | signals are events (`take_events()`), alarm ring timer is host-driven, Wayland activation tokens are `NotifierEvent::ActivationToken` (no `setenv`, R11); typed `HintValue` instead of `QVariantMap`; `ZonedDateTime` is always valid (`QDate()` is `Option<Date>`); no lone UTF-16 surrogates in `&str` (R5); `"Snooze %n min"` replaces `%n` directly; `ReminderSounds` has no static singleton; `is_sound_file` recognises both Unix and Windows absolute paths |
| `brulion-app-pdf` | `src/app/pdf` (UI-free logic) + `platform/pdfsearch`/`pdftext`: `PdfPageLayout`, `PdfVisiblePages`, `PdfViewModel` (opening, chunked sizes, zoom/anchor, spreads, detail tiles, search + OCR fallback, selection, outline, links, password unlock), `PdfReaderPool`/`ReaderLease`, `PdfPagePictures`, `PdfThumbnails` (PNG `tEXt` + `.err` JSON + LRU + pruning), `text_layer_of`, `brulion-pdfoutline` annotation/outline helpers | 53 of 53 UI-free functions (`tst_pdflayout` 13/13, `tst_pdftextlayer` 1/1, `tst_pdfthumbnails` 11/11, `tst_pdfviewmodel` 28/28, every row; real `tests/data/pdf/` fixtures for outline/annotations/OCR) + 4 extra unit/edge tests + 5 proptests | UTF-8 byte offsets in search/selection (R5), UTF-16 units kept for persisted OCR `Word`/`ocr_char_boxes` and title/URL limits (R8); `-1`/`NaN` sentinels are `Option<_>`; `QVariantMap`s are typed structs; explicit `PdfReaderPool` (no singleton); signals/timers/threads are events, timer flags and `Send` jobs (R7); `tr!` in context `brulion::pdfview::PdfViewModel` |
| `brulion-app-projects` | Phase 7 (`src/app/shell/`: `codeprojects.{h,cpp}`, `codeworktrees.cpp`, `codeclones.cpp`, `codeconfig.cpp`, `codeeditors.cpp`, `codescriptsmodel.{h,cpp}`, `codethreads.{h,cpp}`, `remoteprojects.{h,cpp}`): `CodeProjects` (registry, pins, order, icons, defaults, JSON settings persistence, `t3.json` watching/polling, scripts merging, deleted-thread undo, thread file drops), `parse_config` (scripts, `defaultThreadEnvMode`, `iconPath`, `worktreeSubmodules`, `worktreeSparsePatternsPath`), worktrees/branches/PRs (with AI branch namer, submodules, sparse checkouts, `gh` checkout/title), repository cloning (`git clone --progress`, ssh ↔ https retry, cancel/retry/dismiss, `gh repo list`), editors (`known_editors`, `editor_arguments`, POSIX/Windows command splitting, `.cmd`/`.bat` quoting), `CodeScriptsModel`, `CodeThreads` (settle/snooze/wake, scratch promotion, auto-settle, worktree tidying), and `RemoteProjects` (computer list, id collision `~host`, HTTP worktrees/branches/changes/diff/git, cached storage); user texts via `tr!` | 22/22 test groups of `tst_codeprojects.cpp` (all `_data()` rows) + 1/1 of `tst_remoteprojects.cpp` (`sameIdOnTwoComputers`) + `RemoteProjects` HTTP git/changes/diff/errors/storage/forwarding, `CodeThreads` settle/snooze/promotion/tidy, Windows command/batch helpers, and 11 `proptest` property tests over `FakeProjectsFs`, `FakeLauncher`, `FakeThreadsHost`, `FakeSpawner`, `FakeHttp`, `FixedClock` | Single-threaded `Rc<RefCell<...>>` handles (R7); Qt signals become `take_events()` queues; timers and config watchers are host-driven (`fire_config_timer`, `poll_configs`, `fire_clone_timer`, `fire_namer_timeouts`, `fire_hourly_timer`); live clone stderr progress is fed via `report_clone_stderr`/`report_clone_progress`; `"%n file(s) put back"` replaces `%n` without catalog plural rules |

The Markdown module, C++ -O2 against Rust's release profile on `tests/bench/bench_markdown.cpp`'s
rows and `benchdata.h`'s inputs (byte-identical: the digests are compared): parse_note, BlockDocument
(load; typing: `setBody` alternating a block's body with a longer one, the short and the long way, and
a keystroke as PageController handles it — setBody, the whole text, the frontmatter's mode key) and
the InlineRenderer (`scripts/markdown-bench.py`, medians of 5 rounds alternating the two, each row
the median of seven ~100 ms batches; 2026-12-04 on the x86_64 desktop shared with other sessions,
load 13–31). Phase 2's gate ("typing no slower") holds for the crate itself; the facade's cost
(offsets, the C++ structures from one flat buffer) comes on top and is measured when it lands.

| Row | C++ -O2 µs | Rust release µs | Rust / C++ |
|---|---|---|---|
| parse document 1 KB | 63.6 | 22.0 | 0.35 |
| parse document 5 KB | 297.1 | 87.9 | 0.30 |
| parse document 20 KB | 1092.9 | 383.3 | 0.35 |
| parse document 50 KB | 2461.3 | 681.7 | 0.28 |
| parse document 1 MB | 47055.5 | 22246.6 | 0.47 |
| parse journal outline 200 blocks | 904.6 | 394.1 | 0.44 |
| parse outline 5000 blocks | 18542.2 | 7335.0 | 0.40 |
| parse inline html x2000 | 269.3 | 140.3 | 0.52 |
| parse inline html x5000 | 727.9 | 342.2 | 0.47 |
| parse inline html x20000 | 2841.0 | 1337.7 | 0.47 |
| parse flat list 1000 items | 2159.2 | 609.6 | 0.28 |
| parse flat list 5000 items | 9518.4 | 2571.7 | 0.27 |
| parse flat list 20000 items | 41286.9 | 10883.2 | 0.26 |
| parse flat list 50000 items | 80472.3 | 33157.5 | 0.41 |
| parse links+tags 1000 lines | 2761.6 | 1370.3 | 0.50 |
| parse links+tags 5000 lines | 24054.8 | 5804.4 | 0.24 |
| parse links+tags 20000 lines | 99138.4 | 25277.6 | 0.25 |
| parse one paragraph 1000 links | 965.8 | 282.2 | 0.29 |
| parse one paragraph 5000 links | 4828.0 | 1426.1 | 0.30 |
| parse one paragraph 5000 '<' | 325.0 | 101.6 | 0.31 |
| parse one paragraph 20000 '<' | 997.9 | 512.8 | 0.51 |
| blockdoc load outline 500 blocks | 3792.5 | 1769.1 | 0.47 |
| blockdoc 500 blocks setBody | 5.4 | 1.9 | 0.36 |
| blockdoc 500 blocks setBody the long way | 76.9 | 67.4 | 0.88 |
| blockdoc 500 blocks keystroke | 21.2 | 5.1 | 0.24 |
| blockdoc load outline 5000 blocks | 39702.1 | 10863.2 | 0.27 |
| blockdoc 5000 blocks setBody | 9.0 | 2.2 | 0.25 |
| blockdoc 5000 blocks setBody the long way | 921.5 | 665.1 | 0.72 |
| blockdoc 5000 blocks keystroke | 235.1 | 63.2 | 0.27 |
| renderBlock plain sentence | 2.2 | 0.7 | 0.29 |
| renderBlock link + tag + bold | 16.4 | 4.5 | 0.27 |
| renderBlock task with dates | 15.4 | 5.1 | 0.33 |
| renderBlock journal link + url + code | 14.8 | 3.7 | 0.25 |
| renderBlock paragraph 2 KB, 20 links | 161.8 | 69.5 | 0.43 |
| renderPage 200 blocks | 1511.6 | 724.7 | 0.48 |
| renderPage 5000 blocks | 36184.1 | 11747.8 | 0.32 |

#### `brulion-index`: the API decisions

The index is the heart of every later module (dataview, views, reminders, attachments, notebook,
io, extensions), so its Rust API was decided before any of them moves (2026-12-04, recorded in the
crate's documentation too):

* **No QObject, no timers, no threads, no clock (R7).** `VaultIndex::changed()` becomes a pending
  flag: `take_changed()` returns it once per event-loop turn (the C++'s zero timer) and `end_batch()`
  returns true when the outermost batch closes with a change (the C++ emits there). The full-text
  index's background upkeep (the C++'s 300 ms idle timer and 8 ms slices, or the search worker's
  jobs on the index loader's pool) is driven by the host: `search_step(out_of_time)`, or
  `take_search_job()` → `SearchJob::run()` on any thread → `apply_search_job()`, with the C++'s
  rules (one job at a time, a document applied only while its note still has the text it was made
  from). `RelocationPlanner`, `SnapshotTaker` and the cache's `Writer` step the same way: the time
  budget is an `out_of_time` callback the host implements.
* **Owned data, shared like Qt's.** Paths in results are `Arc<str>` (`SharedPath`); the derived
  lists (`paths()`, `tasks()`, `tags()`, …) are `Arc<Vec<_>>`, built on first use and patched with
  every change copy-on-write (`Arc::make_mut`: a list a consumer still holds is copied first, as Qt
  detaches a shared `QList`); a task in a result is the parse's `Arc<Task>`. A note's record
  (`Entry`: path, text, `Arc<ParsedNote>`, content key, recency, the keys it is filed under) is
  immutable once filed and shared with the lists and the cache's snapshots; the resolution of its
  links, which changes as names come and go, lives beside it in the index. The name table is an
  `Arc<NameTable>` too, so a relocation plan keeps the names of before the move without a copy of
  the whole table. The C++'s const methods that build lists on first use are `&self` over a
  `RefCell`: `VaultIndex` is `Send`, not `Sync` (the C++ is single-threaded as well).
* **Incremental updates as values:** `changes_since(version)` → `IndexChanges { complete, notes,
  names }`, followed by `IndexFollower` / `NoteCache<V>` (`notecache.h`) and `QueryCache`, which
  evaluates only the notes a change names.
* **`-1` is `None`, positions are bytes (R5):** a page item's block, a title-only hit's line, a
  missing target. Excerpts, "shortest path" and every "sorted by code units" stay in UTF-16 units
  (`utf16_len`, `utf16_cmp`), so results are the C++'s to the character and in the C++'s order.
* **Persistence:** the index has no database. Its only file is the index cache
  (`index-cache.bin`, `BRULIDX1`), which the Rust writes and reads byte for byte as the C++ does —
  positions converted to UTF-16 units at the format's edge — so either side reads the other's
  file until the facade switches (R8 allowed a rebuild; none is needed).
* **Texts for the user** (query errors, group labels) are `Tr { context, source, args }`: the
  C++'s `QCoreApplication::translate` source text and its `.arg()`s, translated by the bridge
  (R12); `Tr::english()` is the untranslated C++ text byte for byte.

## Rules while the move runs

These go into CLAUDE.md when Phase 0 lands:

* A module marked as moved (Progress, below) is changed in `rust/crates/brulion-<module>` only.
* New core code goes into Rust when everything it depends on has moved; otherwise into C++ as
  before.
* A Rust change comes with its tests, clean `cargo clippy` and `cargo fmt`, and its docs.
* The project's rules apply to Rust as they do to C++: English identifiers and comments, Polish
  test text with diacritics, reminders in local wall-clock time, content edits as pure functions
  that keep line endings and untouched bytes, no evaluation of note content by a script engine.

## Progress

| Phase | Started | Done |
|---|---|---|
| 0 — foundation | 2026-12-04 | 2026-12-04, the gate but the release (branch `t3/rust-phase0-foundation`: every artifact's build calls Rust; `nix flake check`, CI's sanitizer job and the other workflows green; sizes and build times in docs/PERFORMANCE.md "Rust in every build"). The release that closes the gate is the coordinator's. |
| 1 — leaves | — | — |
| 2 — text, dates, calc, Markdown | — | — |
| 3 — notebook on disk | — | — |
| 4 — network and sync | — | — |
| 5 — top of the core | — | — |
| 6 — binaries without an interface | 2026-12-06 (the CLI's framework and commands; `brulion-app-background` and `brulion-cli-serve` 2026-12-07) | 2026-12-07 (all 183/183 CLI commands wired in `brulion-cli` over `brulion-cli-serve`, plus `brulion-app-background` with CalDAV) |
| 7 — the app's logic | 2026-12-04 (`brulion-app-editor`, `-planning`, `-content`, `-code`, `-attachments`, `-extensionviews`, `-qr`, `-scan`, `-widgets`, `-terminal`, `-diag`, `-entry`, `-drawing`, `-navigation`, `-canvas`, `-notify`, `-ui`, `-media`, `-settings`, `-projects`, `-chats`, `-workspace-ops`, `-ai-devices`, `-calendars`, `-sync`, `-extensions`, `-io`, `-pdf`, `-services`, `-workspace`, `-background`) | 2026-12-07 (all 31/31 app logic crates landed and tested in `rust/crates/brulion-app-*`) |
| 8 — `atrament-rs` | 2026-12-04 | superseded 2026-12-07 (UI target switched to Tauri v2) |
| 9 — the interface on Tauri v2, Qt out | 2026-12-07 (M1–M5: React 19 + TypeScript + Vite `web/` frontend implementing Nocny 2 with 123 Vitest tests and IndexedDB/`localStorage` WASM snapshot persistence; pure-Rust unified `brulion-app-shell` implementing all 65/65 RPC methods and 7 `ShellEvent` variants over `VaultFs` + `Clock`; standalone `src-tauri/` shell building the Linux desktop `brulion` binary embedding `web/dist`, Android `aarch64-linux-android` `libbrulion_lib.so` cdylib, and `brulion-android` Kotlin plugin; standalone `src-wasm/` shell building the `wasm32-unknown-unknown` `brulion_wasm.wasm` cdylib) | — |

## Open questions

* Which streams' work waits while its module moves.
* io's paper documents (the PDF export and `printNotes`): the PDF backend and the layout. The C++
  turns the paper HTML into a `QTextDocument` and lets `QPdfWriter` lay it out and paint it (fonts,
  line breaking, lists with markers, tables across pages, a footer "n / N", a PDF 1.6 with the
  fonts and pictures embedded); "What replaces what" names [`krilla`](https://github.com/LaurenzV/krilla)
  or `printpdf` for the PDF, and neither lays text out, so the layout is a second choice: Atrament's
  text and layout crates (`atrament-text`, `atrament-layout`) or a flow written for paper. Pictures:
  the preparer (EXIF-turned, scaled to 2400 px, SVG rasterized at twice its size — `resvg` — and
  re-encoded: the `image` crate). `brulion-io` holds what does not depend on the choice (the paper
  HTML, the DOCX, the page layout and style sheet, the document model) behind `paperdoc::PaperRenderer`.
  What `tst_io_paper` needs of the backend and what is not ported until it exists: `pdf`
  (`%PDF-1.6` … `%%EOF`, `/FontFile2` or `/FontFile3`, an image XObject, the link `https://example.org/remont`,
  no `data:image`, no warnings), `pdfPaperSizes`' `/MediaBox` (595.3 × 841.9 pt A4, 612 × 792 Letter),
  `pdfOfManyNotesHasAPagePerNote` (five notes, five pages), `printOnAPagedDevice` (`printNotes` on a
  paged device: ≥ 2 pages, the same count in the PDF, no warnings, a null device 0) and the PDF half
  of `hostile` (a 6000-row table, 60 list levels, a 20 000-character word, a 400-node diagram: a
  PDF with at least one page, in bounded time). To record in this file before the code: the PDF
  library, the layout engine, the fonts (bundled or the system's), the SVG rasterizer.

### Settled (2026-12-07)

* **Phase 9 web frontend stack:** React 19 + TypeScript + Vite (`web/`, implementing Nocny 2 with
  bundled UI fonts and Zustand state; 123 Vitest tests).
* **Phase 9 IPC and browser transport:** Unified typed JSON-RPC (65 methods) + 7 `ShellEvent`
  variants in `rust/crates/brulion-app-shell`, shared 1:1 between Tauri v2 (`src-tauri/`, carrying
  over the shell structure and `brulion-android` Kotlin plugin from `archive/web-v1`) and the
  browser WebAssembly build (`src-wasm/`, with IndexedDB/`localStorage` snapshot persistence in
  `web/src/rpc/wasmPersistence.ts`).
* **Transitional C++/Qt facades:** Halted. Existing facades in `main` remain intact and green; all
  remaining core, CLI, and app logic lands directly as pure-Rust crates powering `brulion-cli`,
  `brulion-app-background`, `src-tauri/`, and `src-wasm/`.
