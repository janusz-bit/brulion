# Brulion in Rust — the migration plan

The user's decision (2026-12-04): Brulion moves from C++20 + Qt 6 to Rust, **incrementally**, and
its interface ends on **Atrament ported to Rust**. This document is the plan: the decisions, the
starting point, what replaces what, the order of the work with each phase's gate, the risks and
the rules for anyone changing code while the move runs. A change to a decision recorded here
changes this document first.

**Status:** started 2026-12-04 (the user: "rewrite the whole project in Rust", and Atrament resumed
as `atrament-rs`): Phase 0 runs, and Phase 8 and the first modules' ports run beside it as pure
crates (below, "Before the bridge"). Phase 0's foundation is built (below, "Phase 0 as built"):
every binary links Rust and calls it at start, and crypto's SHA-2 is the first function in Rust;
its gate holds but for the release itself (Progress).

## Decisions

| # | Decision | Why |
|---|---|---|
| R1 | **Incremental, never a second app beside the first.** One module at a time moves to Rust behind a [`cxx`](https://cxx.rs) bridge; the C++ app keeps building, passing its tests and shipping releases from `main` between any two steps. | Many streams change the code every day: a rewrite beside it chases a moving target, and two code bases mean every fix twice. A ported module is used by the shipping app at once, so it meets real notebooks from its first release. |
| R2 | **The end state has no Qt and no C++ of Brulion's own:** the core, the CLI, the app's logic, the platforms and the interface are Rust; the interface is Atrament ported to Rust (`atrament-rs`). C++ stays only inside third-party libraries reached through bindings (llama.cpp, whisper.cpp, Luau's Analysis, PDFium). | The user's choice. Atrament already draws from a flat scene with GPUI's model (docs/ATRAMENT.md D4, D5), as Rust's UI libraries do, and its GPU path already runs on wgpu, a Rust library (through wgpu-native). |
| R3 | **Bottom-up along the core's dependency graph.** A ported module's C++ header stays as a thin **facade** over Rust for as long as C++ code uses it; its C++ implementation is deleted. The small helpers on `QString` (`util`, `text`, `log`) live in both languages until their last C++ user is gone. | A facade leaves the module's C++ users untouched; deleting the C++ implementation at once keeps one source of truth. A `QString` helper is no use as a facade: its callers want `QString`. |
| R4 | **Once a module is in Rust, it changes only in Rust.** Its C++ files hold the facade and nothing else; a CI check fails a change that adds logic there. | Otherwise the streams keep fixing C++ that is about to go, and the two drift. |
| R5 | **Text is UTF-8 in Rust; positions are byte offsets.** The UTF-16 offsets of `QString`, the editor (`BlockDocument`, `PageController`, Vim's columns, PDF character boxes) and Atrament (D3) are converted only in facades, only for positions that cross the bridge. | Every Rust text library (regex, parley, harfrust, tree-sitter, …) works in UTF-8; carrying UTF-16 into Rust would fight all of them. The conversion is in one place and testable. |
| R6 | **The C++ tests are the oracle.** Before a module's C++ implementation goes, the same inputs — its test rows plus generated ones — run through both implementations over the bridge and agree (differential tests); then its tests move to `cargo test` with the same rows (Polish text, edge cases, malformed input), and ctest runs them. | 231 of the 281 test files in `tests/core` are data-driven (1137 `_data()` functions): years of edge cases, the specification the port must meet. |
| R7 | **The core does no I/O of its own during the move: the host lends it.** HTTP, timers, processes and the event loop come in through Rust traits (`Http`, `Clock`, `Spawner`, …). While the app is Qt, C++ implements them over `QNetworkAccessManager` (`sync/http.h`) and Qt's event loop; at the end, Rust implementations (reqwest + rustls natively, fetch in the browser) take over. Blocking work runs on a thread the host owns and reports back through a callback posted to the main thread. **No async runtime inside the core.** | One network stack and one event loop in the app (proxies, certificates, Android's lifecycle) until Qt goes; the browser build is single-threaded; a runtime-free core runs the same in the app, the CLI and the tests. |
| R8 | **Persisted formats and protocols do not change** (list below). Rust reads and writes them byte for byte as C++ does; a format change is its own decision recorded here. Caches (`index-cache.bin`, the semantic vector index) may be rebuilt once when their writer moves. | Old and new versions sync with each other over Syncthing and Nextcloud; a notebook is the user's data; scripts and AI agents parse the CLI's JSON. |
| R9 | **One Rust static library per binary** (`brulion_rust`), from one crate (`brulion-bridge`) that holds every `#[cxx::bridge]` and depends on the module crates. | Two Rust static libraries in one binary each carry Rust's standard library and clash at link time. |
| R10 | **No exceptions and no panics across the bridge.** Bridge functions return status values, never throw; a panic in Rust aborts through the crash reporter. | The Android and browser builds must not rely on exceptions crossing a language boundary. |
| R11 | **`#![forbid(unsafe_code)]` in every core crate;** `unsafe` only in `brulion-bridge`, the platform crates and Atrament's GPU and platform layers, each block with a `// SAFETY:` comment. | Notes come from anywhere (imports, sync): memory safety in the code that reads them is the main gain of the move. |
| R12 | **Translations stay in Qt's `.ts` catalogs** (`i18n/`, 9600 messages in Polish and German) until Qt is gone: Rust marks strings with a `tr!` macro, a script adds them to the catalogs beside lupdate's, `build.rs` compiles the catalogs into tables. | One place for the translators of three languages, no second format in the middle of the move. |
| R13 | **AGPL-3.0 stays;** every crate's license is checked by `cargo deny` in CI; crates are vendored for offline builds (Nix, F-Droid). | Brulion's license (LICENSE); Nix and F-Droid build without network. |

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
| qrcodegen | [`qrcodegen`](https://docs.rs/qrcodegen) (the same author's Rust port) | |
| io's own SQLite reader | ported as it is (read-only, no C) | imports of Apple Notes, Trilium |
| Luau | [`mlua`](https://docs.rs/mlua) with its `luau` feature | Luau's **Analysis** (type checking against `brulion.d.luau`) has no Rust binding: a small C++ shim behind `cxx` |
| llama.cpp, whisper.cpp | `llama-cpp-2`, `whisper-rs`, or the existing wrappers behind `cxx` | `3rdparty/*/pin.json` stays the pin |
| Hunspell | [`spellbook`](https://github.com/helix-editor/spellbook) (reads Hunspell's dictionaries) or the C library | Android keeps its system spell checker through Kotlin |
| Tesseract (loaded at run time) | `libloading` | |
| PDF: PDFium, Qt PDF, poppler, Android's `PdfRenderer` | `pdfium-render` on the desktop, `PdfRenderer` through Kotlin on Android; Qt PDF and poppler dropped | io's paper documents: [`krilla`](https://github.com/LaurenzV/krilla) or `printpdf` for PDF, an own DOCX writer |
| QPainter, Qt SVG (drawings, canvases, their export) | Atrament's raster and scene, [`resvg`](https://github.com/linebender/resvg) / `tiny-skia` | |
| Image decoding (Qt's plugins, Atrament's libpng, libjpeg, libwebp, WIC) | the [`image`](https://docs.rs/image) crate's pure-Rust decoders | untrusted pictures meet memory-safe code |
| Qt Multimedia + FFmpeg (playback, video, recording) | per platform: GStreamer (`gstreamer-rs`) or Media Foundation on the desktop, `MediaPlayer`/`MediaCodec` through Kotlin on Android, `<audio>`/`<video>` on the web; `cpal` for recording | decided in Phase 9; no single Rust library does all of it |
| Printing (`QPrintDialog`, Android's `PrintManager`, the browser) | the XDG print portal ([`ashpd`](https://docs.rs/ashpd)), Windows' print API, `PrintManager` through Kotlin, the browser's print | |
| File pickers (QPA, portals, `QWasmLocalFileAccess`, SAF) | [`rfd`](https://docs.rs/rfd) / `ashpd` on the desktop, SAF through Kotlin, `<input type=file>` on the web | |
| The tray, its layer-shell calendar | [`ksni`](https://docs.rs/ksni) (StatusNotifierItem) on Linux, `tray-icon` on Windows; `smithay-client-toolkit` for the layer-shell surface | |
| D-Bus notifications; WinRT toasts, the Run key | [`zbus`](https://docs.rs/zbus); the [`windows`](https://docs.rs/windows) crate | |
| Qt's JNI (`QJniObject`, `RegisterNatives`) | [`jni`](https://docs.rs/jni) + `ndk`; the Kotlin stays | |
| Emscripten (`EM_JS`, IDBFS, Qt for WebAssembly single-threaded) | `wasm32-unknown-emscripten` while Qt stays; `wasm32-unknown-unknown` + `wasm-bindgen`/`web-sys` (IndexedDB, Notification, BroadcastChannel) at the end | |
| `QLocalServer` (single instance, remote control) | Unix sockets with `SO_PEERCRED` (`rustix`), named pipes with the SID check (`windows`) | |
| Atrament: own flexbox | `layout/flexbox.cpp` ported (`atrament-layout`) | D9 rejected Taffy for being Rust; that reason is gone, and Taffy lost on `browser_scenes.html` and the layout benchmark (Phase 8, "measured") |
| Atrament: HarfBuzz, own UAX #14/#29, no bidi | [`harfrust`](https://github.com/harfbuzz/harfrust) + `skrifa` under the own paragraph layout, ported (`atrament-text`); bidi later through `unicode-bidi` | parley as a whole was slower by a third on Atrament's text benchmark (Phase 8, "measured"); D3 (UTF-16) is reversed by R5 |
| Atrament: its own Wayland, X11, Win32, Android and web platforms | [`winit`](https://github.com/rust-windowing/winit) (+ `android-activity`) where it covers what Atrament needs; Atrament's own code ported where it does not (Wayland text-input-v3, Android's `InputConnection`, the web's hidden textarea, the touch gestures) | |
| Atrament: renderers (wgpu-native, Dawn, WebGL2, QRhi, CPU) | [`wgpu`](https://wgpu.rs) (Vulkan, DX12, Metal, GL, WebGPU, WebGL2) and the CPU reference renderer ported | `atrament.wgsl` already is WGSL |
| Atrament: accessibility bridges (Qt, AT-SPI, UIA, Android, web) | [`accesskit`](https://github.com/AccessKit/accesskit) | D13 named AccessKit already |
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
  `rust_<crate>`; ctest also runs `rust_clippy` (`-D warnings`), `rust_fmt`, `rust_deny`
  (`rust/deny.toml`: licenses, bans, sources), `rust_bridge_rules` (`scripts/rust-bridge-check.py`)
  and `rust_tr`. `BRULION_RUST_CHECKS=ON` makes a missing tool an error, `BRULION_RUST_OFFLINE=ON`
  runs Cargo without the network.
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
| P5 | **`tr!` asks `QCoreApplication::translate`** while Qt is in the process; the catalogs compiled into tables by `build.rs` (R12) wait for the first binary without Qt (Phase 6). | Rust's texts follow the language the app loaded, from the same `.qm` files. |
| P6 | **Rust's texts reach the catalogs through `src/core/bridge/trtexts.cpp`**, a file of `QT_TRANSLATE_NOOP` that `scripts/rust-tr.py` writes (and the texts it adds to `i18n/*.ts` at once). | lupdate runs with `-no-obsolete`: a text added to a catalog but found in no source would be dropped, with its translations, by the next `update_translations`. |
| P7 | **A QString's lone surrogate crosses as U+FFFD** (`bridge::utf8Of`). | `QString::toUtf8()` drops it, which would shift every position after it by one (found by tst_bridge's round trips). |
| P8 | **The first function: crypto's SHA-2** (one-shot and in pieces). | Small, stateless enough, used by the app (Meld's oldest notes) and checkable against BearSSL, which stays in the build for the module's other primitives. |
| P9 | **Log levels:** error → critical, warn → warning, info → info, debug/trace → debug; **categories:** `brulion_<module>[::…]` → `brulion.<module>`, a target already named `brulion.…` as it is, other crates → `brulion.rust`. A panic is logged (critical, `brulion.rust`) and the log written before the abort. | One event log with its redaction, verbosity and filters for both languages; a crash report says what panicked. |
| P10 | **The host's callbacks are always queued** to its main thread, also when asked there: never inside `send`, `cancel`, `spawn` or `kill`. | A Rust caller holding a lock while it sends cannot deadlock on its own callback. |
| P11 | **Rust outside Nix comes from rustup** pinned by `rust/rust-toolchain.toml` (`scripts/rust-setup.sh`, rustup-init's SHA-256 pinned); F-Droid's recipe uses rustup's srclib and fetches crates during the build. | The runners have rustup; one file pins the version for Nix, CI, F-Droid and people. |
| P12 | **Android CI builds the bridge for all three ABIs** (NDK r27c's Clang for cxx's C++); the APK stays arm64-v8a, `nix build .#brulion-android-x86_64` the emulator's. | Every ABI proven without three Qt-for-Android downloads per run. |
| P13 | **jiff without its time-zone database** for now (`default-features = false`, civil dates). | Reminders are local wall-clock time; zones come with the module that needs them (and their size is measured then). |
| P14 | **cargo-deny's licenses, bans and sources fail a run; RustSec's advisories warn** (CI's lint job). | A new advisory appears without a change of ours; it must be seen, not block every stream. |
| P16 | **Two Cargo workspaces** (2026-12-04, Phase 0 merged with the crates ported before the bridge and atrament-rs): `rust/` holds Brulion's crates (`members = ["crates/brulion-*"]`; 174 crates in its lock), `rust/atrament/` atrament-rs's (`members = ["../crates/atrament-*"]`, 353 crates). The atrament crates stay in `rust/crates/atrament-*` and name their root with `package.workspace = "../../atrament"`; Cargo runs for them in `rust/atrament` (their check scripts, CI's `atrament-rs` job, `atrament-rs-windows.yml`). `rust/atrament/deny.toml` is a link to `rust/deny.toml`: one policy. ctest runs Brulion's crates (`rust_<crate>`, clippy, fmt, deny over `rust/`), not atrament-rs; the Nix builds take `rust/` without atrament-rs (`nix/rust-sources.nix`). Phase 9, when a binary links atrament-rs, joins the two again. | Vendored, one lock was 575 MB of sources (77 MB compressed) — wgpu, winit, the `windows*` crates with their import libraries, AccessKit, zbus — for an app that links none of it: every Nix build (`importCargoLock`), the release's `rust-vendor` tarball (Flathub, distributions) and the Nix checks' compile would carry it. Apart: Brulion's 108 MB (18 MB compressed), atrament-rs's 468 MB (59 MB). Moving the crates into `rust/atrament/crates` would break their 30 paths to the repository's fonts, goldens and shaders (and every running stream's patches): `package.workspace` keeps them. |
| P17 | **jiff is civil-only in `[workspace.dependencies]`** (`std`, `alloc`); the crates that need zones (`brulion-dates`, `-schedule`, `-markdown`, `-log`, `-comments`, `-vault`) name `tz-system`, `tzdb-zoneinfo`, `tzdb-bundle-platform` themselves. | Keeps P13 for the bridge, so for every binary, while the ported crates keep their zones: Cargo unifies features over the packages it builds, and the app builds only `brulion-bridge`'s. |
| P18 | **clippy's `needless_range_loop` is allowed** in both workspaces (`[workspace.lints.clippy]`); clippy's other lints stay errors (`-D warnings`). | The ports follow their C++ line by line, where the loop's index names the position in a second array or in the result; Rust 1.100's clippy flagged ten such loops in crates ported before CI ran clippy. |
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

### Phase 7 — the app's logic under the interface (≈ 100 k lines)

What `src/app` holds besides drawing moves into UI-free crates (`brulion-app-*`): the shell's
`Workspace*` and `AppSettings`, the controllers (io, export, gitpanel, codefiles), the models'
logic (content, planning, the editor's `BlockListModel` and `PageController*`), notifications'
scheduling, the widgets' snapshot. The QObjects QML sees (2,247 `Q_PROPERTY`, 2,159
`Q_INVOKABLE`, 39 models, all registered through `QML_FOREIGN`) become thin wrappers — written by
hand or generated by [CXX-Qt](https://github.com/KDAB/cxx-qt), chosen by a trial on one area at
the phase's start. The QML stays as it is.

**Gate:** the app's self-tests and the browser and emulator tests green; the logic under every
screen is reachable from Rust, so Phase 9 only draws.

### Phase 8 — `atrament-rs`, the framework

Atrament's Qt-free parts become crates (`atrament-base`, `-layout`, `-text`, `-scene`, `-raster`,
`-gpu`, `-ui`); the GPU path moves onto `wgpu`, the platforms onto `winit` and Atrament's own code
where `winit` falls short, accessibility onto AccessKit, text onto harfrust (each choice recorded
below with its measurements). Atrament's tests and goldens are the oracle: the gallery's
pixels within the existing tolerance (2 levels per channel), `bench_atrament_*` no slower.

Atrament was paused on 2026-12-03 and **resumed for this port on 2026-12-04** (the user's choice of
`atrament-rs` for the interface): it needs nothing from Phases 1–7 and runs beside them; it is a
Cargo workspace of its own (`rust/atrament`, P16) until Phase 9 links it.

**Gate:** the gallery from Rust on Wayland, X11, Windows, Android and the web, with input methods
(Polish diacritics, Gboard's composition), touch and a screen reader on each.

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
| Windows | the clipboard (clipboard-win), ShellExecuteW for a URL (a file: URL as its path), the appearance from the registry and SystemParametersInfo, the double-click time (`windows.rs`; the pure parts in `winpure.rs`, `tests/windows.rs`); AccessKit's UIA adapter and winit's IMM32 input method build | `check-windows.sh`: cross-built for `x86_64-pc-windows-gnu` (mingw-w64 from Nix) and run under Wine — the framework's tests (471), the gallery on Vulkan (winevulkan on lavapipe) and on D3D12 (vkd3d) GPU against CPU largest difference 1, the clipboard round trip; `.github/workflows/atrament-rs-windows.yml` does the same with MSVC (by hand) |
| Android | winit's NativeActivity backend (android-activity, no Java), wgpu on Vulkan or GLES, the surface dropped on `suspended` and made again on `resumed`; the APK built without Gradle (`android/build-apk.sh`: the NDK r27c's clang, aapt2, zipalign, apksigner) | `android/check-emulator.sh` on a headless emulator (API 36, a private AVD and port): the first frame on Vulkan (SwiftShader) at 1080×2400, scale 2.625, GPU against CPU largest difference 2; a drawn gallery, a tap changing the section, no crash. The APK (x86_64) is 4.1 MB |

The pictures decoder (`atrament-image`) is PNG, JPEG and WebP in safe Rust for every platform (the
C++ took the system's libraries): PNG and WebP decode exactly as libpng and libwebp do, JPEG within
2 levels of libjpeg-turbo (`tests/decode.rs`, references from Pillow through those libraries).
The platform's services the app asks for (`Platform::image_decoder`, `pick_files`,
`open_media`, `probe_media`) answer later through `Answer<T>` (the app's task, posted) and wake
the app through `Waker`s (a player's callbacks: none once the waker is gone). A COLR glyph's
foreground is the text's colour (its tile keyed by the colour only when it uses it).

Left for wave 4: on Android, AccessKit (`accesskit_winit`'s adapter needs GameActivity's view, so
the NativeActivity build has none; the GameActivity build needs its Java library in the APK) and
the input method (winit 0.30's Android backend gives keys only: no composition, no Gboard), the
clipboard, a URL and the share sheet (JNI); on the web, accessibility (no AccessKit adapter for the
browser: the C++'s hidden DOM mirror, `web/webaccessibility.cpp`, to port), a file picker and
decoding through `createImageBitmap`; winit 0.30 sends an input method no surrounding text and
drops `delete_surrounding_text` (an autocorrection inserts instead of replacing; pinned by
`tests/sway.rs`); drag and drop between applications (winit has file drops only); the share sheet
and pickers on the desktop (the portal's FileChooser); a CPU-only fallback where no GPU adapter
exists; Windows' input method and UIA checked on Windows itself (Wine has neither), and an MSVC run
of the workflow.

### Phase 9 — the interface on `atrament-rs`, Qt out

A Rust entry, as `brulion-atrament` is today (docs/ATRAMENT.md M4), opens the notebook through
the Rust core and the Phase 7 logic and draws with `atrament-rs`. It grows screen by screen: first
the 38 k lines already written for Atrament in C++ (the block editor, the views, extension pages),
then what is still QML (the shell, the top bar and tabs, the chat and its composer, Code mode, the
settings, the intro). From the phase's start the QML interface gets fixes only; new screens are
written once, in Rust. The platform integrations move with it: notifications and alarms (through
the existing Kotlin), the tray and its calendar, widgets, sharing, pickers, printing, media, PDF,
the PWA shell. When the Rust entry covers the whole journey on a platform, it becomes that
platform's `brulion` and the Qt build there is dropped; when it is dropped everywhere, Qt leaves
the flake.

**Gate:** docs/ATRAMENT.md's M3–M5 gates met by the Rust app; no Qt library in any artifact.

## Risks

| Risk | What answers it |
|---|---|
| The interface is half of the code (142 k QML, plus Qt Quick items and the 38 k Atrament views) and is written again, not translated: QML has no Rust counterpart. | Phase 9 last, on a core and logic already shared (Phase 7), so it only draws; the QML frozen for features when it starts; the Atrament views translate closely. |
| UTF-16 offsets on one side, UTF-8 on the other: an off-by-one in a facade corrupts a note. | Offset maps in one place (Phase 0); property tests over random Polish, emoji and combining text; the editor's tests through every facade. |
| Facades cost time on hot paths (parsing at every keystroke, the index's queries). | Benchmarks before and after each heart module; a facade that slows typing does not land. |
| Qt behaviour the tests do not pin: regex flavours, JSON key order and number format, QSettings' INI escaping, date edge cases, `QLocale`'s formats. | Differential tests on generated input as well as the rows; the notebooks of `tests/data` and a real settings file read by both. |
| Rust inside Qt for WebAssembly (`wasm32-unknown-emscripten` against emsdk), Android (NDK r27c) and MSVC. | Proven by Phase 0's gate before any feature moves. |
| F-Droid and Nix build from source without network. | Vendored crates (R13) and F-Droid's recipe in Phase 0's gate. |
| A second compiler: build time and size on CI's runners. | sccache for Rust, few crates, the numbers in docs/PERFORMANCE.md from Phase 0 on. |
| The streams keep changing C++ that is moving. | R4; a module's move announced before it starts. |
| Media, PDF and printing have no single Rust library. | Per-platform choices in Phase 9, the Kotlin side kept on Android. |
| Atrament's C++ is paused in the app. | Its tests, goldens and benchmarks stay the oracle of `atrament-rs`; the C++ gets no new work. |

## The workspace

`rust/` is Brulion's Cargo workspace (`rust/Cargo.toml`, members `crates/brulion-*`), its Rust
pinned by `rust/rust-toolchain.toml` (the flake reads it through rust-overlay); atrament-rs's crates
sit beside them in `rust/crates/atrament-*` but form a workspace of their own, `rust/atrament` (P16):

| Crate | Holds |
|---|---|
| `brulion-<module>` | the core module `src/core/<module>`, UI-free, `#![forbid(unsafe_code)]` (R11) |
| `brulion-text-offsets` | UTF-16 ↔ UTF-8 positions for facades (R5) |
| `brulion-qt`, `brulion-qxml`, `brulion-qtjson`, `brulion-qurl` | the Qt behaviours the ports share, one home each — `brulion-qt`: `QString`/`QByteArray` conversions and number readers, `QString::number`, base64, percent-encoding, case-insensitive comparisons, `QDir::cleanPath`, `QHostAddress`, `QPointF`/`QRectF` (with `brulion-util`'s `QChar` classes, case mappings and UTF-16 lengths underneath); `brulion-qxml`: `QXmlStreamReader`/`Writer`; `brulion-qtjson`: `QJsonDocument` and `QJsonValue`'s equalities; `brulion-qurl`: `QUrl`. A crate uses these and keeps no copy of its own |
| `brulion-tr` | `tr!`: interface texts translated through the host's translator (R12) |
| `brulion-host` | the traits the host lends the core — `Clock`, `Http`, `Spawner` — and test doubles (R7) |
| `brulion-bridge` | every `#[cxx::bridge]`; the one static library a binary links (R9) |
| `atrament-<part>` | `atrament-rs` (Phase 8): `base`, `scene`, `layout`, `text`, `raster`, `gpu`, `ui`, platforms — workspace `rust/atrament` (P16) |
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
| `brulion-markdown` | `markdown`: the whole module — the data model of `types.h` (`ParsedNote`, blocks sharing the note's text through `SharedText`), `QVariant` as `Value`, the block structure parser and `parse_note` (`PARSER_VERSION` 3), inline links and tags, tokens, tasks, logbook, YAML frontmatter, properties and typed page properties with verified edits, pure edits (tasks, ids, dependencies, renames, token edits), journals, templates, note modes and options, heading links, highlights, clozes, encrypted fragments, macros, formulas (`find_math_spans`, `render_math`), inline expressions, page looks, tag styles, `BlockDocument` with the block clipboard, the `InlineRenderer` and `RenderedText` | 505/506 (all 24 `tst_markdown_*` files with every row: blockclipboard 9, blockdoc 83, edit 70, frontmatter 27, highlight 11, inline 29, linkformat 10, logbook 11, macros 12, math 7, mathsafety 9, model 10/11 — `taskListOwnTasks` tests the C++'s `TaskList`, a `Vec<Arc<Task>>` here —, notemode 15, noteoptions 7, pagelook 8, pageprops 17, parse 59, render 39, renderedtext 9, richtext 6 — the C++'s HTML as rows, Qt's own reading of it not —, tagstyle 2, taskdeps 6, tokenedit 9, tokens 40; renderparity's check in every render test) + 149 proptests; `tst_model`'s golden parse digest reproduced; C++ oracles (scratchpad programs linked against `brulion_core_markdown`) on generated input: parse 68 000 notes, BlockDocument 116 000 operation steps, the renderer 300 000 inputs, render_math 400 000 formulas, the rest 27 000–2 000 000 each — no difference but those listed | byte offsets (R5), the renderer's hrefs keep the C++'s UTF-16 ranges (the HTML is the same); a masked multi-byte character is one space per byte (shows only in a 🔁 rule that does not parse and runs over masked text); `QMap` order by UTF-8 bytes; clocks measured in a passed-in time zone; token shifts outside years 1–9999 change nothing (`QDate` writes `-0001-12-29`); a `%%comment%%` opening in a line's indentation, where the C++ asserts, gives a defined result; template letter `t` writes nothing; renderer atoms with exactly the same range keep the first found (the C++'s unstable sort); `is_web_url` approximates UTS #46; `Delta::size` in bytes; lone surrogates cannot reach Rust; the module docs list the rest |
| `brulion-vault` | `vault`: the whole module — `Vault` (the listing and its cache, atomic writes with the folder's stamps around their steps and the echo of an own save known without a listing, the folder clock's probe, compare-and-swap writes and their async form on the host's writer, staged writes, create with free names, rename and case-only rename, the trash and restore, the watcher's batches and rescans with renames paired by content, the scan's safety: a missing root, another storage, unreadable folders; symlinks, NFD spellings, case-insensitive storage, leftovers of interrupted writes), `ContentCache`, `vaultutil`, `.brulion/config.json` (`VaultConfig`, flashcards, dictionary), Obsidian's settings, the settings note, `History`, `LocalStore`. The file system lent as `VaultFs` (defined here: Phase 0's `brulion-host` has none; `StdFs` over `std::fs` behind the feature `std-fs`, `MemFs` in memory for the tests), the watcher as `VaultWatcher`, the clock as `VaultClock`; signals, `done` and timers are `VaultEvent`s | every test function of the 13 files of `tests/core/vault` (258: tst_vault 82, watch 37, history 23, localstore 22, edge 19, paths 13, async 12, obsidian 12, safety 10, settingsnote 9, coarse 8, contentcache 6, leftovers 5 — counted without `_data()`) with every row, over `MemFs`, + 8 on the real disk over `StdFs`, + 39 proptests; differential tests against the C++ module: 3000 whole scenarios on the real disk (`tests/qt_vault_scenarios.txt.gz`: each operation's result and reported changes, then files, folders, trash, the disk's bytes, History's versions, the trash's metadata), 1400 History/LocalStore sequences (`store.json` and index bytes), 18 229 inputs of the settings' pure functions and the path helpers — no difference | an async write merged by a read or query is reported at once into the event queue (the C++ leaves `done` and `changed()` to the event loop) and reloads the config there; where the C++ takes `QHash`'s first entry (`existingCase`, a stored case variant) the first in path order; times are ms since the epoch, trash stamps and History in the clock's time zone; the fallback without a sync of its own writes a `.brulion-tmp-` file, not `QSaveFile`'s; History ids' random part from `rand`; a moment.js `\` escape of a character beyond the BMP takes the whole character; an invalid `QTime` or `NoteMode` cannot be represented; `MemFs` permissions gate listing, reading and creating only; lone surrogates cannot reach Rust |
| `brulion-comments` | `comments`: a shared notebook's comments — one file each (`.brulion/comments/<id>.md`), `parse_comment`, `serialize_comment` (unknown keys kept), `new_comment_id`, `threads_of`, and `CommentStore` over `CommentFiles` (the five `Vault` calls the C++ store makes: list the folder, `readText`, `writeText`, `exists`, `remove`) | 6/6 (tst_comments, 4 of 4 rows; the store over an in-memory notebook) + its edges + proptests; 11 975 inputs (generated comment files and their mutations, serialisations over previous files, ids, threads) answered as the C++ module answers them (`tests/qt_oracle.txt.gz`, TZ=UTC) | `created` is a civil date-time plus the offset the file named, its local zone a parameter (the C++: a `QDateTime` in the system's zone; equality by fields, not instants); a local time in a daylight-saving gap stays as written; "9999-12-31T24:00" is no time (Qt: "+10000-01-01"); hidden files are names starting with "."; ids' randomness from `set_random`. Found while porting, kept: quoted values are escaped when written but not unescaped when read (`"Ania"` grows backslashes); a key-less frontmatter line of the previous file is kept as an unknown key; "X.MD" is listed but read as "X.md" |


Found while porting, kept as the C++ has it (the C++ is the source of truth until the facade): `%`
and the bracket text objects (`i(` `a{` …) count a bracket in column 0 of a following line twice,
so `%` on the first `(` of `(`, `  (`, `)`, `)` (four lines) stops on the third line where Vim goes
to the fourth.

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
| `brulion-qt` (shared: the Qt value-type behaviours the ports had each copied — `QString::fromUtf8`/`fromLatin1`/`toLatin1`/`simplified`/`left`, `toInt`/`toLongLong`/`toUInt`/`toDouble` of `QString` and `QByteArray`, `qstrntoull`, `QString::number` 'f'/'e'/'g', base64, percent-encoding, the case-insensitive `compare`/`startsWith`/`endsWith`/`contains`, `QDir::cleanPath`, `QDate`/`QDateTime::fromString(Qt::ISODate)`, `QHostAddress` and `parseIp4`, `QPointF`/`QSizeF`/`QRectF`/`QLineF`) | 11 064 rows answered as Qt 6.12 answers them (`tests/qt_oracle.txt` from `rust/tools/qt-oracle`, `tests/oracle/generate.py`), 372 addresses (`qt_hostaddress.txt`, moved from `brulion-tailscale`); 5121 texts read by `QDateTime::fromString`/`QDate::fromString` with `Qt::ISODate` (`qt_isodatetime.txt`, `tests/oracle/isodatetime.py`, added for `brulion-comments`); rows of `tst_qstring` (toDouble, fromUtf8), `tst_qdir` (cleanPath), `tst_qrect` (QRectF: united, contains, fuzzy and strict comparison, isNull/isEmpty/isValid) and the rows `brulion-diagram`, `brulion-calc` and `brulion-gitcli` had | none known. Copies that had drifted from Qt, fixed when they were merged (2026-12-04): `QString::toInt` in `brulion-diagram` and `brulion-log` trimmed Unicode white space (Qt converts to Latin-1 and skips ASCII white space only: "\u00a042" is no number), in `brulion-gitcli` it refused any non-ASCII text (Qt reads "42\0ż" as 42); the case folding of `brulion-gitcli` and `brulion-tailscale` missed U+1C80–U+1C88 and Cherokee, and `brulion-util`'s folded Cherokee capitals to small letters (Qt folds both to the capitals: Ꭰ equals ꭰ); `brulion-calc`'s `QString::number` wrote −0 with its sign ("-0.00"; Qt writes "0.00") and its `toDouble` refused "inf" (no caller passes either); `brulion-term`'s `cleanPath` lost a ".." above the root ("/.." is "/.." in Qt) |
| `brulion-qxml` (shared: `QXmlStreamReader` and `QXmlStreamWriter` on bytes or UTF-16, ported from Qt 6.12's `qxmlstream.cpp` with its LALR tables; moved from `brulion-drawing`'s `xml`) | through `brulion-drawing`'s 19 451 XML inputs (`darkSvg`, the first start tag, `svgWithScene`) answered as the C++ answers them; rows of `tst_qxmlstream` (testFalsePrematureError, test_fastScanName, invalidStringCharacters, entitiesAndWhitespace, writeCharacters, writeAttribute, writeWithUtf8Codec) and the decoder's, names' and writer's own | encodings only ICU decodes are refused (ASCII-compatible ones read when the bytes are ASCII); no entity resolver, devices, `addData` after an error, line and column numbers, namespace/DTD accessors; the writer drops characters XML cannot hold where Qt 6.12 also flags an encoding error, and has no auto-formatting |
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
| `brulion-codefiles` (the walk's folder lent as `WalkFs`, the viewer's file as `ViewerFs`; the programs run by the host) | 38 of 38 functions (tst_codefiles 26, tst_codefiles_search 9 — the real rg and git grep where they are on PATH —, tst_codefiles_highlight 3), 197 of 198 rows (a negative caret has no counterpart), + property tests; 3625 inputs (paths and queries, indexes, rg --json and git grep output, searches, links, shapes, mentions, messages, dropped files, reviews, lines of code in every language) answered as the C++ module answers them (`tests/qt_oracle.txt`) | positions, carets, ranges and spans are byte offsets (one inside a surrogate pair stands at its character's start); regular expressions are fancy-regex's (an error message is fancy-regex's; a pattern invalid on its own may compile under PCRE2 once wrapped for whole words, never here); `relative_inside` takes the folder as absolute; the matcher and lexers walk UTF-16 units with `QChar`'s tests, as the C++; `fromUtf8`, `fromBase64`, `toDouble`, `cleanPath` and `toLower` are `brulion-qt`'s and `brulion-util`'s |
| `brulion-drawing` (all of `drawing`: the model, the Excalidraw scene and its SVG payload, geometry and hit tests, edits and undo diffs, the merge, the SVG Brulion writes and `darkSvg`, the Obsidian plugin's `.excalidraw.md` files, the one API of drawing files, backdrops, the clipboard, LZ-String, the dark theme's colours, the freehand outline; with `xml`: the part of `QXmlStreamReader`/`QXmlStreamWriter` it needs, ported from Qt 6.12's `qxmlstream.cpp` with its LALR tables) | 171 of 171 functions (tst_drawing 41, tst_drawing_elements 62, tst_drawing_exmd 26, tst_drawing_merge 18, tst_drawing_backdrop 16, tst_drawing_clipboard 8), every row; lz-string's own vectors, the golden `auto_theme.svg`; + property tests (scene, SVG, `.excalidraw` and plugin files read back and written again byte for byte, merges deterministic and order-keeping, page ranges, copy-paste); 7677 inputs (strokes, numbers, LZ-String, colours; scenes of every element kind with hostile fields, payloads, SVGs in each theme, the three file formats, geometry, sequences of edits, merges and file merges, plugin files, the clipboard, backdrops) and 19 451 XML inputs (`darkSvg`, the first start tag, `svgWithScene`) answered as the C++ module answers them, written bytes to the byte (`tests/qt_oracle.txt`, `qt_oracle_module.txt.gz`, `qt_oracle_xml.txt.gz`) | a lone surrogate in a scene's string is U+FFFD in the model (an unchanged element keeps it as read); `Result<_, ReadError>` for the C++'s optional and error out-parameter, `None` for index −1, boxed closures for the stamp and the metrics; the random stamp from `rand`; XML in encodings only ICU decodes is refused (ASCII-compatible ones read when the bytes are ASCII); `QJsonValue(double)`'s integer storage and Qt's two JSON equalities, `QPointF`/`QRectF`'s fuzzy `==`, NaN in `std::min`/`max`/`clamp`, x86's `int(double)`, Clang's evaluation order and miniz's raw blocks for ≤ 32 bytes matched and pinned; the XML reader and writer are `brulion-qxml`, `geom` and `base64` `brulion-qt`'s (re-exported), `qjson` folded into `brulion-qtjson`, `fromUtf8`/`toDouble`/`number` `brulion-qt`'s; the C++ oracle's hashes are x86_64 glibc's: the modes that print libm's results (geo, geometry, scene, edit, exmd: 80 of 7677 rows a last bit apart on aarch64, 229 under Windows' UCRT) are compared on x86_64 Linux only, the test is left out on other systems |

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
| 6 — binaries without an interface | — | — |
| 7 — the app's logic | — | — |
| 8 — `atrament-rs` | 2026-12-04 | — |
| 9 — the interface, Qt out | — | — |

## Open questions

* Phase 9: the Rust entry beside the Qt app (this plan), or `atrament-rs` hosted inside the Qt app
  view by view (the C++ host would draw Rust's scene, so the renderer would exist in both
  languages during the move).
* Phase 7: hand-written C++ wrappers or CXX-Qt for the QObjects QML sees.
* Which streams' work waits while its module moves.
