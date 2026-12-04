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
| Atrament: own flexbox | [`taffy`](https://github.com/DioxusLabs/taffy) or `layout/flexbox.cpp` ported | D9 rejected Taffy for being Rust; that reason is gone. Decided by `browser_scenes.html` and the layout benchmarks |
| Atrament: HarfBuzz, own UAX #14/#29, no bidi | [`harfrust`](https://github.com/harfbuzz/harfrust) + `skrifa`, or [`parley`](https://github.com/linebender/parley) as a whole (with bidi) | decided against Atrament's text benchmarks; D3 (UTF-16) is reversed by R5 |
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

What Phase 0 put in place, and the decisions taken on the way (P1–P15; each changes here first).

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
  (SHA-256, SHA-512) are a facade over `brulion-crypto` (RustCrypto's `sha2` with `zeroize`);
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
where `winit` falls short, accessibility onto AccessKit, text onto harfrust or parley (each choice
recorded here with its measurements). Atrament's tests and goldens are the oracle: the gallery's
pixels within the existing tolerance (2 levels per channel), `bench_atrament_*` no slower.

Atrament was paused on 2026-12-03 and **resumed for this port on 2026-12-04** (the user's choice of
`atrament-rs` for the interface): it needs nothing from Phases 1–7 and runs beside them; it is a
pure Cargo workspace member until Phase 9 links it.

**Gate:** the gallery from Rust on Wayland, X11, Windows, Android and the web, with input methods
(Polish diacritics, Gboard's composition), touch and a screen reader on each.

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

`rust/` is one Cargo workspace (`rust/Cargo.toml`, members `crates/*`), its Rust pinned by
`rust/rust-toolchain.toml` (the flake reads it through rust-overlay):

| Crate | Holds |
|---|---|
| `brulion-<module>` | the core module `src/core/<module>`, UI-free, `#![forbid(unsafe_code)]` (R11) |
| `brulion-text-offsets` | UTF-16 ↔ UTF-8 positions for facades (R5) |
| `brulion-tr` | `tr!`: interface texts translated through the host's translator (R12) |
| `brulion-host` | the traits the host lends the core — `Clock`, `Http`, `Spawner` — and test doubles (R7) |
| `brulion-bridge` | every `#[cxx::bridge]`; the one static library a binary links (R9) |
| `atrament-<part>` | `atrament-rs` (Phase 8): `base`, `scene`, `layout`, `text`, `raster`, `gpu`, `ui`, platforms |
| `brulion-app-<area>` | the app's logic under the interface (Phase 7) |

Every crate takes the workspace's package fields and lints (`[lints] workspace = true`); shared
dependencies are pinned once in `[workspace.dependencies]`. A module's tests port its QtTest rows
as tables (the same Polish text, edge cases and malformed input), `insta` for snapshots,
`proptest` for parsers.

### Before the bridge

A module whose dependencies are all ported (or are leaves) may be ported as a pure crate with its
tests before Phase 0's bridge exists. It is not "moved" (Progress) until its facade replaces the
C++ implementation behind the differential tests (R6); until then the C++ stays the source of
truth, and a C++ fix to it is mirrored in the crate.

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
