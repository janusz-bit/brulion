# Brulion in Rust — the migration plan

The user's decision (2026-12-04): Brulion moves from C++20 + Qt 6 to Rust, **incrementally**, and
its interface ends on **Atrament ported to Rust**. This document is the plan: the decisions, the
starting point, what replaces what, the order of the work with each phase's gate, the risks and
the rules for anyone changing code while the move runs. A change to a decision recorded here
changes this document first.

**Status:** started 2026-12-04 (the user: "rewrite the whole project in Rust", and Atrament resumed
as `atrament-rs`): Phase 0 runs, and Phase 8 and the first modules' ports run beside it as pure
crates (below, "Before the bridge").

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

#### Ported before the bridge

One row per crate (keep it a plain table: several streams add rows). "Tests" counts the C++
test functions (not `_data()`) whose rows the crate's tests carry (ported / total); "known
differences" are the places where the Rust gives another result than the C++, each pinned by a
test and listed in the crate's documentation.

| Crate | Ports | Tests | Known differences |
|---|---|---|---|
| `brulion-util` | `util`: paths, strings (+ UTF-16 length and order), unicode, colors, picture headers, pixels | 41/41 (tst_paths 13, tst_unicode 4, tst_strings 4, tst_colors 4, tst_pictureheader 7, tst_pixels 9) + proptests; the Qt comparisons of the last two through pictures Qt wrote (`tests/pictures/`) and the C++'s own outputs (hashes: bit for bit, PNG included) | lone surrogates cannot reach Rust; `cut_length` returns a byte offset; Unicode tables of the Rust crates (16/17); picture headers read from bytes, not a `QIODevice`; sides are `u32` |
| `brulion-text` | `text`: folding, find, words, lines, names, hashing, decoding | 36/36 (tst_text 29, tst_text_find 7) | byte offsets (R5); regexes are `fancy-regex` (`$` without PCRE's final-newline match); Qt's UTF-16 decoder keeps a lone surrogate (here U+FFFD) |
| `brulion-dates` | `dates`: calendar (`local.h`, `DateSpec`), names, languages, natural-language dates (Polish, English, German), recurrence, query expressions, formats; `qt_format`: `QLocale`'s date formats (C, `pl_PL`) for file names | 107/107 (tst_dates 32, tst_dates_natural 47, tst_dates_recurrence 28) + proptests | `jiff` dates are always valid (the C++'s invalid `QDate` is `None`); `now` is a `Now` (wall-clock date-time + zone), not a `ZonedDateTime` (jiff's instants end hours before year 10000); byte offsets; no rule with an unknown frequency |
| `brulion-periodic` | `periodic`: ISO weeks, weekly and monthly file names both ways, labels, typed phrases | 14/14 (tst_periodic) + proptests | settings as `PeriodicSettings` (VaultConfig's six fields) until the vault moves; monthly names read by `qt_format` (accepts what formats back, as Qt's callers do) |
| `brulion-schedule` | `schedule`: scheduled conversations' rules in words (PL/EN/DE), next runs in wall-clock time, the kept JSON | 9/9 (tst_schedule) + proptests | `parse_when` returns `Result`; `When` is an enum; the local zone is passed in (`Now`, a `TimeZone`), not the system's; JSON through `serde_json` (sorted keys, compact, as `QJsonDocument`) |
| `brulion-calc` | `calc`: the expression engine (lexer, Pratt parser, evaluator, units, money, percentages, PL/EN/DE words), calc blocks and inline calculations, page scopes, GFM tables (parse, write, find, edit rows and columns with references following), table formulas, sorting and filtering | 211/211 (tst_calc_numbers 14, tst_calc_engine 40, tst_calc_blocks 54, tst_calc_pagescope 22, tst_calc_table 37, tst_calc_tableeval 33, tst_calc_tablesort 11) + proptests | byte offsets in table spans; `None` for the C++'s -1 / null strings / invalid dates; `usize` columns; `sort_table_text` takes the scope; debug builds compile the crate at `opt-level = 1` (depth limits sized for optimised frames, as in C++) |
| `brulion-vim` | `vim`: the engine (modes, motions, operators, text objects, sentences, numbers, macros, registers, marks, the jump list, visual block, the command line and Ex commands), `Pattern` (the Pike VM), `TextBuffer` | 32/32 (tst_vim 26 with its 883 rows — 754 key rows —, tst_vim_pattern 6 with 126) + proptests; `scripts/vim-oracle.py` reads the Rust rows too (Vim's verdict: the same 41 rows as the C++'s); `scripts/vim-differential.py`: 500 000 generated rows, no difference; every row and random streams the same through a facade that counts in UTF-16 and converts each position with `brulion-text-offsets` (`tests/bridge.rs`: every position the engine gives is a character boundary) | byte offsets (R5), but the wanted column, `'<` `'>`, TextBuffer's marks and redo caret, the insert's start and a block's start are kept in UTF-16 units as the C++ keeps them (a caret carried to another line, or over an edit of the bytes before it, lands where it did); lone surrogates cannot reach Rust (U+FFFD at the bridge); C++'s `gi` after an edit before the insert's end can put its caret inside a surrogate pair (a C++ bug: the Rust stands before the character); the engine owns neither the buffer nor `Shared` (each call is given them), marks are `Anchor([u64; 3])` instead of a `QVariant` |
| `brulion-term` | `term`: the parser, the screen with its scrollback and reflow, the sequences' meaning, keys / paste / mouse / focus encodings, logical lines and the search, links | 51/51 (tst_term 28 with 159 rows, tst_term_keys 5 with 104, tst_term_text 15 with 45, tst_term_fuzz 3: 10 MB of random bytes and of random sequences with resizes) + proptests; `scripts/term-differential.py`: 50 000 generated streams, the whole state (every cell, the scrollback, cursor, modes, title, replies) the same | no I/O: the signals are `Event`s the host takes, `resolve_path` asks the host whether a file is there; positions in text are bytes (a logical line maps each byte to its cell; `index_at` on a wide character's right half gives its first byte, the C++ an astral character's low surrogate); OSC 7's URL is read by an own parser that does what `QUrl`'s strict mode does with shells' URLs (no difference on 50 000 streams); a title cut at 256 UTF-16 units never splits a surrogate pair |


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
| `brulion-qtjson` (shared: `QJsonDocument`'s reader and writer) | 1236 documents read and written byte for byte as Qt 6.12 does (a fixture from `rust/tools/qt-oracle`), + API and property tests | `QJsonParseError::offset` not kept; `QString::fromUtf8()` drops a string's leading U+FEFF, matched |
| `brulion-appupdate` | 7 of 7 functions, 35 of 35 rows (the checker's three as its I/O-free state machine fed the server's replies, R7), + property tests | the check is a state machine (request out, reply in) instead of a `QNetworkAccessManager` |
| `brulion-webhook` | 11 of 11 functions, 39 of 39 rows, + Qt-specific and property tests | none: the JSON body indented by `brulion-qtjson`, `QStringDecoder`'s skipped byte order mark and `QString::fromUtf8()`'s matched (checked against the Qt oracle) |
| `brulion-tailscale` | 18 of 19 functions, 49 of 49 rows (the LocalAPI client over a fake tailscaled behind the lent socket and a fake program), + 372 addresses read as `QHostAddress` reads them (Qt oracle fixture), + property tests | the LocalAPI client is blocking over lent `LocalSocket`/`Spawner`/`Environment` traits (R7) instead of `QLocalSocket`/`QProcess`; `deletedMidQuestion` has no counterpart (the host owns the thread); `QHostAddress` ported with its `inet_aton` IPv4 and IPv6 form; a cut that would split a surrogate pair drops it |
| `brulion-docscan` | 18 of 18 functions, 18 of 18 rows, + property tests; the C++ module run on the same 21 synthetic photos gave the same corners (to 17 digits), straightened pages and looks (pixel hashes), and the same PDF bytes (`tests/qt_scan.pdf`) | none; `QByteArray::number(v, 'f', 2)`'s ties away from zero matched; `order_corners` sorts stably (differs only for a corner given twice) |
| `brulion-diagram` | 30 of 30 functions (21 + 9 of `tst_diagram_layout`), 191 of 191 rows (175 + 16; the 14 shapes of `outlines`), + property tests; kind, error and SVG (both palettes) of 2880 sources (every string of the C++ tests, alone and after each header, and seeded generated diagrams) are the C++ module's to the byte (`tests/qt_oracle.txt`, hashes of the C++ output) | none known; PCRE2's ASCII classes, UTF-16 counts and cuts, `QChar`'s one-unit tests, `QString::number`/`toDouble`/`toInt` matched and pinned; categories from Unicode 16 (Qt's tables may differ for characters assigned since); the layout test's random charts come from another generator |
| `brulion-gitcli` (the parsers of `gitcli.h`; the `QProcess` client, checkpoints and `tst_gitcli_repo` not yet) | 50 of 50 functions, 270 of 270 rows of `tst_gitcli`, + property tests; 5049 inputs (the C++ tests' and mutations of them, garbage included) answered as the C++ module answers them (`tests/qt_oracle.txt`, hashes of the C++ answers) | messages for the user are the English source text (the bridge translates); local clone sources read as on Linux (`QDir`, `QUrl::toLocalFile()`), a file: URL's IPv6/IDN host not normalised as QUrl does; hunk numbers wrap as the C++ ints do; `QString::fromUtf8()`'s one U+FFFD per bad byte, PCRE2's ASCII `\s` and `$` before a final newline matched |
| `brulion-log` (the logic of `log`; the C++ logger stays the sink at the bridge: Qt's message handler, the categories, the timers, the mutex; the files lent as `LogFiles`) | 32 of 32 functions (tst_log_entry 7, tst_log_redact 10, tst_log_logger 15; of these the Qt handler chain, `QLoggingCategory`'s state and the notification's timer only in what is logic), 93 of 93 rows, + property tests; 3225 inputs (the C++ tests' and generated log files, stamps around the zone's changes and beyond year 9999, texts with secrets, sizes, categories) answered as the C++ module answers them in Europe/Warsaw (`tests/qt_oracle.txt`) | lone surrogates cannot reach Rust (`fixSurrogates` has no counterpart); the redaction's lookarounds are checks around `regex` matches (linear on hostile text); notes of several refilled buckets come in the order of their names (C++: `QHash`'s); time comes as `now` and the zone as a `TimeZone`; the logger owns no thread, timer or mutex |
| `brulion-chat` | 37 of 37 functions, 198 of 198 rows of `tst_chat`, + property tests; 5107 inputs (generated conversation pages and mutations of them, their edits — append, fields, flags, marks, cuts, forks, side chats —, titles, pictures, wakes) answered as the C++ module answers them (`tests/qt_oracle.txt`) | a message's time is a civil `DateTime` as written (a time in a zone's gap is not moved on as `QDateTime` would); `history` gives `HistoryMessage`s instead of a `QVariantList`; indexes are `usize` (C++'s negative index is "no such message"); PCRE2's ASCII `\s`/`\d`, `$` before a final newline, `QString::toLower`'s per-character lower case and UTF-16 lengths matched |
| `brulion-secretdrop` (the files, folders and lock files lent as `SecretFs`; the timer the host's) | 7 of 7 functions of `tst_secretdrop`, + `clean_path`'s rows; over an in-memory folder tree (permissions, links, locks of live and gone processes) | the crashed run of `sweepsLeftovers` is a lock of a gone process in the fake (no child process); time comes as `now`, expiries are taken (`take_expired`) instead of a signal; randomness from `brulion-util`'s generator, not `QRandomGenerator::system()` |
| `brulion-webpicture` (with `url`: the part of `QUrl` it needs — parsing strict and tolerant, the recoder's tables, IPv4/IPv6 hosts, IDNA with Qt's whitelist —, ported from Qt 6.12's `qurl.cpp`, `qurlrecode.cpp`, `qurlidna.cpp`; the cache's folder lent as `CacheFs`, the network as `PictureHttp`) | 22 of 22 functions, 120 of 120 rows of `tst_webpicture` (the cache over a folder in memory, the fetcher's tests over a network in memory instead of a local HTTP server), + property tests; 5619 inputs (the tests' URLs, generated URLs of every part and mutations, hosts, redirects, bytes) answered as the C++ module and its QUrl answer them: validity, host, port, decoded path, `toEncoded()`, the cache key, names, privacy, redirects, formats (`tests/qt_oracle.txt`) | UTS #46's mapping table approximated (lower case + NFKC; bidi rules unchecked; a joiner valid only after a virama): Latin, Greek and Cyrillic names as Qt's; an attachment name never cut inside a surrogate pair; the fetcher is a state machine whose events come back as values (a refused URL's failure at once); the cache prunes ties by name |
| `brulion-qurl` (shared: `QUrl`'s parsing, recoding, hosts and IDNA, `toEncoded`/`toDisplayString`/`toLocalFile`, `QUrl::fromPercentEncoding`, `QDir::cleanPath` — ported from Qt 6.12's `qurl.cpp`, `qurlrecode.cpp`, `qurlidna.cpp`, `qdir.cpp`) | checked through `brulion-webpicture`'s and `brulion-codefiles`' differential tests (5619 and 3625 inputs) | UTS #46's mapping table approximated (lower case + NFKC; bidi rules unchecked; a joiner valid only after a virama); only what the ported modules use |
| `brulion-codefiles` (the walk's folder lent as `WalkFs`, the viewer's file as `ViewerFs`; the programs run by the host) | 38 of 38 functions (tst_codefiles 26, tst_codefiles_search 9 — the real rg and git grep where they are on PATH —, tst_codefiles_highlight 3), 197 of 198 rows (a negative caret has no counterpart), + property tests; 3625 inputs (paths and queries, indexes, rg --json and git grep output, searches, links, shapes, mentions, messages, dropped files, reviews, lines of code in every language) answered as the C++ module answers them (`tests/qt_oracle.txt`) | positions, carets, ranges and spans are byte offsets (one inside a surrogate pair stands at its character's start); regular expressions are fancy-regex's (an error message is fancy-regex's; a pattern invalid on its own may compile under PCRE2 once wrapped for whole words, never here); `relative_inside` takes the folder as absolute; the matcher and lexers walk UTF-16 units with `QChar`'s tests, as the C++ |
| `brulion-drawing` (begun: `lzstring`, `palette` without `darkSvg`, `stroke`; the model, the Excalidraw scene, geometry, edits, merge, the SVG Brulion writes, the plugin's files, drawing files, backdrops and the clipboard not yet) | 18 of 176 functions (tst_drawing 13, tst_drawing_exmd's 5 LZ-String ones; lz-string's own vectors from `tests/data/drawing/lzstring`), 100 rows, + property tests; 1714 inputs (strokes of every shape, pressure and size; numbers at rounding ties; texts of every unit, lone surrogates and broken base64; colours) answered as the C++ module answers them, SVG paths and compressed scenes to the byte (`tests/qt_oracle.txt`) | functions of a stroke take its fields until the model is ported; an outline's point is a pair; LZ-String gives text with a lone surrogate as U+FFFD (or the units) |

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
| 0 — foundation | 2026-12-04 | — |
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
