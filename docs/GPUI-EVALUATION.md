# GPUI against Atrament and Qt Quick, on Brulion's needs (2026-11-29)

The question: would Zed's GPUI (Rust) serve Brulion better than Atrament, its own C++ framework
(docs/ATRAMENT.md), or than today's Qt Quick — and what would a Rust future cost. Everything below
was measured on one machine, with one scenario and one page, and the numbers are in
`experiments/gpui/results/`. Nothing here changes Brulion's build: the GPUI prototype is a
separate Cargo workspace in `experiments/gpui/` that CMake and CI never see.

## Verdict

**On the frame, GPUI and Atrament are even; around the frame they differ, and the differences
cut both ways.** The CPU work of a scroll step on a 1 000-block page is the same within 10 %
(GPUI 0.45 ms, Atrament 0.50 ms; 4.6 vs 4.4 million instructions). GPUI wins what a mature GPU
stack gives: a standalone GPU renderer (input to frame submitted 0.67 ms against Atrament's
1.72 ms with its standalone CPU renderer), a working browser build today, AccessKit upstream, a
large team. Atrament wins what being small and ours gives: 7× faster start-up (22 vs 157 ms to
the first frame), a quarter less memory for an empty window (64 vs 87 MB RSS), a binary about a
tenth the size, and Android with a complete input method today (through its Qt host). GPUI's Linux
input-method support is basic, its Android support exists only as a one-person community
project, and its API breaks several times a year with no versioned releases.

**Recommendation: keep Atrament (path a) while Brulion is C++.** GPUI does not beat it on the
measures that decided Atrament (memory, start-up, size, Android input), and adopting GPUI means
a Rust UI over a C++ core — the most expensive combination (path b). **If the project is to be
rewritten in Rust anyway (path c), GPUI is the natural UI for it** and the rewrite should be a
deliberate whole-project decision (≈ 140–180 person-weeks by the estimate below), not a UI swap.

## What was compared

| | Version |
|---|---|
| GPUI | `zed-industries/zed` at `a36d4850f3c087bfef8a3552e2e15d72d97efdf4` (2026-11-29), crates `gpui` (0.2.2 in the tree), `gpui_platform`, `gpui_linux`, `gpui_wgpu`, `gpui_web`; Rust 1.100.0 (Zed's `rust-toolchain.toml`) |
| Atrament | Brulion `main` at `ec9a9b578` (this branch's base), Release, Clang 21, `-O3` |
| Qt Quick | Qt 6.12.0 (the dev shell), Brulion's QML editor in the real app |
| Machine | i5-13450HX (6 P-cores × 2 threads, 4 E-cores), 31 GB, NixOS, kernel 7.3.5-cachyos; Intel Raptor Lake iGPU (8086:a78b), Mesa 26.3.1 (anv Vulkan, iris GL) |
| Compositor | headless sway 1.12 (wlroots, GLES2 on the Intel render node), one output 1280 × 800 @ 60 Hz, no borders |
| Browser | Chromium 157 headless, SwiftShader, CPU throttled 4× |

### The three subjects

* **GPUI** — `experiments/gpui/`: the page as one `list` (rows measured as they come into view,
  as Atrament's measured list does), each block a `StyledText` with runs (bold, italic,
  strike-through, highlight, code in JetBrains Mono, links, tags), bullets and task boxes in the
  gutter, PageView's metrics and colours; block 500 edited by GPUI's own `input` example
  (`EntityInputHandler`). The page is parsed once (`page.rs`), and a test proves the parse equals
  Brulion's own `markdown::parseNote` on all 1 000 blocks (called through `cxx`, see "Path b").
* **Atrament** — Brulion's `PageView` over `PageController`'s `BlockListModel` (the real editor
  view, behind Settings → Editor), in `tests/bench/bench_atrament_window`, three ways:
  `atrament-wayland` (Atrament's own Wayland platform, no Qt in the window path, the CPU reference
  renderer into wl_shm buffers — the standalone path of M4), `atrament-qt-gpu` (hosted in a
  `QQuickWindow` by `AtramentItem`, the QRhi GPU renderer on OpenGL — the path Brulion ships),
  `atrament-qt-cpu` (the same with `BRULION_ATRAMENT_RENDERER=cpu`).
* **Qt Quick** — the real Brulion app with its QML editor, measured by the app probe
  (`tests/bench/app`, `page-scroll`), since a QML editor outside the app does not exist.

Not equal, and said where it matters: Atrament draws Brulion's real model (with its rendered-text
caches, 5 kB per block once shown), the GPUI prototype a plain vector of parsed blocks; GPUI's
tags and highlights are plain run backgrounds (no rounded inline boxes with padding: `TextRun`
has none, Atrament has inline boxes); the app is the whole app.

### The page, and the same picture

`bench_atrament_window --export-md` writes bench_atrament_page's generated page
(`experiments/gpui/data/page-1000.md`: 1 000 blocks — headings every 50, nested items, tasks,
done tasks with strike-through, long wrapped items, links, tags, emphasis, code, Polish text).
The prototype reads that file; its own Rust generator is tested to produce it byte for byte.

| | Atrament (CPU renderer) | GPUI (Vulkan) |
|---|---|---|
| top of the page | `experiments/gpui/shots/atrament-top.png` | `experiments/gpui/shots/gpui-top.png` |
| block 490 at the top | `experiments/gpui/shots/atrament-row490.png` | `experiments/gpui/shots/gpui-row490.png` |

The two draw the same rows at the same positions: the same line breaks in the wrapped items,
the same 30 px row pitch, 36 px headings, the same bullets, boxes and colours; a pass through the
page is 258 scroll steps of 120 px in both (the same content height). The visible differences:
GPUI's tag and highlight backgrounds are square and tight, Atrament's rounded pills with padding.

## Method

* One scenario in both programs, with the same JSON lines (`experiments/gpui/src/bench.rs`,
  `tests/bench/bench_atrament_window.cpp`): an empty window for 30 frames → memory; the page
  opened → memory, the time to its first frame; a pass through the page in programmatic scroll
  steps of 120 px (`ListState::scroll_by` / `ListHandle::scrollBy`) → per step the times below,
  memory; the same pass again from the top; then block 500 edited and 39 keystrokes of
  `zażółć gęślą jaźń pchnąć w tę łódź jeża` sent through the window's key dispatch.
* **Where each action happens**: at the frame's signal, before the frame is drawn — GPUI's
  `Window::on_next_frame`, Atrament's Wayland frame callback (a wrapping `PlatformWindow`). So
  "input → presented" is the frame's work: the scene (render, layout, prepaint, paint) and the
  present (GPUI: the wgpu submission; Atrament/Wayland: the CPU raster and the wl_shm commit),
  without waiting for the display. The Qt host has no such hook: its actions run after the
  previous frame's swap, so its "input → presented" includes the wait for the next vsync
  (≈ 16 ms) and is reported only for completeness.
* **Times** from each framework's own instrumentation: GPUI's profiler (`FrameTimingCollector`:
  each draw's phases, each present's start and end), Atrament's frame callback wrapper. **CPU**:
  the process's user + system time per step (every thread). **Work independent of the clock**:
  the UI thread's user-space instructions (`perf_event_open`), Atrament/Wayland split into scene
  and present. **Memory**: `/proc/self/smaps_rollup` (Rss, Pss, Private) and glibc's heap in use.
* **Fairness**: the variants run interleaved, the order rotated by the round
  (`experiments/gpui/bench/run.py`), 7 rounds, every run in a fresh headless sway, all pinned to
  the P-cores (`taskset -c 0-11`); medians with min–max. Load average 0.45–2.0 during the runs
  (written per run in `results/window/*.jsonl`).
* **Clock**: with the power profile `balanced` (HWP `powersave`) the quiet machine let the cores
  slow down between frames and the same binary measured 0.67 or 1.8 ms a scene from one run to
  the next. The final runs use `powerprofilesctl set performance` (restored afterwards); the
  instruction counts, which no clock moves, agree with the times.
* **Pacing**: GPUI's defaults draw a window that is not active, or any window in a power-saving
  mode, at most every 33 ms (`WindowOptions::inactive_frame_interval`, `low_power_frame_interval`);
  the prototype turns both off, as Brulion would. (`BRULION_GPUI_DEFAULT_PACING=1` keeps them:
  the same per-frame times, measured.)
* **The compositor**: GPUI needs a `wl_seat`; weston's headless backend has none, so every
  window run (GPUI, Atrament, the app) uses one headless sway on the Intel GPU
  (`experiments/gpui/bench/with-sway.sh`, `sway.conf`). A run on the desktop session itself was
  not made: it would open windows on the user's screen.

## Results

Medians of 7 runs (min–max in brackets), `experiments/gpui/results/window/summary.md`.

### The frame: a scroll step of 120 px (the second pass)

| | GPUI (wgpu, Vulkan) | Atrament, own Wayland (CPU renderer) | Atrament in Qt Quick (QRhi, GPU) | Atrament in Qt Quick (CPU renderer) |
|---|---:|---:|---:|---:|
| scene (render + layout + prepaint + paint), p50 / p95 / max ms | **0.45** / 0.57 / 0.74 | 0.50 / 0.60 / 0.75 | ≈ the same scene | ≈ the same scene |
| UI thread's instructions per step (M) | 4.6 | 4.4 scene + 24.6 raster | 4.95 (GUI thread) | 9.6 (GUI thread) |
| present, p50 ms | 0.21 (submit) | 1.19 (raster 1280 × 800 + commit) | on the render thread | on the render thread |
| input → presented, p50 / p95 / max ms | **0.67** / 0.84 / 1.17 | 1.72 / 1.93 / 2.31 | 16.1 (vsync wait included) | 16.1 (vsync wait included) |
| process CPU per step (all threads), ms | **0.78** | 1.72 | 1.00 | 2.24 |
| first pass (rows laid out for the first time): scene p50 / input → presented p50 ms | 0.54 / 0.76 | 0.66 / 1.91 | | |

GPUI's scene splits into prepaint 0.26 ms (layout and text shaping of the rows), paint 0.17 ms
and rendering the views 0.01 ms. Atrament's scene is the same order of work (4.4 vs 4.6 M
instructions); the earlier in-process bench (docs/PERFORMANCE.md, "Atrament's block editor
against M2's gate") gave 0.38 ms for the scene on the test platform. Every variant is far under
120 fps' 8.3 ms.

### A keystroke in block 500

| | GPUI | Atrament, own Wayland | Atrament in Qt Quick (GPU / CPU) |
|---|---:|---:|---:|
| input → presented, p50 / p95 / max ms | **0.58** / 0.74 / 0.75 | 1.88 / 2.17 / 2.37 | 16.0 / 16.1 (vsync wait included) |

The typed Polish text lands in the block in every run (`typed_ok`).

### Memory

| | GPUI | Atrament, own Wayland | Atrament in Qt Quick (GPU) | (CPU) |
|---|---:|---:|---:|---:|
| empty window: RSS / private MB | 87.2 / 51.2 | **64.5** / 20.5 | 130 / 34.5 | 141 / 45.5 |
| … heap in use MB | 10.9 | **2.7** | 14.1 | 16.2 |
| page opened: + RSS MB | +4.35 | +3.37 | +2.34 | +4.94 |
| after the first pass, per block (RSS / heap) | **+86 B / +301 B** | +5.4 kB / +5.2 kB | +5.6 kB / +5.6 kB | +4.5 kB / +5.5 kB |
| a second pass, per block (RSS / heap) | +8 B / +163 B | +41 B / +8 B | +238 B / +10 B | 0 B / +7 B |
| after both passes: RSS MB | 91.7 | **73.2** | 138 | 150 |

Read with care: Atrament's 5 kB per block after the first pass are **Brulion's model**, not
Atrament — `BlockListModel` keeps each shown block's rendered HTML and runs (docs/PERFORMANCE.md
measured Atrament's own share as 0 B per block). The GPUI prototype has no such model; with
Brulion's model under it, it would pay the same 5 kB. What is the framework's own: GPUI keeps
≈ 300 B of heap per block after one pass and another ≈ 160 B after a second (caches, which ones
was not traced; a third pass was not run, so whether it levels off is open), Atrament ≈ 0. The empty
window is where the frameworks themselves show (not broken down further here): GPUI's 87 MB RSS
include what its path loads and Atrament's Wayland path does not — the Vulkan driver, wgpu,
cosmic-text's font database, D-Bus (AccessKit, portals); Atrament on its own Wayland platform
needs 64.5 MB, Qt Core and Brulion's core libraries included (the editor links them; the window
path has no Qt); hosted in Qt Quick it needs 130 MB.

### Start-up, size

| | GPUI | Atrament, own Wayland | Atrament in Qt Quick |
|---|---:|---:|---:|
| main() → first frame presented, ms | 157 (154–164) | **22** (19–28) | 94 (90–105) |
| page set → its first frame, ms | 11.0 | **4.4** | 17.3 |

GPUI's start-up is dominated by creating the wgpu instance, choosing the adapter and the Vulkan
device, and its pipelines (naga compiles the WGSL shaders at run time).

| Binary, x86_64 Linux, release | Size | gzip |
|---|---:|---:|
| GPUI, one window with a line of text (`brulion-gpui-minimal`: LTO fat, `codegen-units=1`, `panic=abort`, stripped) | 19.5 MB | 8.2 MB |
| Atrament, its gallery on its own Wayland platform (`atrament-gallery-wayland`, `-O3`, stripped; CPU renderer only, no X11, no AccessKit) | **1.6 MB** | |
| Qt Quick: the Qt libraries the Atrament Qt host loads (Core, Gui, Qml, QmlModels, Quick, OpenGL, Network, DBus, WaylandClient…) | 54 MB (shared) | |

GPUI's minimal binary by crate (`results/size-gpui-minimal-crates.txt`, `.text` 14.6 MiB): std
1.6, **zbus + zvariant 2.7** (D-Bus: AccessKit's AT-SPI, portals), naga 1.2 (the shader compiler),
harfrust 0.8, gpui 0.75, gpui_linux 0.7, wgpu-core + hal 1.0, accesskit_unix 0.43, skrifa +
read-fonts 0.67, usvg 0.4, regex 0.6, taffy 0.28, wayland-client 0.28, oo7 0.28 (the keyring)
MiB. A fair GPUI-for-Brulion would drop some (the keyring, perhaps the SVG stack), not the GPU
stack or D-Bus.

### Qt Quick: the app's QML editor on the same page

`results/app-qml/` (5 runs, the probe's `page-scroll`: the page opened, then 80 wheel steps down
and 80 up, 40 ms apart, in the same headless sway):

| | median (min–max) |
|---|---:|
| RSS with the page open / after the wheel | 601 (593–634) / 642 MB |
| QQuickItems alive with the page open | 37 693 |
| frame interval median / p95 / max | 16.1 / 16.2 / 64 ms |
| GUI-thread stalls during the wheel: longest / sum | 83 / 185 ms |
| app start → first frame | 185 ms |

The whole app, so not comparable in absolute terms — but the QML editor alone is most of it:
about 130 MB is the app with a small notebook (docs/ATRAMENT.md "Why"), so ≈ 470 MB, ≈ 0.47 MB a
block, is the QML editor's for this page. Its frames are on time; stalls of 40–100 ms appear
while delegates are created. Both GPUI and Atrament are an order of magnitude below on memory and
have no stalls on this page. (The probe cannot measure the app with the Atrament editor: it waits
for QML block delegates, which that editor does not create.)

### The browser

`gpui_web` builds the same prototype for `wasm32-unknown-unknown` on **stable** Rust (with
`gpui_platform`'s default `multithreaded` feature off; Zed's own web example uses nightly,
`build-std` and SharedArrayBuffer). `experiments/gpui/bench/web-bench.mjs`, 5 loads, fresh
profiles, CPU throttled 4× (`results/web/`):

| | |
|---|---:|
| wasm after wasm-bindgen + `wasm-opt -Oz` (with 0.7 MB of fonts compiled in) | 9.7 MB, **3.65 MB gzip, 2.53 MB brotli** |
| JS glue | 153 kB (19 kB brotli) |
| navigation → first frame presented | 759 ms (743–775) |
| a scroll step (input → presented) p50 / p95 | 6.0 / 6.9 ms |
| a keystroke p50 / p95 | 4.9 / 7.5 ms |
| wasm linear memory after both passes | 14.7 MB |

The page renders and Polish typing works (`results/web/web-load1.png`). Atrament has no browser
backend yet (its plan is a WebGPU/WebGL2 renderer, docs/ATRAMENT.md); Brulion's browser version
today is Qt for WebAssembly, ≈ 13.5–17 MB on a first visit for the whole app
(docs/PERFORMANCE.md). Not measured: a real GPU in the browser (headless used SwiftShader),
WebGL2 vs WebGPU separately (`navigator.gpu` was present; which backend wgpu took was not
logged).

### Windows

The prototype builds and runs on Windows unchanged (7.3 MB minimal binary); one run of GitHub
Actions on the branch `diag/gpui-windows`, never on main — "Windows (diag run)" at the end.

### Android

Only a community backend (gpui-mobile): it builds and draws on the emulator (APK 34.6 MB), but
Gboard never composes in it — "Android (gpui-mobile)" at the end.

## Text

| | GPUI | Atrament |
|---|---|---|
| shaping | HarfRust (Rust port of HarfBuzz) via cosmic-text | HarfBuzz |
| glyphs | swash, CPU, into an atlas; 4 horizontal subpixel positions; subpixel AA available | own coverage rasterizer over `hb-draw`, quarter-pixel positions, no hinting |
| fonts | system (fontconfig via font-kit) + added at run time | only those it is given (Brulion bundles its own) |
| line breaking | UAX #14 (ICU4X segmenter, since 2026-10) | own UAX #14 subset |
| colour emoji | yes (COLR/CBDT via swash; an emoji font is recognised only by the name *NotoColorEmoji*) | not yet (COLRv1 via `hb-paint` is on the roadmap) |

Screenshots of the same typography (Atrament's gallery, section "Typografia", and the GPUI
sample with the same texts and fonts): `experiments/gpui/shots/atrament-text.png`,
`experiments/gpui/shots/gpui-text.png`. Polish diacritics are correct and crisp in both, Inter
paragraphs break at the same words; Literata at 17 px breaks one word earlier in GPUI (different
advances at that size); JetBrains Mono identical. GPUI draws colour emoji (here from the system's
Noto Color Emoji by fallback), Atrament does not yet.

## Keyboard and input methods

From GPUI's code (`crates/gpui_linux/src/linux/wayland/client.rs`, `x11/`), not run under a live
fcitx5/ibus (a headless input-method stack was not set up):

* **Wayland, `zwp_text_input_v3`**: enable, preedit (`SetMarkedText` on `done`), commit (a
  one-byte commit becomes a fake key press), the candidate window's position
  (`set_cursor_rectangle` from `bounds_for_range`). **Missing**: the preedit's cursor and
  segments (`cursor_begin`/`cursor_end` dropped; issue zed#65302, fix PR #65847 not merged at this
  commit), `delete_surrounding_text` (ignored), **surrounding text is never sent** (no
  reconversion, no context for predictive input methods), the content type is hard-coded
  (`TextInputConfiguration` — autocorrect, capitalisation, purpose — is read only on iOS and the
  web), no reset other than disable/enable.
* **X11**: XIM with preedit callbacks; known bug zed#60578 (input method dead after one
  `XIMClientError`).
* The app's interface, `EntityInputHandler`, is complete and close to Atrament's `InputHandler`
  (UTF-16 ranges, marked text, bounds for range, character for point).
* **Atrament**: hosted, Qt's input methods (complete on Linux, Windows, Android — Gboard verified
  on the emulator in M1, docs/ATRAMENT.md); on its own Wayland platform, no `text-input-v3` yet
  (M4 step 1: "Not in step 1").

## Accessibility

* **GPUI upstream has AccessKit** since 2026-05-27 (`1d029c5ff5`): `accesskit_unix` (AT-SPI),
  `accesskit_windows` (UIA), `accesskit_macos`; not in `gpui_web` nor `gpui_ios`. Elements appear
  only when given an id and a role (`.role(Role::ListItem).aria_label(…)`); `StyledText` without
  an id is invisible. The text interface (caret, selection, text of an editor) is not solved in
  GPUI nor in Zed's editor (discussion zed#66802).
* **Atrament**: hosted, a semantic tree per frame bridged to `QAccessible` (AT-SPI on Linux, UIA
  on Windows, Android's through Qt); standalone, AccessKit is planned (M4).
* AT-SPI trees dumped with pyatspi (`experiments/gpui/bench/atspi.sh`):
  `results/atspi-gpui.txt` — application → frame → heading + list items named by their text
  (the visible rows; `BRULION_A11Y=1`); `results/atspi-atrament-qt.txt` — application → frame →
  list "Page" → list items with check boxes, links (pages, tags) and fold buttons (PageView's
  semantics). Both work; Atrament's tree is richer because PageView describes more, not because
  of the framework.

## Testing

| | GPUI | Atrament |
|---|---|---|
| deterministic executor, virtual clock | yes (`#[gpui::test]`, seeds, `TestDispatcher`, `advance_clock`) | yes (test platform, virtual clock, D11) |
| simulated input | keystrokes, clicks, input-method text (`VisualTestContext`) | keys, mouse, touch gestures, composition |
| real text layout in tests | not by default (`NoopTextSystem`, fixed advances); `HeadlessAppContext` with a real one | always (its own text stack) |
| pixels without a screen | `HeadlessAppContext::capture_screenshot` with wgpu's headless renderer (Linux since 2026-09) — needs a GPU or a software Vulkan | the CPU reference renderer, bit-for-bit on every platform (golden images, D6) |
| visual baselines | Zed's runner is macOS-only | the goldens in `tst_atrament_*` |

Atrament's tests are its strongest point and nothing GPUI offers replaces them one to one;
GPUI's deterministic scheduler and property testing are strong. Brulion's 34 QML self-tests
(≈ 26 000 lines with their C++ drivers) are tied to Qt Quick and survive neither a GPUI port nor
the end of Atrament's migration as they are.

## Maturity and risks of GPUI

* **No releases**: crates.io's `gpui` is 0.2.2 of 2025-10-22, still on Blade; `gpui_platform`,
  `gpui_linux`, `gpui_wgpu`, `gpui_web` are not published. In practice a git dependency on Zed
  (this prototype) or a community snapshot (`gpui-pre`). README: "pre-1.0 … often breaking
  changes"; gpui.rs: "tied to Zed … contributions will need to be made there".
* **Breaking changes in the last year** (Zed's log): View/ViewContext/WindowContext removed and
  Model → Entity (2025-01), `Result` out of `AsyncApp` (2026-01), Blade → wgpu (2026-02),
  platforms split into `gpui_platform`/`gpui_linux`/… (2026-02), AccessKit (2026-05),
  `ScrollWheelEvent` → `ScrollEvent` (2026-10), hand-written `IntoElement` impls removed
  (2026-11).
* **Activity**: 42–71 commits a month on `crates/gpui`, 60–93 on all `gpui*` crates; 154
  authors in 12 months. Healthy — and steered by Zed's needs (an editor on desktops; iOS and the
  web arrived in 2026, Android is not on the list).
* **Licence**: Apache-2.0 for every `gpui*` crate and its internal dependencies; no GPL in their
  manifests. (gpui-mobile: `GPL-3.0-or-later OR AGPL-3.0-or-later OR Apache-2.0`, so Apache-2.0
  is available.)
* **Atrament's risks are the mirror image**: one team (us), 22 500 lines today, M3–M5 left
  (other views, own platforms on Windows/Android/web, AccessKit); every platform problem is ours
  to solve, and no one else finds our bugs.

## A Rust future: what the rest of Brulion is

Lines of code (cloc, code lines only, `src/`):

| | C++ | other |
|---|---:|---|
| core, 64 modules (`src/core`) | 191 000 | 10 000 Luau (extensions' library), 2 600 JSON |
| app (`src/app`) | 189 000 | **109 000 QML**, 9 400 Markdown (guides) |
| Atrament (`src/atrament`) | 22 500 | 300 GLSL |
| CLI, IPC | 25 200 | |
| platform (`src/platform`) | 8 800 | 10 900 Kotlin (Android) |
| tests (`tests/`) | 291 000 | 1 732 data-driven `_data()` tables (portable as data) |

The core's native dependencies and their Rust counterparts:

| Brulion uses | Rust | Note |
|---|---|---|
| Luau (VM, compiler, **Analysis** for type checks) | `mlua` (feature `luau`) | mlua exposes no Luau.Analysis: a C++ shim stays |
| llama.cpp (pinned), whisper.cpp | `llama-cpp-2`, `whisper-rs` | the pin and the vision model are the risk |
| Hunspell (Android: the system's checker) | `spellbook` (young) or FFI | |
| Poppler / QtPdf / Android PdfRenderer | `pdfium-render` (ships PDFium), `lopdf` for the outline | |
| Tesseract | `leptess` / `tesseract-rs` (FFI) | |
| Qt Multimedia | `cpal`/`rodio`/`symphonia`; video: `gstreamer-rs` | video is the risk |
| WebDAV, Syncthing, CalDAV (QtNetwork) | `reqwest`, `quick-xml`, `icalendar`; WebDAV client by hand | the three-way merge is subtle |
| BearSSL: AES-GCM, AES-SIV, HKDF, PBKDF2 | RustCrypto (`aes-gcm`, `aes-siv`, `hkdf`, `pbkdf2`) | byte-exact compatibility tests needed |
| own read-only SQLite reader, miniz, zstd, qrcodegen | `rusqlite`, `zip`, `zstd`, `qrcodegen` | trivial |
| own terminal, git via the CLI | `vte`/`alacritty_terminal`, `std::process` (`gix` optional) | |
| QString's UTF-16 offsets everywhere, QRegularExpression in 15 parser files, Qt signals in sync/github/acp | `String` (UTF-8) + offset translation, `regex`, channels | the markdown dialect's byte-for-byte edits are the hardest port |

Rough effort for one experienced developer with an AI assistant, including the tests:

| | person-weeks | risk |
|---|---:|---|
| markdown + text + util | 8–10 | high (UTF-16 → UTF-8 offsets, regex semantics, byte-exact edits) |
| dates, reminders, periodic, schedule | 3 | medium |
| index + vault + notebook | 8 | high (cache formats, watcher, signals) |
| io (15 importers, exporters) | 8–10 | high (QTextDocument's HTML, PDF/DOCX writers) |
| sync + caldav + crypto | 8 | high |
| extensions (Luau, the `b` API) | 5–6 | high (Analysis) |
| calc, dataview, views, diagram, chart, vim, drawing, canvas | 12 | medium (large, pure, well tested) |
| ai, semantic, speech, writing | 4 | medium |
| gitcli, term, codefiles, acp, agents | 6 | low–medium |
| the rest of the core | 5 | low |
| **core** | **≈ 70–75** | |
| CLI + IPC | 5 | low |
| **UI** (189 000 C++ + 109 000 QML + Atrament) on GPUI | **60–90** | very high (a rewrite, not a port) |
| platform glue (Android JNI with the Kotlin kept, wasm) | 6–8 | medium–high |
| **total** | **≈ 140–180** | |

### The three paths

**(a) Atrament stays.** Brulion stays one language and one build; Atrament's measured strengths
(start-up, memory, size, deterministic tests, Qt's input methods and accessibility while hosted)
stay; the migration continues view by view (M3–M5). Cost: the remaining roadmap — own platforms
for Windows, Android and the browser, AccessKit, colour emoji, text-input-v3 — is ours alone, and
a standalone GPU renderer (WebGPU) is still to write: the measured gap to GPUI on a frame's
latency (1.7 vs 0.7 ms) is exactly that renderer. Risk: bus factor; nothing is lost.

**(b) GPUI as the UI over the C++ core through `cxx`.** Proven possible in miniature:
`experiments/gpui/core-ffi` calls `brulion::markdown::parseNote` from Rust (a 60-line shim, UTF-8
in, flat blocks out, linking `brulion_core_{markdown,dates,text,util}` and Qt 6 Core): 3.1 ms per
1 000-block page including the UTF-8 ↔ UTF-16 conversions, and the GPUI prototype can take its
blocks from it (`--features brulion-core`; a test proves the blocks equal). Costs: every model
the UI touches needs a hand-written bridge (`QString`, `QList`, `QVariantMap`, `QDate`, Qt
signals → callbacks or channels); Qt Core stays in the binary; two languages, two build systems,
and on Android a C++ core cross-built with CMake plus a Rust UI with cargo-ndk in one APK; the UI
(60–90 person-weeks) is rewritten anyway. It combines the costs of (a) and (c) and keeps both
languages' toolchains forever. Risk: high, for no gain a measurement shows.

**(c) Brulion rewritten in Rust, GPUI as its UI.** One language with the ecosystem the table
lists; GPUI's renderer, web build, AccessKit and team come for free; Zed's code (editor,
terminal, git UI) becomes a reference — for Code mode especially. Costs: ≈ 140–180
person-weeks; for the length of it, two Brulions; Android depends on a community backend or our
own (the same work Atrament's M4 has); GPUI's breaking changes are ours to follow. Risk: high,
mostly schedule; the parts without a mature Rust equivalent (Luau's Analysis, PDF and OCR, video)
stay FFI.

### What would be lost

With (b) or (c): Atrament's 22 500 lines and its 53 test suites (29 000 lines), its CPU
reference renderer and goldens, the M2 block editor in Atrament (PageView, the journal stream,
tables, diagrams… — the design carries over, the code does not); with (c) also the 34 QML
self-tests and their drivers, the app's 163 test suites in their current form, and the
ten-year compatibility of the C++ core's tests (re-expressed as Rust tests from the same
data tables). With (a): nothing; GPUI stays the reference Atrament was modelled on.

## Recommendation

1. **Keep Atrament** and its plan. The numbers do not justify a switch while the core is C++:
   per-frame cost is equal; Atrament starts 7× faster, needs a quarter less memory, a tenth of
   the binary, keeps nothing per block; GPUI's advantages are a renderer and platforms Atrament
   has on its roadmap.
2. **Take from GPUI what the measurement showed**: the standalone GPU renderer is Atrament's
   largest measured gap (present 1.19 ms CPU vs 0.21 ms) — give the WebGPU renderer priority in
   M4; follow GPUI's AccessKit integration (ids + roles, synthetic children) for Atrament's
   standalone accessibility; borrow its frame profiler's shape (per-phase times, a collector).
3. **Decide on Rust as a project, not as a UI**: if Brulion moves to Rust, move the core first
   (path c starting with markdown + dates + index, the data-driven tests carried over), and only
   then the UI on GPUI; do not build path (b).

## What needs a real phone

* GPUI on Android on a real GPU (gpui-mobile ran only on the emulator's CPU Vulkan), and whether
  its missing composition is the proxy's surrounding text; with Gboard and SwiftKey: composition, gesture
  typing, autocorrect's replacements, selection handles — and the same checklist Atrament passed
  hosted on the emulator.
* Frame times and memory on a phone's GPU (Mali/Adreno, Vulkan or GLES): the desktop's Vulkan
  numbers do not carry over; GPUI's 157 ms start-up on a desktop CPU will be several times that.
* Battery while idle with a cursor blinking and while scrolling (GPUI's frame pacing on Android
  is the community backend's).
* The installed size and cold start of an APK with GPUI's wgpu + naga + cosmic-text stack.

## Reproduce

```sh
# Atrament: Release build with the benchmarks, the window bench and the app
nix develop -c bash -c 'CC=clang CXX=clang++ cmake -S . -B build-bench -G Ninja -DCMAKE_BUILD_TYPE=Release -DBRULION_BUILD_BENCHMARKS=ON && cmake --build build-bench --target bench_atrament_window atrament-gallery-wayland brulion'
# GPUI: the prototype (its own dev shell: Rust 1.100, the libraries GPUI loads)
cd experiments/gpui && nix develop -c cargo build --profile bench-profile --bin brulion-gpui-page
nix develop -c cargo build --release --bin brulion-gpui-minimal           # the size
cargo test --profile bench-profile --features brulion-core                # in Brulion's dev shell, Rust on PATH
# The runs (Brulion's dev shell; sway from nixpkgs; powerprofilesctl set performance first)
SWAY=$(nix build nixpkgs#sway --print-out-paths)/bin/sway \
GPUI_LD_LIBRARY_PATH=$(nix develop ./experiments/gpui -c printenv LD_LIBRARY_PATH) \
  python3 experiments/gpui/bench/run.py run --runs 7 --out results/
python3 experiments/gpui/bench/run.py summary results/ --markdown
# The app's QML editor
experiments/gpui/bench/with-sway.sh python3 tests/bench/app/run-bench.py --platform wayland \
  --scenario page-scroll --env BENCH_PAGE=Strona.md --route '{"view":"page","path":"Strona.md"}' …
# The browser
cargo build --release --target wasm32-unknown-unknown --bin brulion-gpui-page
wasm-bindgen --target web --out-dir out/web target/wasm32-unknown-unknown/release/brulion-gpui-page.wasm
wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
  --enable-mutable-globals --enable-reference-types --enable-multivalue -o … …
CHROME=chromium node bench/web-bench.mjs --dist out/web --out results/web --loads 5
```

## Windows (diag run)

GitHub Actions run 46314088131 on `diag/gpui-windows` (`windows-latest`, no GPU, Rust 1.100.0;
the workflow exists only on that branch): the prototype built unchanged in 428 s (cold cache) and
ran the whole page scenario (`experiments/gpui/results/windows/`).

| | |
|---|---:|
| `brulion-gpui-minimal.exe` (release, LTO, stripped) | **7.26 MB** (3.22 MB gzip) |
| `brulion-gpui-page.exe` | 7.57 MB (3.36 MB gzip) |
| main() → first frame | 74 ms |
| scroll step, second pass: scene p50 / p95; input → presented p50 | 0.98 / 1.26 ms; 1.25 ms |
| keystroke p50 / p95 | 0.86 / 0.98 ms |

A shared CI runner, not the laptop: the times show that it works and its order of magnitude,
not a comparison. The binary is less than half Linux's: no D-Bus stack (AccessKit talks UIA
directly) and the DirectX path. (272 steps instead of 258: the runner's window has another
height.) Atrament has no Windows platform of its own yet; hosted, it runs where Brulion's Qt
build runs (CI's Windows job).

## Android (gpui-mobile)

Upstream GPUI has no Android backend. The community's `itsbalamurali/gpui-mobile` (commit
`5f6afdb5`, 2026-11-26; on `gpui-pre` 0.3.12, a crates.io snapshot of Zed — not the commit the
prototype uses) was built for x86_64 and run on the API 36 emulator with Gboard
(`experiments/gpui/results/android/`: screenshots `00`–`13`, logcat, the patch used):

* **Builds and runs**: `cargo ndk -t x86_64` (1 min 24 s) + Gradle `assembleDebug` (58 s), with
  two edits (`abiFilters`, `compileSdk 36`); cold start 1.04 s; draws correctly with Vulkan —
  on the emulator SwiftShader, i.e. the CPU (no dual-source blending: no subpixel text AA).
  Touch scrolling works.
* **APK 34.6 MB** (the release `.so` 20.9 MB uncompressed, a bundled emoji font 10.6 MB, dex
  5.7 MB). Brulion's Qt APK is 43.5 MB (docs/ATRAMENT.md "Why").
* **Frames**: `gfxinfo` sees nothing (wgpu draws past Android's renderer); SurfaceFlinger's
  latency over 7 s of swipes: median 181 ms between frames, p90 456 ms (≈ 5 fps) — CPU Vulkan at
  1080 × 2400 on an emulator, meaningless for a phone.
* **Gboard, Polish, real key taps** (the example patched so its gpui-kit `Input`, which uses
  GPUI's input handler, opens on Android, padded above the keyboard's inset — the example's own
  screen stays under the keyboard): long-press accents give "zażółć gęślą jaźń" exactly,
  backspace deletes one character across ą/ś/ę, glide typing commits whole words. **But Gboard
  never composes**: `setComposingText` is never called, every letter arrives committed — no
  underlined preedit, no suggestions, no autocorrect, while a native EditText on the same
  emulator gets all of them. The likely cause: gpui-mobile's hidden 1 × 1 input proxy clears its
  text after every commit, so the keyboard sees no surrounding text (not proven).

Atrament, hosted by Qt on Android, passed the full Gboard checklist (composition, autocorrect,
gesture typing) on the emulator in M1. On Android GPUI today is behind on exactly the point
Brulion cannot give up — writing with a phone's keyboard.
