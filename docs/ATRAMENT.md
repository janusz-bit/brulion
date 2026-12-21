# Atrament — Brulion's own UI framework

**Historical record (superseded 2026-12-07).** Atrament was superseded as Brulion's target
interface by Tauri v2 (`docs/DECISIONS.md`). The C++ sources and tests named below were removed in
#167 (goldens removed in #942); `rust/crates/atrament-*` remain in `rust/atrament/` as a record.

Atrament ("ink") is a GPU-first, retained-state / immediate-tree UI framework in C++20, built
after the architecture of Zed's GPUI, to replace Qt Quick and QML in Brulion. It draws every pixel
itself — boxes, text, pictures — from a flat list of primitives, the way a game engine or a modern
code editor does, and talks to the operating system directly where Qt sits in between today.

This document is the design and the roadmap. It is the reference for anything under
`src/atrament/`; a change to a decision recorded here changes this document first.

**Resumed as `atrament-rs`** (2026-12-04, the user's decision): Atrament's next life is its Rust
port, Phase 8 of docs/RUST.md, in `rust/crates/atrament-*`; this C++ framework is its oracle (its
tests, goldens and benchmarks) and is not developed further. Inside the shipping app it stays
**paused** (2026-12-03, the user's decision: "not needed in my project, and a large expense; maybe
I will think about it later"). The app draws with Qt again: `AppSettings::atramentPaused()` makes
`viewsAtrament`, `editorAtrament` and `terminalAtrament` read false whatever a device stored (the
views had been Atrament's by default since v0.36.0) and Settings hides their switches; the stored
choices stay for when it resumes (atramentPaused() false again). The developers' flags
(`--atrament-views`, `--atrament-editor`, `--atrament-chat`) and every Atrament test still work.
The work in flight — E5's cut 3 past step 3's first users (the editor's picture sizes and the
picture cache on the codec) — is parked on the branch `t3/atrament-e5-pictures`.

## Why

Measured on 0.30 (docs/PERFORMANCE.md): about 130 MB of memory a quarter of a minute after the
start with a small notebook, 0.1–0.2 MB per prepared block in the editor's list, an Android APK of
43.5 MB to download, about 17 MB for a first visit of the browser version. The core — parsing,
the index, sync, the calculator, Luau — is a minority of all of that; Qt Quick, the QML engine
and the objects behind 334 QML files are the majority.

What Brulion's UI is made of — long scrolling lists of rich text blocks, an outline, a calendar,
a code view with a terminal — is exactly what GPUI was built for: a frame is a few thousand
quads and glyphs, drawn in a dozen GPU calls, from a tree of elements rebuilt only when state
changes.

No existing framework covers what Brulion needs at once — Android with a complete input method
(composition, autocorrect, gesture typing, selection handles), the browser, accessibility, and
rich text editing — and no existing framework is written in the language of Brulion's 200 000
lines of core. The missing parts would be written by us in any case; Atrament makes them ours
from the start.

## Goals and non-goals

Goals, in order:

1. **Light.** Memory proportional to what is on screen; no interpreter, no reflection, no object
   per row of a list; a release binary measured in single megabytes for the framework itself.
2. **Native rendering.** Our own renderer on the platform's GPU API (WebGPU everywhere it exists:
   Vulkan, Metal, D3D12 natively, the browser's WebGPU on the web), with a CPU renderer of the same
   scene as the reference and the fallback.
3. **Text first.** Shaping, line breaking, hit testing, carets, selections and input-method
   composition are the framework's core, not a widget.
4. **Every platform Brulion ships on:** Linux (Wayland, X11), Windows, Android, the browser; macOS
   and iOS when Brulion goes there.
5. **Testable and deterministic.** Every frame can be produced headless, bit-for-bit, from a
   simulated input sequence and a simulated clock.
6. **Incremental adoption.** Atrament runs inside today's Qt Quick shell, one view at a time, until
   nothing of Qt Quick is left.

Non-goals: native-looking widgets (Brulion has its own design system), a declarative markup
language, runtime reflection or scripting of the UI from QML/JavaScript (Luau extensions get a
typed element API instead), print support.

## Decisions

| # | Decision | Why |
|---|---|---|
| D1 | Own framework, GPUI's architecture, C++20 | The core is C++; no FFI; the text engine is the product. |
| D2 | `src/atrament/` uses no Qt at all; Qt appears only in the host adapter `src/atrament/qt/` and in `src/atrament/qtloop/` — QtCore's glue for the app's entries (Qt's event dispatcher over a platform's loop; its `loophost.h` is Qt-free), linked only by the entries, never by the framework's areas or platforms | The framework must outlive Qt Quick in Brulion, and the core of Atrament compiles for any target as plain C++. |
| D3 | Text is UTF-16 (`char16_t`, `std::u16string_view`) | Offsets are `QString` indices and `BlockDocument` positions: an editor caret needs no conversion, and a `QStringView` passes without a copy. HarfBuzz shapes UTF-16 natively. In `atrament-rs` reversed by docs/RUST.md R5: UTF-8 and byte offsets. |
| D4 | The element tree is rebuilt for every frame, in a frame arena; state lives in entities (views, models) and in element state keyed by `ElementId` | GPUI's model: no stale bindings, no per-element objects that outlive a frame, allocation is a pointer bump. |
| D5 | A frame produces a `Scene`: a flat, ordered list of primitives (quads, shadows, glyphs, pictures, paths, underlines) | Any renderer draws it; the GPU renderer batches it into a handful of instanced draws. |
| D6 | The CPU renderer (`raster`) is the reference renderer | Golden-image tests on every platform without a GPU; the first host renders with it; a fallback for devices without a usable GPU. |
| D7 | Fonts: HarfBuzz for shaping and for glyph outlines (`hb-draw`), our own coverage rasterizer, a glyph atlas; no FreeType, no hinting, subpixel x positions in quarters of a pixel | One code path on every platform, pixel-identical output, the fonts Brulion already bundles (Inter, Literata, JetBrains Mono, Brulion Emoji, Brulion Math). Color glyphs (COLRv1, `hb-paint`) come later. In `atrament-rs`: HarfRust shapes and read-fonts' font model (skrifa's, now in read-fonts) reads fonts and outlines (docs/RUST.md, Phase 8 "measured"). |
| D8 | Line breaking and grapheme clusters: our own implementation of the parts of UAX #14 / #29 Brulion's languages need, tables later generated from the Unicode data; bidirectional text later | Small, no ICU (≈30 MB of data). `atrament-rs` ports it (docs/RUST.md, Phase 8 "measured": parley with ICU4X broke the corpus the same way but laid it out a third slower). |
| D9 | Layout: our own flexbox (the CSS algorithm's subset Brulion uses: direction, justify, align, gap, padding, margin, grow/shrink/basis, min/max, absolute position, measured leaves) | GPUI's Taffy is Rust; Yoga brings a node object per element; the tree is ours already. In `atrament-rs` Taffy was measured and lost (50 of 54 browser scenes, a 10 001-node frame 7× slower): the flexbox is ported (docs/RUST.md, Phase 8 "measured"). |
| D10 | Input: hitboxes registered in prepaint, listeners in paint, dispatched in reverse paint order with a capture and a bubble phase; focus handles; actions and keymaps in key contexts; an `InputHandler` interface for input methods modelled on NSTextInputClient / Android `InputConnection`; a finger's or a pen's drags go through the window's touch gesture first — slop, the innermost container that can scroll that way, a fling on Android's curve ("Touch" below) | GPUI's proven model; the IME interface maps 1:1 onto every platform's; scrolling by touch is the window's, so every scroll container gets it and no element has to tell a tap from a drag. |
| D11 | Execution: one main thread, a platform dispatcher, timers; a test platform with a virtual clock and deterministic ordering | Timing-free tests; no flaky waits. |
| D12 | First host: `AtramentItem`, a `QQuickItem` that draws a window's scene with the QRhi GPU renderer in a `QSGRenderNode`, inside Qt Quick's own render pass (the CPU renderer into a texture where Qt Quick has no QRhi, the GPU lacks OpenGL ES 3, or `BRULION_ATRAMENT_RENDERER=cpu`), and translates Qt's events and input-method queries | Views move one by one; Qt keeps providing windows, input methods and accessibility until our own platform layers replace it. |
| D13 | Accessibility: elements describe themselves (role, name, value, state, actions, bounds) into a semantic tree each frame; hosted, a bridge to `QAccessibleInterface`; standalone, AccessKit's C API | Accessibility from the first view that ships, on every platform. Done hosted ("Accessibility" below): the tree in `ui/accessibility.h`, the bridge in `qt/qtaccessibility.h` (tested through `QAccessible`; the gallery read by an AT-SPI client); AccessKit with the own platforms (M4). |
| D14 | Styling with GPUI-like builder methods (`p(12)`, `gap(8)`, `rounded(10)`, `bg(…)`) over theme tokens | Code completion, no style language to parse, compiled. |
| D15 | Geometry in logical pixels (`float`), snapped to device pixels when painted | One scale factor per window; crisp edges at fractional scales. |

## Architecture

```
┌ Brulion views (src/app/…): Entities with render() ────────────────────────────────────┐
├ ui      App · Entity<T> · Context<T> · Window · elements (div, text, img, list, canvas, │
│         input) · events · focus · actions/keymaps · element state · test platform      │
├ layout  flexbox over the frame's nodes, measured leaves                                │
├ text    font collection + fallback · shaping (HarfBuzz) · glyph rasterizer · atlas ·   │
│         line layout · paragraph wrapping · carets / hit tests / selection rectangles   │
├ scene   primitives, draw order, content masks                                          │
├ raster  CPU renderer of a scene (reference, tests, fallback)                            │
├ gpu     QRhi renderer (hosted, in qt/) · WebGPU renderer (standalone) · WebGL2 fallback │
├ base    geometry · colours · arena · ids · small callables                             │
└ platform interface: windows, events, input method, clipboard, cursors, timers, frames ┘
   hosts / platforms: qt (QQuickItem; now) · wayland · x11 · win32 · android · web (later)
```

**The platform's appearance, safe area, sharing and fling limits (built 2026-11-30).** Additions to
`ui/platform.h`, each defaulted, so a platform that gives none changes nothing:
`PlatformWindow::appearance()` — `Appearance { dark, reducedMotion, highContrast, textScale }` —
told through a callback of its own, `Callbacks::appearanceChanged` (not `resized`: none of the
window's geometry changes, and a host tells either without the other); `PlatformWindow::safeArea()`
— the insets (logical px) the system's bars and cut-outs cover — told through `resized`.
`Window::appearance()` and `Window::safeArea()` give them to views as the platform told them (when
the window opened and at each change, which draws a frame): a view pads its bars by the safe area
(edge to edge) and takes the text scale through ThemeTokens. With `reducedMotion` the core's own animations end at
once, at their end state: a fling puts its container where it would have stopped, in the next frame
(the flick keeps its reach without the glide; one running when animations go off ends so too), and
`paintSpinner` draws a still frame (the arc from the top). `Platform::flingLimits()` (`FlingLimits`:
Android's 50 and 8000 px/s by default) is what `FlingCurve` starts and caps by;
`Platform::share(const ShareRequest &)` (title, text, files, MIME type; `App::share`) shows the
system's share sheet, false where there is none (the caller copies);
`Platform::openUrl(const std::string &)` (UTF-8, percent-encoded; `App::openUrl`) hands a URL to the
system's app for it — the browser, the mail client, the file manager —, false where nothing took it
(the caller decides what may be opened). The test platform sets each
(`TestWindow::setAppearance`, `setSafeArea`; `TestPlatform::setFlingLimits`, `setShareSheet`,
`lastShare`, `setOpensUrls`, `openedUrls`). The Qt host: dark from `QStyleHints::colorScheme()`, high contrast and reduced motion
from `QStyleHints::accessibility()` (`contrastPreference`, Qt 6.10; `motionPreference`, Qt 6.12),
followed through their change signals; the text scale 1 (the app's Theme scales its fonts itself);
the safe area from `QWindow::safeAreaMargins()` (Qt 6.9) where it reaches over the item, followed
through `safeAreaMarginsChanged` and the item's moves; no share sheet (the app's own AndroidBridge
shares today); URLs through QDesktopServices; the default fling limits. The Linux platforms start
xdg-open detached for a URL (a grandchild in its own session: never a zombie of the app's; Wayland's
xdg-activation token not passed yet, so a compositor may not raise the browser's window).

### A frame

1. **Render.** The window's root view's `render()` returns an element tree; child views render
   when reached (a view not notified since the last frame may reuse its previous elements' paint
   later — view caching, as in GPUI).
2. **Request layout.** Each element turns its style into a layout node (leaf nodes such as text
   give a measure function).
3. **Compute layout** for the window's size.
4. **Prepaint.** Elements learn their bounds, register hitboxes, update element state (a scroll
   offset clamped to the content), lay out text at its final width.
5. **Paint.** Elements append primitives to the scene and register event listeners on their
   hitboxes.
6. **Present.** The renderer draws the scene; the platform presents it. The hovered hitboxes are
   recomputed from the mouse position; a change of hover requests another frame only where a
   style depends on it.

The arena is reset when the next frame starts. Nothing in it outlives the frame, so listeners
capture entity handles (cheap ids), never pointers into the tree.

### The GPU renderer

`src/atrament/qt/qrhirenderer.h`, after GPUI's Metal/Blade/D3D11 renderers, on whatever Qt Quick
runs on (Vulkan, Metal, Direct3D, OpenGL ES 3 / OpenGL 3.3):

* **Batches.** `GpuFrameBuilder` (`gpuframe.h`, Qt-free) turns the scene into instances of five
  shader kinds — quads, shadows, monochrome sprites, images (colour sprites and pictures), wavy
  underlines — and one batch per run of the same kind and texture in painter's order: one
  instanced draw each (≈ 10 for a busy frame of 7 000 primitives). Every value a shader needs is
  computed there with the CPU renderer's arithmetic, so each fragment shader is the CPU renderer's
  per-pixel formula; blending is premultiplied source-over in sRGB space, as the CPU's.
* **Content masks** cut each instance's rectangle in whole pixels on the CPU, as the CPU renderer
  cuts each primitive: the same pixels as GPUI's test in the fragment shader, without the
  fragments.
* **Paths** are rasterized on the CPU (`CoverageRasterizer`) into tiles of a path atlas, cached by
  content and subpixel offset, and drawn as monochrome sprites.
* **The atlas** is mirrored as textures (A8 → R8): what changed since a renderer's copy goes up —
  the dirty rectangle, or the whole page when another window's renderer cleaned it since
  (`AtlasPage::cleanRevision`) — copied in Qt Quick's sync, uploaded before its render pass.
* **Opacity** inherited from Qt Quick multiplies every primitive (as Qt Quick fades its own nodes;
  the CPU fallback's texture fades as one image).
* Shaders: Vulkan GLSL 440 in `src/atrament/qt/shaders/`, compiled by `qt_add_shaders` (Qt Shader
  Tools' `qsb`, in every build's Qt: SPIR-V for Vulkan, GLSL ES 3.0 for Android's OpenGL ES and the
  browser's WebGL 2, GLSL 3.30, HLSL for Direct3D 11, MSL; a Qt without Shader Tools builds the
  host with the CPU renderer only). Measured
  against the CPU renderer on every primitive kind, masks, scales and atlas updates within 2 levels
  per channel (3 where translucent layers stack) on Intel, NVIDIA and llvmpipe Vulkan and on
  llvmpipe OpenGL (`tst_atrament_qt`).

### The standalone GPU renderer (WebGPU)

`src/atrament/gpu/` (the GPU stream; behind `BRULION_ATRAMENT_RENDERER=gpu` until the platforms'
self-tests pass on desktop and phone): the renderer every own platform (M4) draws with, the same
`GpuFrame` as the QRhi renderer above, through the standard `webgpu.h` so one renderer serves
every platform.

* **The pieces.** `gpu/gpuframe.h` (GpuFrameBuilder, shared with the Qt host),
  `gpu/webgpurenderer.h`: `WebGpuDevice` (instance, adapter — a software one, lavapipe or
  SwiftShader, when there is no GPU —, device), `WebGpuRenderer` (one instanced draw per batch,
  premultiplied source-over; the atlas pages and pictures mirrored as textures, only what changed
  since its copy), `WebGpuSurface` (a platform's `NativeSurface` — Wayland, Win32, Android's
  `ANativeWindow`, an HTML canvas — presenting scenes), `renderToPixels` (offscreen, read back).
  The five shader kinds are the Qt host's GLSL in WGSL (`gpu/shaders/atrament.wgsl`, compiled in).
* **Implementations.** Natively wgpu-native (nixpkgs' `wgpu-native` in the dev shell; official
  builds of v29.0.1.1 for Linux x86_64/aarch64, Windows and Android aarch64/armv7/x86_64) or Dawn
  (`libwebgpu_dawn`); in the browser Emscripten's `emdawnwebgpu`. CMake builds the renderer
  (`brulion_atrament_webgpu`) wherever it finds `webgpu.h` and the library, and nothing else
  changes where it does not. The one implementation-specific line: wgpu-native polls its device
  (`wgpuDevicePoll`) where Dawn and the browser deliver callbacks through
  `wgpuInstanceProcessEvents`; `BRULION_WEBGPU_BACKEND=vulkan|gl` limits wgpu-native to one
  backend. On Linux the library links the Vulkan loader itself: wgpu-native and Dawn open it with
  `dlopen`, which searches their own RUNPATH, not the program's.
* **Presenting.** Mailbox where the surface offers it (else immediate, else FIFO): the platform
  paces frames (Wayland's frame callback), and FIFO's present waited a whole refresh in Mesa's
  Wayland WSI.
* **The platforms' hook** (`gpu/gpupresenter.h`, library `brulion_atrament_gpupresent`, always
  built — without the WebGPU renderer its `present()` is false, so no platform needs an `#ifdef`):
  a window keeps a `GpuPresenter` and starts its `PlatformWindow::present` with
  `if (m_gpu.present(NativeSurface{…its native handle…}, scene, atlas, w, h, white())) return;`,
  the CPU renderer after it as before; `reset()` when its native surface goes (Android's
  `surfaceDestroyed`). One device a process, asked for once and handed to every window waiting —
  in the browser asynchronously (`WebGpuDevice::createAsync`: the adapter and the device are
  promises; `status()` is `Pending` until then, and the web platform draws nothing into the canvas
  meanwhile, so no 2D context takes it). Asked for by `BRULION_ATRAMENT_RENDERER=gpu`; on Android
  by the system property `debug.atrament.renderer=gpu`; in the browser by a build with the
  renderer (`BRULION_ATRAMENT_WEBGPU_WEB`) unless the page's environment says `cpu`. Wayland uses
  it; Android, Win32 and the web wire the same three lines (their streams).
* **Android.** `scripts/wgpu-native-android.sh` builds wgpu-native (v29.0.1.1) per ABI into
  `~/.cache/brulion-wgpu-native/<version>/<abi>/{include,lib}` (static and shared), the Android
  build passing them as `BRULION_WEBGPU_INCLUDE_DIR` / `BRULION_WEBGPU_LIBRARY`. **Vulkan only**:
  no OpenGL ES backend, so a device without a usable Vulkan driver (Android before 7, some old
  GPUs, emulators without host GPU) gets no adapter and stays on the CPU renderer — `GpuPresenter`
  fails over by itself; the `gles` feature would add OpenGL ES at the cost of size.
* **Batches.** `GpuFrameBuilder` lets a primitive join an earlier batch of its kind and texture
  when nothing drawn since reaches its pixels: a page's frame went from ~50 batches (each row's
  highlights under its glyphs cut them twice a row) to a handful, and the present's CPU from 1.35
  to 0.75 million instructions (`tst_atrament_gpuframe`).
* **Size on Android.** wgpu-native's official Android build is 7.2 MB (aarch64, stripped): every
  backend, every shader language. `scripts/wgpu-native-android.sh`'s (only `wgsl,vulkan`, LTO, one
  codegen unit, `opt-level=s`, 35–56 s an ABI on 8 cores): 3.19 MB for arm64-v8a (1.48 MB gzip),
  3.49 MB for x86_64; at `opt-level=3` 4.17 MB.
* **The frame profiler** (`ui/frametiming.h`, after GPUI's): while tracing is on, every frame a
  window draws — its start, the end of layout, prepaint and paint, its present — goes into a ring
  that `FrameTimingCollector`s read.
* **Tests.** `tst_atrament_gpu` draws the scenes every GPU renderer is checked with
  (`tests/atrament/gpucases.h`, shared with `tst_atrament_qt`) plus atlas changes between frames
  and opacity: 19/19 within 2 levels per channel of the CPU renderer on NVIDIA and Intel Vulkan,
  lavapipe and llvmpipe OpenGL. `tst_atrament_wayland` presents a window through it on a headless
  weston. `tst_atrament_webgl2` checks the WebGL2 renderer on the same scenes and the same frames
  (`tests/atrament/gpu/framecases.h`: atlas changes, a one-texel dirty rectangle, a picture
  uploaded once, opacity — shared with `tst_atrament_gpu`): 22/22 within 2 levels on a native
  GLES 3.2 context through EGL (Mesa Intel, llvmpipe, NVIDIA); none: it skips. In the browser
  `atrament-web.mjs --webgl2` (the web stream's harness): Chromium without WebGPU's flags, every
  section of the gallery drawn by WebGL2 within 2 levels of the CPU renderer.
* **Measured** (docs/PERFORMANCE.md "Atrament's WebGPU renderer"): a scroll step of the
  1 000-block page on Atrament's Wayland platform, present 2.11 → 0.59 ms and input to presented
  3.00 → 1.46 ms against the CPU renderer, GPUI's 0.46 and 1.33 ms in the same runs.
  After the builder's inline appends (the afternoon's runs, load 10–22): present 0.48 ms
  (0.66 M instructions, GPUI 0.59 ms), input to presented 1.41 ms (GPUI 1.74 ms), a keystroke
  1.66 ms (GPUI 1.14 ms); `bench_atrament_page gpuFrames` measures the present's CPU without a
  window (the builder 0.42 M instructions a frame, wgpu's encoding and submission 0.12 M).
  With the lead's text patches (the evening's runs, load 11–15): input to presented 0.90 ms
  against GPUI's 1.02, present 0.33 against 0.35, a keystroke 1.07 against 0.89; the step's
  UI-thread instructions 4.32 M against GPUI's 4.62 M.
* **WebGL2** (built 2026-11-30, `gpu/webgl2renderer.h`): the browsers without WebGPU. The same
  `GpuFrame` on OpenGL ES 3.0, which WebGL2 is — one program per kind, one instanced draw per
  batch, premultiplied source-over; `shaders/atrament.glsl` is `atrament.wgsl`'s port to GLSL
  ES 3.00 line for line (kind and stage chosen by defines). The atlas pages and pictures are
  mirrored by the same rules as the WebGPU renderer's (`gpu/pagesync.h`). In the browser's GPU
  build the `GpuPresenter` takes it when the WebGPU device does not come (no `navigator.gpu`, no
  adapter: said once on the console), on the same canvas; `?renderer=webgl2`
  (BRULION_ATRAMENT_RENDERER=webgl2) takes it at once; the web platform needed no change.
  Natively the same code runs on any GLES 3 context, which is how it is tested: on EGL's
  surfaceless platform, no browser. It adds 9.7 kB brotli to the page (JS 4.5, wasm 5.2).
* **A browser with no WebGPU at all** (2026-12-01): where `navigator.gpu` is missing (Firefox and
  Safari before their WebGPU) emdawnwebgpu's `requestAdapter` threw and never answered, so no
  frame came; `WebGpuDevice::createAsync` asks for `navigator.gpu` first and answers "no WebGPU in
  this browser", and WebGL2 draws — `atrament-web.mjs --check-page --webgl2` hides `navigator.gpu`
  and checks it on the page probe.
* **Not yet:** WebGL2's context loss (`webglcontextlost`: a lost context makes `present` false, no retry) and
  real Firefox/Safari measured, Dawn measured (build cost, size: wgpu-native builds on every
  CI job and its Android build from source is 3.2 MB, so there was no need yet). The present's CPU
  is 0.2 ms in the window (above); the rest of a frame's time is the scene's and the editor's.

### Views and entities

```cpp
class Counter {
public:
    int count = 0;
    AnyElement render(Window& window, Context<Counter>& cx)
    {
        return div().flexCol().gap(8).p(16).bg(theme.surface).rounded(12)
            .child(text(u"Kliknięcia: "s + toU16(count)))
            .child(button(u"Dodaj").onClick(cx.listener(
                [](Counter& self, const ClickEvent&, Window&, Context<Counter>& cx) {
                    ++self.count;
                    cx.notify();
                })));
    }
};
```

`App::newEntity<T>(…)` returns an `Entity<T>`, a counted handle to state the app owns;
`entity.update(app, fn)` mutates it, `cx.notify()` marks the windows that drew it for a frame.
`cx.listener(fn)` turns a member-style callback into a listener that holds a weak handle.

A div with `overflowXScroll()` / `overflowYScroll()` is a scroll view: the wheel scrolls it (an
inner one at its end lets the wheel go on to the one around it), and it paints a thumb along each
axis whose content does not fit — 6 px thick, 2 px in from the edges, as long as the view's share
of the content (24 px at least, the track at most), placed by the offset. A press of the left
mouse button on a thumb drags it: the content scrolls by as much as the thumb moves along its
track, from where it was, the other axis left alone; the content gets neither the press nor a
click, the release ends it, and the wheel still scrolls meanwhile (`Div::ThumbDrag`,
`tests/atrament/ui/tst_atrament_scrollbars`). A thumb as long as its track cannot be dragged.

### Text

* `FontCollection`: faces registered from bytes (bundled fonts) or files; families by name with
  weight and style; a fallback chain searched by codepoint coverage, so an emoji or a math sign
  finds its face without the caller choosing one.
* `shapeLine(text, runs)`: splits into runs of one face (itemization by coverage), shapes each
  with HarfBuzz, returns glyphs with x positions and the UTF-16 cluster they came from.
* `TextLayout`: a paragraph wrapped at a width — lines of glyph runs, ascent/descent/line height,
  and the editing queries: caret position for an offset, offset for a point, selection rectangles
  for a range, the next/previous grapheme and word boundary.
* **Alignment** (a style's `textRight()` / `textCenter()`; `ParagraphStyle::align` and
  `alignWidth`): the layout places each line in the paragraph's box itself (`TextLine::x`, the box
  `TextLayout::boxWidth()`: `alignWidth`, else the wrap width, else the widest line), and every
  position it gives is the placed one — glyphs, carets, hit tests, ↑/↓, selection and glyph
  rectangles, inline boxes. Whoever draws or asks the layout adds no offset of its own
  (`Window::paintText` has no alignment parameters any more): a right-aligned or centred `Text`'s
  links' hit regions, its inline objects, its `TextLayoutHandle`'s offsets and its accessibility
  bounds are where its glyphs are, and a `TextInput` aligns its text, caret, selection and
  placeholder in its width. A `Text` aligns in its own box — a wrapping one at its wrap width, one
  that does not wrap in the width prepaint gives it (laid out again when that differs); `size()`
  stays the widest line, what the text needs. Decision: the alignment lives in the layout, not in
  the painter — the painter's offset was the bug (tables placed their text instead), and a
  second offset in every consumer would be the next one. Tested by
  `tests/atrament/text/tst_atrament_text_layout` (`aligned`: every query against the left-aligned
  layout moved by its line's x, rewrapping, the cache) and `tests/atrament/ui/tst_atrament_align`
  (the glyphs' ink against a link's node and click, the handle's offsets, an object's box, wrapped
  lines, a field's caret).
* **Line clamp** (`lineClamp(n)` on an element, `TextStyle::maxLines`; `ParagraphStyle::
  maxLines`): at most n lines; when text was left out the last one is shortened by whole graphemes
  until "…" (U+2026 in the font of the text before it, a fallback's, else three full stops) fits
  the wrap width, spaces before it dropped, and ends with it — CSS's `line-clamp` with
  `text-overflow: ellipsis`. The text keeps its offsets: the last line's `next` is the text's end,
  offsets past its end are at its end for carets and hit tests, `TextLayout::truncated()` says it
  happened (a truncated layout is shaped again when rewrapped: it lacks the glyphs it left out). A
  screen reader reads the whole text; a `TextInput` shows all of it. Tested by
  `tst_atrament_text_layout` (`maxLines`) and `tst_atrament_align`.
* **Background shapes** (`TextBackground`, `ui/style.h`: a span's `style.background`): a pill
  (`pill`), a rounded box (`radius`) or a square box behind a span's glyphs, `paddingX` beyond them
  on each side, `inset` in from their extent — the fonts' ascent above and descent below the
  baseline (`TextBackgroundExtent::Glyphs`, CSS's content area: the default) or the line box
  (`Line`). One rounded quad per line the span shows on (`TextLayout::glyphRects`: caret to caret,
  no hanging spaces at a wrap, the extent of the runs' own fonts — an emoji from the fallback face
  makes no shape taller), each a whole shape, rounded and padded at both ends (CSS's
  `box-decoration-break: clone`); adjacent pieces with equal backgrounds are one shape (a
  highlight with a bold word in it), `group` keeps two of one look apart (two tags side by side).
  The layout reserves no room for a shape: padding reaches under the neighbours (a chip's room is
  the no-break spaces inside it, as in the QML editor), so lines and rows keep their sizes.
  `Window::paintText` draws the paragraph's shapes, then its glyphs and decorations; an element
  with a selection draws `paintTextBackgrounds`, its selection, `paintTextGlyphs` — a selection is
  over the shapes and under the glyphs.
* **Inline boxes**: a run laid out as one box of a width, an ascent and a descent instead of its
  glyphs (`FontRun::inlineBox`; in `ui`, `Text::inlineObject(range, size, painter)` or a span's
  `object`, the size in px or in ems of the text there) — an icon over the no-break spaces
  reserved for it, a checkbox at U+FFFC. The line reserves its width and counts its ascent and
  descent as a font's; it wraps as one unit (no break inside it; before and after it where its
  characters allow one — U+FFFC breaks around it as UAX #14's CB); carets and hit tests see one
  cluster (`nextCaretStop` / `previousCaretStop`, `offsetAt` never inside it); `inlineBoxes()`
  says where each ended up. `Text` calls the object's painter in paint, after the text, with its
  box in window coordinates, the baseline, the text's colour and size there.
* **Baseline shifts and overlines** (a formula's scripts and radicands): `FontRun::baselineShift`
  raises a run's glyphs above the line's baseline (negative: lowers them) and moves its ascent and
  descent with them — the line grows to hold a raised or lowered run (CSS's `vertical-align` by a
  length), `glyphRects` and decorations follow it, x and carets do not move (`LaidOutRun::
  baselineShift`; part of the layout cache's key, kept by rewrapping). In `ui`, a span's
  `style.baselineShift` (px) and `style.overline` (a line at the font's ascent over its glyphs,
  `TextPaintStyle::overline`). Tested by `tests/atrament/text/tst_atrament_text_shift` and
  `tests/atrament/ui/tst_atrament_vectorpaint`.
* **At most N lines** (`Text::maxLines(n)`, CSS's line-clamp: a query result's four lines): the text
  past the n-th line is left out and that line ends with "…" in the style of its last character,
  cut at the last grapheme from which the ellipsis fits the width (spaces before it dropped). The
  layout the element keeps — carets, hit tests, links, `trackLayout`'s handle — is of the text
  shown; a screen reader still gets the whole text. Tested by `tests/atrament/ui/tst_atrament_inline`.
* **A text field's caret, objects and read-only state** (`TextInput`, `ui/textinput.h`): the caret
  is a bar before the character (the default, blinking), a block over the character after it (as
  wide as that character on its line — its caret stop: an inline object whole —, half an em at a
  line's end; painted over the text in the caret's colour at 45 %) or a 2 px line under it
  (`CaretShape`, `setCaret(shape, blinks)`, `caretBox()`); a block or a line is not drawn while
  something is selected. The styler's spans may carry inline objects as a `Text`'s do (laid out the
  same way, painted after the glyphs): one unit for the caret — ←/→ step over one (the layout's
  caret stops), Backspace / Delete remove it whole, a click never lands inside — and an object
  with `onClick` (any button; `up.button`) or `onLongPress` takes its presses before the field (a
  hitbox over its box, the pointing hand; the caret and the selection stay). `setReadOnly(true)`:
  keys still move the caret and select, nothing but the owner's own calls changes the text (no
  typing, Backspace, Enter, paste, cut, undo, an assistive technology's SetValue), and the field
  gives the window no input handler (below). `restyle()` asks the styler again when what it reads
  besides the text changed (a spell checker's verdicts, the caret).
* Glyphs are rasterized once per (face, glyph, size, subpixel x offset) into an A8 atlas; the
  renderers read the same atlas.
* Caches are generational: what was used in the last frame stays, the rest is dropped at the end
  of the next.

### Vector paths and icons

`scene/vectorpath.h`, `scene/vectoricon.h` (Qt-free): what diagrams, charts and icons are drawn with.

* **`VectorPath`**: moveTo / lineTo / quadTo / cubicTo / close, SVG's elliptical `arcTo` (endpoint
  parameters, radii grown to join the points, zero radii a line), `addRect` with rounded corners,
  `addEllipse`; `flatten(PathTransform, tolerance)` cuts curves into lines (Wang's formula) under a
  uniform scale and a translation into contours that know whether they were closed.
* **Strokes are paths**: `strokeContours(contours, StrokeStyle, PathBuilder&)` makes the outline of
  a line of a width — a rectangle per segment, a join per corner (`LineJoin::Round`: a disc, or a
  wedge where the turn is flatter than the tolerance; `Miter` up to `miterLimit`, else `Bevel`), a
  cap per open end (`Butt`, `Round`, `Square`; a contour of one point is a dot) — as polygons of
  one orientation, so the non-zero fill of the rasterizer (min(|winding|, 1)) is their union; discs
  are polygons of the circle's area. Dashes (`dashes`, `dashOffset`, SVG's rules: an odd list
  repeats, a negative length or a pattern too fine for the line's length is solid) cut the
  flattened line first (`dashContours`). Decision: no stroke primitive — the result is the scene's
  `PathPrimitive`, which the CPU raster fills and the QRhi renderer rasterizes into its path atlas
  as before; one shader less, the same pixels in both.
* **`Window::fillPath(path, transform, colour)`, `strokePath(path, transform, style, colour)`**
  (logical px, the stroke's width and dashes in the path's units scaled by the transform) and
  **`paintIcon(icon, bounds, colour)`**.
* **`VectorIcon::parseSvg(text)`**: a monochrome icon from SVG's subset — `<svg viewBox>`, `<g>`,
  `<path d>` (every command of SVG 1.1, implicit repeats, compact numbers and flags), `<rect rx
  ry>`, `<circle>`, `<ellipse>`, `<line>`, `<polyline>`, `<polygon>`; fill, stroke, stroke-width,
  stroke-linecap, stroke-linejoin, stroke-miterlimit inherited (any paint but `none` paints: one
  colour, the caller's); `<defs>`, `<clipPath>`, text, styles skipped; malformed input gives what
  was read before the mistake, oversized input nothing. Every icon of `assets/icons` (Lucide's,
  BIcon's) reads. `outline(side)` — the filled and the stroked outline fitted into a square of
  `side` device px — is kept for the icon's last four sizes; `paintIcon` snaps the square to whole
  device px and copies the outline's points into the frame.
* Tested by `tests/atrament/scene/tst_atrament_vector` (coverage of strokes, caps, joins, holes,
  dashes, path data, the subset, malformed input) and `tests/atrament/ui/tst_atrament_vectorpaint`
  (pixels at scale 1 and 2, masks, an icon's outline reused).

### Input methods

```cpp
class InputHandler {
    virtual std::u16string textForRange(Range r) = 0;
    virtual std::optional<Selection> selectedRange() = 0;
    virtual std::optional<Range> markedRange() = 0;          // the composition (preedit)
    virtual void replaceText(std::optional<Range> r, std::u16string_view text) = 0;
    virtual void replaceAndMark(std::optional<Range> r, std::u16string_view text,
                                std::optional<Range> selectedWithinMarked) = 0;
    virtual void unmark() = 0;
    virtual std::optional<Rect> boundsForRange(Range r) = 0; // candidate window position
    virtual std::optional<int> offsetForPoint(Point p) = 0;
};
```

A focused element that edits text installs one for the frame; the host maps it onto Qt's
`inputMethodQuery` / `QInputMethodEvent`, later onto `text-input-v3`, `InputConnection`, TSF and
a hidden `<textarea>` in the browser. A read-only `TextInput` installs none: no input method
composes into it, the platform's keyboard is not shown for it, and keys reach it as key events with
their text (Qt sends them so when `ImEnabled` is false) — what Vim's command modes need, as Qt
Quick's read-only TextEdit gives the QML editor.

**Through Qt** (`qt/qthost.h`): Qt's input methods — its Android input context over
`InputConnection`, IBus and Fcitx, the browser's hidden input, Windows' — expect a field as Qt's own
controls keep it, with the preedit *outside* the text, at the caret; Atrament's marked text is part
of the text (as in NSTextInputClient). `AtramentItem` converts both ways: the text it reports
(`ImSurroundingText`, the text before and after the caret, the selection) leaves the composition
out, the caret and anchor sit where it is, and a `QInputMethodEvent` is applied with Qt's meaning —
the old preedit goes, the commit replaces `replacementStart` / `replacementLength` around the caret
(typing replaces a selection), a `Selection` attribute sets caret and anchor, the new preedit is
marked at the caret with the `Cursor` attribute inside it — with the common cases one handler call
each, so that a composition stays one undo step (an input method that marks a word already there,
Android's `setComposingRegion`, adds none). The item also answers the queries with an argument
(`ImCursorPosition` at a point, for Android's selection handles; the text before or after the
caret of a length), emits `cursorPositionChanged()` whenever the field's text, selection or
composition changes (Android's input context listens to it and tells the keyboard:
`InputMethodManager.updateSelection`), sets the input item's rectangle to the field, shows the
virtual keyboard when a field takes the focus or is tapped and hides it when none has the focus,
asks the input method to commit before a press and makes it forget a composition that ended
without it (another field, a press, the focus gone; the field keeps the text). It has an
`inputMethodHints` property: Qt's Android input context drops every call of the keyboard's
`InputConnection` to a focus object without one (Qt Quick's text fields have it). A screen reader
moving its focus onto a field opens no keyboard; activating it does. Tested with the event
sequences of Qt's Android input context for Gboard (`tests/atrament/qt/tst_atrament_qt_input`).

A field keeps its caret in view (`Window::revealRect`: the scroll containers around an element —
scrolling `div()`s and `uniformList`s push themselves in prepaint — scroll the least that shows a
rectangle after the frame): when it takes the focus, when the caret or the text changes, and when
the window gets another size, which is how an on-screen keyboard reaches Atrament (the QML around
ends the view at the keyboard's top). A `uniformList` keeps the row with the focus in its frame
while that row is scrolled away (painted outside the view, so unseen): the field keeps its input
method, and comes back into view when a keyboard covers it or the caret moves. A finger's tap only
places the caret: selecting is the platform's long press and handles; a finger's or a pen's drag
scrolls (below), only a mouse's selects.

### Touch

A finger's (or a pen's) press, drag and release go through the window's touch gesture
(`ui/touch.h`, `Window::dispatchTouch`) before any element sees them. A mouse never scrolls by
dragging; the wheel does as before.

* **Which container.** Every scrolling `div()` and `uniformList` registers itself with its hitbox
  in prepaint. When a drag passes the slop (`Platform::touchSlop`: Qt's `startDragDistance`, 10 px;
  Android's 8 dp on the test platform), the innermost container under the press that can still
  move in the drag's direction takes it — vertical when the drag is at least as vertical as
  horizontal — for the whole drag: latched, as browsers and Android's lists do, so an inner list
  reaching its end leaves the page around it to the next drag, not to the rest of this one. A drag
  nothing takes stays the elements' (a slider's thumb, a sideways drag over a vertical list) and
  never becomes a scroll.
* **1:1.** The content follows the finger from where the drag passed the slop (no jump by it).
* **A press waits.** Inside a container that can scroll, the elements get a finger's press after
  100 ms (Android's tap timeout): a drag that starts sooner is a scroll they never hear of — a
  field it started on is not focused, no keyboard opens, its caret stays —, a release is a tap
  (the press and the release at once: a click), a finger that stays gives them the press (pressed
  looks). Outside scroll containers the press is immediate.
* **A scroll clicks nothing.** When a drag becomes a scroll, the press the elements had is
  cancelled: a `MouseUpEvent` with `cancelled`, dispatched over nothing, so nothing is clicked and
  pressed looks end. The hover goes too: a finger hovers nothing, no hover look follows the content
  under it or stays behind after a tap.
* **Fling.** The release velocity is a least-squares quadratic over the finger's last 100 ms of
  samples, its slope at the newest (Android's and Flutter's `VelocityTracker`), zero when the
  finger rested 40 ms. The fling follows Android's `OverScroller`: the distance and the duration
  from the velocity (friction 0.015, deceleration rate ln 0.78 / ln 0.9, gravity at 160 px per
  inch — a logical px is Android's dp), the position along its spline, the Bézier with time
  (0, 0.175, 0.35, 1) and position (0, 0.5, 1, 1); flings below 50 px/s do not start, faster than
  8000 px/s are capped (ViewConfiguration); each axis on its own. 2500 px/s glides 954 px in
  1.09 s, 5000 px/s 3178 px in 1.81 s — a hard flick crosses a long list, as on Android.
* **Frames.** A fling moves its container at the start of each frame to where the curve is at the
  platform's time, and asks for the next one (`PlatformWindow::requestAnimationFrame`). Qt Quick
  builds it when its render loop starts the next frame, paced by the display (asked from inside a
  frame, the item is polished after that pass: within it, Qt Quick would polish it again at once,
  a busy loop with nothing shown); the test platform draws it at the next 16 ms of its virtual
  clock (`TestWindow::advance`).
* **Stops.** A finger on the flinging container stops it and drags it on at once, a press no
  element sees (a tap that stops a list opens no row); a press of the mouse or a wheel stops it
  too. An edge stops it on its axis: no bounce, no glow — Android 12's stretch needs a transform of
  the content's layer that the scene does not have yet, and a bounce would be the iOS look on
  Android.
* **Long press.** A finger held still for the long-press time (`Platform::longPressInterval`:
  Android's `ViewConfiguration.getLongPressTimeout()`, 400 ms by default; elsewhere Qt's
  press-and-hold interval) on the focused field scrolls nothing more: Android's input context
  selects the word under it then (`QAndroidInputContext::longPress`, from its own
  `GestureDetector`), and the finger moving on must not carry the selection and its handles away.
  Held anywhere else, the finger still scrolls when it moves, as native lists do — unless an
  element under it takes long presses (`div().onLongPress(f)`, `Window::onLongPress`): the topmost
  such listener runs at the finger's place, the elements' press is cancelled (the release clicks
  nothing) and the finger scrolls nothing until it lifts (a block's touch selection mode). Inside
  the focused field only a listener whose hitbox lies within the field's bounds — something drawn
  in its text: an inline object's `onLongPress`, a reminder chip's menu — runs instead of the
  platform's selection. The
  listener may keep the finger as a drag (`Window::dragAfterLongPress()`): its moves and its
  release then reach the elements' mouse listeners — still no scroll, and the release clicks
  nothing (the press was cancelled) — a block's selection extended as the finger moves, blocks
  dragged to another place.
* **Drags an element claims.** A finger's or a pen's press on an element that claims its drag
  (`div().claimTouchDrag()`, `Window::claimTouchDrag(hitbox)`: a grip at a selection's end, a
  slider's thumb, a handle) is that element's from the press on: no wait, no slop, no container
  scrolls, no long press — the press, every move and the release reach the mouse listeners at
  once, as a mouse's do, also inside a list that scrolls the same way (the topmost claim under the
  finger; a cancelled touch ends it with a cancelled release, over nothing). Over a hosted Qt
  Quick item the item takes such a press from the child (below).
* **Edge scrolling** (`ui/edgescroll.h`): a drag held near a scrolling view's top or bottom edge
  (a selection dragged past what is shown, a row being moved) scrolls the view by itself —
  `edgeScrollSpeed(y, top, bottom)`, px per 16 ms frame, the QML editor's curve: a zone of a fifth
  of the view (16–56 px), from 2 px at its inner side to at most 40 — and `EdgeScroller` steps it on
  the app's timers (the virtual clock in tests) while the pointer stays in the zone; the view's
  owner moves its content and follows what came under the pointer.
* **Through Qt** (`qt/qthost.h`) the item takes `QTouchEvent`s itself (`setAcceptTouchEvents`):
  the first finger down is the pointer until it lifts, with the events' times; `TouchCancel`, or
  the grab taken away (a Drawer's edge, a Flickable around: `touchUngrabEvent`, and
  `mouseUngrabEvent` while a press is still down — Qt Quick ungrabs after every release too), ends
  the press as cancelled. Not the mouse Qt Quick makes of a touch: that one says nothing when the
  touch is cancelled or stolen (a press stuck down, a scroll that never ends), brings hover events
  where the finger was and double clicks of its own; and the touch events have the second finger
  for a pinch (below). A pen comes as the mouse Qt makes of it, of kind Pen, and scrolls as a finger.
* **Over hosted Qt Quick items** (qthost.h "Hosted children": a QML delegate over a row Atrament
  does not draw) the item filters its children's touch events, as a Flickable does its delegates':
  the window's gesture follows a finger pressed on a child without giving its elements the press
  (`MouseDownEvent::scrollOnly`: no press, no tap, no long press — only the slop, the container,
  the scroll), the child keeps the press; once the drag becomes a scroll the item takes the touch
  (the child's grab is cancelled, its handlers that watched passively too — a TapHandler would
  otherwise fire its long press mid-scroll), and the content follows the finger and flings. A
  child that keeps its grab (`keepTouchGrab` / `keepMouseGrab`: a slider, an inner Flickable
  dragging its own way) keeps the drag; a drag nothing scrolls stays the child's; a tap is the
  child's; a finger on a flinging list stops it and drags on, a press the child never gets. A
  press on an element of the window's that claims its drag (a selection's grip over a hosted row)
  is the item's at once: the child never has it. A press that no child takes reaches the item as
  any other. The wheel a child leaves reaches the item by Qt Quick's own delivery.
* **Two fingers** (2026-11-30, once the views were Atrament's by default: the graph had lost its
  pinch on the phone — its QML PinchHandler under the item gets no touch) make a pinch, as
  Android's `MotionRouter` and the browser's: a second finger down while the first is followed
  cancels the first's press (a cancelled release: no tap, no drag, no fling) and starts a
  `PinchEvent` (Started, scale 1, at the two fingers' centre); while both are down an event that
  moves either is a step (Moved, its scale their distance over the step before's, at their
  centre); the first of them up, a cancelled touch or a grab taken ends it (Ended), and the fingers
  still down are no one's until the last lifts. A third finger changes nothing. A touchpad's pinch
  comes as Qt's `ZoomNativeGesture` (a `QNativeGestureEvent`, its value the step's scale − 1):
  Started at its first step, Ended at `EndNativeGesture`, its pointer Mouse (the cursor's hover
  stays); the item takes it only when something used it, as the wheel — a PinchHandler under the
  item gets the rest.
* Left for later: two-finger scroll, an overscroll effect, smooth programmatic scrolling.

### Accessibility

While an assistive technology listens (`Window::setAccessibilityEnabled`, which the host sets),
paint also builds a **semantic tree** (`ui/accessibility.h`): nodes with a role, a name, a value,
a description, states (focusable, focused, selected, checked, disabled, expanded, editable,
multiline, offscreen…), actions and bounds in window pixels; a text input's text, selection and
laid-out text; a list's row count and each shown row's index; a scrolling node's offset. The nodes
live in the frame arena next to the elements and are known across frames by their element's id
path, as element state is — a screen reader follows a node from frame to frame, and a list's row
by its index. Nothing of it is built, and paint costs nothing more, while it is off.

A text node's and a text input's laid-out text keeps how it is painted (`textStyles`, by run), so
`textAttributesAt(node, fonts, offset)` says what a screen reader is told of the text at an offset:
the family, weight and style of the run's own face, its size, the colour, underline and
strike-through, and the range around the offset with the same look (neighbouring runs that look
alike are one) — the one place the platforms' text attributes come from (UIA's TextPattern today).

Elements describe themselves:

| Element | Node |
|---|---|
| `div()` | none by default; a **button** with an `id` and `onClick`, a **checkbox** with `checked(…)`, a **scroll view** when it scrolls, a **group** when it tracks focus or has a label; `role(Role::…)` gives any role (`Role::None`: no node) |
| `Text` / a string | names the node around it when that one is named by its content (button, checkbox, link, heading, tab, list item, menu item — as on the web), else a **text** node of its own |
| `TextInput` | a **text input**: the text as its value, the selection and caret, `label` as its name and the placeholder as its description (the placeholder names it when there is no label) |
| `uniformList`, `list` | a **list** with its row count; each shown row a **list item** with its index, described by the row's root element (its click, `selected(…)`, its text as the name); a row whose root is `ariaHidden()` is none (a hosted Qt Quick item over it has its own nodes); `list()`'s header and footer are no rows |
| `img(…).alt(u"…")` | an **image**; without `alt` decoration |

The builder methods of `div()`: `role(Role)`, `ariaLabel(u"…")` (the name, in place of the text
inside), `ariaDescription`, `ariaValue`, `ariaLevel(n)` (a heading's), `checked(bool)`,
`selected(bool)`, `expanded(bool)`, `disabled()` (also keeps its click listeners from running),
`rangeValue(value, min, max, step)`, `ariaHidden()` (it and what is inside are left out — icons
beside their label, decoration, text that changes every frame), `onAccessibilityAction(action, f)`
(a slider's Increment / Decrement, a custom SetValue).

**Live regions, a value's words, panes, a field's box** (built 2026-11-30, as M4's platforms
asked): `ariaLive(Live::Polite | Live::Assertive)` (`AccessibilityNode::live`) — when what the
region says (`spokenText()`: its name, its value's words, the text inside) changes between two
frames to something, the diff gives `LiveChanged` (not for a region that just appeared or was just
made live); `ariaValueText(u"40 %")` (`valueText`; a change is a `ValueChanged`) — the slider's is
the caller's `valueText`, else `sliderValueText()` (the number with its step's decimals);
`paneTitle(u"…")` (`paneTitle`; `PaneChanged` when one appears or changes). Each makes a group
of a div without another role. A text input's node takes as its bounds the box drawn around it —
the innermost element with a background or a border and no node of its own, when the field is the
first node in it (`Window::pushAccessibilityBox`): its padding and border; the placeholder stays
its description (its name without a label, HTML-AAM's rule). The dump shows `live=polite`,
`valueText="…"`, `paneTitle="…"`. The Qt bridge announces a region's new words
(`QAccessibleAnnouncementEvent` with its politeness), answers a value's words as
`QAccessible::Value` (the value interface stays numeric), and names a pane by its title when it has
no name — a pane's appearing or new title is a `NameChanged`, as Qt has no pane event. Android's and
Windows' bridges do not map `LiveChanged` / `PaneChanged` yet.

Actions of an assistive technology go through `Window::performAccessibilityAction(node, action)`
to the element's own listeners, as input does: Click (a `ClickEvent` with `fromAccessibility`),
Focus, SetValue / ReplaceText / SetSelection of a text input, ScrollIntoView (every scrolling node
around it moves the least that shows it), ScrollForward / ScrollBackward (a page less an eighth),
ScrollTo. After each frame the window compares the tree with the previous frame's and gives the
platform the differences (`PlatformWindow::accessibilityChanged`): nodes added and removed (the
topmost of each part), children changed, focus, name, description, value (with the old text),
selection, states, role, the focused node's bounds, scrolling.

**Tables**: a `Role::Table` node's `Row` children are its rows (other children — a filter's
fields — are none), their `Cell` and `ColumnHeader` children its cells, in order; the Qt bridge
gives a table Qt's `QAccessibleTableInterface` (rows and columns counted, the cell at a row and a
column, a column's description from its header, the selected cells, rows and columns; selecting
through it is the view's own keys') and its cells `QAccessibleTableCellInterface` (their row and
column, an extent of one, the column's header cell, selected, the table). Tested by
`tests/atrament/qt/tst_atrament_qt_accessibility` (`tableInterfaces`).

**The Qt bridge** (`qt/qtaccessibility.h`): AtramentItem's `QAccessibleInterface` (from a factory,
so it answers before Qt Quick's) has the root node's children as its own; every node an
assistive technology asks for gets an object-less interface registered with Qt's cache — role and
states mapped, the text and editable-text interfaces for text, actions (Press, Toggle, SetFocus,
Increase / Decrease and Scroll Up / Down for scrolling — TalkBack scrolls forward with Increase —,
ShowOnScreen inside scrolling content), the value interface for ranges and the viewport interface
for scrolling (a list counts rows). On Android a selectable tab is also checkable, and checked when
selected: Qt's Android bridge (6.12) gives Android's nodes no selected state at all (it never calls
`AccessibilityNodeInfo.setSelected`), which is why the emulator's tree showed the gallery's tabs
without one — Qt Quick's own TabButton is a checkable button for the same reason. The item is
marked accessible as QML's `Accessible` would (`QQuickItemPrivate`, Qt6::QuickPrivate), so its
window lists it; `Accessible.name` set in QML names it. Its hosted children (Qt Quick items over the
frame, qthost.h) follow the tree's nodes among its children — Qt Quick's own interfaces, whose
parent is the item — and are found first under a point. The tree is turned on when Qt says an assistive technology is active, or when one first
asks; an action draws its frame at once, so the next question sees its result. The tree's changes
leave as `QAccessibleEvent`s — Focus, NameChanged, TextUpdated, TextCaretMoved and
TextSelectionChanged, StateChanged one state at a time, ObjectCreated / ObjectShow and
ObjectHide / ObjectDestroyed, ObjectReorder, ScrollingPositionChanged — for the nodes an assistive
technology has seen (and the focus); a removed node's interface answers for its last place until
the event loop runs again.

## Writing a view

```cpp
#include "ui/atrament.h"
using namespace brulion::atrament;

class TaskRow {
public:
    TaskRow(Context<TaskRow> &cx, std::u16string title)
        : m_title(std::move(title))
        , m_note(cx.newEntity<TextInput>(TextInputOptions { u"Notatka…", true }))
    {
        // Another entity's events, while this view lives.
        m_subs.push_back(cx.subscribe<TextInput::Changed>(m_note,
                [](TaskRow &self, const TextInput::Changed &, Context<TaskRow> &cx) { cx.notify(); }));
    }

    AnyElement render(Window &window, Context<TaskRow> &cx)
    {
        return div()
                .flexRow().itemsCenter().gap(8).px(12).h(36).rounded(8)
                .hover([](Style &s) { s.background = Background::solid(rgb(0x2c2e33)); })
                .child(div().id(u"check").size(16).rounded(4).border(1.5f).borderColor(rgb(0x9a9ca4))
                               .checked(m_done).ariaLabel(u"Zrobione") // a checkbox for screen readers
                               .when(m_done, [](Div &&d) { return std::move(d).bg(rgb(0x8b93ff)); })
                               .onClick(cx.listener([](TaskRow &self, const ClickEvent &, Window &, Context<TaskRow> &cx) {
                                   self.m_done = !self.m_done;
                                   cx.notify();
                               })))
                .child(div().flex1().child(m_title).when(m_done, [](Div &&d) { return std::move(d).lineThrough(); }))
                .child(m_note);
    }

private:
    std::u16string m_title;
    bool m_done = false;
    Entity<TextInput> m_note;
    std::vector<Subscription> m_subs;
};
```

Rules of thumb:

* **State lives in entities** (views and models); elements are throwaway descriptions of one frame.
  A view's `render()` is called whenever its window draws: keep it cheap and free of side effects
  other than starting and stopping its own timers.
* **Listeners capture handles, never pointers into the tree** — `cx.listener(…)` does this for you.
  A pointer to the element itself (`this` inside an element's paint) is fine: the element and the
  listeners it registers live in the same frame arena.
* **Elements that keep state across frames need a stable identity**: `id(…)` on rows of lists whose
  order changes; without one an element is known by its index among its siblings.
* **Accessibility comes with the elements**: buttons, text, fields and lists describe themselves;
  name what has no text (`ariaLabel` on an icon button, `alt` on a picture), say what a custom
  control is (`role`, `checked`, `selected`, `expanded`), and leave decoration out (`ariaHidden`).
* **Strings**: `std::u16string` / `std::u16string_view`, offsets in UTF-16 code units — what
  `QString` and Brulion's core use, so text from the core passes without conversion.
* **Hosting in the Qt app**: `auto *item = new AtramentItem(parent); item->attach(app, view)` — the
  item is a `QQuickItem` like any other; one `App` serves every item of the process. In the app's
  QML, `AtramentView { view: "gallery" }` (src/app/ui/atramentview.h) shows a named view of the
  process's App; `brulion --atrament` opens it in a window of the design system
  (qml/dev/AtramentDemo.qml, developer QML: desktop builds and debuggable APKs — on a phone
  `adb shell am start -n io.github.januszbit.brulion.test/io.github.januszbit.brulion.android.BrulionActivity
  --es applicationArguments --atrament` for the APK of
  `BRULION_ANDROID_ID_SUFFIX=.test BRULION_ANDROID_BUILD_TYPE=Debug scripts/android-build.sh`: Qt passes start
  arguments only to a debuggable APK).

## Code

* `src/atrament/<area>/` — `base`, `scene`, `raster`, `text`, `layout`, `ui`, each a static
  library `brulion_atrament_<area>`; `src/atrament/qt` — the Qt Quick host, the QRhi renderer and
  the accessibility bridge (`brulion_atrament_qt`); `src/atrament/gallery` — a developer app showing
  every element (`atrament-gallery`; `--screenshot <file> [--renderer gpu]` renders a frame headless
  with either renderer and prints their times, `--accessibility` prints the frame's tree,
  `--grab <file>` saves what a Qt Quick window drew).
* Namespace `brulion::atrament`. No Qt, no exceptions thrown, no RTTI needed outside the host.
  Headers relative to `src/atrament` (`#include "text/textlayout.h"`).
* Tests: `tests/atrament/<area>/tst_atrament_<area>*.cpp` (QtTest is only the runner; golden
  images go through `QImage` in the tests, never in the framework).
* External dependency: HarfBuzz 14.5.1, vendored in `3rdparty/harfbuzz` (the release's files its
  amalgamation needs, 4.9 MB of sources; `scripts/harfbuzz-vendor.sh <tag>` updates it) and
  compiled as one static library with hidden symbols — the same sources on every platform, never
  the system's (the same shaping and outlines everywhere, nothing to find or download; Qt's own copy
  never meets it). CMake option `BRULION_ATRAMENT` (default: with the app — Linux, Windows,
  Android, the browser).

## Testing

* `TestPlatform` / `TestWindow`: a window without a screen — size, scale, a virtual clock, input
  simulated in process (`simulateClick`, `simulateKeys(u"ctrl-a backspace")`, `simulateText`,
  `simulateComposition`), a frame rendered by `raster` to an RGBA image.
* Touch on the virtual clock: `simulateTouchDown` / `Move` / `Up` / `Cancel` (events stamped with
  the clock's time; a pen with `PointerKind::Pen`), `simulateTouchDrag(from, to, duration, steps)`,
  `simulateTap`, and `advance(ms)`, which moves the clock in frames of 16 ms and draws what each
  asks for — a fling's frames too (`tests/atrament/ui/tst_atrament_touch.cpp`; the Qt host's
  `QTouchEvent`s in `tests/atrament/qt/tst_atrament_qt_touch.cpp`).
* Golden images compared with a tolerance of 2 per channel (fused multiply-add differs between
  processors), regenerated with `BRULION_ATRAMENT_UPDATE_GOLDENS=1`.
* Layout tests: the flex algorithm against hand-computed CSS results; text tests: Polish
  diacritics, combining marks, emoji, wrapping at a width, carets and hit tests round-tripping.
* The GPU renderer is compared with the CPU renderer on every QRhi backend that can be made
  headless (`tests/atrament/qt`: Vulkan from the loader under any platform plugin, OpenGL with a
  display; skipped with neither), and `AtramentItem` is drawn inside Qt Quick through a
  `QQuickRenderControl` on that QRhi.
* Accessibility: `window.setAccessibilityEnabled(true)`, then `accessibilityTree().dump()` (one
  node per line: `button "Zapisz" [focusable]`), `performAccessibilityAction`, and the events a
  frame gave in `TestWindow::takeAccessibilityEvents()`; the Qt bridge through `QAccessible` itself
  (`tests/atrament/qt`, an offscreen window, `QAccessible::installUpdateHandler` for the events).

## Roadmap

Each milestone ends with something running and measured; the gates decide whether to go on.

| Milestone | Content | Gate |
|---|---|---|
| **M0 Foundation** | base, scene, CPU raster, text (fonts, shaping, glyph raster, atlas, paragraph layout, hit tests), flex layout, ui (App, entities, window, div/text/canvas, events, hover, click, scroll, focus), test platform, Qt Quick host, gallery | The gallery runs in Brulion's Qt; every area has tests; a frame of the gallery in < 4 ms of CPU raster at 1280×800 (-O2). |
| **M1 Editing** | text input element with selection, clipboard, undo hooks, the `InputHandler` through Qt (desktop + Android IME), virtualized lists (uniform and measured), images, keymaps, accessibility bridge | Polish text typed with Gboard (composition, autocorrect, gesture typing) and with a Linux IME into an Atrament field, TalkBack reads it. First check (2026-11-26, on the Android 16 emulator with Gboard — the phone was not connected): typing, gesture typing, a suggestion replacing the word (`replaceText`), Backspace, Enter in the multiline field, autocapitalisation, a long press selecting a word with Android's handles and Cut / Copy / Select all, the clipboard both ways (a Polish word cut and pasted from Gboard's clipboard), the caret kept above the keyboard, TalkBack's tree (tabs, buttons, a toggle, both fields with label and placeholder) and its focus following the field; three bugs found and fixed on the way (below). Gboard committed every letter there (no composition, so no autocorrect on space) — Qt Quick's own text fields alike: composition and Polish autocorrect still need the phone. Since then: scrolling with a finger and the fling ("Touch" above; tested on the test platform and through Qt's touch events), the tabs' selected state for TalkBack (a checked tab on Android), the focused row of a `uniformList` kept while scrolled away. Left, on the phone: composition and Polish autocorrect with Gboard, the fling's feel against native lists, TalkBack's speech. |
| **M2 First Brulion view** | the journal / page block editor in Atrament inside the QML shell, behind a setting (design: "The block editor in Atrament" below); the QRhi GPU renderer (in place: every primitive kind, within 2 levels of the CPU renderer) | Memory per block < 2 KB (today 100–200 KB), scrolling a 1 000-block page at 120 fps on the desktop, the editor's existing behaviour tests pass against it. Measured 2026-11-27 (`tests/bench/bench_atrament_page`, docs/PERFORMANCE.md "Atrament's block editor against M2's gate"): the view keeps nothing per block shown (the model's rendered-text caches 5.2 kB), a scroll step of a 1 000-block page 1.2 ms of scene and 2.8 ms with the CPU renderer at 1280 × 800 (median; p95 3.5 ms), a keystroke 1.3 ms. After step 5 (every kind of block Atrament's), a 1 000-row page of every kind has no foreign row and scrolls at 1.9 ms a step with the CPU renderer (median; p95 4.9 ms, the machine under load). Again on 2026-11-28 on a quiet machine after the M2 closure: a scroll step of the text page 0.84 ms with the CPU renderer (p95 0.95 ms, the scene alone 0.38 ms), a keystroke 0.41 ms, the every-kind page 0.81 ms (p95 0.93 ms) with no foreign row; the view still keeps nothing per block over passes (+0–2 B). The behaviour tests' counterparts: `tst_editor_qml_atrament` (130 checks a run, desktop and phone, "Tests" below) and the C++ suites of each step; left: Bases and `view:` database views still hosted as QML rows (the media's **Not yet** items). |
| **M3 Views** | calendar, tasks, search, settings, Code mode (editor, terminal), the chat; the shell (design and order: "The views in Atrament (M3)" below). First (2026-11-26, behind a setting): Code mode's terminal drawn by Atrament — `TerminalScreen` paints the grid, cursor, selection and matches from the shared glyph atlas while `TerminalView` keeps its Qt input (docs/CODE-TERMINAL.md "Drawn by Atrament"): a view's drawing can move before its input. **State (2026-12-03)**: `viewsAtrament` is on by default since 2026-11-30 (151dd3c2e, v0.36.0: every view under it passed its self-tests on the desktop and the phone), and draws the Tasks list, Search's field and results, the Calendar's agenda, month, week and day panel, Settings' groups (all but AI agents, Appearance's theme pages and the recorder of a shortcut), Code mode's file viewer and diff, All pages, Tags, the Graph, pictures, the PDF's pages, the sound and video screen, the canvas's board, the drawing's paper, extension pages (`brulion.ui`), and of the shell the bottom bar, the status bar, the toasts and the sidebar tree's step (a). Behind flags: the chat's messages (`--atrament-chat`: with their pictures and the mouse's selection; the footer hosted as QML; the composer, drawings, the work log and touch selection not yet), the command palette (`--atrament-views` only: its content drawn, the shell's slice 4), the block editor (`editorAtrament`, off) and the terminal (`terminalAtrament`, off). Left for the gate: the chat's footer and composer, Code mode's editor, the editor by default, Bases and `view:` rows drawn, the shell's top bar and tabs, the sidebar tree's menu and drag, the palette by default and the root as an Atrament view | No QML in the default journey. |
| **M4 Own platforms** | Wayland (xdg-shell, layer-shell, text-input-v3, fractional scale), X11, Win32, Android (GameActivity + our own `InputConnection` in Kotlin), web (canvas + WebGPU / WebGL2, hidden textarea for the IME); the WebGPU renderer (built 2026-11-30 over `webgpu.h`: "The standalone GPU renderer" above). Step 1 built (2026-11-28, "M4, step 1" below): Atrament's own Wayland platform — xdg-shell, wl_shm with the CPU renderer, the pointer and the keyboard through xkbcommon —, the gallery as `atrament-gallery-wayland` with no Qt library linked, run on a headless weston in the tests | The app runs with no QtGui/QtQuick loaded on Linux and Android. |
| **M5 Qt Quick out** | QtGui, Qt Quick, QML, Controls, Svg, Pdf leave the build (PDF through PDFium/poppler into a picture) | APK < 20 MB, start-up memory < 60 MB, first browser visit < 6 MB. |

The targets in M5 are estimates of what the change can reach, not measurements.

## The block editor in Atrament (M2)

The design of M2: the page and journal block editor drawn by Atrament, inside today's QML shell,
behind a setting, replacing `BlockEditor.qml` one kind of row at a time. This section is the plan
its code follows (and changes first); built so far (2026-11-27): `list()` (below) and every step —
reading, editing, selection, structure (the journal stream as one list), and every kind of block
but audio, video, Obsidian bases and database views, which stay hosted QML delegates (each step's
entry under "Steps", with what is **not yet** done).

### What stays

Everything below the view is already C++ and stays as it is — the editor's behaviour lives there,
and its tests (`tests/app/editor/tst_editor_*.cpp` over `FakeEditorHost`) keep testing it whatever
draws the page:

* **The model.** `BlockDocument` (src/core/markdown/blockdocument.h): the blocks of a page in
  order, every structural edit (`split`, `mergeWithPrevious`, `indent`, `moveUp`, `toggleTask`…)
  an `EditResult` of `BlockChange`s with the row and caret to focus; undo by `Delta`s.
* **The controller.** `PageController` (src/app/editor/pagecontroller*.cpp): loading and saving
  through `EditorHost`, the undo stack, the edited row and caret, folding, zoom, block selection,
  find, properties, Vim. The Atrament view calls its C++ methods directly (not the QVariant API QML
  uses) and follows `BlockListModel`'s row signals, as `PageRows` does.
* **Rendered text without rich text.** `InlineRenderer::renderBlockRuns` gives a block's display
  text as a `RenderedText` (src/core/markdown/renderedtext.h): plain text, flattened style runs
  (bold, italic, code, colours, a pill or box background, a role: link, chip, tag…), inline
  objects (an icon, a rule) and the display ↔ source map — the format the Z10 prototypes
  (`RenderedTextItem`, `PageItem`, `JournalDayItem`) already draw, and exactly what Atrament's text
  needs: `QString` is UTF-16 (D3), so the text passes as a `std::u16string_view` over the
  `QString`'s data, and each run becomes a `TextSpan`. Links stay `href` schemes (`page:`, `tag:`,
  `block:`, `task:toggle`, `date:…`) handled by the code that handles them today.
* **Rows and heights.** `PageRows`, `RowHeightTree`, `ScrollAnchor` (pure QtCore): which rows are
  shown, their summed heights, the scroll position as a row and an offset.
* Suggestions (`SuggestionModel`'s logic), input rules, `blocktext.h` (token edits, slash
  commands), spell checking, the Vim session — all logic the view calls.

### What is new

In **Atrament** (`src/atrament/ui`, Qt-free, generic — nothing Brulion-specific):

* **`list()`, a measured list**: rows of different heights, virtualized like `uniformList`. The
  list asks a `RowExtents` interface (row count, a row's height or its estimate, the row at an
  offset, the offset of a row) and tells it the heights it measured; it scrolls by an anchor (a
  row and an offset into it), so rows measured above the view never move what is on screen. The
  editor's `RowExtents` is a thin adapter over `PageRows` / `RowHeightTree` on the app side (D2:
  the list itself knows no Qt). Touch scrolling, the fling and the focused row kept in the frame
  come from M1 as they are for `uniformList`. **Built** (`src/atrament/ui/measuredlist.h`,
  `tests/atrament/ui/tst_atrament_list.cpp`): `list(id, extents, render)`; `RowHeights`, the
  ready `RowExtents` (a Fenwick tree in 1/64 px, like `RowHeightTree`); a row measured as 0 is
  hidden (a fold) and never shown, a row the list lays out is at least 1 px; a `ListHandle`
  (`trackScroll`) shares the anchor: `scrollToRow(row, Start | Center | End | Nearest)`,
  `scrollToRowPart(row, part, position, above, below)` — a part of a row (a block inside a journal day's
  section) given by a resolver once the row is laid out in that frame, with air around it —,
  `rowsInserted` / `rowsRemoved` in front of the anchor (the top is sticky), `scrolledSinceFrame()`
  (the scroll its next frame takes), `anchorOnPart(row, part, into)` (the view kept on a part of a
  row for one frame: a long journal day's block, "The journal stream as one list"); a user's scroll
  re-anchors on the first measured row in view (rows above measured later move nothing on
  screen); a list scrolled to its end stays there (the rows filling the view from the bottom
  measured first); a new width makes every height an estimate (`markAllEstimated`). A header and a
  footer (`list(…).header(render).footer(render)`: a page's title above its blocks, the room under
  them) scroll with the rows, laid out at the list's width in every frame — no rows of the extents,
  no list items; a list at its very top stays there while its header grows.
* **Inline boxes in text**: a `TextSpan` with a background shape (a pill, a box, rounded, padded)
  drawn under its glyphs across line breaks, and an inline object of a given size (an icon, a
  checkbox) the line layout reserves room for — what `RenderedBackground` and `RenderedObject`
  ask for. **Built** ("Text" above; `tests/atrament/text/tst_atrament_text_boxes`,
  `tests/atrament/ui/tst_atrament_inline`, the gallery's typography page): `TextBackground {
  color, radius, pill, paddingX, inset, extent, group }` is the type of `TextStyle::background`
  (the field that held a flat colour, so spans and `TextPaintStyle`s written before keep
  compiling; a plain `TextBackground{c}` is now a square box around the glyphs, CSS's look, where
  it was the line's height); `TextLayout::glyphRects(range)`, `runs()`, `inlineBoxes()`,
  `nextCaretStop` / `previousCaretStop`; `InlineBox` on a `FontRun` (part of the layout cache's
  key); `InlineObject { InlineObjectSize { width, ascent, descent, em }, painter }` on a
  `TextSpan`, `Text::inlineObject(range, size, painter)`, the painter told an
  `InlineObjectPaint { bounds, baseline, range, color, fontSize }`; `Window::paintTextBackgrounds`
  / `paintTextGlyphs`. Decisions: shapes reserve no room (the QML editor's rows keep their
  heights), each line's piece is a whole shape, the extent comes from the runs' own fonts, shapes
  go under the glyphs and under a selection; an object is a span, so a block's objects come with
  its styles from one function and the view building the text needs no second list (and the
  styled `TextInput` can take them the same way), and its painter is a `std::function` (spans may
  be kept across frames); objects do not overlap (the first given wins) and a span's end inside
  one does not cut it. In the app, `renderedSpans()` gives Pill and Box runs the QML editor's
  shapes — pills, and boxes of `PagePalette::boxRadius` (Theme.radiusXs, 4 px), around the glyphs,
  no padding or inset (RichTextPills' geometry), `tintElement` as the group, the run's CSS colour
  or the palette's (`chipBackground`, `tagBackground`, `codeBackground`, `highlightBackground`) —
  and a page's app icon (`RenderedObject::Icon`) an inline object of `kPageIconSize` (the room of
  the three no-break spaces it covers, its middle where the QML editor centres its icon).
  The icon is BIcon's SVG drawn as vector paths ("Vector paths and icons";
  `src/app/editor/atrament/pageicons.h`: read once per name from `:/icons`, never outside it) in
  the link's colour; a rounded square outlined in that colour stands for a name with no icon.
* **Hit regions in text**: the range of a span reported under the pointer (a link's `href`, a
  chip), its hover look, and a link node per span in the accessibility tree (`Role::Link`). **Built**:
  `Text::link(range, onClick)` (`src/atrament/ui/text.h`, `tests/atrament/ui/tst_atrament_links`)
  — a hitbox per line of the range, the pointing hand, an underline while hovered (the range's
  pieces get paint styles of their own), the click (or a tap) runs `onClick` and stops there,
  a link node named by the range's text that a screen reader activates. A link may have a menu
  of its own (`link(range, onClick, onMenu)`: a chip's, a tag's): a right-click on it or a finger
  held on it runs `onMenu` at that point instead of the row's right-click or long press around it
  (the page's chips open DateChipMenu, its tags and links the link menu).
* **A styled `TextInput`**: the input's text with spans from a callback (the edited block's
  Markdown highlighted: markers dimmed, bold bold, code in its face), so editing keeps the look of
  `InlineEditor.qml`'s `MarkdownHighlighter`. **Built** (the rules: `src/app/editor/atrament/editstyles.h`,
  `EditStyler` over markdownstyles.h's `styleMarkdownLine` / `flattenStyles` with BlockEditor's
  `highlighterPalette` — the same colours, weights, faces and boxes InlineEditor shows):
  `TextInput::setStyler(f)` — `f(text)`
  gives the spans, asked once per text (a revision counter; `restyle()` asks again), applied over
  the inherited style as a `Text`'s spans are, inline objects included ("Text" above: one unit for
  the caret, their own clicks and long presses); `setColors(caret, selection)`, `setPlaceholder`,
  `clearUndo()` (an owner with an undo stack of its own), `layout()`, the event `SelectionChanged`
  next to `Changed`, the caret's shape (`setCaret`) and `setReadOnly` (Vim's command modes).
* **Keys before the field**: `div().captureKeyDown(f)` — a key down on its way to the focused
  element, in the capture phase (GPUI's `capture_key_down`): an editor around a text field sees
  Enter, Backspace, Tab, ↑/↓ first and stops the ones it takes. **Built** (`ui/div.h`).
* **A text's layout after the frame**: `Text::trackLayout(handle)` — a `TextLayoutHandle` the
  element fills in prepaint with its laid-out paragraph and bounds, so code outside the frame
  resolves a click to an offset (`offsetAt`) or finds the x of a caret on a line. **Built**
  (`ui/text.h`).

In the **app** (`src/app/editor/atrament/`, may use QtCore; only in builds with Atrament):

* **`PageView`**, an Atrament entity over a `PageController`: renders the page as a `list()` of
  rows; a row is a `div()` with its guides, bullet or number, fold arrow, task box, tag tint and
  selection band drawn as quads and paths (no element survives the frame, no object per block),
  and its text — a `Text` from the block's `RenderedText`, or, for the edited row, the styled
  `TextInput` over the block's source.
* **The highlighter as a pure function**: `MarkdownHighlighter` is a `QSyntaxHighlighter` over a
  `QTextDocument`; its rules move into a function from a block's source to style ranges, used by
  both the QML highlighter and the Atrament input (one set of rules, tested once). **Built**
  (`src/app/editor/markdownstyles.h`, QtCore only; `tests/app/editor/tst_editor_markdownstyles.cpp`):
  `styleMarkdownLine(line, previousState, StyleOptions, LineStyles *)` — the mode (inline,
  source, code; Luau) — gives a line's `StyleOp`s (`{from, length, style, merge, modifier, tint}`:
  a `MarkdownStyle` — "heading", "marker", … "luau.comment" — set or merged in the highlighter's
  order, a DemiBold or on-the-heading variant, a coloured `<mark>`'s tint), the state its next line
  starts in (source mode's fences — a Luau fence's lexer state inside —, the frontmatter, `%%`
  comments, `$$` formulas), its `SpellRange` and its reminder `LineChip`s; `flattenStyles(ops,
  length)` turns them into non-overlapping `StyleRun`s of `StyleAttributes` — a `ColorRole` (the
  palette key with its fallbacks: `colorRolePalette()`), a `BackgroundRole` or tint, the weight,
  italic, strike, underline, monospace — for the Atrament input. `MarkdownHighlighter` applies the
  operations with `setFormat` and builds its formats from the same table (`styleAttributes()`); the
  test compares, character by character over a corpus in every mode, the flattened runs with its
  `QTextLayout` formats.
* **Keymaps**: the editor's keys (Enter splits, Backspace at the start merges, Tab / Shift+Tab
  indent, Alt+↑/↓ move, Ctrl+Enter toggles the task…), each one `PageController` call; the edited
  row's caret and the row to focus come from the `EditResult`. **Built** as a capture listener on
  the edited row (`PageView::editorKey`), not as keymap actions: Atrament's key bindings run after
  the focused element's own key listeners, and the field takes Enter, Backspace, Delete, ↑/↓
  itself — the editor's meaning depends on the caret (Backspace merges only at the start, ↑ leaves
  the block only from its first line), which a binding cannot see. Rebindable keys come with the
  app's keymap settings.
* **Layout cache**: a block's laid-out text is kept by (uid, revision, width) while its row is
  shown and one frame after (Atrament's generational caches); a row off screen costs its
  `BlockEntry` and its height in the tree — the < 2 KB per block of the gate.

### Hosting and the setting

`AtramentView { view: "page" }` takes the place of the `ListView` inside `BlockEditor.qml` when
the device setting **Settings → Editor → "Draw the editor with Atrament"**
(`AppSettings.editorAtrament`, off by default, shown only in builds with Atrament) is on — the
same pattern as `terminalAtrament` (docs/CODE-TERMINAL.md "Drawn by Atrament"). The QML around
it stays: the toolbar, the find bar, the suggestion popup (placed from the input's
`boundsForRange`), menus, dialogs, source mode. `BlockEditor.qml` hands the view its
`PageController`; the view hands back what QML needs (the edited row, a link clicked, a context
menu asked for at a point).

### Rows Atrament does not draw yet

Until every kind of block is Atrament's, a row it cannot draw is a **foreign row**: the list
reserves the height the QML delegate reports and `AtramentItem` positions that delegate (today's
`BlockDelegate`, made by `BlockParts`) over the row after each frame's layout, clipped to the
view — what `PageItem` does with its "rich" rows. Foreign rows scroll with the list (their
positions change in the same frame), take their own input, and leave the accessibility tree to
Qt Quick's own nodes. Each step below turns kinds of foreign rows into Atrament rows.

**Built** (2026-11-27; `src/app/editor/atrament/foreignrows.h`, `foreignhost.h`, `qt/qthost.h`
"Hosted children"):

* **PageView** paints a foreign row as an empty box of the row's height (the delegate's once
  measured, the estimate before), aria-hidden (no list item: the delegate's nodes are Qt Quick's),
  with a `canvas` that records where the frame put it — row, block uid, bounds in window px, the
  list's content mask: `PageView::foreignFrames()`. The page's **header** (the title, the first
  property's draft, the zoom's breadcrumb: BlockEditor's `header`) and **footer** (the room under the
  last block; a tap there appends an empty block and edits it) are the list's header and footer,
  boxes of their QML items' heights recorded the same way. `setForeignHeight(row, px)` makes the
  delegate's height the row's measured one — the list's own layout of a foreign row never counts
  as a measurement (`PageExtents::foreign`) —, `setHeaderHeight` / `setFooterHeight` the edges';
  `foreignRowsNear(above, below)` and `rowBounds(row)` place rows not in the frame.
* **ForeignRowHost** (owned by `AtramentView` for "page"; `delegate`, `header`, `footer` properties,
  given by `EditorAtramentPage.qml`) runs after every frame the item builds
  (`AtramentItem::placeHostedChildren`, in the same polish, before Qt Quick syncs): each painted
  foreign row gets its delegate — made as `PageItem` makes its hosted rows (`hostedrow.h`, shared
  with it: the row's roles as required properties, `index`, a model object), kept by the block's
  uid — over its box; rows half a screen above and below the view get theirs too, measured before
  they scroll in; delegates more than one and a half screens away go unless edited or holding the
  keyboard. The heights go back to the page, and when one changed the item builds the next frame
  at once, in the same polish (`AtramentItem` builds up to four in a row): nothing lags behind,
  and rows above the anchor measured late move nothing on screen. A height that changes later (a
  picture loaded) is told when it changes. Delegates follow the model's moves and roles.
* **Input**: the delegates take their own taps, clicks and keyboard focus; a finger's drag that
  starts on one scrolls the page ("Touch" above: the hosted children's drags), the wheel over one
  scrolls it; a press on the page's own rows takes the keyboard back from a delegate (while one has
  it the Atrament window is inactive: no caret).
* Tested: `tst_atrament_editor` (the frames as the list scrolls, heights fed back, a height above
  the anchor moving nothing, the header and footer, rows near the view, no list items) and
  `tst_atrament_editor_hosting` (a real offscreen Qt Quick window: a code block and a table hosted
  at their rows, following a scroll and released far away, a finger's drag on a MouseArea's and on
  a TapHandler's delegate scrolling, taps staying theirs, the wheel, the accessible children).
* A hosted editor's caret (a code block's InlineEditor) stays in view: `BlockEditor.ensureVisible`
  asks the page drawn by Atrament (`AtramentView.revealArea` → `PageView::reveal` →
  `ListHandle::scrollBy`, taken by the list in its next frame as the wheel's offset is).
* A selected hosted row is on the page's band like the rows Atrament draws: the band (and the
  touch selection mode's grips) is painted in the row's box, under its delegate, which draws none of
  its own here (BlockDelegate's band and grips are off `usesAtrament`); a grip there takes the
  finger from the delegate (`claimTouchDrag`, "Touch" above). The find bar's matches in a hosted
  row are its delegate's own, as in the QML editor (a code block or a table tints none there
  either; a block the find bar edits shows its match selected in its InlineEditor).

### The journal stream as one list

M2 step 4's second stage: the journal stream (JournalsView's lazy `ListView` of `ContentJournalDay`
items, each a FocusScope with its own `PageController` and autoHeight `BlockEditor` whose rows an
`AtramentView` drew) becomes **one Atrament list with no QML item per day**, behind the same
setting; with it off the QML stream stays as it is.

**Decision: a row per day, each day's page a nested view.** The stream's `list()` has one row per
day of the days' model — the day's *section*: the line between days, the day's heading (its date,
"Today" / "Yesterday", "Open as page"), then the prompt of a day without a note or the day's
page. A day's page is a `PageView` entity in **embedded mode**, drawn into the section as a nested
view (`ViewElement`: an entity converts to an element): a column of its header, every block it
shows and its footer — no list and no scrolling of its own. Considered and left: the days' blocks
flattened into the stream's rows (a row per block, the days' `PageRows` behind one composite
`RowExtents`). It would virtualize inside a long day, but every part of PageView that scrolls,
reveals, drags, selects or hosts foreign rows works on one page's rows and its own list; a nested
page keeps all of it, the stream's anchor — a day and an offset into it — is what
`viewState()` already saves. A long day is laid out only where it shows (built: "A long day laid out
where it shows" below), unlike the QML stream (ContentJournalDay builds all of a day's blocks:
BlockEditor.autoHeight).

**Embedded mode** (`PageView::setEmbedding(PageEmbedding *)`):
* `render()` returns the page's column — the header, each shown row, the footer, the layers — at
  the width the section gives it. Each row is wrapped in a box that remembers its layout node and
  tells the page's `PageRows` its height in prepaint: after every frame the rows' heights are exact
  and `rowBounds`, `rowAtY`, the drags' rows and the foreign rows' places work as in the page's own
  list (they go from the header's frame and the rows' offsets).
* What scrolls the page's list scrolls the embedding instead (`PageEmbedding`, the stream): a row
  revealed — the edited one after Enter, ↑/↓ or a zoom, `revealRow`, a table's cell, Vim's zt / zz /
  zb —, `reveal()` of a hosted caret, the drag's edge scrolling, the scroll since the last frame a
  drag follows. A reveal is a part of the day's row: `ListHandle::scrollToRowPart(row, part,
  position, margin)` (generic, `ui/measuredlist.h`), the part — a top and a height inside the row —
  given by the page after the list laid the row out in that frame (`PageView::embeddedPart(row)`,
  from the rows' layout nodes), so a block Enter just made is shown by its real height at once.
* The block selection's key layer (keys no focused element took) is the active day's only
  (`setKeysActive`); ↑ on the first line of a day's first block and ↓ on the last line of its last
  block are the embedding's (`onPastEdge`): the stream edits the day above / below that has blocks,
  the caret at the same x (the QML stream stops there). Enter and Backspace at a day's edges stay
  inside the day (a new block at its end; Backspace at its first block's start merges nothing).

**`JournalView`** (`src/app/editor/atrament/journalview.{h,cpp}`), an entity over the days' model
(any `QAbstractItemModel` with JournalListModel's roles `date`, `path`, `exists`, `isToday`, found
by name):
* **Days near the view** — the rows the last frame showed and a screen above and below them — are
  made in `render()`, before the list lays them out: the day's `PageController` from the host's
  factory (`makeController`: its host, path, read-only state…), a PageView in embedded mode set up by
  the host (`setUpPage`: looks, callbacks; the same as a page's). Days farther away are released
  after the frame (their controllers save on destruction), unless being edited, zoomed into, or —
  without a selection over several days, whose parts the stream selection keeps by path and row —
  with blocks selected or the active day: one PageView and controller per day near the view. A
  day released keeps its measured height; heights are kept by date across the model's resets and
  moves (a new day at midnight is inserted above: the anchor follows its day).
* **The active day** (the one written in: the side panel's, the find bar's, Back's zoom, the
  commands'): the day that started editing, selected blocks or zoomed (its controller's signals), or
  that the host made active (`activateDay`); the day active before stops editing, unless a selection
  over several days spans them (`spanActive`), and loses its selection once the new day selects or
  edits on its own (a Shift+click there extends it first). `onActiveDayChanged` (−1 when the day
  written in went far away with only a part of a span).
* **The heading** (ContentJournalDay's): the long date (the host's `formatDate`) in the editor's
  face, semibold, larger for today; "Today" / "Yesterday" as a badge; "Open as page" at the right —
  compact (phones): the weekday and the badge's word as a small line above the date, the button an
  icon; the date and the button open the day as a page (`onOpenAsPage`). A day without blocks
  shows the prompt ("What's on today? Click to start writing." …) whose click begins the day
  (`beginDay`: its last block edited, or the journal template's first empty block of a new page —
  the file is made by the first edit; `onBeginRequested` lets the host refuse in reading mode). For
  screen readers: the section a group named by the date, the date a heading, the button and the
  prompt buttons.
* **The stream's header and footer** (the missed reminders, "%n day(s) with notes", "Go to day…";
  the empty journal's hint) are QML items placed over the list's header and footer, as a page's.
* **Scrolling**: `scrollToDay(day, position)`, `scrollToDate(date)` (the day or the nearest earlier
  one), `viewState()` / `restoreViewState()` (the day at the top and the offset into it), the
  room the touch toolbar covers at the bottom (`setBottomInset`: reveals keep above it).
* **Across days**: the find bar's matches tinted in every day (`setFind`), the days attached to the
  stream's `StreamSelection` and `StreamFind` while they are made (Shift+↑/↓ past a day's edge and
  the selection keys' `ExtendPastTop` / `ExtendPastBottom` extend the span into the next day;
  Shift+click and taps go through the host as on a page).

**Hosting**: `AtramentView { view: "journal" }` (qml/editor/EditorAtramentJournal.qml) takes the
QML stream's place in JournalsView when the editor is drawn by Atrament. There is **one BlockEditor
for the whole stream**, without rows of its own (`BlockEditor.atramentHost`: the stream's
AtramentView is its page), whose `controller` is the active day's: every signal of a day (a click
asking to edit, a link, a menu, a selection key…) makes that day the active one first
(`AtramentView.activeController`, `activeDayChanged`), so the editor's functions — menus,
suggestions, the touch toolbar docked on the stream's frame, Vim, the find bar's current match —
act on that day with the handlers a page has (EditorAtramentPage's). The AtramentView's page API
(`editRow`, `editText`, `revealRow`, `selectInEdited`, `rowTop`…) is the active day's. A day's
foreign rows (its properties, what Atrament does not draw yet) are BlockDelegates over its rows
as on a page (a `ForeignRowHost` per day made), their editor the stream's: a press on one makes its
day the active one.

**Built** (2026-11-27): `ListHandle::scrollToRowPart` (`tests/atrament/ui/tst_atrament_list`),
PageView's embedded mode (`pageembed.cpp`: `setEmbedding`, `takeReveal`, `embeddedPart`,
`setKeysActive`, `setFooterTapHeight` — the strip under a day's blocks appends one —,
`pointerReleased`, `pressedRow`), `JournalView` as above, with what the design left open decided
so: a day's sections are known by date (the list's row ids, the heights kept across resets); days
are made within a screen of the last frame's view and released beyond two (a little hysteresis);
the stream's own defaults for the selection's keys past a day's edge (`StreamSelection.extendBy`)
and Shift+↑/↓ from an edited block when the host takes neither; the selection's span moving into
another day (`focusMoved`) makes it the active day and reveals the row, `revealRequested` scrolls
to the day; a mouse's press on a block dragged into another day extends the span
(`StreamSelection.extendFrom`); the docked toolbar is the list's bottom padding (its rows, reveals
and the focused field's caret end above it); a word an input method composes in the day being left
is committed first. AtramentView's "journal" (`daysModel`, `editorHost`, the days' options,
`streamSelection`, `streamFind`, `journalLook`, `streamHeader` / `streamFooter`, `bottomInset`;
`activeController`, `dayController`, `scrollToDay` / `scrollToDate` / `scrollBy`, `activateDay`,
`beginDay`, `viewState` / `restoreViewState`, `dayTop` / `dayRowTop` / `dayPoint`, `followRename`,
`refreshModes`, `markFoldsRestored`; signals `activeControllerChanged`, `openAsPageRequested`,
`beginRequested`, `dayMade` / `dayLoaded` / `dayReleased`, `dayFoldStateChanged`,
`dayExternallyChanged`); its looks and callbacks are per page (`forEachPage`), the touch selection
mode and Vim the active day's. In the app: qml/editor/EditorAtramentJournal.qml,
`BlockEditor.atramentHost`, JournalsView's `atramentStream` / `streamEditor` / `streamView` (docs/UI.md
"The journal stream drawn by Atrament"). Tested by `tests/atrament/editor/tst_atrament_journal`
(18 cases) and `tst_content_journals_atrament_qml` (ContentJournalsAtramentSelfTest.qml: the app
with `--atrament-editor`). **A day zoomed into a block** has the zoom's breadcrumb above its
blocks as ContentJournalDay's editor has it in its header: AtramentView's `dayHeader` (a Component,
EditorAtramentJournal's: ZoomBreadcrumb over the day's controller) is made for a day when its
controller zooms and released when the zoom ends (`updateDayHeader`), the day's `ForeignRowHost`
placing it over the page's header as a page's header is (a host tells each edge's height while it has
an item for it and 0 once the item goes: a day's footer, the stream's room under its blocks, is never
the host's); the zoom reveals the day's top to the zoomed block (`JournalView::revealZoom`: the day
got shorter, what was in view may be past its end). Tested by `tst_atrament_editor_hosting`
(`headerComesAndGoes`), `tst_atrament_journal` (`zoomShowsTheDaysTop`) and the app's self-test (the
breadcrumb above the day's blocks, its parent crumb clicked zooming out to it, Back). **Drags across
days** (`journaldrag.cpp`): a day's drag goes on in the stream when it leaves the day — a mouse's
drag selection and a finger's (a long press, a grip) select on into the day under the pointer
(`PageEmbedding::selectTo` → `JournalView::selectAcross` → `StreamSelection.extendFrom`, the day
and block where the days are now: the pointer held into the view, the scroll since the last frame
added; over the day it began in the page selects itself, which ends a span); held near the stream's
top or bottom edge it scrolls the stream (`PageEmbedding::viewport`: the stream's view, not the
page's, whose header may be far away) and the days that scroll in take the selection's end; its
moves and its release are followed by the stream (a capture listener painted after the days:
`JournalView::followDrag` → `PageView::followDrag`; an embedded page registers none) so a drag
whose day scrolled away — no longer laid out, no layer of its own — still ends where it is let go.
Tested by `tst_atrament_journal` (`mouseDragAcrossDaysScrollsTheStream`,
`fingerSelectionAcrossDaysScrolls`: they failed before — the day's own drag took the moves into the
next day and selected inside its own day). **A long day laid out where it shows**: an embedded
page lays out only its rows within a screen of what the stream shows of it — where the last frame
put it (its header's place, the scroll since), where the stream says its next frame goes
(`PageView::setEmbeddedView`, told to every day made before the list lays them out:
`JournalView::tellDaysTheirView`), the edited row and a row being revealed (`takeReveal`: its part is
what the stream scrolls to) — and the rest of its column is room of the rows' heights (measured, or
the estimate); the rows are chosen once per frame, before the page's frames of the last one go
(`embeddedRows`). Rows above the view laid out as they come near get their real heights, and the
stream's anchor — a day and an offset into it — would let what is on screen move by the difference:
after each frame the stream keeps the view on the block at its top
(`JournalView::keepAnchorOnBlock` → `ListHandle::anchorOnPart(row, part, into)`, generic in
`ui/measuredlist.h`: the next frame lays that row out, asks the resolver where the part starts now
and puts the view `into` px below it, the scroll since added; one frame's, dropped by a jump, the
list at its top or end, rows inserted or removed). Measured (docs/PERFORMANCE.md "Atrament's journal
stream: a long day laid out where it shows"): a wheel step through a 1 000-block day 1.6 ms median
(17–22 ms laid out whole), 81 of its rows laid out a frame. Tested by `tst_atrament_list`
(`anchorOnAPartOfARow`) and `tst_atrament_journal` (`longDayLaidOutWhereItShows`,
`longDayRowsMeasuredLateMoveNothing` — a row in view moves by the scroll alone, 48 px off without
the anchor —, `longDayRevealsADeepBlock`). **The span self-test against this stream**:
`tst_content_journals_span_atrament_qml` (desktop) and `…_touch` (a phone) run
ContentJournalsSpanSelfTest's steps (qml/content/ContentJournalsSpanAtramentSelfTest.qml, loaded by
JournalsView for `--editor-script journals-span-selftest --atrament-editor`) with real mouse, touch and
key events at the places the stream says its days' blocks are — Shift+click and a tap in the
selection mode into the next day, the floating and the docked tools with the stream's count, Ctrl+C
and the tools' Copy with the days' links, Delete, Tab, Cut and the block menu's Move up changing
nothing, Shift+↓/↑ across a day's edge, Esc and Back, a mouse drag into the next day and on, held at
the stream's bottom edge, into the days coming in, the span's days scrolled far away and back, a tap
with none of them on screen editing and ending it. It found, and these changed: a day made the one
written in by a click took the selection of the day before away before the editor could extend it
(Shift+click and the selection mode's tap selected the clicked block alone) — its selection now
goes when the new day selects or edits on its own (`dayActivity` → `clearOtherSelections`); two keys
before a frame went to the day whose key layer the last frame drew, not to the day the span's end had
just moved into (an embedded page's key layer listens always and takes a key only while its day is
the active one); a long press on a row Atrament draws set the editor's "the release is no tap" flag,
which nothing reset there (Atrament cancels the press itself), so the next tap — into the next day —
did nothing (`BlockEditor.longPressBlock`, EditorAtramentPage's long press, without the flag); a day's
part of a selection over several days kept the day made, and the day written in too, so its tools
showed with no day of the span on screen and a tap far away extended the span instead of editing (a
span's days, the day written in among them, go when far away; the stream is told no day is written
in, and the editor's selection mode, one for the stream, ends with a day that has no block selected
and no span to extend). **Not yet**: a hosted row's delegate showing the active day's editing state
while its own day is not active.

### Steps

Each step ships behind the setting and is measured (memory per block, frame time while
scrolling, `tst_atrament_editor`) before the next:

1. **Reading.** Text rows whose `RenderedText` is `drawable` (paragraphs, list items, headings,
   quotes, callouts, tasks shown) drawn by Atrament; everything else foreign. Links, chips and
   task boxes clickable; touch scrolling and fling; the accessibility tree of the rows.
   **Built** (2026-11-26): `src/app/editor/atrament/` (library `brulion_editor_atrament`, only
   where Atrament is): `PageView` over `BlockListModel` (`PageExtents`: the list's `RowExtents` over
   `PageRows`, folds hidden; the model's inserts, removals and moves told to the `ListHandle`), text,
   heading and quote rows with drawable text — bullets, numbers, the task box (a checkbox for screen
   readers), done tasks struck through, a document's and an outline's indents (`PageItem::textX`'s
   geometry) —, `renderedSpans()` (a `RenderedText`'s runs as `TextSpan`s: bold, italic, strike,
   code, links, chips, tags, highlights; `cssColor()` reads the renderer's colours). Hosted by
   `AtramentView { view: "page" }` (qml/editor/EditorAtramentPage.qml) instead of the
   `ListView`'s rows when Settings → Editor → "Draw the editor with Atrament"
   (`AppSettings.editorAtrament`, shown where `DeviceInfo.atrament`) is on; tested by
   `tests/atrament/editor/tst_atrament_editor`. Foreign rows are the editor's QML delegates placed
   over the list, the page's title and properties its header ("Rows Atrament does not draw yet");
   callouts and a tap that edits a block came with step 2. Links, chips and tags open
   (`AtramentView.linkActivated` → `BlockEditor.activateLink`) and a task's box toggles it
   (`taskToggled` → `PageController.toggleTask`), through the hit regions below.
2. **Editing text rows.** The styled input in the edited row: typing, the keymaps, Enter / Backspace
   / Tab through `PageController`, input methods as in M1 (composition is one undo step), the caret
   kept above the keyboard, suggestions, input rules, slash commands.
   **Built** (2026-11-27, `src/app/editor/atrament/pageediting.cpp`): with a `PageController`
   (`PageView::setController`; `AtramentView.pageController`), the controller's editing row —
   when Atrament draws it and it is a paragraph, a list item, a task, a heading or a quote — is a
   `TextInput` over the block's `editText` in the text's place, styled by `setEditStyler`.
   Typing goes to `PageController::setEditText` (one undo stack: the controller's; its input
   rules and normalisation come back through `editTextReset` and are shown); a word an input
   method composes stays the field's until it is committed (the controller never sees half a word:
   a composed word is one step), and every command key commits it first. The keys
   (`PageView::editorKey`, BlockEditor.handleEditorKeyCode's): Enter splits (Shift+Enter, or Enter
   in a quote with its "> ", a line break), Backspace at the start merges with the block above —
   a task loses its marker first, a document's list item leaves the list —, Delete at the end
   joins the next block, Tab / Shift+Tab indent (a document: list items only), Alt+↑/↓ move the
   block, ↑ on the first line and ↓ on the last go to the block above / below with the caret at
   the same x (through that row's drawn text), Ctrl+Enter the next task status, Ctrl+. folds,
   Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z the page's undo (`BlockEditor.undoStep`), Ctrl+C / Ctrl+X the
   controller's exact copy, Ctrl+V its paste (Markdown into blocks, HTML as Markdown, a picture
   as an attachment), Alt+Enter follows the link at the caret, Esc stops editing and selects the
   block (`BlockEditor.stopEditing(true)`: the selection's band is drawn, its keys are the QML
   list's for now). A click or a tap on a drawn row edits it at the character under the pointer —
   the row's text layout (`trackLayout`) gives the display offset, the rendered text's display ↔
   source map the source one, `renderOffset` and `editOffset` the `editText`'s; Shift / Ctrl+click
   and the touch selection mode go to `BlockEditor.blockTappedWith`. An input method's line break
   in a one-line block splits it and a paste with line breaks becomes blocks
   (`PageController::pasteText`), as in InlineEditor. Suggestions: the field's state
   (`AtramentView.editText`, `editCursor`, `editCaretRect`, `editStateChanged`) drives
   `BlockEditor.updateCompletionAt`, the popup is placed at Atrament's caret (`SuggestionPopup.
   caretItem` / `caretBox`), its keys come back while it is open (`suggestionsOpen`,
   `suggestionKeyPressed`) and accepting one commits the composition first
   (`AtramentView.commitComposition`); slash commands follow. An empty paragraph shows "Type / for
   commands". Also built with it: callouts drawn and edited by Atrament (BlockPartCallout's tinted
   frame and bar; Enter a line break with its "> "), the outline's fold arrows (under the mouse,
   while folded, always on touch; a click folds), the bullet's click zooming into its block, a
   right-click opening the block menu, a finger held on a block's text its touch selection mode
   (`BlockEditor.longPressText`, through Atrament's new long press), Shift+↑/↓ past a block's
   text selecting blocks
   (`BlockEditor.extendBlocksFrom`), Ctrl+A on a block's whole text selecting every block.
   The find bar's matches are tinted in the drawn rows and in the edited one
   (`PageView::setFind`, `AtramentView.findQuery` …) and its current match is selected in the
   edited block (`selectInEdited`); while the bar keeps the keyboard, a block it edits does not
   take it (`AtramentView.editingStarted`: the QML around decides). The edited field is a text
   input named "Block text" for screen readers, as InlineEditor.
   Tested by `tests/atrament/editor/tst_atrament_editing`. Also built (2026-11-27), what
   InlineEditor, MarkdownHighlighter and spellmarks.h do for the QML editor:
   * **Spell marks** (`pagespell.cpp`; `PageView::setSpellCheck`, `AtramentView.spellCheck` /
     `spellColor`: the `SpellCheck` singleton, Theme.danger): the misspelled words of the edited
     text's prose — each line's `SpellRange` from the highlighter's rules (`EditStyler::Extras`),
     `spell::findWords` over it, `SpellCheck::verdict` — underlined with a wavy line (Qt Quick drew
     the QML editor's straight), the word ending at the caret left alone while it is typed
     (MarkdownHighlighter's rule: styled again when the caret leaves it, `TextInput::restyle`),
     never in code; with `SpellCheck.wholePage` the drawn rows' words too —
     `SpellCheck::wrongWords` over the block's body, each put on the display text through the
     rendered text's source map only where every piece over it maps character by character
     (spellmarks.h's verbatim rule: a Markdown link's text or a chip is shown as a whole, left
     alone even when its text is the word). New verdicts (`revisionChanged`), the checker switched
     on or off and `wholePage` style the field and draw the rows again. A right-click on a marked
     word — on touch UIs a tap on one in the edited text, after the caret went there — asks for
     the spelling's menu (`onSpellingMenu`, `AtramentView.spellingMenuRequested(row, edited,
     {from, to, word, text}, x, y)` → `BlockEditor.openAtramentSpellingMenu`: the text menu's
     spelling items; a correction through `PageController.replaceRange` in the edited text,
     `replaceInBody` in a drawn block); a right-click elsewhere is the block menu as before.
   * **Reminder chips while editing** (`pagechips.cpp`): every ⏰ / ⏰! token of the edited text
     (`LineChip`s of the same rules, labelled in the controller's locale relative to its day, both
     followed) is an inline object of the field's spans — the room of its words ("⏰ jutro 18:00")
     in ems of the field's font, the pill of the palette's `reminderBackground` /
     `alarmBackground` 2 px beyond it, the words in `reminderChip` / `alarmChip` on the line's
     baseline — while the text keeps the token byte for byte; one unit for the caret (a caret put
     inside by the controller or Vim goes to its end, a selection's moving end over it: chipSnap);
     a click is its dialog, a right-click or a finger held on it its menu, neither moving the caret
     (`onReminderChip`, `AtramentView.reminderChipActivated` →
     `BlockEditor.editReminderInText` / `openReminderMenuAt`). **A table cell's field** too
     (2026-11-28; each field's `FieldChips`, the block's and the edited cell's): its tokens are the
     same chips (a formula's text none), one unit for its caret; a click or a right-click leaves the
     cell and asks what the cell's rendered chip asks — `onCellLink` / `onCellLinkMenu` with the
     token's `date:from-to` in the cell's text, which the page's cell holds too (written per
     keystroke) → `BlockEditor.openCellTokenDialog` (the reminder's dialog) / `openCellTokenMenu`,
     the change written by `PageController.applyTableCellToken`. Tested by `tst_atrament_chips`
     (chipInAnEditedCell) and `AtramentTableSelfTest`'s last steps (`tst_editor_qml_atrament_table`:
     a real click on the drawn chip opens the reminder's dialog on the token's 18:00, a right-click
     its menu, the page unchanged).
   * **Vim** (`pagevim.cpp`; `PageView::setVim`, `AtramentView.vimSession`: `BlockEditor.vimSession`;
     the decision under "Open questions"): the edited block's keys go to the `VimSession` first by
     `BlockEditor.handleEditorKey`'s rules (an idle Esc goes on to the editor, a mouse's selection
     in normal mode becomes the visual one, in the command modes every key but the editor's
     shortcuts — `vimPasses` — is Vim's or dropped; after a key Vim took `vimKeyHandled` →
     `BlockEditor.afterVimKey`); the field follows the mode — a steady block caret in normal and
     visual mode, an underline in replace mode, read-only there (no typing, no input method), the
     bar in insert mode —, Vim's visual selection in the block is the field's
     (`textSelectionRequested`), over several blocks their band; zt / zz / zb scroll the list
     (`scrollRequested`), H M L are told the rows in view (`viewRequested` → `setView`); Vim's Ctrl
     keys win over the window's shortcuts in its command modes (`AtramentView`'s ShortcutOverride,
     `BlockEditor.vimOwnsShortcut`); VimStatus shows the session as before. Keys reach the session
     as Qt's key events would (`Qt::Key`, modifiers, the typed text; Ctrl+letter its control
     character).
   * **The touch toolbar's highlight menu**: with the page drawn by Atrament the toolbar's Highlight
     opens the same colours (`BlockEditor.openHighlightMenuAbove` without an InlineEditor); a colour
     goes to `EditorAtramentPage.applyHighlight` — the composition committed, the field's selection
     (`AtramentView.editSelectionStart` / `editSelectionEnd`) through `PageController.setHighlight`,
     the highlighted text selected again (`selectInEdited`).
   Tested by `tst_atrament_spell`, `tst_atrament_chips` and `tst_atrament_vim` (tst_editor_vim's
   key rows typed into the Atrament window), TextInput's carets, read-only state and objects by
   `tests/atrament/ui/tst_atrament_textinput`.
   * **The edited text's menu** (`pagetextmenu.cpp`; InlineEditor's right-click): a right-click
     inside the edited field (beside it — the bullet, the margin — the block menu as before) commits
     the input method's word, moves the caret to the pointer unless it is inside the selection, and
     asks for the text menu (`onTextMenu(row, misspelling, at)` → `AtramentView.textMenuRequested`
     → `BlockEditor.openAtramentTextMenu`): BlockEditor's own menu, its items acting on the field
     (`textMenuAtrament`) — Cut, Copy, Paste and Select all through `AtramentView.textCommand`
     (`PageView::textCommand`: what the keys do, the controller's exact copy and paste, a paste's
     pictures from the internet offered as after Ctrl+V), "Highlight…" and "Block…" under the
     caret once it closed (`EditorAtramentPage.openMenuAtCaret`; the colours through
     `applyHighlight`), the AI's items and "Encrypt selection…" on the field's selection
     (`BlockEditor.pointedAt()` "atrament"), a misspelled word's corrections at its top
     (`replaceRange`); the keyboard back in the field when it closes. On touch UIs the platform's
     long press selects a word through the input method and its handles and floating toolbar ask
     the item what is selected (`ImCurrentSelection`, `ImReadOnly`); the toolbar's Cut / Copy /
     Paste / Select all reach the field as Ctrl+X / C / V / A without text
     (`QAndroidInputContext::sendShortcut`) — the editor's keys, the controller's copy and paste. A
     tap on a misspelled word still opens only its corrections. Tested by `tst_atrament_editing`
     (`textMenuOnARightClick`, `textCommandsActOnTheSelection`), `tst_atrament_spell` and the
     self-test (`atramenttest`: the menu's items with real clicks, the highlight, a correction; on
     a phone the input method's selection and the toolbar's shortcuts).
3. **Selection.** Block selection (Shift+click, Shift+arrows, a mouse's drag across rows), its band,
   copy / cut / paste through `PageController`'s selection; on a phone the long press and the
   handles. **Built** (2026-11-27; `src/app/editor/atrament/pageselection.cpp`, `pagedrag.cpp`):
   the band (`selectionEdge`) in BlockPartSelectionBand's geometry — a block alone framed from its
   own level, a range one straight band from the column's edge, a little past the text column on
   the right; also under hosted rows —, Shift+click and Ctrl+click
   (`BlockEditor.blockTappedWith`), Shift+↑/↓ out of the edited block, Ctrl+A twice, Esc, a
   mouse's press dragged from one block into another (`PageView::dragOver`: the row under the
   pointer from the list's anchor; its release edits nothing; `dragSelectRequested` →
   `leaveEditingForSelection` + `selectRange`), a finger's long press (the touch selection mode).
   **The selection's keys are the page's**: the page keeps the keyboard while blocks are selected
   (BlockEditor's `keysHolder` is the AtramentView, not the list), and a listener on the window's
   root dispatch node takes every key no focused element took (`PageView::selectionKey`,
   BlockEditor.handleSelectionKeyCode's): Shift+↑/↓ extend or shrink the selection, ↑/↓ move it
   (with none: ↓ the first block, ↑ the last), Alt+↑/↓ move the blocks, Tab / Shift+Tab indent
   them, Ctrl+Enter their tasks' next status (a parent selected alone: itself), Ctrl+. folds, Enter
   edits (a table: its delegate takes the keys), Delete / Backspace, Ctrl+C / Ctrl+Insert, Ctrl+X /
   Shift+Delete, Ctrl+V / Shift+Insert, Ctrl+A, Ctrl+Z / Ctrl+Y, Esc, Android's Back. Each asks
   the host first (`onSelectionCommand` → `AtramentView.selectionCommand(command, row)` →
   `BlockEditor.atramentSelectionCommand`, `acceptSelectionCommand()`): copies, cuts, deletions and
   pastes with their toasts, Esc and Back leaving the selection mode, the task status menu
   (Ctrl+Shift+Enter), source mode (Ctrl+E), the block reference (Ctrl+Shift+C), the journal
   stream's selection over several days (refused, or extended across the day's edge), a selection
   with gaps that does not move; the rest the page does through `PageController`, scrolling the
   selected row into view (`PageView::revealRow`, also `AtramentView.revealRow` for
   BlockEditor.ensureRowVisible). The selection's Ctrl keys win over application-wide shortcuts
   (`Keys.onShortcutOverride` on the AtramentView). **Touch**: in the touch selection mode
   (`AtramentView.selectionGrips`, BlockEditor.selectionGrips) the band's first and last rows carry
   BlockSelectionGrip's grips (a round 18 px grip in a 44 px hit area, inside the window's edge,
   named for screen readers) that claim the finger's drag (`claimTouchDrag`: no scroll, also over a
   hosted row's delegate) — the other end stays, the finger moves this one; a long press goes on as
   a drag that extends the selection from its anchor (`Window::dragAfterLongPress`; "One by one",
   `selectionPicking`, picks only). **Edge scrolling**: a mouse's drag selection, a grip's or a long
   press's drag held near the view's top or bottom edge (above the touch toolbar:
   `dragBottomInset`) scrolls the page (`EdgeScroller` → `ListHandle::scrollBy`), the selection
   following the rows that come under the pointer (where they are since the last frame:
   `lastY`); a drag's moves and release are the page's (a capture listener: no hover, no click).
   `AtramentView.selectionRect` is where the band is (its rows shown) for the selection's tools.
   Tested by `tests/atrament/editor/tst_atrament_selection` (the selection self-test's checks;
   `tests/atrament/ui/tst_atrament_drag` for the gestures). A mouse's drag from one journal day into
   another extends the stream's selection, and the edge scrolling scrolls the journal stream ("The
   journal stream as one list": drags across days). Not yet: Vim's keys over a selection.
4. **Structure.** Folding, zoom into a block, drag to move, dates and reminders chips, the journal
   — a stream of days as sections of one list (what `JournalDayItem` draws today).
   **Built so far** (2026-11-27): folding (the arrows, step 2's entry), the bullet's zoom, and the
   journal's days drawn by Atrament as a first stage — each day's editor (`ContentJournalDay`'s
   autoHeight `BlockEditor`) shows its blocks in an `AtramentView` as tall as they are
   (`PageView::contentHeight` / `onContentHeight` after each frame's measuring →
   `AtramentView.contentHeight` → `BlockEditor.atramentContentHeight` → the day's
   `fitEditorHeight()`); the journal's list scrolls (a wheel Atrament does not take goes on to it)
   and keeps the caret in view (`BlockEditor.ensureVisible` through its `scroller`). The stream as
   one Atrament list (no item per day) is the second stage, built (2026-11-27): "The journal
   stream as one list" above. **Drag to move** (`pagedrag.cpp`; the QML
   editor has none): an outline's bullet (a list item's marker, also a document's) pressed with the
   mouse and dragged past 4 px moves its block — the selection when it is in it, else the block
   alone, selected — and a finger's long press on a selected block while the grips show moves the
   selection; a drop line (2 px of Theme.focusRing with a dot at its start, from the bullet's column
   of the drop's level to the column's right edge) shows where they would go — **between any two
   rows, as deep as the pointer's x says**, as outliners do: the gap above or below the half of the
   row under the pointer, and of the levels it allows (from the next block's, a sibling of it, to a
   child of the block above) the one nearest the moved blocks' text column (it follows the pointer
   from where the drag began: `PageView::dropAt`), the nearest one that takes them when that one does
   not; none inside the blocks or over their own place. The release drops them there in one undo
   step (`PageController::moveSelectionTo(BlockPlace)`; `canMoveSelectionTo` for the line), the
   blocks staying selected, a folded new parent opened. The move is planned as the range's own steps
   (`src/app/editor/blockmove.h`, pure over `BlockDocument`, `tests/app/editor/tst_editor_blockmove`:
   `planBlockMove(doc, first, last, place)` — Alt+↑/↓ to the place's siblings, Tab into a deeper
   parent after sliding past the child on the way, Shift+Tab out of one at the end of the siblings,
   so it takes no sibling along — tried on a copy first, then `applyMoveStep` on the page): the
   blocks keep their uids (the selection, folds), every byte no step touches stays, numbered lists
   are renumbered as the steps do; refused inside the blocks or under one of them, under a block that
   is no list item, deeper than the block above allows, where the next block's parent would change,
   above the page's properties, outside a zoom, and for a paragraph, a heading or a table below the
   top level. The edge scrolling as in step 3; the release clicks nothing (a bullet's click without a
   drag still zooms). **Across the journal's days**: blocks dragged out of their day show the drop
   line in the day under the pointer (`PageEmbedding::dragBlocksTo` → `JournalView::dragBlocksTo`:
   the same `dropAt` on that day's page, its places those `PageController::canInsertBlocksAt` takes —
   a paragraph, a heading, a table only at the top level —, drawn there: `PageView::setIncomingDrop`),
   the stream scrolling at its edges and the days coming in taking it; let go there
   (`endBlockDrag`), their Markdown (`selectionMarkdown()`) goes into that day's file first
   (`insertBlocksAt`: their nesting below the place, their block ids kept — a move) and then out of
   theirs (`deleteSelection`), selected where they went. **Undo**: two steps, one per file (each day
   has its own undo stack, PageController's); the stream pairs them — Ctrl+Z in either day while both
   are still those days' last steps (`undoToken()`) takes the move back in both, Ctrl+Y right after
   does it again in both (`JournalView::undoMoveAcross` around the day's `onUndo`); after another edit
   in either day each undoes its own half. Not yet: a drop into a day without blocks (its prompt),
   the toolbar's and the menu's Undo pairing them (they undo the day they act on).
5. **Blocks with views.** Code (the input with the code highlighter), tables, math (Brulion Math's
   glyphs through Atrament's text), charts and Mermaid (their core layouts painted as Atrament paths),
   pictures (`img`), queries, transclusions, properties. When nothing is foreign, M2's gate is
   measured; the QML delegates go in M3.
   **Built so far** (2026-11-27): code blocks (`PageView::setDrawsCode`, `AtramentView.drawsCode`
   / `codeLook`): CodeBlockView's sunken panel with its language label, the code in the code face
   coloured by the highlighter's Code mode (`EditStyler`, Luau for ```luau / ```lua), a click
   editing it at the character (the code is shown as it is edited), Enter a line break and Tab a
   tab in the field, ↑/↓ across blocks. With line numbers on (the device's setting or the note's
   `line-numbers`: `CodeLook::lineNumbers`, `codeLook.lineNumbers` in EditorAtramentPage) the panel
   has CodeBlockView's gutter (`pagecode.cpp`): Theme.space3 in, a column as wide as the longest
   number, Theme.space3 to the code; each line of the code numbered on its first visual line (a
   wrapped line once), right-aligned, in the code face and size and the label's faint colour, on
   that line's baseline — painted in the frame from the code's own layout of that frame (the drawn
   `Text`'s or the edited `TextInput`'s, laid out in prepaint), so a new wrapping or a typed line
   moves the numbers at once; no node for screen readers. Code blocks are Atrament's with or without
   them (`drawsCode` no longer depends on the setting; tested by `tst_atrament_codelines`).
   Calculations
   (`PageView::setDrawsCalc`, `AtramentView.drawsCalc` / `calcLook`, `calcrows.cpp`): CalcBlockView's
   panel under its small "Calculation", the lines in the note's face, each line's result
   (`calcResults`) right-aligned at its line's top past a thin separator — an assignment's muted,
   an error smaller in red, a total semibold under a rule —, a result node per line for screen
   readers ("Result: 178"); a click edits the lines at the character, Enter is a line break, the
   highlighter's Code rules colour comments in the note's face. Where a line starts comes from the
   text's layout of the last frame: a frame that wraps the lines anew draws once more. Thematic
   breaks (`---`, `rulerows.cpp`): BlockPartRule's 1-px line in `AtramentView.ruleColor` across the
   text column, a line's height tall (a separator for screen readers), its Markdown in the field
   while edited.
   Charts and Mermaid diagrams (`PageView::setDrawsDiagrams`, `AtramentView.drawsDiagrams` — on —
   and `diagramLook`; `src/app/editor/atrament/diagramrows.cpp`, `diagrampaint.h`): the core scene
   (`diagram::render`, `chart::layoutChart` at the column's width) painted by `paintDiagram` with
   Atrament's paths and text — MermaidView's painter: the same items and colours
   (`diagram::themedPalette`, light and dark), round caps and joins, dotted 2/3 and dashed 6/4,
   labels in the app's font measured by Atrament's own fonts (`atramentMetrics`) — on
   ChartBlockView's / MermaidBlockView's sunken panel; `DiagramElement` is as tall as the scene at
   its width (scaled down, never up; a diagram to 70 % at most, then the row scrolls sideways);
   the text alternative is the panel's image node (a chart: its type, every value as the
   description; a diagram: its title or kind); a source that cannot be drawn shows itself with the
   translated reason under it (danger colour, a type Brulion does not draw muted); a click edits the
   fenced source in the field (the code highlighter's colours; on the shown source at the
   character) with the diagram drawn under it as it is typed, Enter a line break, Tab a tab, Esc
   and ↑/↓ leave it. Math formulas (`setDrawsMath`, `AtramentView.drawsMath` — on —;
   `mathrows.cpp`): `renderMath`'s rich text read into runs (`renderedTextFromHtml`, the block's
   `renderedText`) and drawn as Atrament text, centred on the panel in the editor's font (Brulion
   Math's symbols by fallback): scripts at 0.7 of the size raised 0.4 em or lowered 0.2 em
   (`baselineShift`), the radicand overlined, \texttt in the code face; a formula with what the
   text does not draw yet (small capitals, `PageView::mathDrawable`) stays the QML view's, decided
   per formula — and when the editing starts: an edited formula stays whose editor it was until it
   is left. A click edits the LaTeX source (Enter a line break, the field left-aligned where
   MathBlockView centres it). Page icons drawn from BIcon's SVGs ("Vector paths and icons").
   Tested by `tests/atrament/editor/tst_atrament_diagrams`.
   Tables (`PageView::setDrawsTables`, `AtramentView.drawsTables` — on by default — / `tableLook`;
   `src/app/editor/atrament/tablerows.cpp`, `tablelayout.h`): TableBlockView's grid — the header on
   its sunken band, the frame (the focus ring at half while a cell is edited), the lines between the
   rows (a stronger one under the header) and the columns, formula cells tinted and right-aligned in
   a column without an alignment — with each cell's rendering (the model's `tableData`: its `html`
   read into RenderedText, drawn with `renderedSpans()`, so links, chips and tags open:
   `AtramentView.tableLinkClicked`, handled as TableBlockView handles them), the columns'
   alignments (`:--`, `:-:`, `--:`), TableBlockView's natural column widths (the header's lines and
   each cell's visible text measured by Atrament's text layout, 56…280 px) shared out in proportion
   to them on a wider page (flex-grow), a table wider than the page scrolled sideways inside its row
   (the wheel with Shift, a touchpad, a finger), a cell longer than its column on one line ending
   with "…" (a header: its `<br>` lines; "Text", line clamp), as TableBlockView elides it, each cell
   aligned by Atrament's own text alignment ("Text": its links, its layout handle's offsets and the
   caret a click puts are where its glyphs are). A click or a tap on a cell edits it at the
   character under the pointer (`BlockListModel::tableCellText`: the cell rendered with its source map; a formula as written,
   the caret at its end): a TextInput styled by EditStyler's Inline rules, each change written by
   `PageController::setTableCell(…, typing)` (one undo step per cell, nothing waits for the cell to
   be left), the controller editing no block meanwhile. The keys, TableBlockView's cell field's:
   Enter the cell below, Tab / Shift+Tab the next / previous cell (Enter in the last row and Tab in
   the last cell add a row), ↑/↓ the cell above / below at the caret's x and — where the QML table
   stops — past the header or the last row the block above / below (↑/↓ from those edit the
   header's or the last row's cell under the caret), ←/→ at the text's edge the cell beside,
   Ctrl+Enter a row below, Alt+↑/↓ and Alt+←/→ move the row / the column with the cell, Alt+Enter
   the link at the caret, Ctrl+V of several cells pastes them from this one (then selected), Esc
   cancels the cell's typing (`cancelTableCell`) and selects the table, Ctrl+Z / Ctrl+Y the page's undo with the cell
   edited on (the touch toolbar's undo in a cell). "+ Row" / "+ Column" under the grid while a cell
   is edited or the table is selected (always on touch UIs); a right-click on a cell opens the block
   menu with its Row and Column (`tableCellMenuRequested` → `BlockEditor.openCellBlockMenuAt`) —
   also on the edited cell, whose editing ends first (the table stays the current block) —, and a
   right-click or a finger held on a cell's link or chip its own menu (`link(range, onClick,
   onMenu)` → `AtramentView.tableLinkMenuRequested` → `BlockEditor.openCellTokenMenu`, else the
   link's menu; in the touch selection mode a finger held there is the row's long press). For
   screen readers a table of rows of cells — Atrament's new generic roles `Table`, `Row`, `Cell`,
   `ColumnHeader` (`ui/accessibility.h`, mapped to Qt's in `qt/qtaccessibility.cpp`) —, each cell
   named by its text and described by its column's header, the edited one a text input "Cell …", the
   table with Qt's table interfaces ("Accessibility" above). With `drawsTables` off every table is the QML view's. Tested by `tests/atrament/editor/
   tst_atrament_tables` (TableSelfTest's checks of the keys, of the cell selection and of the filter
   row among them) and `tst_editor_qml_atrament_table[_touch]` (qml/dev/AtramentTableSelfTest.qml,
   `--editor-script atramenttabletest --atrament-editor`: TableSelfTest's steps with real input
   against the page drawn by Atrament — the cell's block menus and their new cells edited after
   them, the keys in a cell, sorting, the filter row, CSV, the cell selection with Shift+arrows and
   Shift+click, copying, cutting, emptying, pasting, typing over a cell, Enter on the selected
   table; on a phone the toolbar's More, Next cell, Undo, Redo and Hide keyboard with the edited
   cell above it; TableSelfTest's chart part is the chart's, drawn by Atrament too, and left out).
   * **The cell selection** (`tableselection.cpp`; TableBlockView's): Shift+arrows from the edited
     cell (a horizontal one at its text's edge) and Shift+click on a cell of its table select a
     rectangle from it; Shift+click moves its end. While it is there no cell is edited and its keys
     are the page's (the window's root key listener, before the block selection's:
     `PageView::cellRangeKey`): the arrows move it, with Shift its end (the header and the last row
     stop), Home / End the row's first / last cell, with Ctrl the table's, Tab / Shift+Tab the
     next / previous cell (a new row after the last cell), Enter / F2 edit the cursor cell, a typed
     character edits it with that character in place of its text (written at once), Delete /
     Backspace empty the cells, Ctrl+C / Ctrl+X copy and cut them as TSV, Ctrl+V pastes the
     clipboard over them (TSV, CSV, a Markdown table, lines; one value fills the selection; rows
     added past the last) with the pasted cells selected after — as a paste of several cells from
     the edited cell does —, Ctrl+A every cell, Ctrl+Z / Ctrl+Y the page's undo with the selection
     kept, Esc ends it with the table selected; each change one undo step (`PageController.
     copyTableCells` / `clearTableCells` / `pasteClipboardCells`), its toasts through
     `PageView::onNotice` (`AtramentView.noticeRequested` → `BlockEditor.notice`, in TableBlockView's
     translations). It ends when a cell or a block is edited or blocks are selected. Drawn in the
     cells: Theme.accent's tint, the cursor cell outlined in the focus ring and scrolled into view,
     also sideways (`canvas(…).onPrepaint(f)`, new in Atrament: a painter that also runs in prepaint,
     where the scroll containers around are known); selected cells are selected for screen
     readers. Its Ctrl keys win over the application's shortcuts (`AtramentView.cellsSelected`).
   * **The filter row** (`tablefilters.cpp`): while a table filters (the block menu's "Filter
     rows", "Filter by this column…") a field per column under the header — BTextField's look,
     "Filter" in it, named "Filter of column …" for screen readers, its × emptying it —; typing
     filters the rows (`PageController::setTableFilter`: nothing written; a composed word once
     committed), Esc empties a field and in an empty one hides the row and selects the table, Enter
     leaves the field; a filtered column's header has the funnel (BIcon "filter" in Theme.accent);
     under the grid "N of M rows shown" and "Clear filters" next to "+ Row" / "+ Column" (also in
     reading mode). `PageView::focusFilter` gives a column's field the keys.
   * **The editor reaches a table drawn by Atrament as it reaches a TableBlockView**:
     `AtramentView.tableAt(row)` is an `AtramentTableItem` (an item never shown, the view's) with
     TableBlockView's functions and properties by name — `startCell`, `focusFirstCell`,
     `openFilter`, `inSelection`, `selectedRows`, `selectionLeft` / `Right`, `nextCell`,
     `undoInCell`, `redoInCell`, `closeCell`, `cellLength`, `cellRowCount`, `cellAlignOf`,
     `commitComposition`, `blockIndex`, `editRow`, `editColumn`, `columns`, `filtering` —, which
     `BlockEditor.tableAt` returns first (through the new `QmlCall.objectOf`): the block menu's Row
     and Column items edit their new cell afterwards (`BlockEditor.editTableCell`), "Filter by this
     column…" gives its field the keys, a right-click on selected cells offers the cells' commands
     (`BlockMenu.readPicked`). While a cell is edited that item is the editor's `editingTable`
     (`AtramentView.tableEditingChanged`, `editedTable()`): the touch toolbar's cell tools work on it
     (Undo and Redo with the cell edited on, Next cell, More: the table's block menu at its row,
     Hide keyboard; `cellHasKeys` for the toolbar), and the Atrament page ends at the toolbar's top
     while a toolbar of typing is docked (BlockEditor's `atramentLoader`), so the edited cell — and an
     edited block's caret — stays above it: Atrament's field keeps its caret in view when the window
     gets another size. Enter on a selected table edits its first cell (`AtramentView.
     editFirstTableCell`, `PageView::editFirstCell`), and Alt+←/→/↑/↓ in a cell move its row or
     column instead of being the app's Back and Forward (the page's ShortcutOverride while
     `AtramentView.editTableRow` is a row). The tools are `PageView::nextCell`, `undoInCell`,
     `closeCell`, `onCellEditingChanged`.
   A wide table's sideways scroll bar is dragged with the mouse as any Atrament scroll view's
   ("Views and entities"). The mouse pointer resting on a cell whose formula failed shows the
   error as a tooltip, on a cell cut short ("…") its whole text (TableBlockView's BToolTip:
   `PageView::onToolTip` → `AtramentView.toolTipRequested` → EditorAtramentPage's BToolTip over the
   cell), and on a link of a cell its preview as everywhere on the page (below).
   **Pictures, files, embedded blocks and query results** (2026-11-27; `PageView::setDrawsMedia`,
   `src/app/editor/atrament/mediarows.cpp`, `queryrows.cpp`, `picturecache.h`; `AtramentView.
   drawsPictures` / `drawsFiles` / `drawsTransclusions` / `drawsQueries`, all on, and `mediaLook`).
   A row is Atrament's only when every part of it is drawable and its kind switched on
   (`PageView::drawsMediaRow`), else the whole row stays foreign, its text too (before, such a
   row's text was drawn and its pictures lost). A block's embeds go below its text as EmbedView
   lays them out (from the text column's edge; no text line for a block of nothing but embedded
   blocks, nor for a document's paragraph of nothing but pictures, unless edited — the edited row
   keeps them under its field):
   * **Pictures** at their natural size up to the column's width and 420 px high, their shape kept,
     the frame's size from the file's header (the model's `embeds`): the row is as tall before the
     picture is decoded as after; one without a size in its header is 320 × 180 until decoded, then
     what it measured (once); rounded, the hairline frame by the note's or the device's setting or
     while nothing is shown (loading, a format the device cannot decode — its frame names it, as the
     picture view does), the light backing in a dark theme; its alt text (else its name) an image
     node for screen readers. A click opens it (`AtramentView.embedClicked`: what EmbedView's
     signals open — the picture, WebPictureViewer for one from the internet, the PDF viewer, a
     file), a click beside it edits the block, a right-click or a finger held on a picture from the
     internet its menu (`embedMenuRequested` → WebPictureMenu), elsewhere the block's menu. A
     PDF's thumbnail is PdfEmbedTile's (white paper of the page's shape, the caption with the page
     count; while it is drawn the spinner on it, a PDF that cannot be shown a lock or a warning and
     the reason, its button named with it — `PageView::pdfTile`), other files are BChip's chips (an icon of Atrament's own — a page, a picture — and the
     name). While a picture loads BSpinner turns in its frame (a ring and an arc of 100°, once in
     850 ms: `paintSpinner`, the page drawn again every 33 ms on Atrament's clock while it does). An
     **animated picture** (a GIF) plays while it is shown — its frames from the cache, each as long
     as it says (`Media::animationFrame`: one timer on Atrament's clock for the page, the earliest
     frame due; `PictureFrame::frame`) — and waits where it was while scrolled away (nothing is drawn
     for it then: no timer), going on with the time it had left when it comes back; it loops.
     A **picture from the internet not shown yet** (`web`, its state "ask", "loading" or "failed")
     is EmbedView's placeholder: a 320 px frame at least 180 high naming its alt text (or why it
     could not be fetched) and its site ("Picture from …"), "Show" ("Try again" after a failure)
     and "Save to notebook" (`onWebPicture` → `AtramentView.webPictureRequested` →
     `PageController.showWebPicture` / `BlockEditor.downloadWebPictures`; nothing is fetched
     before), only the spinner while it loads (the words keeping their room); then its picture.
     A **drawing** (`drawing`: its preview from the app's "drawing" image provider,
     `EditorHost::drawingUrl`, the dark version in the dark theme — `MediaLook::dark`) is drawn at
     its own size, never enlarged (fitted into 1024 × 420), fitted into its frame as an SVG, without
     the light backing, a pen in its corner (BIcon's `pen-tool` on a raised square) when the frame
     is at least 72 × 48; a click opens the drawing editor (`embedClicked`).
   * **PictureCache** (one per process, `PictureCache::shared()`): QImageReader on two worker
     threads, from `file:` and `data:` URLs (a picture from the internet once cached), at the
     frame's longer side in device pixels in PictureDecode's steps (never enlarged; an SVG rendered
     at that size), premultiplied RGBA as `ImageData`, a photo stored sideways turned upright by its
     EXIF orientation (as QML's Image with autoTransform and `editor::pictureSize`: a quarter turn
     transposes the size and the side it is scaled to). A 48 MB budget over what nobody holds — a
     page keeps the pictures of its last two frames, so a screenful larger than the budget stays
     whole and nothing is decoded twice per frame —, the least recently asked for first; one
     picture per file, decoded again for another side while the old one is shown; a header of more
     than 50 MP refused, a failure remembered until the file's size changes. An animated picture is
     decoded whole on the worker (every frame, composed by the decoder, with its delay — 0 or 10 ms
     shown for 100, as browsers do; `Result::animation`, its first frame `image`), at most 32 MB of
     frames (`MaxAnimationBytes`: a larger one decoded smaller to fit) and 1 000 frames; the budget
     counts every frame and lets go of none while a page holds the animation. Pictures of image
     providers (`image://<id>/…`) come from a provider function registered for the process
     (`PictureCache::setImageProvider`, QQuickImageProvider::requestImage's contract, called on the
     worker threads: AtramentView registers DrawingImageProvider as "drawing"). Since M5
     (`PictureCache::setPlatform`, 2026-11-30): a still picture the platform's own decoders first
     (`Platform::decodeImage` on the workers: Android's ImageDecoder, Windows' WIC), an animated or
     scalable one QImageReader's, then the other; a file nothing on the workers decoded is asked of
     `Platform::decodeImageAsync` on the main thread (the browser's createImageBitmap), its answer
     a decode as any other (none: a failure, remembered). The header's size (QImageReader reads only
     the header) refuses more than 50 MP before any decoder sees the bytes and is the picture's own
     size; a platform's picture is upright already (the hook's contract). Qt's platform has no
     decoder: the desktop decodes as before.
   * **Embedded pages, sections and blocks** in TransclusionView's frame: the source's edge line,
     the header (a link: opens the source), the blocks rendered read-only (their HTML read into
     `RenderedText`: headings, quotes, closed tasks, code as plain text in the code face, rules,
     nested embeds' lines and what stops them, guide lines by depth), links clickable
     (`embeddedLinkActivated`: a date chip's dialog, a task's or a reminder's place, else the
     link), a task's box changing the task in its own file (`PageController::toggleTaskAt`), a click
     on the text editing the block, "N more blocks — open the page". A block with math or
     preformatted text keeps the QML view.
   * **Query results** (QueryBlockView, its `QueryResultModel` kept for the block while it is
     drawn, run when it is first drawn): the header with the count, the filters as chips, group
     headers, tasks with a working box (`QueryResultModel::toggleTask`), items rendered as text with
     their links and their page as a quiet link (a daily note by its date), Dataview TABLE rows as
     columns under their headers, at most 4 lines an item ("…" after the fourth), "Show N more", the messages
     (still indexing, nothing found, an error, no notebook). A click on an item opens it
     (`queryAnswered` → BlockEditor.revealRow on this page), a link goes through
     `queryLinkActivated` (a date chip's dialog, else `AtramentView.activateQueryLink`), a click on
     the header or the filters edits the query — while edited the row is the QML delegate's (its
     InlineEditor, the results following the typed query).
   Tested by `tests/atrament/editor/tst_atrament_media` (an animation playing, waiting off screen
   and going on; the spinner; a picture from the internet's placeholder and its buttons; a
   drawing's preview from a provider, its dark version) and `tst_atrament_picturecache`.
   * **Sounds and videos** (2026-11-28; `mediacards.cpp`, `mediasource.h`, the app's
     `ui/atramentmedia.h`; MediaKind `Sounds`, AtramentView.drawsSounds): MediaEmbedTile's card over
     the app's one player (MediaPlayback through `MediaSource`, a fake in the tests) — the file's
     name with its kind's icon ("Cannot be played here" when the player could not read it), the bar
     (Play / Pause, where it is and how long, the seek bar — a press and a drag seek, a file not
     loaded starts there; for screen readers a slider with its time —, the speed, a video's "Full
     screen", "More"), a video's screen above it: its poster with a play button until it plays
     (a click plays it from its fragment, `#t=83`), then the player's frames (a QVideoSink attached
     to the player while a card shows the video, its frames made Atrament pictures:
     `PictureCache::imageData`), the spinner while it loads. The cards a frame shows are told to the
     player (addView / removeView: the now-playing bar shows a sound no view shows), a video no
     longer shown pauses. "More" opens MediaEmbedMenu (transcribe, a link to the moment, another app),
     "Full screen" MediaFullscreen, both made by EditorAtramentPage; a build without Qt Multimedia
     (or the browser) shows "Open in another app". Tested by `tst_atrament_media` (a recording
     played, paused, sought and sped up; a video's poster, its frames, full screen and "More"; the
     card where nothing plays). Not yet: the volume (MediaControls' own), the transcription's
     progress under a recording, a self-test in the app with a real file (Qt Multimedia
     offscreen).
   * **Database views** (design, 2026-11-28; the last QML rows of a page): a ```query block with
     `view:`, a ```base block and a .base embed are DatabaseView.qml (1 500 lines: five layouts,
     cells edited in place, cards dragged) over ViewResultModel. Drawn by Atrament in steps, each
     behind MediaKind `Databases` and a layout at a time, the editing handed to the QML view until
     Atrament's own: (a) **the table, read**: the columns' labels (the sorted one's arrow), the rows'
     cells as rendered text — a `runsAt(row)` of ViewResultModel next to its HTML `cells`
     (InlineRenderer::renderRuns with the same context), so links, tags and chips work as in the
     block's text —, the summaries under the columns, sideways scroll when wider than the column
     (the tables' horizontal bar), "+" for a new row; a click on an editable cell asks the host to
     edit it (`onDatabaseCell(row, viewRow, column)`): the row is the QML delegate's while the model
     is `held` (DatabaseView.editCell(r, c) starts the edit there) and Atrament's again when it is
     released — one decision, the model's hold, where a row's owner is chosen. (b) the list and the
     gallery (cards, covers through the picture cache), (c) the board (columns of cards; a drag
     moves a card between columns through ViewResultModel's edits), (d) the calendar (the month's
     grid of monthview.h with the rows as pills), (e) the cells edited by Atrament's TextInput, the
     cell cursor and a multi-cell selection (TODO "Database views: what remains") — then no row
     of the page is QML's. Tests as the tables' (tst_atrament_tables): a view over a temp notebook's
     pages (tests/app/editor's FakeEditorHost with a QueryHost), every layout's geometry and
     requests, the hand-over to QML and back; the self-test AtramentSelfTest's database steps.
     **Step (a) built** (2026-11-28; `databaserows.cpp`, MediaKind `Databases`,
     AtramentView.drawsDatabases): a ```query block with `view:table` is Atrament's once its
     ViewResultModel (made when the row is first asked about, kept while it shows, as a query's) has
     its results — the columns' labels with the sorted one's arrow, the cells as rendered text read
     from the model's HTML once (`renderedOnce`, shared with the queries), the summaries, sideways
     scroll; a table for screen readers (column headers, rows, cells). A click hands the row to the
     QML view (DatabaseView, which edits it) until the row leaves the view; still running, failed,
     edited, held or another layout: the QML view's. Tested by `tst_atrament_media`
     (databaseTableDrawn: drawn, its texts, the click's hand-over, off without the kind, a board
     left to QML). **A click on a cell edits it at once** (2026-11-28): each cell (named by its
     text for screen readers) tells `onDatabaseCell(row, viewRow, column)` (a click beside the cells:
     −1, −1); AtramentView tells QML `databaseCellRequested` once the frame after it has made the
     row's delegate (four frames without it: given up), EditorAtramentPage passes the cell to its
     QueryBlockView (`editViewCell`) and DatabaseView starts the edit when its table shows the cell
     (`editWhenShown`: after its results, in the next turn) — the cell editor over the cell with the
     keyboard, as a click in the QML table does. Where a cell is drawn: PageView.databaseCellBounds
     (the rows' lines recorded by the frame) and AtramentView.databaseCellPoint, what the self-test
     clicks. Tested by `tst_atrament_media` databaseTableDrawn (the cell and the header told) and
     AtramentSelfTest's database steps (`tst_editor_qml_atrament`, also with `--touch`: a click /
     tap on the drawn cell edits it with the keyboard, the typed value written into the row's page).
     **The list** (step b, its first half): a `view:list`'s shown rows as their lines (the model's
     `rowLine`, rendered text read once), a list for screen readers; a click on a line opens its row
     (ViewResultModel::open: this page's block scrolled to through onQueryAnswer, another page
     opened by the host). Tested by `tst_atrament_media` databaseListDrawn. Not yet: a link inside a
     line followed by itself (the whole line opens).
     **The gallery** (step b's second half): each shown row a 200 px card — its cover (the row's
     picture through the picture cache, fitted to cover; a colour cover; else the backing), its
     headline (two lines), three details at most — wrapped across the column; a click opens the row.
     Tested by `tst_atrament_media` databaseGalleryDrawn.
     **The board** (step c, read): a column per group (its label and count, a list for screen
     readers) with its rows' cards (the gallery's card, its cover only when it has one), sideways
     scrolled; a click opens a card's row, a card dragged hands the board to the QML view, which
     moves it between the columns (Atrament's own drag: not yet). Tested by `tst_atrament_media`
     databaseBoardDrawn. The table, list, gallery and board share the frame and the card
     (`databaseFrame`, `databaseCard`) and the hand-over (`handDatabaseToQml`).
     **The calendar** (step d, read): the month's title with its arrows (ViewResultModel::moveMonth),
     the weekdays, 6 weeks of days (another month's faint, today's bold) with their rows as pills —
     three, then "+N" — named by their first cell; a pill's click opens its row, a day's click hands
     the calendar to the QML view (which adds rows to a day and drags them between days). Tested by
     `tst_atrament_media` databaseCalendarDrawn. A ```base block runs as a base (the view's language
     from the block: QueryRole's `view`) through the same layouts (baseBlockDrawn). Left of the
     design: .base embeds (`![[Zakupy.base]]`: an embed's own model by its path and view name), a
     Dataview CALENDAR's dots, the click going on into the QML view,
     Atrament's own drags and cell editing (step e).
     **Step (e), the table's cells Atrament's** (designed 2026-11-28; `databasecells.cpp`,
     `databasecells.h`): one state for the page, `m_viewCells` — the table's block (its uid), an
     anchor and a cursor cell (the view's row and column) and whether the cursor cell is edited (an
     edit is of one cell: anchor and cursor the same). A click on a cell that opens a field
     (editable, not a checkbox, a task's status or priority: DatabaseView's `opensField`) edits it in
     place: a one-line TextInput over the cell with its `cellEditText`, all of it selected, named by
     the column's label; Enter writes it (`editCell`; the same text: nothing written), Esc leaves it
     unwritten, the cursor staying on the cell either way; Tab / Shift+Tab, ↑ / ↓ and ← / → at the
     text's edge write it and edit the next cell that opens a field (`fieldBeside`, DatabaseView's,
     a pure function over the view's columns, `neighbourRow` and opensField), Tab with none left
     ends the edit as Enter does; the field losing the keys (a click elsewhere) writes it. A
     checkbox's click toggles it (`editCell` with the other value); a status or priority cell (their
     menus) and a click beside the cells (the header's menu) still hand the view to QML. The cursor
     without an edit is a ring around its cell, the keys the page's (`viewCellKey`, in the key layer
     before the Markdown tables' `cellRangeKey`): the arrows move it to any cell, Tab / Shift+Tab
     along the rows, Home / End to the row's first and last cell, Shift with an arrow and Shift+click
     stretch a rectangle from the anchor (tinted as a Markdown table's selection), Ctrl+A takes every
     cell, Ctrl+C copies the rectangle as TSV (the cells' plain text, `cellText`, io's quoting),
     Enter / F2 edit the cursor cell (a checkbox toggled, a status handed to QML), a typed character
     edits it from that character, Esc ends the cursor. No Delete, cut or paste: several rows are
     several edits, some of other files, which one toast's Undo cannot take back. An edit's answer
     (`{ok, error, undo, title}`) goes to `onDatabaseEdited(row, answer)` — AtramentView's
     `databaseEdited`, EditorAtramentPage's toast with DatabaseView.report's texts, another file's
     edit with an Undo through BlockEditor.viewUndoAction on the row's model
     (`AtramentView.databaseModel(row)`, kept by C++). The cursor ends when a block or another cell
     is edited, blocks are selected, the view goes to QML or its row leaves the page; the model run
     again (an edit re-sorting the rows) keeps it at its row and column, clamped. Tests:
     `tst_atrament_databases` (a `view:table` over a notebook's pages with properties: a value typed
     and written, Esc, Tab and the arrows, the checkbox, the status handed over, the cursor's keys,
     the rectangle and its TSV, a typed character, Ctrl+A, the answers told), the self-test's
     database steps typing into Atrament's field.
     **Built** (2026-11-28) as designed: `databasecells.h` holds the pure steps (`fieldBeside`,
     `cellBeside` over a `ViewGrid`), `databasecells.cpp` the cursor, the field (an Atrament
     TextInput placed in the cell's box, the view's ViewResultModel held while it is open and kept
     by the frame's pruning), the keys (`viewCellKey` in the key layer, `viewFieldKey` captured on
     the table) and the copy (`io::recordsToTsv`, the Markdown tables' quoting); a click on a cell
     no longer hands the table to QML, except a status or priority and a click beside the cells.
     AtramentView tells `databaseEdited(row, answer)` (EditorAtramentPage's toast, its Undo through
     `databaseModel(row)`, owned by C++) and `databaseCellEdited(row, viewRow, column)` for the
     self-test. Tested by `tst_atrament_databases` (16 functions after a second mutation round: the steps' tables, a value typed
     and written with Enter, Esc, Tab and the arrows across rows, the checkbox by click and Space,
     a status handed over, the cursor's keys and its selected cell for screen readers, Shift+arrows
     and Shift+click with TSV and Ctrl+A, a typed character, the cursor ending with a block edited
     and the open field written then), `tst_atrament_media` databaseTableDrawn and the self-test's
     database steps (desktop and touch: a click / tap edits in Atrament's field with the keyboard,
     the typed value written, the table still Atrament's). Not yet: the cursor brought into view
     (a sideways-scrolled table keeps its scroll), the board's and the calendar's own drags.
     **Step (f), the cards dragged by Atrament** (designed 2026-11-28; `databasedrag.cpp`): one
     state, `m_viewDrag` — the view's block, the dragged row and the group it came from (a
     calendar: −1), where the press was and where the pointer is, and whether it has moved past the
     threshold (4 px, the block drags' own). A press on a board's card or a calendar's pill starts it,
     a move past the threshold makes it a drag: the model held (its rows stay), the card drawn under
     the pointer as a ghost (the card itself at 85 %, centred on the pointer, over the frame), the
     column or day under the pointer tinted, the board scrolled sideways near its edges (the
     edge-scroll the page's drags use). The drop asks the model — `moveRow(row, from, group)` on a
     board, `moveRowToDay(row, day)` on a calendar, the target found in the frame's recorded bounds
     of the columns and days (as the cells' are) — and tells its answer as a cell's edit
     (`onDatabaseEdited`: the toast, its Undo); Esc, a drop outside the targets or on the card's own
     column cancels it; a release without a drag is the card's click (its row opened). A finger
     starts it with a long press (the page's 400 ms; before it, the finger scrolls the page). The
     QML view then has the views only for their menus and for adding a row. Tests:
     `tst_atrament_databases` (a board over `group:etap`: a card dragged to another column writes
     the page's property, the ghost and the target drawn while it moves, Esc and a drop outside
     cancel it, a short move is a click; a calendar's pill dragged to another day; a long press
     with a finger), the self-test's database steps (a real drag of a card with the mouse).
     **Built** (2026-11-28) as designed: `databasedrag.cpp`; the trackers record the cards (by the
     view's row), a board's columns, a calendar's days and the frame (`boundsTracker`); a card's
     press and a finger's long press start it (`pressedAsCard`), the page's drag layer follows it
     (`dragging()` includes a pressed card, `followDrag` hands its events to `followCardDrag`, so a
     journal day's card is followed by the journal around as its blocks' drags are), the model is
     held while it moves (`heldViewUid`: kept by the pruning, still drawn by Atrament), the ghost is
     the card's own copy (`CardIn::Ghost`, no id nor click) or the pill's at 85 % under the pointer.
     A board or a calendar no longer goes to the QML view on a drag — only a day's click (adding a
     row), a status's or priority's menu and a click beside a table's cells do. AtramentView's
     probes for the self-tests: `databasePoint(row, part, index, column)` ("cell", "card", "group",
     "day") and `databaseState()` (the cursor and the drag). Tested by `tst_atrament_databases`
     (cardDraggedToAnotherColumn, cardDragCancelled — Esc, outside, its own column, a click —,
     pillDraggedToAnotherDay, cardDraggedWithAFinger), `tst_atrament_media` databaseBoardDrawn and
     AtramentSelfTest's boardDrag (Qt's mouse events through AtramentView: pressed, moved, the
     column its target, the value written, the board still Atrament's). Then the board scrolls
     sideways while a card is held near its left or right edge (the page's EdgeScroller speed on the
     board's ScrollHandle, the column under the card found again at each step), and every column is
     as tall as the tallest, so a card drops anywhere along it (boardScrolledAtItsEdge). Not yet: a
     card's drag in the browser build and with a finger on a real phone.
     **The block around the view** (2026-11-30, M3's views stream): a view's block is Atrament's from
     the start — when it fails and when nothing matches too —, drawn as
     QueryBlockView draws it with DatabaseView inside: the query block's frame, header ("Query",
     "Base" or "Dataview"; a click edits the query) and filters as chips (`queryFrame`, shared with
     the plain queries, and `queryLine`, the row with the selection's band, the block's menu and a
     finger's long press), then the view's header (a base's view by its name, else the layout's kind;
     "3 rows", "3 of 40 rows"), its notice (`databaseNotice`: the error in the danger colour, a base's
     problems, the model's notice, "Nothing matches this view.") and the layout once it has rows (a
     board and a calendar always). Tested by `tst_atrament_databases` (blockHeaderDrawn,
     failedViewDrawn, emptyViewDrawn). **Its menus** (2026-11-30): the view's header has a base's views
     (more than one) and Columns as icon buttons, a column's header sorts at a click (ascending,
     descending, none: `sortBy`, written into the query) and asks for its menu at a right click or a
     finger held, a status's or priority's cell asks for its menu under the cell (a click or Enter,
     the cursor kept on it) — `onDatabaseMenu(row, menu, args, at)` → AtramentView's
     `databaseMenuRequested` → EditorAtramentPage's `DatabaseMenus` (the menus taken out of
     DatabaseView.qml, which uses the same component) over `databaseModel(row)`, a status chosen
     written and reported as the cells' edits. Only a calendar's day click (adding a row) still hands
     a view to QML. Tested by `tst_atrament_databases` (statusMenuAsked, headerSortsAndAsksMenu,
     headerToolsAskMenus), `tst_atrament_media` databaseTableDrawn and AtramentSelfTest's
     databaseMenus (a click on the status cell opens the menu, Done written into the task's file).
     **A new row** (2026-11-30; `databaseadd.cpp`): "+" in the view's header (not a board's), a
     board column's "+" ("New in “płytki”") and a calendar's day double-clicked open one field for
     the new row's title under the view (`m_viewAdding`: the view, the column, the day): Enter makes
     the row (ViewResultModel::addRow — a page in the view's folder with its tag and the column's or
     day's value, or a task), Escape or an empty title drop it, the field left for a block or a cell
     makes it; a row that cannot be made is told as an edit's error. A Dataview calendar's day (its
     pages in a menu) is the one click still handing a view to QML. Tested by
     `tst_atrament_databases` (newRowAdded, newRowDropped, newRowOnADay), `tst_atrament_media`
     databaseCalendarDrawn; on the way a task added to the page showing the view crashed in
     ViewResultModel::addRow (a QStringBuilder returned from a lambda, pointing at its local
     string: `tst_editor_queryresults` newTaskOnThisPage).
     **Embedded bases** (designed 2026-11-30): `![[Zakupy.base]]` (`#Widok` its view) in a block's
     text is EmbedView's DatabaseView over the .base file — the last foreign row a page has. A view
     is then no longer one per block: the views are keyed by a **view key** — the block's uid for a
     ```query / ```base block, `embedViewKey(uid, k)` for the block's k-th embed — and each
     Media::View keeps its place (the block's uid, the embed's index: −1 for the block itself), so
     the cells' cursor, the cards' drag and the new row's field (all keyed by the view) find their
     row through the place, not the block's uid. The view's model is made from its source: a block's
     text and language, or an embed's base path, view name and this page (`thisPath`); the layouts,
     the header, the notice and the field are the block's, drawn in the embed's place in the row's
     embeds column (no query header: EmbedView shows the view's own). What a view asks of the host
     carries the embed's index (`onDatabaseMenu`'s `embed`, AtramentView.databaseModel(row, embed)),
     so the menus act on its model. Tests: `tst_atrament_databases` over a page embedding a base of
     the notebook's projects (drawn, its cells edited, a card dragged, "+", the menus' embed index),
     the self-test's base step.
     **Built** (2026-11-30) as designed: `embedPart` sends a base (EmbedKind::Base, with the
     `Databases` kind) to `databaseEmbed` — the view's header, notice, layout and new row's field
     (`databaseBody`, the block's too) in the text's column with no frame of its own, as EmbedView
     shows DatabaseView —; `embedModel` makes its ViewResultModel (language "base", the base's path,
     the view's name from `#View`, this page as `this`); AtramentView.databaseModel(row, embed) for
     EditorAtramentPage's menus and the toast's Undo. With it the table looks as DatabaseView's: the
     columns as wide as the model says (`columnWidth`: the title 220, a number 104 …), a header band of
     the sunken background with small upper-case labels, rows of 32 px (a finger's 44) with a line
     between them, each cell on one line cut with "…", the layout's icon before the view's name.
     Tested by `tst_atrament_databases` embeddedBaseDrawn (drawn in its block's row with no foreign
     row, a cell edited and written, the Columns menu and the edit told with `embed`,
     databaseModelAt), `tst_atrament_media` databaseTableDrawn (the model's widths) and
     AtramentSelfTest's embeddedBase (desktop and touch: no QML delegate for the block). Screenshots
     of EmbedView's and Atrament's at 1280×800 and 412×915 compared (impeccable critique / audit,
     Operate, refinement preserves). With it no row of a page is QML's but a Dataview calendar's day
     click (its pages' menu).
   **Not yet** (the QML delegate's rows): Obsidian bases and database views (`view:`, ```base) —
   the design above. Nor: BIcon's icons
   for files' chips and the transclusions' headers (Atrament's own glyphs there), an animation's
   loop count (every animation loops), Theme.reducedMotion for the spinner, the pen badge's
   hover look.
   * **Link previews** (2026-11-28): the mouse pointer coming onto a link of the page — a block's
     text, a table cell, an embedded block, a query result — tells the page its href and the file
     it is written in (`TextLink::onHover`, Atrament's: the link it came onto told before the one
     it left, none for a finger; `PageView::onLinkHover`, which keeps the link told last so a late
     leave of another is not told, and resolves a day chip to its day's page as BlockText's
     `previewLink` does) → `AtramentView.linkHovered` → `LinkPreviews.hover` on the view, which
     opens the preview after its delay and closes it when the pointer leaves (an empty href).
     Tested by `tst_atrament_links` (`hoverComesAndGoes`), `tst_atrament_editor` (`linkHovered`),
     `tst_atrament_tables` (`linkInACellHovered`, `cellToolTips`) and the self-test (the preview
     opening and closing over a `[[link]]`).
   * **Menus inside embedded blocks and results** (2026-11-27): a right-click or a finger held on
     a chip or a link of an embedded block's text or of a query result's opens its own menu, not the
     block's (`onEmbeddedLinkMenu`, `onQueryLinkMenu` → `AtramentView.embeddedLinkMenuRequested` /
     `queryLinkMenuRequested` → `EditorAtramentPage.openPartLinkMenu`): the token's menu in the
     block's own file (`BlockEditor.openTokenMenuIn`), else the link menu, whose "Open" follows the
     link as TransclusionView and QueryBlockView do (`linkMenuOpenRequested` with the page as its
     requester; a result's link through `activateQueryLink(…, newPane)`). A result's quiet page
     link ("open:") has none. A result's item ends with "…" after its fourth line
     (`Text::maxLines`). A selected block with pictures or embedded blocks lies on one band
     (`selectionBand()` under the whole block, its grips at its ends). The embedded blocks' and the
     results' texts are kept per frame (`PageView::partTexts()`), so `linkPoint()` — what the
     self-tests click — finds their links too. Tested by `tst_atrament_media` and the self-test.

### Tests

* The C++ tests of `PageController` and `BlockListModel` stay as they are.
* `tests/atrament/editor/tst_atrament_editor` (QtTest runner, `TestWindow` + `FakeEditorHost`): a
  page drawn headless, typing, Enter splitting, Backspace merging, Tab, composition, a tap on a
  link, a finger's scroll, golden frames of each row kind.
* The QML scripts (`tst_editor_qml_*`: selftest, taskstatus, datechips, table, selection,
  keyboard_touch…) drive the QML delegates and cannot run against Atrament; each script's checks
  get their counterpart in `tst_atrament_editor` as its step lands — the gate's "the editor's
  existing behaviour tests pass against it" is that list, complete.
* `tests/atrament/editor/tst_atrament_journal`: the journal stream as one list ("The journal stream
  as one list"); `tst_content_journals_atrament_qml`: its self-test in the app;
  `tst_content_journals_span_atrament_qml[_touch]`: the selection over several days in the app.
* `tst_editor_qml_atrament` (desktop) and `tst_editor_qml_atrament_touch` (a phone, `--touch`):
  the editor playground's `atramenttest` (qml/dev/AtramentSelfTest.qml) runs the outline and keys
  parts of `selftest` against the page drawn by Atrament (`--atrament-editor`, `DevTools.atramentEditor`: the
  device's setting is never written) with real input — keys and typed letters through the window, an input
  method's composition to the AtramentView, clicks and taps on its rows (`AtramentView.rowTop` /
  `rowHeight` say where they are) — and checks the model, the field (`editRow`, `editText`,
  `editCursor`), what an input method is told and the suggestion popup — then document mode's
  keys and its toggle, the zoom's breadcrumb (a hosted QML item) clicked, reading mode's taps and
  toast, "/" commands setting a task's status, the gestures on chips, tags, links and task boxes
  (`AtramentView.linkPoint` / `taskBoxPoint` say where they are), sources taking "[[" as text,
  spell checking's correction, a task box's status menu and Ctrl+Shift+Enter's, the edited text's
  menu (a right-click's items with real clicks: copy, cut, paste, select all, a highlight, a
  misspelled word's correction; on a phone the input method's selection and the floating
  toolbar's shortcuts) and the menus of chips and links inside an embedded block and a query
  result: the QML around the view and the view tested together. It found a composition left
  marked by Backspace, a zoom's end leaving the edited block out of view, another page opening at
  the last one's scroll, a tap in reading mode saying nothing, a right-click on a chip opening the
  block menu (and a finger held on a tag the selection mode), a revealed row left short of the view
  past estimated heights, `BlockEditor.ensureRowVisible` doing nothing for the Atrament page,
  suggestions opening in code, a task box with no status menu.
  `tst_editor_qml_atrament_table[_touch]` (qml/dev/AtramentTableSelfTest.qml) does the same with
  `tabletest`'s table steps (step 5's tables entry).

### Open questions

* ~~Vim mode's block cursor and visual selection~~: decided (2026-11-27) — Vim stays with the
  editor drawn by Atrament, not on the QML editor until M3: the session is the same object and its
  logic is all C++ (the engine, VimPageBuffer over PageController), so what the view adds is small —
  `TextInput`'s caret shapes (a generic option: bar, block, underline) and read-only state, the
  field's own selection for the visual one, the keys routed by BlockEditor's rules (step 2's entry,
  `pagevim.cpp`). Built.
* ~~The find highlight~~: spans with a background over `text::findMatches` of the display text
  (and of the edited text), built.
* ~~Spell marks~~ as wavy underlines mapped through the display ↔ source map: built (step 2's
  entry, `pagespell.cpp`).

## The views in Atrament (M3)

The design of M3's first part: the Tasks, Search and Calendar views drawn by Atrament inside the
QML shell, behind a setting, the way M2 moved the editor. Their models are C++ already and stay; what
moves is the drawing of their rows (the bulk of a view's items, memory and frame time) first, then
the chrome around them, until the view's route shows no QML item ("No QML in the default journey").

### What stays

* The models and their tests: `TaskListModel` (src/app/planning/tasklistmodel.h: sections, filters
  through the query engine, subtasks, incremental updates), `SearchResultModel`
  (src/app/content/searchmodel.h) and `CalendarModel` (src/app/planning/calendarmodel.h), with
  `tests/app/planning` and `tests/app/content` over them.
* The views' actions in QML until their chrome moves: TasksView's toggle with its undo toast, the
  token menus (PlanningTokenMenu), the dialogs (date, query, time), opening a page at a line, the
  route and its parameters, the shell's keys. The Atrament list asks for them; the QML view does them
  — the same functions its QML delegates call today.

### Hosting and the setting

* `AppSettings.viewsAtrament` (now "Draw the views with Atrament"; "Draw the task list with
  Atrament" while only Tasks was drawn — every view joined it under the same switch —, Settings →
  Editor, next to the editor's), **on by default since 2026-11-30**: every view it covers passed
  its self-tests on the desktop and on a phone, and the first CI series from 38be3f930 on was green
  on all five workflows; the test suite keeps the QML views (BRULION_TEST_QML_VIEWS, set for every
  test by tests/CMakeLists.txt) unless a run passes `--atrament-views`;
  `--atrament-views` (`DevTools.atramentViews`) turns it on for one run without writing the
  device's setting, as `--atrament-editor` does.
* `AtramentView { view: "tasks"; viewModel: taskModel }` (likewise `"search"`, `"calendar"`): the
  same QML element as the editor's, with one QObject property for the view's model and one signal,
  `viewAction(action: string, args: var)`, for everything a row asks of its view (`"toggle"`,
  `"open"`, `"tokenMenu"`, `"link"`, `"status"`, `"fold"` …) — one decision in one place, and the
  editor's 101 properties not grown further. Where a row's parts are (a self-test's
  click) comes from `viewPartRect(row, part)`; menus open at the click's point, in the actions' `x`, `y`.
* Each view reads a row's roles once into a typed struct (`TasksView::RowData`, from the roles the
  QML delegates read: one source of truth, the model untouched) and draws from it — only the rows
  in view are read. Model signals (rows inserted, moved, removed, data changed) update a measured
  `list()`'s heights (`ModelRows`), each row's element keyed by the task's `key` (path:line), so
  the anchor row stays put when rows above it change (as the journal stream's days do).

### Looks from the theme's tokens (plan, 2026-11-30)

The design and UX remake (its own stream, `t3/design-remake`) will hand over tokens and a
specification; once the user accepts its direction, views move to Atrament straight into the new
look. So that a new design is a change of tokens, not of each view's code, a view's look comes from
the theme's tokens and nothing visual is written into a view as a number:

* **`ThemeTokens`** (lookmap.h, the lead's): Theme.qml's tokens as every view reads them — the
  spacing scale (`space1`…`space6`), the radii (`radiusXs`…`radiusXl`), the text sizes and their
  line heights, the control's height and the touch target, the icon sizes, the UI, editor and mono
  families, `touch` and `narrow` — parsed once from the look's `theme` map (each view's host
  QML gives `Theme.tokens`, one map, instead of copying the tokens it needs), the defaults today's
  "Nocny". Each look holds its `ThemeTokens` and only its own colour roles.
* **No literal sizes in a view**: a padding, a gap, a radius, a size is a token or a named field of
  the view's look that says what it is (`quoteIndent`, `bubbleShare`, `picturesMaxWidth`) with the
  current value as its default — read from the look's map when the design names it. Structure stays
  code (row order, which part is a column); numbers do not. Today 146 literal sizes sit in
  `src/app/views/atrament/*.cpp`.
* **Colours** stay the look's roles by name (Theme's), as now; a new role is added to the look and
  to its host's map together.
* **Order**: ThemeTokens and the `theme` map first (one commit, the views unchanged: their looks'
  defaults equal the tokens'), then one view per commit replacing its literals by tokens — the
  tests unchanged prove nothing moved —, the chat first (the lead's), Settings, then the others.
  The design stream adds tokens only by adding (new fields, defaults equal to today's look); a
  change of an existing token's API goes through the lead.
* **DESIGN.md's names** (direction A "Nocny 2", `t3/design-remake`, 2026-11-30): ThemeTokens is
  named after DESIGN.md's front matter so the remake's tokens land field for field —
  `spacing` "1"…"12" → `space1`…`space8` (`space10`, `space12` added when a view needs them);
  `rounded` xs, sm, md, lg, xl, sheet → `radiusXs`, `radiusSm`, `radiusMd` (Theme.qml's `radius`),
  `radiusLg`, `radiusXl`, `radiusSheet`, and `full` → Atrament's `roundedFull()`; the typography
  roles → a size, a line height and a family each: `meta` → `textXs`, `fontMono`; `label` →
  `textSm`; `body` → `textBase`, `lineHeight`; `title` → `textLg`, `lineHeightTight`; `reading` →
  `textEditor`, `lineHeightLoose`, `fontEditor`; `day-heading` and `page-title` (25 and 30 px) are
  the editor's look's until a view outside it needs them. The colours stay each look's roles by
  Theme's names (`bg`, `accent`…), which the remake maps to its own (`layer-0`, `coral`…) in
  Theme.qml, the one place both meet.


### Rows

* **Tasks** (step 1): a section header (label, count, the fold chevron) and a task row — the
  checkbox (the editor's task box: status shapes, a click toggles, a right click or long press its
  status menu), the text as the editor's rendered spans (`renderedspans.h`: links and tags
  clickable, a link's menu, the 4-line "…"), the chips (`pagechips.cpp`'s date, reminder,
  recurrence and priority chips, their menus), where it is written, the subtasks' fold and
  progress, "Waits for …", the clock. Keys: Up/Down, Space, Enter, the Menu key in the view's focus
  handle; the filter bar, the quick-add field and the empty state stay QML around the list at
  first.
* **Search** (step 2): a result row — the kind's icon, the title and the excerpt with the matched
  words highlighted (ranges from the model, spans with a background, as the find highlight), the
  folder or the PDF's page / the document's part, "Close in meaning"; the recent searches when the
  field is empty. The field is an Atrament `TextInput` from the start (its IME path is M1's), Up/Down
  and Enter move and open in the list, Escape clears.
* **Calendar** (step 3): the agenda first (day headers and entries: the tasks' rows' parts again),
  then the month grid (7 × 6 cells: the day's number, its entries as chips, today and the selected
  day marked, a week number column) and the week grid (hour rows, events placed by their times), the
  day panel's list last.

### Tests

* `tests/atrament/views/tst_atrament_tasks` (QtTest, the test platform, a `VaultIndex` over a temp
  notebook as `tests/app/planning` builds it): sections and counts drawn, a click on the checkbox
  asking for "toggle" with the task's path and line, Enter and a click opening, a section folded,
  rows moving when the model changes with the anchor kept, the chips' menus, the accessibility tree
  (a list, its items, checkboxes with their state). Likewise `tst_atrament_search` (step 2) and
  `tst_atrament_calendar` as its step lands.
* The in-app self-test `tasks-atrament-selftest` (qml/dev/TasksAtramentSelfTest.qml, ctest
  `tst_views_qml_atrament`; Search's `search-atrament-selftest`, qml/dev/SearchAtramentSelfTest.qml,
  ctest `tst_views_qml_atrament_search`; Calendar's as it lands): TasksView, SearchView and CalendarView with
  `--atrament-views`, real clicks and keys on the rows (`viewPartRect`), the toggle's toast and undo,
  a token menu, a query typed and a result opened — the QML around the view and the view together.
  Each is registered by `brulion_atrament_selftest` (tests/atrament/views/CMakeLists.txt) and, with
  `PHONE`, run a second time on a phone (`…_phone`: `--touch`, 412 × 915 in place of its size) — a
  view becomes the default once both runs pass. First phone runs (2026-11-30): Tasks, the chat,
  the agenda (both widths), Search (its field tapped before ↓: on touch a recent search leaves the
  keyboard to the results), every Settings group, and the diff pass on the phone as on the desktop
  (their `PHONE` set; AI agents' once its clicks waited for the row to stand still — the groups
  above it still loading moved it, on CI's sanitizers too —, Layout's once it clicked a check box
  and a slot by their own parts, `option <index>`, wherever the width puts them); not yet — Code
  mode's file viewer (the selection's bar, the drag over the
  numbers, the line menu: touch selects otherwise). The month and the week swipe
  (`views/atrament/swipe.h`, as CalendarMonthGrid and CalendarWeekGrid: the weeks or the hours'
  columns follow the finger, past min(120 px, 18 % of the width) the next period to the left, the
  previous to the right; a mouse never swipes; the finger lifted over what it pressed — the grid
  moved with it — ends the swipe, no tap) and pass on the phone: the month a swipe there and back
  and a week's number tapped, the week a day's head tapped (on a phone that opens the day's sheet
  over the week, modal: the self-test closes it before it swipes) and a swipe there and back. The
  bottom navigation's is a phone's only.
* A gate measured as M2's: a 1 000-task view's memory per row, a scroll step's scene and CPU-renderer
  time at 1280 × 800, the time from the route to its first frame, against the QML view
  (`tests/bench/bench_atrament_views`).

### Steps

1. **Tasks** (2026-11-28; `src/app/views/atrament/tasksview.h`, `qml/planning/TasksAtramentList.qml`,
   `AppSettings.viewsAtrament`, `--atrament-views`; docs/UI.md "The task list drawn by Atrament"). TasksView's rows are Atrament's under the
   ListView's header (the quick-add field, the filters, the summary stay QML above them; the
   ListView keeps no rows): a section's header with its count and chevron folds it; a task its box
   (a click toggles it — TasksView's toggle with its undo toast —, a right-click its status menu,
   TaskStatusMenu made by TasksView), its text as the model's rich text in rendered spans (links and
   #tags clickable, a link's menu, at most four lines), its chips (the due date — "…, overdue" in
   red —, scheduled, "from …", the next reminder, the recurrence, "Waits for: …", progress or the
   subtasks' count, the clocked time, the priority; a right-click on a date, reminder, recurrence or
   priority chip opens its token's menu, PlanningTokenMenu) and where it is written, a subtask
   indented by its depth. Keys: ↓ / ↑ through the tasks (headers skipped), Space toggles, Enter
   opens. For screen readers: the list, a header a heading (expanded or not), a task's box a
   checkbox named by its text. The model's changes keep the list's anchor on its row. Tested by
   `tests/atrament/views/tst_atrament_tasks` (sections and chips drawn, every click's request, the
   menus at their point, the keys, rows following a filter) and the app's self-test
   `tst_views_qml_atrament` (qml/dev/TasksAtramentSelfTest.qml: real clicks and keys through the
   window, the file written). The subtasks' chip folds them ("fold"). The current task gone from
   the list (ticked off into the folded Done, a filter) leaves the task now at its place current,
   as a ListView's currentIndex stays (`nearestTask`). `TasksLook::fromMap` reads
   AtramentView.viewLook; `ModelRows` (views/atrament/modelrows.h) keeps a list's heights with a
   model's rows. An open task without a date has TasksRow's "Add date" chip (a button for screen
   readers): its click asks for the quick date menu under it (`dateMenu`: PlanningTokenMenu.openAddDate,
   QuickDateMenu; tst_atrament_tasks addDateChip, the self-test's "Add date" steps through the keys of
   the menu to the task's due date in its file). Also TasksRow's: "Missing dependency" /
   "Dependency cycle" and "Blocks n tasks" (while open) among the chips, a cancelled task's text
   struck through, Ctrl+click on a #tag asking for its page (`tagPage`: AppController.openTag), a
   finger's long press on a row or a token's chip opening its menu as a right-click does
   (tst_atrament_tasks dependencyChips, cancelledTextStruckThrough, ctrlClickOnATagOpensItsPage,
   longPressOpensTheMenus). The new look (`TasksLook::newLook`, docs/UI.md "The task list drawn by
   Atrament"): its own header and row builders (`newHeaderRow`, `newTaskRow`) beside the old ones,
   which it leaves as they were; a finger's swipe on a row (`withRowSwipe`, new look on touch)
   reveals "tomorrow" / "delete" (tst_atrament_tasks newLook*). Measured (docs/PERFORMANCE.md "Atrament's views against M3"): a scroll
   step through 1 000 tasks 0.6 ms of scene, 1.0 ms with the CPU renderer at 1280 × 800 (median).
   **Not yet**: the header items drawn by Atrament (they stay QML above the list).
2. **Search** (2026-11-28; `src/app/views/atrament/searchview.h`, `qml/content/SearchAtramentList.qml`,
   the same `viewsAtrament`; docs/UI.md "The task list drawn by Atrament"). SearchView's results are
   Atrament's in its ListView's place (the ListView stays, without rows, for the empty state): a
   result its kind's icon, its title (a daily note's date in words, `formatDate` from DatesHelper)
   and its excerpt (two lines at most) with the model's matched characters in the accent and bold
   (one span per matched word; on the current row the text's colour, as the delegate), its folder
   (not a daily note's), "Close in meaning", an attachment's place (`pageInfo`: a PDF's page and how
   many more pages match, a slide, a part, "Found by its name") and "Recognized text". A click opens
   it (`viewAction("open", {row, modifiers})`: OpenIn.clickTarget, Ctrl a new tab), a middle click in
   a new tab. The field keeps the keyboard: ↓ / ↑ call `viewRevealRow` (SearchView.currentResult
   replaces the ListView's currentIndex), the current result highlighted and scrolled into view
   (the least scroll), Enter opens it. For screen readers the list's items are the results, read as
   their texts. A new look (zoom, theme) measures the rows again, the row at the view's top staying
   there. `views/atrament/partrecorder.h` (the parts a frame drew, `viewPartRect`) and
   `lookmap.h` (a look from AtramentView.viewLook by its fields' names) are shared with Tasks;
   AtramentView's views are one template (`EntityViews`). Tested by
   `tests/atrament/views/tst_atrament_search` (rows, a11y texts, the matches' glyphs in the accent, a
   journal's heading, every place's words, clicks and middle clicks, the current row revealed, the
   model's changes followed, a restyle) and the self-test `tst_views_qml_atrament_search`
   (qml/dev/SearchAtramentSelfTest.qml: a query typed, ↓ in the field, a click opening a result).
   Nothing typed yet, the same view draws the recent searches (SearchView's `recent` and `idle`
   through the look's map): "Recent searches" with its "Clear", a row per search with the history
   icon; a click asks for its query (`recent`: SearchView.applyRecent, the field keeping the
   keyboard), "Clear" for none (`clearRecent`); with none the view's QML empty state shows
   (tst_atrament_search recentSearchesWhileIdle, the self-test's first steps: a search remembered,
   drawn, clicked, its results). A row held down has the delegate's pressed background
   (`pressed`: Theme.bgPressed; tst_atrament_search pressedRowShown).
   **The field** (designed 2026-11-29; `views/atrament/searchfield.h`, AtramentView kind
   `searchfield`, the same `viewsAtrament`): BSearchField's place in SearchView's column taken by a
   small Atrament view of one TextInput — the search icon, the placeholder ("Search in all notes…",
   "Search in %1…") and the field's name for screen readers from the look's map, the clear button
   (×) while it has text — kept focused in its own window, so the AtramentView's Qt focus is the
   field's (IME, the touch keyboard through the host as for the editor). Its inputs come in the look's
   map (`query`: the text SearchView shows — a recent search picked, a route's query, set into the
   field only when it differs and no word is being composed); its outputs are actions: `text` on
   each change (SearchView debounces it into results.query, as BSearchField's 180 ms), `move`
   {by: ±1, ±8} for ↓ ↑ PageDown PageUp, `accept` {newTab} for Enter / Ctrl+Enter, `escape`
   (empty field: SearchView's own Escape) after Escape cleared the text. BSearchField stays,
   hidden, holding the text and its debounced search (the field's `text` goes into it), so the rest
   of SearchView (the route, remember(), the filters) reads `field.text` as before;
   `focusField()` gives the keyboard to whichever field shows. A model-less kind: `make` gets a view with no model
   (`makeAlone`). Tests: `tst_atrament_searchfield` (typing and its `text`, a composed word's
   text only once committed, the look's `text` set into it and not echoed back, the keys' actions,
   Escape clearing then asking, the clear button, the placeholder and the name for screen readers),
   the search self-test typing its query through the Atrament field.
   **Built** (2026-11-29) as designed: `searchfield.h` (SearchFieldView, its words from a table),
   `qml/content/SearchAtramentField.qml`, SearchView's `fieldAction()` and `focusField()`; the
   model-less kind is `makeAlone` beside `make` (both through `made`). A word being composed keeps
   its keys (↓ is the input method's then, not a move) and is not replaced by the host's query.
   (2026-11-30) The field is a search field (`InputHandler::Purpose::Search`, as BSearchField's
   `Qt.ImhNoPredictiveText`): a phone's keyboard offers no word predictions and gives each letter
   as typed, so the results follow every key, not each committed word.
   Tested by `tst_atrament_searchfield` (8 functions: the focus and the name and placeholder for
   screen readers, a new look's words, typing told, a composed word once committed, the host's
   query not told back, the keys' actions as data and the caret they leave alone, Escape, the clear
   button) and `tst_views_qml_atrament_search` (a key typed through Qt into the Atrament field is
   the query, Escape clears it, ↓ there moves the current result). Measured: a scroll step through
   1 000 results 0.3 ms of scene, 0.7 ms with the CPU renderer (median; docs/PERFORMANCE.md
   "Atrament's views against M3").
3. **Calendar, the agenda** (2026-11-28; `src/app/views/atrament/agendaview.h`,
   `qml/planning/CalendarAgendaAtramentList.qml`, the same `viewsAtrament`; docs/UI.md "The task
   list drawn by Atrament"). CalendarView's agenda mode shows the CalendarModel's days as rows of an
   Atrament list in CalendarAgendaList's place (its empty state stays QML over it): a day's number
   on its disc (today's red, the selected day's dark, a past day's outlined), its weekday and date
   with "Today" / formatHuman's one-word "Tomorrow" under it, the "Journal" button of a day with a
   daily note, its entries as PlanningItemRow shows them — a task's box (`taskbox.h`, shared with
   Tasks), an event's colour or the entry's icon (a reminder's and an alarm's in their colour), the
   time, the title on two lines at most (done or past: muted, cancelled: struck out), where it is
   written ("Journal · 13 Oct", the page, an event's end, calendar and place), the kind of date as a
   chip in its variant's colours (none on a row narrower than 300 px) — or "Nothing planned." /
   "Only a journal entry.", and a separator. A header's click picks its day (CalendarView.showDay:
   the side panel follows), the "Journal" button opens the daily note, an entry's click opens it, a
   box toggles its task (the undo toast), a right-click on the box its TaskStatusMenu, on an entry
   with a token its date's PlanningTokenMenu. Keys: ↓ / ↑ from the selected day move the current
   one (a focus ring), Enter picks it. The list scrolls to the selected day (else today) when the
   range changes (`viewShowRow`). For screen readers: the days' headers buttons named by their
   date (", today"), the entries list items named as PlanningItemRow's, a task's box a checkbox.
   Tested by `tests/atrament/views/tst_atrament_agenda` (discs, every click's and right-click's
   request, the keys, the chips' colours and narrow rows, a day shown at the top, the model
   followed, the look's map) and the self-test `tst_views_qml_atrament_agenda`
   (qml/dev/AgendaAtramentSelfTest.qml: tomorrow's task ticked off in its file by its box, a day
   picked by its header, ↓ and Enter, the Journal button; `_narrow` at 1000 px, where the view is
   too narrow for the day panel beside it and a picked day opens its sheet over the agenda, closed
   before the next keys and clicks). Measured: a scroll step through 120 days
   of four entries 0.2 ms of scene, 0.6 ms with the CPU renderer (median; docs/PERFORMANCE.md
   "Atrament's views against M3"). Tab through the entries (2026-11-29): Tab / Shift+Tab go from
   the current (else the selected) day's first (last) entry through the next days' (the days
   before), one focus the current entry tracks (EntryRows' `focus`: a ring outside it, Enter opens
   it as a click), past the ends the key is not the agenda's and the days' focus is back; ↑ / ↓ go
   back to the days (tabThroughEntries). The tasks' and the agenda's roots one `keyedList`
   (modelrows.h). **Not yet**: touch's long press for the menus, Tab in the day panel.
4. **Calendar, the month** (2026-11-28; `src/app/views/atrament/monthview.h`,
   `qml/planning/CalendarMonthAtramentGrid.qml`, the same `viewsAtrament`; mouse UIs — touch UIs keep
   CalendarMonthGrid, whose swipe between months Atrament's grid has not yet). The 42 days of the
   CalendarModel as 6 weeks × 7 days filling the view: the weekday names (`weekdays` from
   DatesHelper, a weekend's faint), the ISO week numbers (a weekly note's in the accent; a click opens
   the week's note), each day's number on a disc (today's red, the selected day's dark, another
   month's faint), a daily note's book, the day's entries as pills in their variants' colours — open
   ones first, the time in bold in cells ≥ 104 px, a done one's check, a cancelled one's cross, an
   alarm's clock, a series' repeat, an event in its calendar's colour with its stripe — and "+N more"
   when they do not all fit (as many as the cell's height holds: `pillsFitting`), a narrow cell
   (< 72 px) an icon per kind of open entry in its colour. A click selects the day (the side panel
   follows), a double click opens its daily note, a pill's click its entry; the keys as
   CalendarMonthGrid's (← → ↑ ↓, Home, End, PageUp, PageDown, Enter, Ctrl+Enter) through
   `viewAction("move" / "previous" / "next" / "day" / "open")`, the selected day ringed while the grid
   has the focus. For screen readers: a table of cells named by their date, "today", their entries
   and a journal; pills buttons named by their time, title and state. Tested by
   `tests/atrament/views/tst_atrament_month` (the grid's geometry, names, discs, pills and "+N more",
   narrow cells' icons, every click and key, the look's map) and the self-test
   `tst_views_qml_atrament_month` (a click, →, PageDown / PageUp, a pill opening its entry).
   Measured: → with five entries a day and its frame 0.9 ms of scene, 1.8 ms with the CPU renderer
   (median; docs/PERFORMANCE.md "Atrament's views against M3"). **Not yet**: the swipe between
   months (touch), a pill's tooltip.
5. **Calendar, the week** (2026-11-28; `src/app/views/atrament/weekview.h`,
   `qml/planning/CalendarWeekAtramentGrid.qml`; mouse UIs as the month). Over the 7 columns each
   day's weekday and number on its disc (`calendarkeys.h`'s `dayDisc`, shared with the month) and its
   all-day entries as pills (three rows at most, the third "+N more", which selects the day); the
   corner's ISO week number opens the week's note. Under them the 24 hours in a scrolled area that
   opens at the week's first timed entry (CalendarModel.firstHour; applied once the hours are laid
   out), their lines and labels; the timed entries at their time — 45 minutes tall (at least two
   pills), an event as long as it lasts (to midnight without an end), side by side in their lanes,
   cascaded 6 px / 10 px in columns under 80 px (`timedRect`) — with a check or a cross when closed;
   the selected day's column tinted, a weekend's sunken, now's red line in today's column
   (DatesHelper.now). A column's or a head's click selects the day, a head's double click opens its
   note, an entry's click opens it, a right-click its date's menu (PlanningTokenMenu at the
   pointer); the keys as the month's (`gridKey`). Tested by `tests/atrament/views/tst_atrament_week`
   (heads, discs, tints, the scroll to the first entry kept within a week, entries' places and
   lanes, now's line, cascades, every click and the menu, the keys) and the self-test
   `tst_views_qml_atrament_week` (a head clicked, →, PageDown / PageUp, a double click opening the
   daily note). Measured: → with eight timed and three all-day entries a day and its frame 0.4 ms of
   scene, 1.2 ms with the CPU renderer (median; docs/PERFORMANCE.md "Atrament's views against M3").
   **Not yet**: the swipe between weeks (touch), now's line following the clock between redraws.
6. **Calendar, the day panel** (2026-11-28; `src/app/views/atrament/daypanelview.h`,
   `qml/planning/CalendarDayAtramentPanel.qml`; the side column with a mouse — the stacked panel
   under a phone's month and the day's sheet stay QML). The CalendarModel's selected day
   (`anchorDate`; its dayEntries(), dayHasJournal(), overdue and overdueCount by name): the relative
   word and the date, "Open journal" / "Write in journal", "Add task", "Add reminder", today's overdue
   tasks under a folding "Overdue" header (five at most, with their due dates, then "All N overdue
   in Tasks"), the day's entries under "Plan of the day" or "Nothing planned" and why. The entries
   are the agenda's rows: `planningrow.h`'s EntryRows, now shared by both. Tested by
   `tests/atrament/views/tst_atrament_daypanel` (today's and another day's panel, every click, the
   fold) and the month's self-test (the side column drawn by Atrament, the selected day's plan in
   it). **Not yet**: the phone's sheet and the stacked panel, the gate's measurements.
7. **Code mode's file view** (designed and built 2026-11-28; the first of "After the three views";
   `src/app/views/atrament/codelinesview.h`, `qml/codefiles/CodeFileAtramentLines.qml`, AtramentView
   kind `"codefile"` over the panel's `CodeFileDocument`): CodeFileView's ListView of lines drawn
   by Atrament, behind `viewsAtrament`. Each line a row of the monospace line's height (a uniform
   list: 50 000 lines lay out only what is shown): its number in the gutter, which stays at the
   view's left edge while the lines scroll sideways together (one horizontal offset; the gutter
   painted over the scrolled text), and the line's text in the document's colours — the
   highlighter's spans and the find's matches as **segments** (`CodeFileDocument::lineSegments`:
   the text with its tabs expanded, a colour, matched or not — the one source `lineHtml()` writes
   its StyledText from too, so nothing is parsed back from HTML), a line cut at `MaxLineLength`
   ending in "…". The marked line tinted, the selected lines (and their numbers) in the selection
   colour. Mouse and keys as CodeFileView's: a click selects a line, Shift+click extends, a drag over
   the numbers selects a range (the view scrolled at its edges), a right-click selects the line
   unless it is in the selection and asks for the line menu; Esc clears, Ctrl+C copies, Ctrl+F asks
   for the find bar. The selection stays CodeFileView's (its bar — Comment…, Copy, × — and its menu
   follow it), the view asking for changes through `viewAction` (below, "As built");
   `viewShowRow(line - 1)` shows a line (CodeFileView.showLine), the marked one from the look. The bar, the menu and the
   find bar stay QML over the view. For screen readers a list of lines, each named by its number
   and text. Tests: `tests/atrament/views/tst_atrament_codefile` over a `CodeFileDocument` of a
   temporary file (colours, the gutter fixed while scrolled sideways, a cut line, tabs, matches,
   the selection by click / Shift+click / a drag on the numbers, the marked line, the menu's
   point, the keys, the accessibility tree) and the self-test `tst_views_qml_atrament_codefile`
   in the files panel (real clicks and drags, the bar's Comment… with its range, Copy read back
   from the clipboard). Then the diff (`GitDiffView.qml`): the same rows with two gutters and the
   added / removed tints.
   **As built**: one writer for the selection — CodeFileView keeps `selFrom` / `selTo` /
   `markedLine` and gives them to the view with its look (`selFrom`, `selTo`, `marked`), so the
   panel's clearSelection() after a comment reaches the lines too; the view asks `"select"`
   {line, extend} (a click, Shift+click, a press on a number and each line a drag over the numbers
   reaches), `"menu"` {line, x, y} (on the press, as the other views' menus), `"clear"` (Esc),
   `"copy"`, `"find"`; CodeFileView.atramentAction() answers as its delegates and keys did. The
   sideways scroll is the view's own offset, moved by the wheel's x (Shift with a vertical wheel)
   and by a bar under the lines (a scroller as wide as the lines, synced in its prepaint); the
   numbers are drawn over the scrolled text. `currentRow()` / `revealRow()` give CodeFileView's
   topLine() / scrollTo() (a file read again keeps its place), `showRow()` its showLine(). Tests:
   `tst_atrament_codefile` (12 cases) and the self-test in the gallery (`--gallery --section
   codefile`, the file `tests/data/code/kalkulator.py`; ctest `tst_views_qml_atrament_codefile`:
   a click and the bar, Shift+click, the bar's Copy and Ctrl+C read back, a drag over the numbers,
   a right-click's menu, Esc, Ctrl+F, a line shown in the middle and marked, the first line in
   view). **Not yet**: the find bar's matches are drawn (their segments) but not scrolled to by the
   view itself (CodeFileView's showLine does), the diff.
   **Touch (built, 2026-11-30)**: the lines drawn by Atrament on touch UIs too (CodeFileView's
   `atrament` loses its `!Theme.touchUi`), a finger doing what it does on the ListView: a drag up or
   down scrolls the lines (the list's own scroll, flung), a tap on a line selects it alone (the bar
   shows: Comment…, Copy), a finger on the numbers selects from its line to the one it is over as
   it moves and never scrolls (the gutter's `claimTouchDrag`, as the MouseArea's
   `preventStealing`), a drag across moves the lines sideways — the numbers staying — once it is
   past the platform's slop, from there on (`SidewaysScroll`'s finger: `fingerDown` / `fingerMove`
   / `fingerUp`; a mouse never pans, it has the wheel and the bar), and its release selects nothing
   (`HorizontalSwipe::isSwipe`, the calendar's). No menu on touch, as the ListView's (its right
   click is a mouse's). Tests: `tst_atrament_codefile` (a tap, the numbers dragged without a
   scroll, a drag up scrolling, a drag across the text moving it sideways and selecting nothing, a
   mouse's drag across moving nothing) and the self-test's phone run
   `tst_views_qml_atrament_codefile_phone` (412 × 915, touch).

8. **Controls, for Settings** (design, 2026-11-28; the third of "After the three views" starts with
   its parts; `src/atrament/ui/controls.h`): SettingsView.qml is 103 setting rows of BSwitch,
   BSegmented, sliders, fields and buttons — before its rows move, Atrament gets the controls they
   hold, as free functions building a Div (the rest of the framework's style: no new element
   type), each its own accessibility node with keys, the pointer and a look of the theme's colours
   (`ControlLook`):
   * `switchControl(id, on, label, onChange)`: BSwitch's track (34 × 20, a finger's 40 × 24; on:
     the link colour, off: borderControl) and its knob at that end, with a check when on and a
     cross when off (WCAG 1.4.1: not the colour alone); a click, Space and Enter toggle
     (onChange(!on)); for screen readers a switch, `checked`, named by its label, its Click action.
   * `segmented(id, options, selected, label, onSelect)`: BSegmented's row of segments on the
     sunken band, the selected one raised; a click picks, ← / → move the choice (Home / End the
     first / last); for screen readers, as BSegmented's, a tab list named by its label of tabs, the
     selected one selected.
   * `slider(id, value, min, max, step, label, onChange)`: a track and its filled part, a 16 px
     thumb; a press on the track puts the value there and a drag moves it (steps kept, ends
     clamped); ← / → a step, PageUp / PageDown ten, Home / End the ends; for screen readers a
     slider with its range (`rangeValue`), Increment / Decrement / SetValue.
   The value is the caller's (one writer: the view's state, onChange asks); the slider's drag
   state is the element's own (`Window::elementState`, kept across frames while it is drawn),
   its track's bounds recorded by its prepaint for the press's value. Focus by the caller's
   `FocusHandle` (`.trackFocus`) — a row's keys go to its control. Tests:
   `tests/atrament/ui/tst_atrament_controls` (each control's look at both values, clicks, keys,
   the slider's press, drag, steps and clamps, the accessibility tree and its actions); the
   Atrament gallery's "Controls" section. Then the settings rows (label, description, control)
   and SettingsView's first section drawn by Atrament behind `viewsAtrament`.
   **Built** (2026-11-28): the three controls as designed; a switch's mark is two strokes
   (`strokePath`) in the track's colour; the slider's press puts the value under the pointer, its
   moves follow while the button is held (an `active` style keeps them coming outside it), each
   change asked only when the value changes. Tested by `tst_atrament_controls` (23 checks: the
   track's colours and the knob's side, the marks, clicks, Space / Enter, other keys ignored, a
   screen reader's Click; the tabs, a click, ← → Home End, nothing asked at an end or for the
   segment shown; the slider's fill and rail, a press, a drag past the end, the release, the keys,
   Increment / Decrement / SetValue on a step; the values under the pointer and the keys' choices
   as data). **Not yet**: disabled controls, the settings rows.

9. **Settings, the rows and the first section** (design, 2026-11-29;
   `src/app/views/atrament/settingsview.h`): SettingsView.qml's groups are SettingsGroup cards of
   ShellSettingRow rows (a title, a description, the controls at the end) and SettingSwitch rows
   (BSwitch with a description: the whole row is the switch). Their Atrament form is one view kind,
   `view: "settings"` (model-less: the look's map is all it is given), drawing one group:
   * **The data**: the look's `heading`, `note` and `rows`, parsed once where they enter
     (`SettingRow::fromMap`) into `SettingRow {key, title, description, control}` whose control is
     a `std::variant` — `SettingHeading` (no control: it titles the rows after it, no hairline
     below it, as ShellSettingDividers), `SettingSwitch {on}`, `SettingChoice {options, values,
     selected}` (BSegmented's model: `[{value, text}]`, `selected` the index of the row's `value`,
     −1 when none matches) and `SettingButton {text, icon, ghost}` — by the map's `kind` ("switch",
     "choice", "button"; any other kind a heading). A choice's value is the option's, so the host
     sets what it gave without a second list.
   * **The card**: the heading (Theme's heading text), the note (muted), a card (bgElevated,
     border, radius, 20 px padding; `compact`, Theme.compact: flat — no surface, border or padding)
     of the rows with a hairline between them and 16 px (compact 12) on each side of it.
   * **A row**: the text (the title as a label, the description muted and smaller, both wrapped)
     and the control at the end, centred on the text. The text's flex basis is the least it keeps
     beside the control — 180 px, or 40 % of the row when `compact` (ShellSettingRow's two rules) —,
     so a control that would leave it less wraps below it (the row's `flexWrap`), and a wrapped
     control grows to the row's width (the text's grow far larger: beside it the control keeps its
     size): a choice's segments share the row, as BSegmented's `fill` in a stacked row.
   * **A switch row** is `switchControl` with the description (the framework's switch gains one:
     drawn muted below its label, the node's description): a click anywhere on the row, Space and
     Enter toggle it. **A button row**: BButton's small button (an icon and text; framed, or a
     ghost's without a frame), a click, Space or Enter.
   * **Asked** as actions: `toggle` {key, on}, `choose` {key, value}, `click` {key}; the host sets
     the setting and gives the new rows (one writer: the host's state).
   * **Keys**: each control its focus (`trackFocus`; a press focuses it), Tab / Shift+Tab move to
     the next / previous control of the section (a ring on the focused one; the host asked to show
     its row: `reveal`); past the ends the key is not the view's.
   * **Its height** is the rows': the view tells it (`onContentHeight`, AtramentView's
     `contentHeight`, as the page's) so the QML page places the section among its other groups.
   * **Hosted**: SettingsView's "General" section (Language, the intro again) drawn by Atrament
     behind `viewsAtrament`, the QML group otherwise; the self-test
     `tst_views_qml_atrament_settings` picks English and Polski by clicks and keys, and finds the
     intro's button by its name.
   Tests: `tests/atrament/views/tst_atrament_settings` (the rows parsed — every kind, a value
   among none of the options, an unknown kind —, a row's text beside and below its control by
   width, the stacked choice's width, the hairlines, each action, Tab's order, the height told,
   the accessibility tree), the switch's description in `tst_atrament_controls`.
   **Built** (2026-11-29) as designed: the framework's switch has its description, the segmented
   choice's segments keep their words whole (as wide as the word, sharing what the band has beyond
   them; the selected one semibold, the others medium, as BSegmented); a view's height goes to
   AtramentView's `contentHeight` through `onContentHeight` for any view kind that has it (the
   page's hook, now shared); the General group drawn by Atrament matches the QML one to a pixel's
   height (322 px against 323 at 1000 × 700). Tested by `tst_atrament_settings` (15 functions) and
   `tst_views_qml_atrament_settings`. **Not yet**: the other sections (Appearance's swatches,
   sliders and font pickers; text fields as `TextInput`s), disabled controls, Tab out of the group
   into the QML rows around it, the touch UI's sheet of sections.
   **Next, Appearance** (design, 2026-11-29): its group needs three more things of the rows, the
   rest being General's kinds — so the data grows, not the layout:
   * a choice's options with an icon each (`{value, text, icon}`: Theme's System / Light / Dark
     with monitor, sun, moon), drawn before the word in the segment (`segmented` takes the icons as
     elements beside the words; a segment without one as now);
   * a **swatches** row (`kind: "swatches"`: `{options: [{value, colour, label, icon}], value}`):
     BColorSwatch's round buttons — 26 px, a 2-px ring in the text colour on the selected one and
     a check in black or white, whichever reads on the colour; `icon` instead of a colour ("plus"
     for "Custom…" without one) — wrapping onto even lines as ShellSettingRow's
     `evenWrapWidth` (the row's text above them when they wrap, as a wrapping group always stacks);
     a click asks `choose` {key, value}; ← / → move the selection; for screen readers a radio group
     named by the title, each a radio button named by its label;
   * a **ghost button row** at the group's end without a title ("Restore the default look…": a
     button kind with `ghost` and no title — its own row, no text column).
   Rows that QML shows only sometimes (the light background without the dark theme, the interface
   size where it is supported, the interface font where fonts can be chosen, density without a
   touch UI) are left out of `rows` by the host (its list is built from the same conditions); the
   colours of the swatches come from the host too (ThemePalette.accentSwatch per preset and theme).
   Tests: `tst_atrament_controls` (a segment's icon), `tst_atrament_settings` (swatches parsed,
   drawn, wrapped evenly, clicked, the keys, the radio group; the ghost row), the self-test (the
   theme picked Dark and back, an accent swatch).
   **Built** (2026-11-29): as designed, with one correction the screenshot against the QML group
   showed — beside the text the swatches take one line and the text keeps what they leave (as
   ShellSettingRow gives a wrapping group its width on wide windows; 180 px for the text had
   broken them 4 + 4); compact, below the text in even lines. SettingsView.qml builds Appearance's
   rows on the QML rows' own conditions (`appearanceRows()`), sets what they ask
   (`chooseSetting`, `clickSetting`; "Restore the default look…" back to its section through
   `resetLookRequested`), and its self-test `tst_views_qml_atrament_appearance` picks Dark and
   System by their segments (the light background's row gone and back), a swatch, Reduce motion by
   its row. **Not yet**: the other groups of Appearance's page (the layout — built since —, the
   theme pages). The segmented band as tall as BSegmented (2026-11-29: ControlLook.controlHeight,
   Theme.controlHeight — 34, dense 30, a finger's 44; bandAsTallAsTheTheme).
   **Then the Editor group** (2026-11-29): its rows are General's and Appearance's kinds but one —
   the font's choice has "Choose another font" beside it while a font of one's own is set: a row's
   `extra` {key, icon, label}, an icon-only button after its control. A switch's or a plain choice's
   key is now AppSettings' property itself (`toggle` and `choose` set it as given — a number stays
   one: the font size's 18), the rest named where it is more (the accent's "Custom…", the font's
   "Other…" and the font pickers, the dictionary). The preview stays QML, under the group's card.
   Self-test `tst_views_qml_atrament_editor_settings`. A control reached by Tab (or the host's
   revealRow) asks `reveal` {top, bottom}: SettingsView scrolls its page the least that shows that
   row (a group 1 900 px tall has rows below the window's edge, which Atrament does not draw).
   **Not yet**: the preview inside the card.
   **Next, the Layout group** (design, 2026-11-29): its switches and its "Edit as text…" button are
   kinds there are; three are new, each a row whose title and description stand above what it
   holds (as the QML group's title-only rows before them):
   * **checks** (`{options: [{value, text}], checked: [values]}`): the sidebar's entries as check
     boxes, two columns (compact: one); a click, Space or Enter asks `toggle` {key, value, on}. The
     check box is the framework's (`checkBox(id, checked, label, onChange, look)` in controls.h,
     beside the switch: a 16-px box, the fill colour and a check when checked, a check box for
     screen readers);
   * **order** (`{items: [{value, text, icon}]}`): the sidebar's sections top to bottom, each its
     number, icon and name with ↑ and ↓ (disabled at the ends: "Move %1 up" / "down"); a press asks
     `move` {key, value, by: −1 / +1}; for screen readers each a list item "1. Favorites";
   * **slots** (`{items: [{value, text, icon}]}`): the bottom navigation's five buttons in equal
     columns (5; compact 3), each its view's icon and name ("Button %1: %2" for screen readers); a
     click asks `slot` {key, index, x, y} — the button's bottom-left in the group, where the host
     opens its menu of views.
   SettingsView.qml builds the rows (`layoutRows()`) and does what they ask (AppSettings'
   setSidebarItemShown, moveSidebarSection, the slot menu at the point). Tests:
   `tst_atrament_controls` (the check box), `tst_atrament_settings` (each kind parsed, drawn,
   asked, the ends' disabled buttons, the columns), a self-test of the Layout group (an entry hidden
   and shown, a section moved, a slot's menu opened).
   **Built** (2026-11-29) as designed, but: the check boxes may be given by the ones not checked
   (`unchecked`: the sidebar's hidden entries are what the settings keep), a slot's menu opens at
   the pointer, and Tab passes over these rows (several controls each: not yet one at a time).
   The actions that name a place in the group (`reveal`, `slot`) go to SettingsView.groupAction()
   with the group itself: the Layout group lies below Appearance's on the same page, and a row to
   show is shown in its own group's place. `tst_views_qml_atrament_layout`; the check boxes' size
   and lines as BCheckBox's (18 px, 36 px apart) from a screenshot against the QML group.
   **Next, text fields** (design, 2026-11-29; the Notebook section's ConfigFields, a kind most
   sections have): `kind: "field"` {text, placeholder, icon, error} — an Atrament `TextInput` in
   BTextField's frame at the row's end (its leading icon inside; compact or squeezed: below the
   words, as ShellSettingRow stacks a text field always on compact windows), the host's `text`
   put into it while it is not being edited (a change made on another device shows; never told
   back). Editing finishes — Enter, or the focus gone elsewhere — with `edit` {key, text} when the
   text is not the host's; Esc puts the host's text back. `error` (the host's: the config refused
   the value) frames it in the danger colour with the words below it. One `TextInput` entity per
   field row, kept by the row's key while the rows change.
   **Built** (2026-11-29, the view; the Notebook section not hosted yet): as designed — the field's
   focus is the row's (Tab to it, out of it: told), the commit after the frame that saw the focus
   go (`App::defer`: what the host does with it is no change in the middle of a frame).
   `tst_atrament_settings` (fieldEditedAndTold, fieldFollowsTheHostWhileNotEdited, fieldError,
   clickMovesBetweenFields). Then the Notebook group hosted: SettingsView's vaultRows() (the
   notebook's config as "config:<name>" keys: a field's edit or a choice saved through
   Workspace.setConfig, a refused value the field's error from `configErrors`), the reminder time's
   clock as the field's extra button (its dialog the section's), the warnings QML under the card;
   self-test `tst_views_qml_atrament_notebook_settings` (a folder typed and saved, a refused file
   name format's error, the new pages' mode).
   **Next, the Reminders group** (design, 2026-11-29): its rows need two things more —
   * a row's **extras** (the one `extra` grown into a list): buttons after its control, each an
     icon-only square (`{key, icon, label}`, as "Choose another font") or BButton's small framed
     button (`{key, text, icon}`) — the sound's "Choose ringtone…" and "Play sample" after its
     choice, the system settings' "Reminders" and "Alarms"; a click asks `click` {key, x, y} (the
     pointer: a menu of sounds opens there);
   * a **badge** kind (`{text, tone: "success" | "warning"}`): BBadge's pill at the row's end
     (the permission's "Allowed" / "Not allowed"), its extras after it ("Allow").
   A switch row gets its `icon` before its words (BSwitch's iconName: the bell); a choice can be
   `disabled` (the background check while reminders are off: drawn faded, asking nothing).
   **Built** (2026-11-29, the view; the section not hosted yet): `extras` (with `extra` still read
   as one), the badge, a switch's icon (the framework's switchControl takes a leading element), a
   disabled choice. `tst_atrament_settings` (extrasAfterTheControl, badgeRow, switchWithAnIcon,
   disabledChoiceAsksNothing; 44 checks). Then the Reminders group hosted: its rows from
   SettingsView's Reminders section (a permission's badge with "Allow", the sounds' modes with
   "Choose ringtone…" and "Play sample" after them, the system settings' "Reminders" and "Alarms",
   Android's background check faded while reminders are off); a choice tells `choose` {key, value,
   x, y} and a button `click` {key, x, y} with the pointer, so the sounds' modes and ringtones go to
   two ReminderSoundSettings not shown (`selectModeAt`, `chooseSoundAt`: their menu of sounds opens
   at the pointer, the sample plays); self-test `tst_views_qml_atrament_reminder_settings` (the
   switch by its row, the snooze's 10 min, the sound's first mode).
   **Next, the Application section** (design, 2026-11-29): its four groups — Performance,
   Application, Browser extension (Web Clipper), For developers — each a SettingsAtramentGroup, the
   last two only where they are (`WebClipperSetup.available`, `remoteControl.available`). They need:
   * a button's **`variant`** — BButton's `"secondary"` (framed, the default), `"ghost"`,
     `"primary"` (the accent's fill, `primary` / `onPrimary` of the look, its hover and press) — in
     place of the `ghost` flag, for a row's button and an extra with words alike (one enum: a ghost
     primary cannot be written);
   * a **disabled switch** (the tray's switch without a tray, "Start when you sign in" in a separate
     profile): faded, asking nothing, as a disabled choice;
   * the Web Clipper's browsers as rows (their badge "Connected" / "Broken", none: words only) and
     its buttons as a title-less button row with extras ("Connect browsers" primary until one is
     connected, "Disconnect" and "How to install the extension" ghost). The clipper's message and
     the remote control's status stay QML under the card, as the Notebook group's warnings.
   **Built** (2026-11-29): the variants (`buttonTone`: fill, frame, hover, press, words; a button
   alone or a ghost keeps its width, a framed one beside words fills what they leave), the
   disabled switch, the look's primary, error and badge colours from Theme; SettingsView's
   appAtramentSection with its four groups (the browsers' rows made backwards, recursively: a
   list held across a call does not compile), switches that are no AppSettings property set where
   they live (`toggleSetting`). Each group of every section is now hosted by one
   SettingsAtramentSlot (the group loaded by its file while `active`, its heading, note and rows,
   its dev self-test). `tst_atrament_settings` (buttonVariants, extraVariants,
   disabledSwitchAsksNothing, a framed button alone keeping its width; 47 functions), self-test
   `tst_views_qml_atrament_app_settings` (Detailed log by its row, the tray's switch asking nothing
   without a tray, the event log's Open showing the log).
   **Next, the Privacy section** (design, 2026-11-29): ShellPrivacySettings' three groups — App
   lock, Encrypted notes, Privacy policy — as slots in the section itself (`atrament`, set by
   SettingsView), the section their host: a slot's group asks whatever its `settingsView` is, so
   the section answers `groupAction` and `atramentSettingsAction` with its own logic (the PIN
   dialog, AppLock, Workspace.encryption) and no row of it moves into SettingsView. One kind more:
   a **disabled button** ("Use the phone's lock" without a screen lock, "Lock" with nothing
   unlocked): faded, asking nothing, as a disabled choice or switch.
   **Built** (2026-11-29) as designed; the section's settings by explicit setters (a var value
   passed after a call does not compile). `tst_atrament_settings` (disabledButtonAsksNothing),
   self-test `tst_views_qml_atrament_privacy_settings` ("Set a PIN…" opening the PIN dialog, the
   encrypted notes' 5 min, "Remember passwords" by its row).
   Then Search by meaning (ShellSemanticSettings, hosting its own slot as Privacy does): one kind
   more, a row's **`progress`** (0–1: a bar under the row, BProgressBar's 4-px track on the band, its
   share in the accent — the model's download), and words-only rows (`"text"`) told from headings
   (a hairline after them; a heading titles the rows after it). `tst_atrament_settings`
   (wordsRowsHaveHairlines, progressBelowTheRow; 50 functions); no self-test (each action downloads
   or opens a page): a screenshot checked. Then a row's **`busy`**: BSpinner at its end while the
   notebook is read by meaning — the editor's `paintSpinner` moved into the framework
   (`ui/controls.h`, the platform's clock), the view drawn again every 33 ms while a row is busy and
   asking for nothing otherwise (busyRowSpins).
   Then Automation's first card (ShellAutomationSettings hosting it as Privacy does: what links
   without the key may do, the key with Show / Copy / New key / Remove, the browser's links); the
   link builder (chips, fields without titles, the link in mono) stays QML under it — a form, not
   rows. Self-test `tst_views_qml_atrament_automation_settings` ("Only open", "Create a key",
   "Show").
   Then Backups (ShellBackupSettings hosting two groups): the settings (the last backup and
   "Create a backup now", a problem in the danger tone, what runs with its progress and Stop, the
   schedule, how many are kept, the folder with "Use the default" and "Open") and the saved backups
   (words rows, each with Restore / Download or Share / Delete as icon-only extras, the same on
   every row: an extra's click tells its row's key, `click` {key, row, x, y}; Restore and Delete
   faded while a backup runs — an extra can be `disabled`; "Restore from a file…" last); words rows
   take extras and a `tone: "danger"`. The confirmations stay QML. Self-test
   `tst_views_qml_atrament_backup_settings` (a backup made and listed, "Every week"). Then Sync's
   first card (SyncSettings hosting it: Syncthing's badge, the phone's folder, Nextcloud with "Sync
   now" turning while it syncs, conflicts, the event log, the sync center); the deletion guard, the
   Nextcloud form and the encryption card stay QML. Self-test `tst_views_qml_atrament_sync_settings`.
   Then the search in attachments (AttachmentSettings hosting its card: the search, OCR — faded
   where this device cannot recognize text, saying why —, its languages as check boxes where several
   are installed and "Automatic" after them when chosen by hand, what this notebook holds with
   BSpinner while it reads and Pause / Resume at its end, the device's cache with "Clear" behind its
   confirmation). Self-test `tst_views_qml_atrament_search_settings`.
   **Next, Keyboard shortcuts** (design, 2026-11-29): its card of commands drawn by Atrament
   (ShellShortcutSettings hosting it), the Vim switch, the search field, the recorder and "Restore
   all" staying QML above it. One kind more, **`keys`** (`{keys: ["Ctrl", "K"], none}`): BKbd's key
   caps at the row's end (18 px, the card's fill, a frame), `none` muted when there are none. A
   command's row: its title, "Default: …" when changed, its keys, then Change (Cancel while
   recording it), "No shortcut" (×) and "Restore the default" (↺) as extras — the same few lists on
   every row, the click telling the row (`shortcut:<action>`); while recording, why the key cannot
   be its shortcut as a words row in the danger tone (a conflict's with "Assign here").
   **Built** (2026-11-29) as designed: the rows made backwards from ShortcutMap.entries, their keys
   split at once by `TextHelper.shortcutKeysOf` (read by index where each row is made). Of
   Settings' sections only Extensions (its AI groups) stays QML. `tst_atrament_settings` (keyCaps),
   `tst_ui_helpers` (shortcutKeysOf), self-test `tst_views_qml_atrament_shortcut_settings` (a
   command without a shortcut, Change recording, Ctrl+Alt+Shift+J becoming its shortcut).
   **Next, Extensions** (design, 2026-11-29; the AI's groups free now): group by group in
   SettingsView, first the Extensions group (notifications, habits, the gym, flashcards and their
   notebook settings, each built-in extension's code). Its rows need one kind more: a **multi-line
   field** (`multiline: true`: the cloze patterns, one a line) — a TextInput of several lines below
   the words, as wide as the row, at least 64 px; Enter breaks a line, the edit is told when the
   focus leaves it. A pair of fields in one QML row (the separators) becomes two rows of their own.
   **Built** (2026-11-29): the Extensions group (`extensionsRows()`: 32 rows with flashcards on; a
   built-in extension's code as a button row with Restore and Settings after it; the FSRS fit with
   "Use the defaults"; the notebook's flashcard settings saved by key, a refusal the field's error)
   and the multi-line field. `tst_atrament_settings` (multilineField: below the words, Enter breaks a
   line, the edit told when the focus leaves; the fields' heights), self-test
   `tst_views_qml_atrament_extension_settings` (Habits by its row with its code's row, the notes'
   base ease typed and saved). The AI groups next. **Next, the AI group** (design): its rows need a
   **password field** (the API key) — and Atrament's TextInput drew a password in plain text (only
   screen readers heard dots): the input itself now draws a dot per character for
   `InputHandler::Purpose::Password`, never copies or cuts it, tells the keyboard it is a password;
   a password field of Settings empties once its edit is told — and a row's button telling the
   pointer's place (the default partner's menu opens there).
   **Built** (2026-11-29): the AI group (`aiRows()`: the assistant and its code, the provider, then
   the model on this device — its files with the download's progress, its name or licence, models
   of one's own with "Use" or "In use" — or the API's key, model and address, then the check
   turning while it asks and the chat's settings), made from the end (the head inserted before the
   models of one's own and the rows after them); its words, choices, partner menu and pickers
   moved out of the QML group into SettingsView, shared by both. Self-test
   `tst_views_qml_atrament_ai_settings` (the OpenAI-compatible provider, a model's name typed and
   saved, the chat's notifications never; no key typed: it would reach the device's key store).

10. **Code mode's diff** (design, 2026-11-29; the rest of "After the three views" 1;
    `src/app/views/atrament/diffview.h`): GitDiffView.qml's `ListView` of RowLoader delegates (a
    hunk's header with its Stage / Unstage / Discard / Revert, "N unchanged lines", a unified or a
    split line) drawn by Atrament behind `viewsAtrament`; the find bar, the comment bar and the
    empty state stay QML around it, as Search's field did first.
    * **The data**: `CodeGit.diffRows` as the look's `rows`, parsed where they enter into
      `DiffRow {kind, hunk, oldNo, newNo, line, leftLine, rightLine, segs, leftSegs, rightSegs,
      hiddenLines, oldFirst, oldLast, newFirst, newLast}` — `kind` an enum (hunk, equal, delete,
      insert, change, skip; another word: equal), the segments `{text, changed}` — and parsed
      again only when the list is another one (QList's shared data compared first: a new
      selection or match does not parse 5 000 rows again). The view's state comes with the look
      too (one writer, GitDiffView): `split`, `wrap`, the selection's first and last rows, the
      current match's row, the query, which hunk actions the file allows.
    * **The rows** as a measured list (`MeasuredList`: a wrapped line is as tall as its lines, a
      row measured only when shown, the list's heights kept while the rows stay): a hunk row on
      the sunken band (its header muted and mono, its actions as ghost buttons at its end), a skip
      row (the fold icon and "%n unchanged line(s)", hover tint), a unified row (two gutters of
      numbers, − / + in the delete / insert colour, the line on the delete / add tint) and a split
      row (each half its gutter and line; an inserted line's left half and a deleted one's right
      sunken; a hairline between). Changed words on the strong tint, the query's occurrences on
      Theme.mark — from the segments and the query directly, no HTML; the current match's row on
      Theme.mark; selected rows under the selection tint. Not wrapped and unified: the lines scroll
      sideways together (the code view's `scrollX`), split ones elide.
    * **Asked** as actions: `select` {row, extend} (a click, Shift+click; a touch's long press
      extends), `hunk` {action, first, last} (the header's buttons: the lines as the QML's —
      stage, discard, revert the new side's, unstage the old side's), `expand` {} (a skip row),
      `escape` {} (Esc), `find` {} (Ctrl+F). GitDiffView keeps doing what its delegates' signals
      did; `viewShowRow(row)` puts a match in the middle.
    * **For screen readers**: a list of rows; a unified line "Removed: …" / "Added: …" / the line,
      a split one "Before: %1. After: %2", a hunk its header with its buttons, a skip row a button.
    Tests: `tests/atrament/views/tst_atrament_diff` (the rows parsed and kept while the list is the
    same, each kind's look in both layouts, the words and the query marked, wrapped heights, the
    sideways scroll, every action, the accessibility tree); the self-test
    `tst_views_qml_atrament_diff` over a repository with a change (a hunk staged by its button, a
    skip row expanding, lines selected and the comment bar shown, a match shown).
    **Built** (2026-11-29) as designed, in the gallery's "gitdiff" section for its self-test (a
    hunk's Stage asking for lines 2–3, a click and a Shift+click selecting, Esc, the unchanged lines
    shown, Ctrl+F and a match shown in the rows; `tst_views_qml_atrament_diff`); a line is as tall as
    GitDiffView's (the mono font's height × 1.15, given in px: a factor of the pixel size made the
    rows 22 px against the QML's 25), a hunk's buttons in BButton's small text. Tested by
    `tst_atrament_diff` (19 functions). **Not yet**: the stacked, not wrapped lines' sideways scroll
    (cut at the row's end), Tab through a hunk's buttons, the split rows' elision mark.
    **Next, the sideways scroll** (design, 2026-11-29): the code view's (its offset clamped to
    what the content leaves, the wheel's x and Shift's vertical wheel, the bar under the lines
    whose drag moves them and which the wheel moves) taken out into `SidewaysScroll`
    (`views/atrament/sideways.h`), a member of each view, so the diff's unified lines not wrapped
    scroll the same way: the content as wide as both gutters, the sign and the widest unified line
    (its columns counted where the rows are parsed); each line's text moved left by the offset
    inside its clipped part, the numbers staying; wrapped or split, no offset and no bar.
    **Built** (2026-11-29) as designed; a split half not wrapped cuts its line at its end.
    `tst_atrament_diff` (sidewaysScroll: glyph by glyph 120 px left, the numbers where they were,
    Shift's wheel up to the widest line's end, the bar's thumb; noSidewaysScrollWrappedOrSplit),
    `tst_atrament_codefile` (sidewaysScrollAlone; the bar's drag drawn at once). Then Tab and
    Shift+Tab through the hunks' buttons (each its focus, made with the rows; a hunk out of view
    shown; Enter or Space presses the focused one, a ring outside it; past the ends the key is
    not the view's): tabThroughHunkButtons. **Not yet**: the split rows' elision mark.
    **Touch, sideways** (2026-11-30): a finger's drag across the unified lines not wrapped moves
    them as the code view's (`SidewaysScroll`'s finger, from the platform's slop on, the numbers
    staying); a drag across that ends over a line, a hunk's button or the unchanged lines' fold
    selects, stages or unfolds nothing (`fingerPanned`, swipe.h), a tap does.
    `tst_atrament_diff` (fingerAcrossMovesTheLines, fingerDragsPressNothing).
    **Next, the elision mark** (design, 2026-11-29): CSS's `white-space: nowrap; text-overflow:
    ellipsis` — a text not wrapping whose lines are clamped (`whitespaceNowrap().lineClamp(n)`)
    ends each line wider than its box with "…" where it is cut: `ParagraphStyle::ellipsisWidth` (the
    box's width, given by the element in prepaint, in the layout cache's key) cuts each such line
    as maxLines cuts the last one (by whole graphemes, no spaces before the mark, the mark in the
    font of the text before it, the text left out at the cut for carets and hit tests); a split
    diff's half uses it.
    **Built** (2026-11-29): `TextLayout::Builder::truncate` / `cutLine` (out of `wrap`, which
    keeps the rest), the width in the cache's key, the element's box as `ellipsisWidth` and
    `alignWidth` while it cuts (laid out again for another width only); a split half's text is a
    column's child (as wide as its part) clamped to one line. Tests: `tst_atrament_text_layout`
    (ellipsisWidth: one line, a word longer than the box, lines of their own, right-aligned),
    `tst_atrament_align` (nowrapCutAtItsBox), `tst_atrament_diff` (a split line ends with "…" inside
    its half).

11. **The AI chat's transcript** (design, 2026-11-29; "After the three views" 2): ChatView.qml's
    `ListView chatMessages` — one delegate per ChatMessageModel row (a day's header, the "not sent"
    rule, a flagged line, a sub-conversation's header, the work log, the bubble with its pictures,
    its text and its drawings, the time) and its footer (the turn's changes, the live answer with
    its thoughts, the speed, the live tool calls, the status, a question's card, a secret's card, a
    failure, a held turn, the waiting messages) — drawn by Atrament behind `viewsAtrament`, in
    slices, each its own self-test, the QML list staying for whatever is not drawn yet:
    * **The data**: a message's Markdown (the model's `markdown` role, not its HTML) parsed where
      it enters into **blocks** (`views/atrament/chatblocks.h`, pure, the tests'): a paragraph, a
      heading, a list item (its depth and marker), a quote, a code block (its language, its
      lines), a rule, a table (its grid: `tablelayout.h`), a drawing (a chart, a diagram, a
      formula: the segment it is) — each text one `markdown::RenderedText` (the editor's
      `InlineRenderer::renderBlockRuns`, drawn by `renderedSpans`, its links `renderedLinks`).
      Parsed again only when a row's `markdown` is another one (rows are matched by `number`).
    * **The list**: a measured list over ChatMessageModel (ModelRows), the user's bubbles right on
      the accent, the AI's left framed, a day's header above its first, the time under, pictures as
      thumbnails (PictureCache), a not-sent message faded; anchored at its end while it follows
      (`following`), the anchor kept when one scrolls up.
    * **The live answer** as the list's last row: the settled part's blocks measured once, the tail
      re-measured per token batch (the roadmap's "one row measured again per token batch").
    * **Asked** as actions: `link` {href} (the QML's followLink), `menu` {row, x, y} (the message's
      BMenu at the pointer), `picture` {path}, `drawing` {row, index} (opened large), `copy` {text}
      (a selection's); the cards (a question, a failure, a secret) are their own slice after.
    * **Selection**: a message's text selectable by drag (the TextLayout's ranges), Ctrl+C its text.
    First slice: the blocks (`tst_atrament_chatblocks`), then the list of messages without the
    footer (a self-test over the demo's AI conversation: a message's text drawn, a link followed, the
    menu at the pointer).
    **Built** (2026-11-29), the first two slices: the blocks (a table's cells rendered, each column's
    alignment and share of the width: its longest cell's characters, 4…40), then
    `views/atrament/chattranscript.h` — ChatTranscriptView over ChatMessageModel's roles, a message's
    blocks parsed with the model's own RenderContext (`messageContext()`: links resolved in the
    notebook) and kept by its number until its Markdown or rendering changes; the bubble as wide as
    its text (at most 82 % / 92 % of the row, 720 px), the day, the "not sent" rule, a flagged
    answer's line (Show / Fold), a sub-conversation's header, the time; tables as grids (Table, Row,
    ColumnHeader, Cell for screen readers); a right-click asks for the menu on the button's
    release (a menu opened on the press takes the release as a click on its item) with what it shows
    (whose, its mark) and does (its number and line), a long press on a touch screen.
    `ListHandle::scrollToEnd()` (new): the next frame shows the list's end and keeps it while rows
    come, until a scroll — a conversation opens there (again for another one: the look's
    `conversation`). Hosted by `qml/views/ChatAtramentList.qml` behind `--atrament-chat` only: the
    footer is not drawn yet. The message's menu is one component, `ChatMessageMenu.qml`, both lists'.
    Tests: `tst_atrament_chatblocks` (tableCells), `tst_atrament_chattranscript` (27: sides, widths
    and an empty bubble's, blocks, headings by size, a table's grid and alignment, list nesting
    and spacing, a rule, links (the first of many), the menu on release and a long press, faded
    and ruled, folded, a sub-conversation, parsed once, from its end — rows coming later too —,
    the middle, framed, the time on its side, the day centred, the look; mutation testing found
    three layout bugs on the way: a text in a row box is as wide as its words, so alignment needs
    a column), `tst_atrament_list`
    (scrollToEnd), the self-test `tst_views_qml_atrament_chat` (a conversation written into the demo:
    the bubbles on their sides, the answer's blocks, its menu at the pointer, its link opening the
    page — the chat view goes then, the self-test with it: its last check is made as it is destroyed).
    **Not yet**: the footer (the live answer as the last row, the cards), pictures, drawings, the work
    log, selection.
    **Next, the footer hosted** (design, 2026-11-29): the list's footer — ChatView's footer column
    (the turn's changes, the answer being written with its thoughts and tool calls, the status, a
    question's, a secret's and a failure's cards, a held turn, the waiting messages) — stays QML for
    now, placed by Atrament as the editor's page places its header and footer: AtramentView's
    `footer` item, for a view other than the editor, is the view's list's footer — the view reserves
    the item's height there (`setFooterHeight`, told by AtramentView whenever the item's implicit
    height changes: a frame drawn at once) and records where the footer was laid out (part
    "footer", row −1); after each frame AtramentView puts the item there (its x, y and width, in the
    same polish: it scrolls with the list), hidden while the footer is not laid out. The list kept
    at its end keeps the footer's bottom at the view's bottom as it grows (the answer being written),
    and a scroll up leaves it. The pointer and keys over the footer are the QML item's (it lies above
    Atrament's surface); the wheel goes on to the list. ChatView's footer becomes a Component both
    lists use (the ListView's `footer`, the Atrament list's item). With it the chat drawn by Atrament
    lacks only pictures, drawings, the work log and selection: then `viewsAtrament` draws it.
    **Built** (2026-11-30) as designed: `ChatTranscriptView::setFooterHeight` (the list's footer: a
    box of that height inside the side margins, the part "footer" of row −1, then the last gap),
    AtramentView's `tellViewFooterHeight` / `placeViewFooter` (atramentviews.cpp; the item's
    `heightChanged` told, the item put on the part after each frame, hidden while it is not laid
    out), ChatView's footer a Component (`chatFooter`: the ListView's `footer`, or made by
    ChatAtramentList and set as its `footer`; as wide as a message: `footerWidth`). Tests:
    `tst_atrament_chattranscript` footerReserved (its room under the last message, its bottom at the
    view's while it grows at the end, scrolled up its growth moving nothing), the self-test (the
    footer placed under the last message, as wide as a message).
    **Next, pictures** (design, 2026-11-30): a message's pictures (the model's `pictures` URLs and
    `picturePaths`) above its text as ChatView draws them — one as wide as the bubble allows (at
    most 280 px), several two to a line, each as tall as its picture's shape allows up to ¾ of its
    width, cropped to fill (`ObjectFit::Cover`), the corners of the bubble's inner radius —, decoded
    by the editor's PictureCache at the size shown (a placeholder on the sunken ground meanwhile;
    the cache's `changed` draws the view again), a click asking `picture {path}` (ChatView opens the
    page), each an Image for screen readers ("Picture <path>"). The bubble's width counts them (as
    wide as the widest of its text and its pictures).
    **Built** (2026-11-30) as designed (the view subscribes to the shared PictureCache and holds the
    pictures of its last two frames); on the way the bubble's frame moved into an overlay over its
    edge, as ChatView's Rectangle draws its border: the bubble is its text and padding wide, the
    frame taking no room (it was 2 px wider than ChatView's). Tests: picturesAboveTheText (280 px,
    as tall as its 2 : 1 shape once read, painted, two side by side half as wide, a click asking
    `picture`), bubblePaddingAndSpacing at ChatView's offsets.
    **Next, selection** (design, 2026-11-30): a message's text selected by the mouse as ChatView's
    BRichText does — within one message, across its blocks: the selection is the message's row
    and two places in it, each a text block's index (a paragraph, a heading, an item, a quote,
    code; a table's cells are not selectable yet) and a UTF-16 offset in that block's text. A
    press on a bubble's text puts the anchor where the pointer is (each block's text laid out with
    a TextLayoutHandle, kept per row and block for the frame: its offsetAt); a drag past the slop
    moves the other end (a point between blocks or beyond the text: the nearest block by y, its
    start or end); a press that does not move is a click (a link followed, the selection gone). The
    selected range of each block between the ends is a span with the selection's ground over the
    rendered text. Ctrl+C copies the selected text (the blocks' rendered text, joined by new
    lines) to the clipboard (App::writeToClipboard); Esc and a click elsewhere clear it; the menu
    opened on the selected message says "Copy selection" and copies it. The view takes the
    keyboard (a focus handle) when its text is pressed. Touch: the menu's "Select text" selects the
    whole message (handles later).
    **Built** (2026-11-30), the mouse's part: ChatTextPlace / ChatSelection (rangeIn: a block's
    selected range) and chatSelectedText (pure), each text block's layout kept per row and block
    for the frame (one handle a text: the first link's part shares it), the press on a bubble, the
    drag over the view (its root's mouse move and release), a click — a link's too — clearing it,
    Ctrl+C through App::writeToClipboard, Esc, the menu's `selected` (ChatAtramentList's Copy copies
    it through ChatView.copyText). Tests: dragSelectsAndCopies, selectionAcrossBlocks,
    clickClearsTheSelection, menuOnTheSelection. Left: touch (Select text and handles), a table's
    cells, a selection across messages.
    **Next, the parts of a message still QML** (design, 2026-11-30): a message's work log
    (ChatActivity: "Worked for …", its tool calls and plan, kept on the device) and a message with
    drawings (ChatSegments: its text and its charts, diagrams and formulas) stay QML for now,
    placed by Atrament in the message's row as the page places its foreign rows ("Rows Atrament
    does not draw yet"), so the chat drawn by Atrament lacks nothing the QML list shows and can
    become `viewsAtrament`'s:
    * **The view** keeps, per message (by its number), the heights the host told for its hosted
      parts — `worklog` (a box above the bubble, as wide as the row's bubble may be) and `drawings`
      (the bubble's content, in place of its blocks, when the model's `segments` role is not empty;
      as wide as the bubble may be) —, draws a box of that height for each (none while the height
      is 0: a message without a work log), aria-hidden (the item's nodes are Qt Quick's), and
      records where the frame laid each out: `hostedParts()` — {row, number, part, bounds} of the
      last frame. `setPartHeight(number, part, px)` draws the next frame.
    * **AtramentView**, for a view with hosted parts and a `partDelegate` (a QQmlComponent: its
      required properties `row`, `number`, `part`), after each frame: an item per hosted part
      painted (kept by number and part, made once), put on its box (x, y, width); its height told
      back as it changes; the items of parts not painted for two frames hidden, and gone once far
      away (more than a screen of rows: ModelRows' rows around the view). The pointer and keys over
      an item are its own (a tool call's fold, a drawing's click); the wheel goes to the list.
    * **ChatAtramentList's delegate** shows ChatActivity for `worklog` (the work log read from
      ChatView by the message's number) and ChatSegments for `drawings` (the row's `segments`);
      its height is the component's.
    Tests: the view's boxes and recorded parts (heights told, none at 0, the drawings in the
    bubble's place, parts of rows not shown not recorded); the self-test: a work log written into
    the device's state and a conversation with a chart — the work log above the answer, the chart
    in its bubble, a click on the work log folding it open.
    **Built** (2026-11-30): `ChatTranscriptView::hostedParts()` / `setPartSize` (a box the item's
    size, aria-hidden, recorded in prepaint; the drawings as wide as told, at most the bubble's
    inside; sizes kept by number, forgotten with their message or another conversation; the work
    log at most `workLogMaxWidth`, a look field), AtramentView's `placeViewParts` / `makeViewPart`
    (atramentviews.cpp: an item of `delegate` with `row`, `number`, `part`, its implicit size told
    back, hidden while not painted, deleted 120 frames after), ChatAtramentList's delegate
    (ChatActivity from WorkspaceChats.workLog, ChatSegments from ChatMessageModel::segmentsAt).
    Tests: workLogHostedAboveTheBubble, drawingsHostedInTheBubble, hostedPartsOfRowsShownOnly; the
    self-test with a formula's answer (ChatSegments inside its bubble); the work log's own
    self-test needs a turn's log on the device — not yet. On the way, comparing screenshots of the
    two chats (desktop and phone) found a bubble taller than its text under a table: Atrament's
    layout measured a shrink-to-fit column's height with its children at their own widths, so a
    table of basis-0 cells narrower than the bubble wrapped there; the engine now lays such a
    column out again at the width it found (as browsers do: `tst_atrament_layout`
    fitContentItemWithBrittleCells, the chat's tableInANarrowBubble).

12. **The shell** (design, 2026-11-30; "After the three views" 4; M4's gate needs it): the window's
    frame around the views — `AppShell.qml` with its rail (`ShellRail`), sidebar (`ShellSidebar`:
    the notebook's tree), top bar (`ShellTopBar`), tabs (`ShellTabBar`, `ShellTabPane`), status bar
    (`ShellStatusBar`), the phone's bottom navigation (`ShellBottomNav`) and drawer
    (`ShellContextDrawer`), the toasts, the command palette, the side panel —, drawn by Atrament in
    slices behind `viewsAtrament`, each its own self-test on the desktop and on the phone, the
    shell's QML staying for what is not drawn yet:
    * **Slices, smallest first**: (1) the bottom navigation (the phone's floating capsule: its
      views, the extensions' buttons that fit, the current one an accent pill with its name; a
      model-less kind `"bottomnav"`, its items in the look, `open {id}` asked), (2) the rail and the
      status bar, (3) the toasts (a queue drawn over the views, their action and timeout), (4) the
      top bar and the tabs, (5) the sidebar's tree (a measured list over the page tree's model,
      folding, drag to move, the context menu asked), (6) the command palette (a TextInput over
      the palette's model), (7) the root: AppShell's layout as one Atrament view whose views are
      hosted QML items (a view's rectangle, as the chat's footer is placed) until each is
      Atrament's — the window's root then the app entry's (M4: `makeApp` / `openApp`).
    * **Looks from the tokens** from the first slice ("Looks from the theme's tokens"): the shell is
      where the design remake shows first.
    * **Fidelity**: each slice compared with its QML by screenshots at 1280 × 800 and 412 × 915
      (touch) before it is done; the design skills' critique and audit (native for the phone) on
      them.
    * **Built, slice 1** (2026-11-30): `views/atrament/bottomnav.h` (`BottomNavView`, the kind
      `"bottomnav"`, no model) draws ShellBottomNav's capsule from the look's `items` — made by
      ShellBottomNav itself (`viewItems`: its views' tabs, then the extensions' buttons that fit,
      the same list its QML Repeater shows) —, its sizes named in `BottomNavLook` over the theme's
      tokens; a tap asks `open {id, current}` or `activate {extension, id}`, which ShellBottomNav's
      `atramentAction` sends where its own buttons do; the bar's height (capsule, margins, the
      system's bar under it: `bottomInset`) given to the host. Screen readers see a tab list named
      "Navigation" with a selected tab. Tests: `tst_atrament_bottomnav` (the current item the
      widest, a touch target each, a tap's action, the badge, the extensions' buttons) and the
      phone's self-test `tst_views_qml_atrament_bottomnav` (412 × 915, touch: a tap on Tasks opens
      Tasks and its item becomes the pill), plus the capsule's edge and corners, the others
      sharing the rest, hover and press, a badge (BBadge's: 18 px, 20 on touch, "99+") and a name
      too long elided in its pill — the last two found different from the QML by the tests. On the
      way: a QML file whose root is an AtramentView cannot declare a property AtramentView has (its
      properties are FINAL: `bottomInset`, the journal's), so the host's is `navBottomInset`.
      **Not yet**: the icon darker under the pointer or a finger (Theme.fg), the pill's width
      animated and the press's scale, the focus ring, a long press's tooltip with the name, the
      flashcards' count in the tab's description for screen readers.
    * **Slice 2, the status bar (built, 2026-11-30)**: ShellStatusBar's thin bar along wide
      windows' bottom as `views/atrament/statusbar.h` (`StatusBarView`, the model-less kind
      `"statusbar"`, hosted by `qml/shell/ShellStatusBarAtrament.qml` where Atrament's views are
      on): its items in the look, made by ShellStatusBar (`statusItems()`) from what it shows —
      each `{id, text, icon, color, dot, mono, bold, keys, name, tooltip, extension, active, end,
      share}`: the sync state (a dot in its state's colour and its words, half the width at most;
      a click opens the sync center), Vim's mode (mono, bold, the accent's text), the view's
      position and words (mono, muted), the extensions' texts (an icon and a label in its tone;
      one that does something a button, hovered and pressed), the palette's key (BKbd's caps,
      `keycaps.h`, shared with the settings' shortcut rows, and "commands"); `end` puts it at the
      end, an empty item leaves no gap, each item is capped at its `share` of the width and its
      text elided. What it asks: `activate {id, extension?}`, which ShellStatusBar's
      `atramentAction()` turns into the sync center, the extension's item or the palette. A press on
      it leaves the keyboard where it was (the editor keeps it): the Qt host's new `focusOnPress`
      (AtramentItem, false here), as ShellStatusBar's own items take no focus. For screen readers a
      group named "Status bar" with a button per active item (its `name`: "Sync: …", "Command
      palette"; a tooltip's words as its description), a text per plain one. Its height the
      host's (ShellStatusBar's: 22 dense, 24), its line on top when the theme draws pane lines. Tests:
      `tst_atrament_statusbar` (the sides and order, no gap for an empty item, the caps, the dot,
      hover and a click's `activate` with its extension, the accessibility tree, the palette's caps)
      and the self-test `tst_views_qml_atrament_statusbar` at 1280 × 800 (an extension written and
      run: its item before the palette's key at the end, the sync state at the start; a click on the
      extension's item runs its command and leaves the keyboard where it was, the palette's key
      asks for the palette, the sync state opens the sync center); no phone variant (the bar is
      wide windows' only). Compared with the QML bar on a screenshot: the same but for the key
      caps, 2 px wider — an Atrament frame adds to the box, BKbd's is drawn inside it (the
      settings' caps had it too; both fixed in `keycaps.h`, its frame 2 px at the bottom as BKbd's). **Not yet**: an extension item's tooltip on hover (Atrament has
      no tooltips yet; its words reach screen readers), the extension buttons as Tab stops with
      the focus ring and Enter / Space (the bar is no Tab stop: `activeFocusOnTab: false`).
    * **Slice 3, the toasts (built, 2026-11-30)**: BToastHost's stack as
      `views/atrament/toasts.h` (`ToastsView`, the model-less kind `"toasts"`), hosted by
      `qml/components/BToastHostAtrament.qml` in the ListView's place where Atrament's views are on.
      The host keeps what it has — the ToastListModel, each toast's timer (paused while hovered),
      showToast / dismiss / clear and their signals — and gives the view the toasts in the look
      (`{id, text, kind, actionText}`, newest first, `atTop`): BToast's pill each — the inverse
      surface, the kind's icon in its colour, the message wrapping (plain text), the action's words
      in the action colour, a close button —, at most 480 wide (as wide as the window less its
      margins when compact), stacked up from the bottom (`atTop`: the newest at the top). What it
      asks: `action {id}`, `close {id}`, `hover {id, on}` (the host pauses that timer). The view is
      as large as the stack, not the window (its height told, the host sizes and places it), so the
      pointer and the hover over everything else are the views'; a press leaves the keyboard where
      it was (`focusOnPress: false`): a toast never takes it. For screen readers each toast a group
      named by its words (Atrament has no alert role; the host's polite announcement stays the
      announcement), its buttons buttons. As built: the kinds a table (icon, colour), a toast's id
      told back as the words it came as (`ToastListModel::toastMaps`, the host's routeInt reads
      them), BToast's 46 px with its close button (its least 44 is under its content). Tests:
      `tst_atrament_toasts` (14: the order bottom up and at the top, the pill's width part by part
      measured against the words, the 480 cap and compact, each kind's icon and colour, the wrap to
      four lines, the buttons' clicks, hover, the height told once changed, the parts of a toast
      gone, the accessibility tree), `tst_ui_models::toastMaps`; the self-test
      `tst_views_qml_atrament_toasts` and its phone run (two toasts, the newest at the bottom; Undo
      pressed — the host's actionTriggered — leaving the keyboard; the other one closed; a timer
      held under the pointer, run out once it left). Against BToast in the gallery's "feedback"
      section: the same pills, the same places. **Not yet**: the enter and leave animations
      (opacity, scale: Atrament's own animations come with M4's core).
    * **Slice 4, the command palette (design, 2026-11-30; the extensions' stream, the lead's
      review)**: BPalette's content — the search row, the results, the empty state, the keys'
      hints — as `views/atrament/palette.h` (`PaletteView`, the kind `"palette"` over BPalette's
      `PaletteFilter`), hosted by `qml/components/BPaletteAtrament.qml` in BPalette's
      `contentItem` when asked for (`usesAtrament`: `--atrament-views` only — not `viewsAtrament`,
      on by default, while Atrament's work is paused: the palette's phone review first; the
      suite's QML tests keep QML through `BRULION_TEST_QML_VIEWS`). Its field is a search field
      (`InputHandler::Purpose::Search`: no word predictions, the lead's condition for
      `viewsAtrament`), so a phone's keyboard gives each letter as typed and the rows follow it. One view for both of its users: Ctrl K's
      BCommandPalette (CommandModel's commands) and Ctrl O's BQuickSwitcher (the pages, "Create
      page …", "Search the notes for …", ">" asking for the commands).
      * **What stays QML**: the popup itself — `T.Popup` in the overlay, modal, its scrim
        (`scrimModal` floating, `scrim` full screen), its place (the upper third, 640 wide at most;
        the whole window when compact), its enter and exit transitions, open and close, Escape and
        a press outside closing it (`closePolicy`) —, the focus (the popup gives it to the view
        when it opens: `onOpened`), the filter (`PaletteFilter`: fuzzy, diacritics folded, the
        subtitle at half weight, `maxResults`, the extras after the matches) and the callers'
        meaning of a row (BCommandPalette's command id, BQuickSwitcher's page, create, search and
        the ">" prefix — their `rowActivated` unchanged).
      * **What Atrament draws**, from the filter's rows in the look (`rows`, `count`) and the query
        it is told: the search row (the search icon; when compact a back button, "Close"), the
        field — an Atrament `TextInput`, its placeholder BPalette's `placeholderText` —, a hairline,
        the results as a measured list (a row: its icon or emoji, its title with the matched
        characters marked — the filter gives their ranges, `matches`, besides today's
        `titleMarkup` —, its subtitle after the title when floating and under it when compact, its
        shortcut as key caps from `keycaps.h`; the current row raised), the empty state (the
        search icon, `emptyTitle`, `emptyDescription`) and, not on touch screens, the hints (↑ ↓
        navigate, Enter open, Esc close) on the panel's surface under a hairline.
      * **Keys and the pointer** (BPalette's, in the view): ↑ / ↓ wrapping, Page Up / Page Down by
        the rows that fit, Ctrl+N / Ctrl+J and Ctrl+P / Ctrl+K as ↓ and ↑, Enter the current row;
        Escape is the popup's (the view leaves it). The pointer over a row makes it current, a
        click activates it; the list scrolls with the wheel and a finger and shows its scroll bar
        from the start when it scrolls.
      * **What it asks** (`viewAction`): `query {text}` (BPalette's `query`, the filter's), `current
        {row}` (BPalette's `currentIndex`, which the callers read), `activate {row}` (BPalette's
        `activate()`: it closes the popup and emits `rowActivated` / `itemActivated` as today),
        `close` (the back button).
      * **Its height**: as tall as its content, told through `onContentHeight` — the search row,
        the list's whole rows up to the room the look gives (`listRoom`: 420 and the popup's own
        limits, computed by the host as today's `_listRoom`), the empty state, the hints; the host
        sizes the popup by it (its `implicitHeight`), full screen it fills the window.
      * **For screen readers**: the field a text input named by the placeholder; the results a list
        named "Results", each row a list item named by its title and subtitle, its shortcut as its
        description, the current one selected (followed as the keys move it); the empty state a
        status line; the hints left out (they repeat the keys).
      * **The look**: `viewLook` from Theme's tokens (`ThemeTokens` and the colour roles by name,
        as ShellStatusBarAtrament's). "Nowy wygląd" off: today's palette one for one (BListItem's
        rows, Theme.bgElevated's panel, BKbd's caps). On: the look's flag `newLook` draws
        docs/REDESIGN.md "Search and the palette" and the mockup
        `design/remake/detail/desktop-notes/palette-dark.png` — the field with its scope and key cap
        at its end (BPalette's `scope` and `scopeKeys`: "Polecenia" and Ctrl K, "Strony" and
        Ctrl O, the keys from ShortcutMap), the results grouped under heads with their counts
        (an item's own `group`, else BPalette's `itemGroup`: the command palette's "Polecenia",
        the switcher's pages "Strony" and its extra rows "Polecenia"), two-line rows with the meta
        line, the key cap of the current row ("Enter") and of each command, the footer's "> tylko
        polecenia" (BPalette's `commandsHint`: the switcher's, where ">" turns to the commands) on
        the sunken layer (Layer 2, no hairline over it, inside the panel's frame and corners:
        `panelRadius`); the matched characters bold in ink (blue is the links' only), the current
        row Layer 4 at night (`bgElevated2`; `bgSelected` on paper) with its icon in the accent; on
        a phone full screen with the field at the bottom above the keyboard (`fieldAtBottom`). One
        view, the flag in the look (Theme.newLook through `viewLook`; the view never reads the
        settings), no second view. **Not in this slice**: the blocks' group (Bloki: hits from the
        search index, a model the shell does not have yet — the lead's decision, a step of its own
        with its own design), the rows' rich titles (chips and tags drawn as in the note).
      * **The keyboard and the input method**: Atrament's `TextInput` holds the window's focus while
        the palette is open (BPalette gives it back when a view finishing its making under the
        popup takes it); BPalette's QML field, kept as the query's store, is disabled where Atrament
        draws, so neither keys nor an input method reach it. A word being composed stays the
        field's until it is committed, then the query is told (the self-test composes one).
      * **Not yet** (requests to the lead, the core's): colour emoji — Atrament draws glyphs from
        the coverage atlas only (D7: COLRv1 later), so a row's emoji and an emoji in a subtitle
        are drawn in the text's colour through Brulion Emoji, as everywhere in Atrament, where
        QML's text shows the system's colour font; the subtitle's elide in the middle (a long
        folder path keeps its start and its end in QML) — Atrament elides at the end only. The
        view works round neither. (A third, no predictive text in the field, is done: the core's
        `InputHandler::Purpose::Search`, `Qt::ImhNoPredictiveText` as BPalette's QML field's.)
      * **Tests**: `tst_atrament_palette` (rows and their marks, the caps, the keys — wrap, pages,
        Ctrl+N/P —, hover and click, the empty state, the hints and their absence on touch, the
        height told for few and many rows, the accessibility tree, both looks: the grouped heads
        and counts with `newLook`) and the self-test `PaletteAtramentSelfTest.qml` at 1280 × 800
        and on a phone (Ctrl K, a command typed, ↓ and Enter running it; Ctrl O, a page typed and
        opened; "Create page …"; ">" turning to the commands; Escape closing), the quality gates
        (CRAP under 10, dry, mutants with the equivalent ones named), the words in en / pl / de.
    * **Slice 5, the sidebar's tree (design, 2026-11-30)**: ShellSidebar's tree, its ListView
      `sidebarTree` over FolderTreeModel's flat rows (a folder's children follow it, `depth`), drawn
      as `views/atrament/pagetree.h` (`PageTreeView`, the kind `"pagetree"` over the model; it
      reads the rows by their roles' names, as CodeLinesView does, so the views' library does not
      link the shell's — M4's gate), hosted by `qml/shell/ShellSidebarAtramentTree.qml`
      in the ListView's rows' place where Atrament's views are on: the header above it (the
      notebook's name, the sections before the tree, the "Pages" header with its count, its "+"
      and its drop on the root) and the footer below it (the sections after, the extensions'
      panels) stay ShellSidebar's QML, and the tree scrolls by itself between them, as Tasks'
      rows do under their header — one scroll for all of it when the sections are drawn too.
      * *Rows* as ShellSidebar's: the indent (14 px a level, 18 on touch, 8 past the fourth), the
        guides (`guideOnSunken`), a folder's chevron, the page's icon (`fileIcon`, an emoji of
        the page's own), the title elided, the current route's row selected (`accentBg`, the
        accent's text), hover; BListItem's dense height (26, 30 with the larger text, 44 on
        touch). The new look from the tokens (DESIGN.md "Nocny 2": `bgPane`, 32-px rows, the
        selected row Layer 3 with ink text, 18-px icons in ink faint) — the look's fields, not a
        second view; off, today's 1:1.
      * *Asked* (ShellSidebar does today's work): `open {path, newTab}` (a click, the middle
        button), `toggle {path}` (a folder's click, Right / Left), `menu {path, x, y}` (the right
        button, a long press, the Menu key, the "⋯" a touch row shows: QML opens its menu, built
        as today, at the point), `delete {path}` (Delete); folding is the model's (`toggle(row)`,
        which ShellSidebar calls), so the view holds no folder state of its own. The current row is told in the look
        (`current`: the route's page) and revealed — scrolled into view as `reveal` does today,
        the scroll kept when the model resets.
      * *Drag to move* (a mouse's or a touchpad's, as today): the row's ghost under the pointer,
        `impact {from, to}` asked as it moves over a folder (Workspace's `requestMoveImpact`,
        the answer back in the look as the ghost's second line), a closed folder opened after
        600 ms over it, the tree scrolled near its edges, Escape cancels, the drop asks
        `move {from, to}`; a drop on the "Pages" header (the root) stays the header's.
      * *Keyboard and screen readers*: the tree one Tab stop, ↑ / ↓ the current row, Enter opens,
        → / ← fold; each row a list item named by its title, a folder described as an expanded or
        collapsed folder (ShellSidebar's words), its level.
      * *In steps*: (a) the rows, clicks, folding, the current row and its reveal, the keyboard,
        the accessibility tree; (b) the menu asked; (c) the drag to move. Each step its tests
        (`tst_atrament_pagetree` over a FolderTreeModel of a temporary notebook with Polish
        names) and the self-test `tst_views_qml_atrament_pagetree` on the desktop and the phone
        (in the drawer); compared with ShellSidebar by screenshots at 1280 × 800 and 412 × 915.
      * *Not in slice 5*: the new design's counters (a folder's pages, a page's open tasks,
        crimson when one is overdue) and its Agenci section at the foot (docs/REDESIGN.md) — after
        the tree, with the sections drawn too.
      * **Built, step (a)** (2026-11-30): `PageTreeView` and its kind `"pagetree"`; FolderTreeModel's
        role `pageIcon` (Workspace::pageIconOf, renewed with the properties); ShellSidebar's ListView
        gives its one row to `ShellSidebarAtramentTree.qml` with `--atrament-views` only — not
        `viewsAtrament`, which is on by default, until the menu and the drag are in (its
        height the list's less its header and footer, at least eight rows), its BListItem rows
        otherwise; `atramentAction` does what the rows do. Shared with the other list views:
        lookmap's `QStringField`, `ListCursor` following its model from its constructor, `listRoot`,
        `rolesByName`. Tests: `tst_atrament_pagetree` (22), `tst_shell_workspace::
        folderTreePageIcons`, the self-test `tst_views_qml_atrament_pagetree` (no current row on the
        journals; a folder opened and closed by clicks, a page opened and made the current row; ↑,
        ↓, Enter). **Not yet**: the menu (b), the drag (c), the self-test on the phone's drawer, the
        screenshots against ShellSidebar.
    * **The shell in the new look (design, 2026-11-30; the lead)**: DESIGN.md "Nocny 2" and
      docs/REDESIGN.md's shell, behind `Theme.newLook` (off: today's shell pixel for pixel, its
      goldens unchanged), the QML shell and its Atrament slices together. docs/REDESIGN.md:290-293:
      what the phone needs most changes the shell in place before the shell is Atrament's. In steps,
      each with its `tst_newlook_goldens` shots (Atrament's with `--atrament-views`) and impeccable's
      critique against the mockup:
      1. *The phone's pill* (mockups `phone-capture/tasks-light`, `phone-agents/agents-dark`):
         ShellBottomNav's capsule as DESIGN.md's `nav-pill` — 60 px on Layer 2, 12 px from the
         sides and above the gesture inset, every item 48 px with its 11-px name under its icon, the
         current one a Layer 4 capsule (not the accent pill). In BottomNavLook: `named` and
         `nameSize`, the sizes and colours from the tokens; BottomNavView draws both from one
         layout. The default tabs in the new look Dziennik, Zadania, Szukaj, Agenci (a person's own
         choice of tabs kept).
      2. *The capture button*: a 56-px coral circle attached at the pill's end — an item of the
         look's `items` with `capture` set, asking `capture {}`. Dropped by the author on 2026-12-04
         with the top bar's "+": the shell gives the pill no such item; BottomNavView still draws
         one it is given.
      3. *Agenci as one destination* (the rail's and the pill's): the AI chat and Code mode under
         one id `agents` (the conversations and projects in the tree's place); a violet dot on it
         while an agent waits (DESIGN.md 428-429), counting every device's (the AI stream's model
         of devices and their threads, docs/CODE.md). Code mode no longer swaps the rail.
      4. *One bar at the bottom*: the pill hides with the keyboard; a view's composer or the
         editing toolbar takes its place, never two bars.
      5. Then the status bar (sync · the next alarm, amber · the running agent, violet), the
         tree's Agenci section, the inspector's segments (Konspekt · Linki · Dzień · Graf).
      Steps 2 and 3 on the phone in detail: the pill's tabs in the new look are four — Dziennik,
      Zadania, Szukaj, Agenci (`code`) — unless the person chose their own (then their first
      four); AppSettings keeps its five for the old look. Agenci is current in Code mode and opens
      it; the pill shows in Code mode too, except while a thread is open (its composer takes the
      bottom: one bar).
      **Built**: step 1 (2026-12-01) — BottomNavLook's `named`, `nameSize`, `current` (Layer 4,
      the new look's `border`: its bgElevated2 is white on paper) and `currentText`;
      ShellBottomNav's capsule 60 px on Layer 2, 12 px from the sides and above the inset, NavTab's
      icon over its name. Step 3 on the desktop: ShellRail's Agenci (`railAgents`) after the views,
      the views kept in Code mode, no mode switch. Steps 2 and 3 on the phone: AppSettings'
      `navPillTabs`; ShellBottomNav's Agenci (`bottomNav_code`, current in Code mode; its route
      switches the mode); BottomNavItem's `capture` and the look's `capture`, `onCapture`,
      `captureSize`, `captureGap` (asking `capture {}`), unused by the shell since 2026-12-04; in Code mode the pill over the list, not while a thread (or a new one) is
      open — its composer takes the bottom (AppShell's `codeThreadOpen`). Step 5, the status bar
      (desktop): 26 px; the next reminder and its countdown in amber after the sync state
      (`statusBarAlarm`, the Atrament bar's item `alarm`), a button to its note. Not yet: the
      running agent in violet (it needs the AI stream's DeviceThreads on main).
### After the three views

The order after Tasks, Search and Calendar, each behind `viewsAtrament` until it passes its own
self-test, by how much of the default journey it covers and how much it reuses:

1. **Code mode's file view and diff** (`CodeFileView.qml`, `GitDiffView.qml`): read-only code with
   line numbers and the highlighter's colours — the editor's code rows (`pagecode.cpp`,
   `EditStyler`) over a measured list of lines, so a file of 50 000 lines lays out what is shown;
   a diff's hunks as rows (added / removed tints, the gutter's two line numbers, word-level marks);
   find in the file as the editor's find spans. The terminal is drawn already ("M3" in the roadmap).
2. **The chat** (`ChatView.qml` and its segments): the messages as a measured list in reverse
   (anchored at the end while a reply streams in, the anchor kept when one scrolls up), a message's
   Markdown as the editor's rendered text and its blocks as the page's row kinds (code, tables,
   math), tool calls and their results as cards with a fold, the composer an Atrament `TextInput`
   (multiline, its chips for @-mentions and attachments). Streaming appends to the last row only:
   one row measured again per token batch, not the list.
3. **Settings** (`SettingsView.qml`): a form of sections — rows with a label, a description and a
   control: Atrament's own switch, segmented choice and slider (new elements: `switchControl`,
   `segmented`, `slider`, each with its accessibility role and keys), text fields as `TextInput`,
   the pickers (a folder, a colour, a font) still QML dialogs opened from a row. The search over
   settings filters the rows.
4. **The shell** (sidebar, bottom bar, route header, toasts, the command palette): last, once no
   view in the default journey is QML, so the window's root becomes an Atrament view hosting the
   QML views that remain (the reverse of today's hosting: `QQuickItem`s placed by Atrament, as
   `ForeignRowHost` does for rows).

M4 then replaces the Qt host under that root view, platform by platform: Wayland first (the
desktop the project is built on: xdg-shell, text-input-v3, fractional scale, the cursor shape and
clipboard protocols), then Android (GameActivity, our `InputConnection` in Kotlin, AccessibilityNodeProvider
from the tree), X11 and Win32, the web last (a canvas with WebGPU / WebGL2, a hidden textarea for
the IME) — each starting with the gallery and the test suite's golden frames on that platform.

### Views of the notebook (stream 7)

The views of the notebook other than the editor, Tasks, Search and Calendar, by the default journey:
All pages, then Tags, the Graph, the file viewers (PDF through the present tiles, pictures,
documents), sounds and videos, the canvas and drawings — each behind `viewsAtrament` with its own
self-test, its model in C++ untouched, its look the QML view's (screenshots of both, desktop and
phone, compared before it lands).

1. **All pages** (2026-11-30; `src/app/views/atrament/pagesview.h`, `qml/content/AllPagesAtramentList.qml`):
   AllPagesView's rows are Atrament's (`AtramentView { view: "pages"; viewModel: pages }`) under its
   toolbar and column headers (QML): wide, a page a row of columns — its icon and title with the
   filter's matches (`matchspans.h`, shared with Search), its folder, change, backlinks ("–" for none)
   and tags, each cut with "…" (`lineClamp(1)` on a column stretched to its text), a thin line under
   it; narrow, its title over "folder · change · N links · #tags". The folder's subfolders are the
   list's header under "Folders" (their counts as BListItem's pill), scrolling with the pages; the
   list's footer the ListView's bottom margin (a phone's floating bottom bar). A click opens a page
   (Ctrl: a new tab), a middle click in a new tab, a right click or a finger held its menu
   (AllPagesView's rowMenu at the point), a subfolder's click opens it, its menu likewise; the
   filter's ↓ makes the first page current and gives the list the keys (with nothing focused in its
   window the list takes them), ↑ / ↓ move, Enter opens (Ctrl+Enter: the side panel), ↑ on the first
   goes back to the filter. For screen readers each page is the list's item named by its texts.
   Tested by `tests/atrament/views/tst_atrament_pages` (9 functions: wide and narrow rows, clicks
   and menus, the keys, the folders, the model's changes, the bottom margin, the look's map) and the
   self-test `pages-atrament-selftest` (qml/dev/AllPagesAtramentSelfTest.qml, ctest
   `tst_views_qml_atrament_pages`). Not yet: a page's own icon (BPageIcon: an emoji or a Lucide name
   from Workspace.pageIconOf), the column headers drawn by Atrament. The new look (2026-11-30,
   `Theme.newLook`; docs/REDESIGN.md "All pages, Tags, Graph"): the notebook's own folders under
   their default names ("journals", "templates") named in the interface's language in the folder
   rows and the folder column (the look's `folderNames`, `shownFolder()`, the sidebar's rule), and on
   a narrow view the filter on its own line over one row of chips scrolling sideways; the rows as
   DESIGN.md's "Rows" (2026-12-01, `PagesLook::newLook`): a page's last change and its backlinks in
   meta (Theme.textXs, JetBrains Mono, ink faint) — narrow, the change at the title's line's end and
   "folder · N links · #tags" under it —, no line under each row but one between the folders and the
   pages, a folder's icon in ink faint and its count in meta without the pill; goldens
   `pages-phone-light-atrament`, `pages-desktop-dark-atrament` and their `-oldlook` twins
   (`tst_atrament_pages`'s `oldLookUnchanged`: the old look's frame the same with the new fields set;
   the self-test's `tst_views_qml_atrament_pages_newlook`).
2. **Tags** (2026-11-30; `src/app/views/atrament/tagsview.h`, `qml/content/TagsAtramentList.qml`):
   TagsView's list of every tag is Atrament's (`view: "tags"` over TagListModel) under its filter and
   sort (QML): a tag is its "#" (Theme.tagFg), its name with the filter's matches — sorted A–Z and not
   filtered, a nested tag by its last part, indented by its depth —, "N notes" and "→ Page" when it
   names a page of another title, its count as a badge and the overview's button (a finger's 36 px
   target). A click opens the tag's page, the button its overview, ↓ from the filter / ↑ / ↓ /
   Enter as All pages (`listcursor.h`: the current row, one rule for both lists). Tested by
   `tests/atrament/views/tst_atrament_tags` (10 functions) and the self-test `tags-atrament-selftest`
   (ctest `tst_views_qml_atrament_tags`). The new look (2026-12-01, `TagsLook::newLook`; DESIGN.md
   "Rows", docs/REDESIGN.md "Screens → Tags"): one line a tag (Theme.listItemHeight) — its "#" in ink
   faint, its name with the matches, "→ Page" in meta after it, its count trailing in meta (no badge)
   and the overview's button —, read by screen readers as "name, N notes, count"; sorted A–Z, a
   sub-tag under its tag with a 1-px guide (Theme.guide) under each ancestor's "#"; goldens
   `tags-desktop-dark-atrament`, `tags-phone-light-atrament` and their `-oldlook` twins, the
   self-test `tst_views_qml_atrament_tags_newlook`. Not yet: the tag overview's route ("tag": its
   tagged blocks rendered as the editor's).
3. **Graph** (2026-11-30; `src/app/views/atrament/graphview.h`, `qml/planning/GraphAtramentCanvas.qml`):
   the link graph's drawing is Atrament's (`view: "graph"` over GraphModel) in GraphItem's place,
   GraphView's overlays (the toolbar, the cards, the zoom buttons, the legend) staying QML. The rules
   are GraphItem's, taken out of it into `src/app/planning/graphframe.h` and shared by both
   renderers: the camera (fit with the toolbar's and the buttons' margins, zoom at a point, the
   wheel's factor), the frame (where each node is, which show, the highlighted neighbourhood, the
   local centre), the node under a point (a finger's wider slack), the labels' rule over
   geometry::placeLabels, a tap's outcome (the mouse opens; a finger selects, then opens). Drawn as
   GraphItem's QPainter renderer: edges as one stroked path (the highlighted node's stronger), discs
   by kind with the others dimmed while a node is highlighted, a missing page a ring, the focus's and
   the highlight's rings, labels on their boxes cut with "…" at 220 px. Gestures: hover, click, tap
   then tap, a node dragged (the simulation follows), the background panned, the wheel zooming at the
   pointer, a touchpad's scroll panning; keys + / − / 0 / arrows / Enter / Escape. GraphView.qml
   reaches whichever draws through one set of functions (graphSelect, graphReset, graphZoomBy …) and
   `AtramentView.viewCommand(name, args)` (new: a view's own commands — "zoomBy", "panBy",
   "centerOn", "fitAll", "resetView", "select"). Tested by `tests/atrament/views/tst_atrament_graph`
   (10 functions) with `tst_planning_graph` pinning GraphItem through the move, and the self-test
   `graph-atrament-selftest` (ctest `tst_views_qml_atrament_graph` and `_graph_phone`). Screenshots
   of GraphItem's and Atrament's at 1280×800 and 412×915: the same picture. Two fingers' pinch
   (2026-11-30, the core's PinchEvent): each step zooms at the pinch's centre — where a platform
   sends pinches (Android's, the own ones; not the Qt host yet). The new look moves the labels
   inside the view (never cut at the edge: `geometry::placeLabels(…, inside)`, each place clamped
   before the overlap test) and draws (2026-12-01, docs/REDESIGN.md "Screens → Graph") the pages'
   dots in ink muted (journals ink faint, tags violet, a missing page a faint ring), each ringed in
   Ground (1.5 px of the background around it: a dot stands clear of the lines under it), the links
   in ink faint, today's daily note coral (the look's `todayDate`, GraphModel::Node's `date`), the
   local graph's centre in coral, and a highlighted node with its neighbours lit in ink (their
   pages' dots, its links, its ring), the others dimmed; GraphItem and the legend take the same
   colours (not its rings nor today). Goldens `graph-desktop-dark-atrament` and its `-oldlook`
   twin, the self-test `tst_views_qml_atrament_graph_newlook`. Not yet: the camera's animation
   (fitAll and centerOn jump), the card following a node while the layout moves.
4. **Pictures** (2026-11-30; `src/app/views/atrament/pictureview.h`, `qml/content/ContentPictureAtrament.qml`):
   ContentPictureView's picture is Atrament's (`AtramentView { view: "picture" }`, model-less: the
   look's map brings the path, the URL, the header's size, SVG or drawing, the mode, the places a
   search found) in the Image's place; the bar, the references under the fitted picture, the
   recognized text and the file as text stay QML, and so does the layout (the Image, without a
   source, keeps the fitted box the references hang under). Fitted the item is that box and the
   picture fills it; at its own pixels the item is the whole view and scrolls the picture itself
   (`overflowScroll`: the wheel, a finger with its fling, the scroll bars; the mouse dragging it as
   the Flickable did), centred while smaller than the view and centred again on entering. Decoded by
   the editor's PictureCache at what is shown (`picturelayout::decodeSide`: the fitted box in
   PictureDecode's steps, its own pixels at most 2048, an SVG or a drawing at 2048), the picture
   shown kept while another size or another URL of the same file (a drawing's other theme) is
   decoded; a drawing's preview through the "drawing" provider (`AtramentView::provideDrawingPictures`,
   shared with the page). Over it: the light backing in a dark theme, the places found framed in the
   accent. What it tells: "toggle" (a click or a tap: the other size) and "status" (loaded, loading,
   failed, its own size once decoded — the spinner, "Cannot load", the size toggle and a header
   without a size follow it). Tested by `tests/atrament/views/tst_atrament_picture` (13 functions:
   the decode side, the layouts, fitted, centred and scrolled, the mouse's drag and click, a finger's
   scroll and tap, the places and the backing, a broken file, a header without a size, the look's
   map) and the self-test `picture-atrament-selftest` (ctest `tst_views_qml_atrament_picture` and
   `_picture_phone`: fitted, a click to its own pixels, another back). Screenshots of the QML and
   Atrament views at 1000×700 (light and dark) and 412×915: 0.02 % and 0.16 % of the pixels apart
   (an SVG's edges smoothed at another fraction of a pixel).
5. **PDF** (2026-11-30, first step: the pages' drawing; `src/app/views/atrament/pdfpagesview.h`,
   `qml/content/ContentPdfAtramentPages.qml`): ContentPdfView's pages drawn by Atrament
   (`AtramentView { view: "pdfpages"; viewModel: pdf }`) under its Flickable — the paper framed on
   the sunken background (the frame over the background, the page on whole device pixels as Qt
   Quick places a Rectangle), the base picture, the detail picture once drawn for its box, the
   search's hits (the current one with its border), the selected text — for the pages near the
   view (PdfVisiblePages), where the host says the content is (`viewCommand("viewport", {x, y,
   scale, originX, originY})`: the Flickable's scroll and the pinch preview's scale around its
   origin, `pdfgeometry::Viewport`). The pictures come from `PdfPagePictures` (src/app/pdf): the
   provider "pdfview"'s by the same URLs and the same drawing (`PdfViewImageProvider::renderPicture`
   on PdfRenderPool's threads), kept per slot ("3/base", "3/detail") while shown, the last one until
   the new one is drawn, the rest dropped and cancelled. Input stays QML for now: the Flickable
   scrolls, pinches and selects over the item (`enabled: false`), the delegates — transparent,
   without pictures — keep the links, "cannot be shown" and the screen readers' pages. Tested by
   `tests/atrament/views/tst_atrament_pdfpages` (tests/data/pdf/wyklad.pdf: the geometry, the pages
   on the background, scroll and preview, the detail when zoomed in, hits and selection, the look),
   `tst_pdfviewmodel`'s pagePictures, and the self-test `pdf-atrament-selftest` (ctest
   `tst_views_qml_atrament_pdf` and `_pdf_phone` over a folder holding wyklad.pdf: the first page
   in place, the pages following the scroll, Ctrl+=). Screenshots of the QML and Atrament pages at
   1000×700 light and dark and 412×915: the frame and the layout the same pixels, 0.04–0.07 % of the
   pixels apart (the text's edges: another filter scaling the base picture). Not yet: the input in
   Atrament (scroll, a pinch — Atrament's touch has one finger —, selection, links), the bar and
   the search row.
6. **Sounds and videos** (2026-11-30, the screen; `src/app/views/atrament/mediascreenview.h`,
   `qml/content/ContentMediaAtramentScreen.qml`): ContentMediaView's screen drawn by Atrament
   (`AtramentView { view: "mediascreen" }`, model-less: the file, video by its name, the route's
   fragment) over the app's one player — the item's `mediaSource()` (AtramentMediaSource; a view
   without an editor host asks the Workspace for a file's URL), given by EntityViews to a view that
   takes one (`setMediaSource`). The page's cards and this view share the card's state and the
   screen's drawing (`MediaCardState`, `paintMediaScreen` in mediasource.h, out of PageView): a
   video's poster with the play button, the frames once it plays (the sink attached while shown,
   let go with the view), the spinner while it loads; a sound's icon on the sunken card, the accent
   while it plays, "This file cannot be played on this device." under it when the player could not
   read it. A click plays or pauses from the fragment. The bar (MediaControls), the references and
   full screen stay QML, the QML screen's poster, video surface, icon and tap off. Tested by
   `tests/atrament/views/tst_atrament_mediascreen` (a fake player: the icon and its accent, the
   words, a click from the fragment, a video's poster then frames, the video let go, the look) with
   `tst_atrament_media` unchanged, and the self-test `media-atrament-selftest` (ctest
   `tst_views_qml_atrament_media` and `_media_phone` over a folder holding tests/data/media/cisza.wav,
   0.1 s of silence: drawn in the card's place, a click asking the player for the file). Screenshots
   of the QML and Atrament screens at 1000×700 light and dark and 412×915: the card the same pixels
   (the differences: the status bar, drawn by Atrament under `--atrament-views` since the lead's
   step). Not yet: the bar (MediaControls) and full screen in Atrament.
7. **Canvas** (2026-11-30, the board's groups and edges; `src/app/views/atrament/canvasboardview.h`,
   `qml/canvas/CanvasAtramentBoard.qml`): CanvasView's edges and groups' frames drawn by Atrament
   (`AtramentView { view: "canvasboard"; viewModel: board }`, over the CanvasEditor: its camera —
   zoom, panX, panY —, its CanvasNodeModel and CanvasEdgeModel in z-order, redrawn on its content,
   view and selection) under the world: each group's frame (its tint at 0.08 or bgSunken at 0.55,
   the tint or the strong border, the accent and 2.5 px selected) as Qt Quick draws a Rectangle
   without antialiasing in the scaled world — its outer and inner edges each on whole device pixels
   (`canvasboard::snappedFrame`: a 1.5 px border is 1 or 2 by side) —, each edge from its SVG path
   data (`parseSvgPathData`) in canvas units under the camera (`PathTransform`: widths scaled with
   it) — the selection's ring, the curve with round caps in its colour (`canvas::colorHex`) or the
   faint line, its arrowheads filled; a group's background picture (its URL from CanvasCards, the
   look's `cards`; the editor's PictureCache: covering, fitted — "ratio" — or tiled at its own
   pixels — "repeat" —, at 0.85, clipped to the frame) over the frame and under the edges, as in
   QML. Drawing only (`enabled: false`): the board keeps every gesture; the cards, a group's label,
   the edges' labels and an edge being dragged out stay QML (CanvasEdge's Repeater empty, a group's
   QML frame transparent and its picture not shown). Tested by
   `tests/atrament/views/tst_atrament_canvasboard` (the widths, the snapped frames, a group and an
   edge on the camera, selected, following the zoom, a colourless group, a group's background
   picture, the look) and the self-test
   `canvas-atrament-selftest` (ctest `tst_views_qml_atrament_canvas` and `_canvas_phone` on the
   demo's "Plan remontu.canvas": its group and edges drawn, no QML edge, the group following the
   zoom). Screenshots of the QML and Atrament boards at 1000×700 light and dark and 412×915: first
   the group's border smeared (1.5 px antialiased where Qt draws 2) and its sides 1 px off — now
   snapped as Qt does: the phone 3 pixels apart, the desktop the rounded corners' smoothing (and
   the status bar, Atrament's since the lead's step). Not yet: the cards.
8. **Drawings** (2026-11-30, the editor's paper and committed elements; `src/app/views/atrament/drawingpaperview.h`,
   `qml/drawing/DrawingAtramentPaper.qml`): what DrawingCanvas's cached image showed, drawn by
   Atrament under it (`AtramentView { view: "drawingpaper"; viewModel: canvas }`): the paper's
   colour and its lines or grid (a device pixel each where the cosmetic line falls, none closer than
   6 px), and every element in view but those the canvas works on (`DrawingCanvas::layer()`: the
   drawing, its prepared elements, the scene → item transform, the theme, the hidden keys, the
   backdrop) — freehand lines, shapes, lines and arrows as paths (`vectorPathOf` a QPainterPath,
   made once per version: area, ink, outline with round caps and joins and its dashes, hatching,
   arrowheads; an element's opacity in its colours), text and pictures as the canvas painted them
   (drawingrender.h paintElement into a picture of their box on whole device pixels, at the zoom
   and the theme: the same fonts, rotation, flips, the backdrop's dark twin). DrawingCanvas got
   `layerElsewhere` (no cache, no paper: transparent, `layerChanged()` where its cache would be
   invalidated) and keeps every input and what is being made — a stroke, a shape, a moved
   selection, the lasso, the frame, the eraser — on top. Tested by
   `tests/atrament/views/tst_atrament_drawingpaper` (the path conversion; the canvas's own picture
   and Atrament's the same but for under 1 % of the view's edges; the canvas transparent on the
   layer; the camera; an element deleted) and the self-test `drawing-atrament-selftest` (ctest
   `tst_views_qml_atrament_drawing` and `_drawing_phone` over tests/data/drawing/excalidraw_shapes.svg:
   the elements on the layer, following the zoom). Screenshots of the QML and Atrament editors at
   1000×700 light and dark and 412×915: first the text blurred (its picture at a fraction of a
   pixel) — now on device pixels: 0.02–0.06 % of the pixels apart (thin hatching's and dotted
   lines' smoothing). Not yet: the element being made drawn by Atrament, the input (the pen's
   pressure, palm rejection, two fingers), the toolbars.

**In the new look** (Theme.newLook, stream 7; DESIGN.md "Nocny 2": no screen of its own in
docs/REDESIGN.md, so the tokens, the layers and "The No Hairline Rule" decide) these views keep
their content — the pictures, the PDF's pages, the drawing's ink, the canvas's colours — and
change their chrome, each through its look (`viewLook`); off, all of it stays as it was:

* **One rule for lines**: at night the new look parts surfaces by shade alone — the hairline under
  the bars of the picture, PDF and media viewers, the rule over their references, the PDF page's
  frame (`PdfPagesLook::frame`: the white page on Layer 2), a sound's card's frame, a canvas card's
  and an untinted group's line (`CanvasBoardLook::newLook`: the group on Layer 2 opaque, the card on
  Layer 3; the accent's line while selected), a base's cards' line (`MediaLook::newLook`) go; by
  day, where Layer 2 and 3 are too close to the cool paper to part by shade, the lines stay.
* **The PDF's selection** in the theme's own (coral at 30 %, paper 20 %) instead of one blue.
* **Drawings** (`DrawingPaperLook`): the default white paper shown in the app's own light or dark
  takes the page's ground (`Theme.bg`: true black at night, cool paper by day), its lines and grid
  the rule of that ground (`paperShown`); a paper of the drawing's own colour, or a drawing shown in
  the other theme than the app's, as before.
* **The drawing's and the canvas's chrome** (QML: DrawingToolbar, DrawingSelectionBar,
  DrawingStylePanel, CanvasToolbar, CanvasSelectionBar): the bars on Layer 3 without their hairline
  to the paper or the board at night, the floating bars, the style panel and the compact bar's
  colours on Layer 3 with the Float shadow and no frame at night (the radii as they were: 14 for a
  floating bar, 10 for a button); the chosen tool (and the canvas's "Select several") in ink on
  its selected layer instead of the links' blue (`BIconButton.checkedInk`, opt-in); the zoom
  ("150 %", the drawing's in its corner and the canvas's button) and the style panel's opacities in
  the mono font; the one primary button stays "Done" (coral). By day the lines stay.
* **Bases** (the editor's database views, `MediaLook::newLook`): a calendar's day numbers in the
  mono font with tabular figures and today's in the accent (as the Calendar's month), its rows'
  pills with their whole titles wrapping, never cut, at Label's line, on the hover tint (the
  neutral chip — `Theme.chipBg("neutral")`, `newlookchips.h`'s — is Layer 3 itself, the base's
  frame's own); at night the cards without their line.

Tested by `tst_atrament_pdfpages` newLookPagesUnframed, `tst_atrament_canvasboard`
newLookGroupOnLayerTwo, `tst_atrament_drawingpaper` newLookPaperOnTheGround / newLookFromItsMap,
`tst_atrament_databases` newLookCalendar / newLookCardsUnlinedAtNight / oldLookUnchanged, the
self-tests `tst_views_qml_atrament_{picture,pdf,media,canvas,drawing}_newlook[_phone]` and
`tst_shell_newlook_goldens`' stream 7 rows (pdf, picture, canvas, drawing, base; each also
`-oldlook`); the chrome by the same self-tests (the toolbar's hairline, the chosen tool's ink, the
zoom's font, the floating bar's frame). Not yet: the editor's media cards
(the editor's stream), a base's table (the editor's `TableLook`, shared with Markdown tables).

### Extension views (stream 8)

Luau extensions' views (`brulion.view`, `brulion.ui`) drawn by Atrament instead of `ShellExtensionView.qml`:
the design is docs/EXTENSIONS.md "Views drawn by Atrament" (the elements, state and events, the
typed tree, the pages' own parts, migration). The steps, each behind `viewsAtrament` until the
view passes its self-test on the desktop and the phone:

1. **The typed tree** (`src/core/extensions/viewtree.h`): the render result parsed once into lines
   and controls of their own kinds, every tap a typed target; `ExtensionViewModel` builds its QML
   roles from it (`tst_extensions_viewtree`, `tst_shell_extensions` unchanged). **Built**
   (2026-11-30): the QML list draws from it, the model's own reading of the Luau tables is gone,
   the view numbers' formatting, parsing and stepping are the tree's (`ui::formatNumber` …).
2. **`ExtensionPageView`** (`src/app/extensionviews/`, AtramentView's kind `"extension"` over
   `ExtensionViewModel`): words, buttons, links, menus asked of the host, rows of checks (the
   tasks' box), texts, links and buttons, stats, progress, dividers, empty states; keys (a
   button's `key`); a card's lines as its parts; the accessibility tree. **Built** (2026-11-30;
   docs/UI.md "Extension views", "Drawn by Atrament"): those kinds and Markdown (the model's blocks
   as rendered spans), ShellExtensionView's route views drawing it under their header; Tab through
   the controls with a ring after keyboard moves only, Space / Enter, the menus anchored under what
   opened them from the keyboard. Checked against the QML list on the flashcards' Decks and
   Review (desktop 1280 × 800 and phone 412 × 915, the dark theme): the same sizes to the pixel but
   for the Markdown card (natural line height) — impeccable's critique (24/36, the shared design's
   issues left for their own work) and native audit (14/20 before its fixes: the menu's anchor, the
   frames inside the paddings, the progress track, the small plain button, the hit areas, the
   keyboard's menu). Tested by `tst_atrament_extensionview` (an extension page of a notebook
   through the real model on the test platform). Not yet: Markdown links reached by Tab (as in the
   QML list), the focus kept on a control when the view's kinds change.
3. **Fields**: stepper (its number typed in as well), input (`TextInput`), select, slider, date,
   toggle — `controls.h`'s switch and slider where they fit. **Built** (2026-11-30;
   `extensionfields.cpp`): a text field and a stepper's number are `TextInput`s kept per line and
   control (what is typed, the caret and the touch keyboard survive a drawing; the script's text
   replaces it only while it is not typed into), in BTextField's frame (hover, the focus ring);
   Enter (Ctrl+Enter with several lines) or the button submits, a stepper's − / + and ↑ / ↓ step
   from what is typed, leaving its number writes it; a select's options and a date's calendar are
   the host's (viewAction "menu", "date"); a slider gives its value once let go or at once from a
   key; a switch asks for the other state. On touch screens a small button stands in a finger's
   target. Checked against the QML list on the gym's catalog, desktop and phone (within 2 px). The
   model's calls are made after the event or the drawing that asked for them (the model draws the
   view again).
4. **Pictures and charts**: table, chart (the editor's `DiagramElement`), heat map, month,
   pictures (the editor's picture cache). **Built** (2026-11-30; `extensioncharts.cpp`) but for the
   pictures: a table's head and rows in their columns' shares (cells and column headers for screen
   readers), a chart laid out by `chart::layoutChart` at the line's width in ChartView's palette
   and described, a heat map's cells by level (each named by what it says), a month's days in
   their weeks from the notebook's first day (`viewLook`'s `weekStart`, `weekdays`, `today`),
   tapped, their menus on a right-click or a long press. Checked against the QML list on the
   gym's volume and the habits. The pictures too (`extensionpictures.cpp`): 3:2 boxes on the sunken
   surface, two or four to a line, each fitted from the editor's picture cache at its box's size
   (the view drawn again when one is decoded), a spinner while one from the internet loads, why one
   does not show in its place and as its description, "Show the pictures" / "Try again" for those
   that wait (`ExtensionViewModel::showPictures`).
5. **Pages of their own**: `header`, `tabs`, `timer` in `brulion.ui` and in both drawers; the gym, the
   flashcards and the habits moved onto them, their routes the generic `ExtensionRouteView`.
   **Built, the nodes** (2026-11-30): `brulion.ui.header`, `brulion.ui.tabs`, `brulion.ui.timer` (engine.cpp's ui,
   brulion.d.luau, the reference and the guide's "Extension API" in en / pl / de with an example the docs
   test runs), the tree's Header / Tabs / Timer, the model's roles (a header's button as its controls,
   the tabs' items with the raised one, `selectedTab`, `activateTab`; the extension's timer as
   `timerRemaining` … with `timerChanged` every second, `stopTimer`), ShellExtensionView's delegates
   (the gym's header, BSegmented, its rest banner) and Atrament's (`extensionparts.cpp`: the header
   on the accent's button, the core's segmented choice, the timer's card with its ghost Skip). **The
   gym moved** (2026-11-30): its views begin with its header, tabs and timer on its page
   (`params.shown` "page": `ExtensionView.place`, which every host sets — a route "page", a
   ```` ```view ```` block "block", the side panel "panel", the sidebar "sidebar"), GymView.qml keeps
   the route, the "gym is off" state and its error line only. **The flashcards moved** too: their
   header (the cards to study now, "Study" opening the review), their tabs, the decks' grouping
   (a second tabs line, each tab its own `selected`) and the deck a review or the statistics are
   about with "All cards" are fiszki.luau's on its page; FlashcardsView.qml keeps the route, Escape
   and the "off" state. **The pager** (2026-11-30): `brulion.ui.pager(title, { previous?, next?, reset?
   })` — ‹ a period's title ›, a way back to the present —, each way the view drawn again with its
   params (`turnPage`, and ← / Page Up, → / Page Down through `activateKey`), in both drawers (a
   BIconButton pair and a ghost button; Atrament's icon buttons shared with the "⋯").
6. **Embedded**: a ```` ```view ```` block and the side panel's sections drawn by the same view, as
   tall as their lines. **Built** (2026-11-30): `ExtensionPageLook::embedded` draws every line at
   once in a column (no list of its own), its height told through `onContentHeight` (the host's
   `contentHeight` → ShellExtensionView's `atramentHeight`), no room after the last line, no inset
   and no widest; ShellExtensionView uses Atrament embedded too. A wheel or a pinch over the view
   is the page's when nothing in the view used it (the core's fix, 2f543ce73), so the page holding
   it scrolls there.
   **What stays QML of an extension's page** (2026-11-30), with Atrament drawing its lines: the
   route (GymView, HabitsView, FlashcardsView, ExtensionRouteView — the route's params, the
   navigation, its keys N and Escape, the "off" state with "Switch on"), ShellExtensionView's
   header — the view's error when its render fails, the generic route's title and "Built-in view"
   (none over a view with its own header: `hasHeader`) — and what opens over the page: the
   questions (ShellExtensionQuestion), the menus, the date picker, a heat cell's BToolTip, the
   toasts. All of it is the shell's, as for the app's other views: it goes with the shell (M5),
   not with the extension views. The routes' error lines are one now, ShellExtensionView's.
7. **Types and documentation**: the nodes and their options in `brulion.d.luau`, the guide's
   "Extension API" page in every language; the self-test `extension-atrament-selftest` with
   `--atrament-views` (the gym's Today: a set added and its stepper typed into, a tab, the
   timer), and the measurements against the QML list (`docs/PERFORMANCE.md`). **Built, the
   self-test** (2026-11-30): `qml/dev/ExtensionAtramentSelfTest.qml` (ctest
   `tst_extensionviews_qml_atrament` and its `_phone`; ShellExtensionView loads it) on the habits'
   page — the header and pager drawn by Atrament with no delegate, › and the way back clicked, →
   and Page Up, "Add habit" asking its form. **The gym's** too (`tst_extensionviews_qml_atrament_gym`
   and `_phone`, the gym switched on by the test): "Start a workout" and the dialog's plan clicked,
   the first exercise's weight typed into its stepper (a click, Ctrl+A, 90, Enter) and written to
   its line, "+ set" starting the rest timer drawn on the page, its Skip, the Progress tab. **The
   flashcards'** (`tst_extensionviews_qml_atrament_flashcards`, `_phone`): "Study" opening the
   review, Space showing the answer, 3 grading it and the next card shown, Escape back to the
   decks (the route's key, left by the view to the page). **The
   measurements** (2026-11-30, docs/PERFORMANCE.md "Atrament's extension views"): a 900-line view's
   first frame 7 ms, a scroll step 0.5 ms (0.9 with the CPU renderer), a tap 12 ms — the Luau
   render's. Open: the types of the options; the QML list's frames over the same model.

### M4: the core's part — what the own platforms need from it (lead's decisions, 2026-11-30)

The platform streams asked (Android's native audit, the web's, Windows' appearance, the GPU's
measures); each is an addition — a defaulted virtual, a field, a builder — so no platform breaks,
and each comes with the test platform's and the Qt host's side, so it is no dead code. **Built
2026-11-30**: the appearance with reduced motion, sharing, the safe area and the fling's limits
(described under "Architecture", where the platform interface is) and the glyph lookup the scene's
cost asked first; the rest below as each lands.

* **The window's appearance** — night mode, reduced motion, high contrast, the text's scale (Android's
  `fontScale` and nonlinear scale, Windows' text size, the web's `prefers-*`): `struct Appearance
  { bool dark; bool reducedMotion; bool highContrast; float textScale = 1; }`,
  `PlatformWindow::appearance()` and `Callbacks::appearanceChanged`, `Window::appearance()` for
  views (a change draws a frame). Views take the text scale through ThemeTokens (Theme's
  `fontScale` already scales the QML's; standalone, the app multiplies its text tokens by it);
  reduced motion stops the fling's and the spinner's animations at their end state.
* **Touch targets** — Android's 48 dp, others' 24: `Platform::minimumHitSize()` (0 by default: no
  change), by which a pressable element's hitbox and its accessibility bounds grow around its
  drawn box (centred, never over a neighbour's own drawn box: the growth stops halfway), as
  Material's minimum interactive size; the drawing stays. ThemeTokens' `touchTarget` stays the
  design's (what an element is drawn as), this is the platform's floor. **Built** (2026-11-30):
  `Window::hitsAt` takes the drawn boxes as before, then the nearest pressable hitbox (a click's,
  not disabled) whose box grown to the minimum (kept inside its content mask) holds the point goes
  on top unless it is hit already — the nearest drawn box when two grown ones overlap (the topmost
  of equally near ones), none below what blocks the mouse; a pressable element's accessibility node has the grown
  box (`Window::grownHitBounds`); the Qt host gives 48 on Android, the test platform what a test
  sets (`setMinimumHitSize`). Tests: `tst_atrament_ui` smallTargetsGrowToTheMinimum,
  nearestGrownTargetTakesTheTap, growingStopsAtWhatBlocks, growingOnlyWherePlatformAsks,
  grownTargetsForScreenReaders.
* **Accessibility**: `Div::ariaLive(Live::Polite | Assertive)` → `AccessibilityNode::live` (a change
  of its name or text announced: Android `setLiveRegion`, the web's `aria-live`, AT-SPI's
  `live` attribute through AccessKit); `Div::ariaValueText(…)` → `valueText` (a slider's "100 %":
  Android's state description, `aria-valuetext`; the slider control sets it); `Div::paneTitle(…)`
  → `paneTitle` (a view that replaces the content announces it: `setAccessibilityPaneTitle`,
  a region's label); a text input's node bounds its field's padded box, its placeholder its hint.
* **Sharing**: `Platform::share(const ShareRequest &)` as the Android stream wrote it (title, text,
  files, MIME type; false: none, the caller copies), the Qt host's over the app's AndroidBridge.
* **The safe area**: `PlatformWindow::safeArea()` (insets in logical px, `Callbacks::resized` on a
  change) and `Window::safeArea()`; a view pads its bars by it (edge to edge).
* **The fling's limits**: `Platform::flingLimits()` (the minimum and maximum velocity; Android's
  `ViewConfiguration` scaled ones), `ui/touch.h`'s 50 and 8000 its defaults.
* **The Linux stream's asks** (2026-11-30): *keys between `focus()` and the next frame* — a key
  for an element focused since the drawn frame waits for that frame (the window draws it first, at
  once), so it reaches the element's own listeners, not the old path's (**built**:
  `Window::dispatchInput`, `tst_atrament_ui` keyBeforeTheFrameReachesTheNewFocus); *Tab in the gallery* — the
  focus ring follows a Tab (a refresh with the new focus, as above); *the appearance for views* —
  `Window::appearance()` (per window, built), no second one on the platform; *the title bar where
  `decorations()` is `Client`* — a core control, `titleBar(title, buttons)` in `controls.h`: a
  drag area calling `PlatformWindow::startMove`, the corners and edges `startResize`, double-click
  to maximize, the buttons the platform asks for (GNOME's: close at the right), its height the
  theme's; the shell's root draws it (step 12's last slice), the gallery first (**built**:
  `titleBar(id, title, buttons, maximized, onClose, words, look)` and `windowEdges(content,
  width, corner)`, the buttons as `PlatformWindow::titleBarButtons()` lays them out — GNOME's
  `gtk-decoration-layout` by the Linux platform —, the words for screen readers the app's
  `TitleBarWords`; corners without diagonal cursors yet); *PRIMARY* —
  `Platform::writePrimarySelection(text)` and `readPrimarySelection()` (no-ops by default; Wayland's
  primary-selection protocol, X11's PRIMARY): a text input writes its selection there as it
  changes and pastes it on a middle click (**built**: `TextInput::selectionMoved`, `pastePrimary`;
  a password's never written); *drag and drop* — while a drag moves the platform knows only the
  offer's MIME types (Wayland's `wl_data_offer`, XDND's types before XdndDrop), the data comes
  with the drop: `DragOffer {mimeTypes, allowed}`, `DragData {texts by MIME type, files as UTF-8
  paths}`, `DropAction` (None, Copy, Move, Link; `DropActions` their bits); the platform window's
  callbacks `dragEntered(point, offer)` / `dragMoved(point)` return the action the element under
  the point would take, `dragLeft()`, `dropped(point, data, action)` whether it was taken;
  `Div::onDragOver(offer → action)`, `Div::onDrop(data → taken)`, `Div::draggable(data, allowed)`
  starting `PlatformWindow::startDrag` once a mouse press moves past the slop; the test platform
  simulates both ends (the signatures on `t3/atrament-core-dnd` first, for the Linux platform).
* **The scene's cost** (GPU's measure: 4.4 M instructions a scroll step against GPUI's 4.6 M whole
  step): the lead takes the stream's measures and proposals into the core's own work — a frame's
  element tree, layout and scene for the rows that did not change (the list's rows cached by key
  and their scene fragments replayed) is the first candidate.

* **The web stream's asks** (2026-11-30; decisions, the first two to build after the
  window of 2026-11-30 13:20):
  * *Damage* — the browser's CPU path rasters and puts the whole window each frame (a key 21 ms
    at 4× CPU). `Scene` gains `std::optional<Rect> damage` (device pixels; none: all of it), set
    by the Window before `present()`: the union of the bounds (cut by their masks) of the
    primitives in one frame and not in the other — new and gone, compared by value whatever
    their order —, the whole window when the size or the scale changed or no frame came before
    (an atlas tile two consecutive frames share holds the same glyph: eviction takes only tiles
    unused for long, so it needs no rule). A platform reads `scene.damage()` and gives it to
    `RasterRenderer::render(…, damage)` and to its put; the GPU path may ignore it.
    `PlatformWindow::present` keeps its signature. **Built** (2026-11-30): `sceneDamage(before,
    after)` in scene/ (each primitive kind compared by all its values — a picture by its image
    object —, matched through a hash of its kind and bounds), worked out by the Window only for a
    platform whose `PlatformWindow::usesDamage()` says it draws only the damage (false by default:
    no cost for the others; the test window's true). The damage is the change on the frame
    presented last: a platform drawing into several buffers in turn adds the damages since that
    buffer was drawn (its age). On the way `Window::draw` was split (its tail as
    `presentFrame`, `dropStaleStates`): CRAP 14 → 9. Tests: `tst_atrament_scene` (the same scene,
    a changed or moved primitive, any order, new and gone ones cut by their masks, every kind),
    `tst_atrament_ui` (damageOfAFrame: none first, a box's in device pixels, nothing when nothing
    changed, none after a resize and a new scale; and the cursor and the accessibility call the
    split moved: cursorFollowsAFrameUnderAStillPointer, noFrameInsideTheAccessibilityCall).
  * *Appearance* — built already (`Appearance::reducedMotion`, `dark`, from the platform); the
    framework's animations following reduced motion are the manager's item.
  * *Drop* — built (PlatformWindow's `dragEntered` / `dragMoved` / `dragLeft` / `dropped` with
    `DragOffer` / `DragData`, `startDrag`, `dragEnded`; `Div::onDragOver` / `onDrop` /
    `draggable`): the browser feeds them from its drag events, as Wayland's and X11's do.
  * *Pinch* — a gesture, not the window's scale: a `PinchEvent {position (its center), scale
    (relative to the step before), phase, modifiers}` input to the elements under its center
    (`Div::onPinch`, innermost first, stopped as a wheel is; a pinch ends a fling); a zoom is the
    app's setting. Ctrl and the wheel stay a wheel with `modifiers.ctrl` (the app maps it).
    **Built** (2026-11-30): the event, `onPinch` (registered beside the mouse's listeners, not in
    them), `TestWindow::simulatePinch`; `tst_atrament_ui` (pinchToTheElementUnderItsCenter,
    fingersPinchingLeaveNoHover: fingers' leave no hover where they ended, a touchpad's — its
    `pointer` Mouse — leaves it under the pointer), `tst_atrament_touch` (pinchEndsAFling). The
    platforms feed it from their gestures: the browser's ctrl+wheel from a touchpad and two
    fingers, Android's ScaleGestureDetector, Qt's ZoomNativeGesture.
  * *M5's step 2* — the editor's model (BlockListModel, PageController and what they use)
    out of `brulion_editor` into a library on QtCore / QtGui only, so PageView links no Qt Quick;
    the split is designed in "M5" before anyone moves a file.

* **The extensions stream's asks** (2026-11-30, built): *a wheel over an embedded view* — the
  window answered "handled" for any input over a hitbox, so the Qt host accepted every wheel and
  the page holding an extension's view (or a group of Settings) never scrolled. A wheel or a pinch
  is now the window's only when something used it — a container scrolled (each stops it), a
  listener stopped it (the code view's and the diff's sideways wheel do when they move) —; a
  press, a move, a release over a hitbox stay the window's (`takenByWindow`;
  `tst_atrament_ui::wheelTakenOnlyWhenUsed`, the extension view's test without its expected
  failure). *A switch's row on touch*: 32 px; a switch's and a check box's rows are BSwitch's and
  BCheckBox's now — 28 px at least, 44 on touch (`toggleRowHeight`;
  `tst_atrament_controls::rowsATouchTargetOnTouch`).
* **A press over nothing that takes presses** (2026-11-30, with the toasts): an Atrament item laid
  over Qt Quick's (BToastHost's stack over the page) answered "handled" for a press anywhere over a
  hitbox, and the Qt host accepted every press — the list under the stack lost its clicks (the
  tasks view's chips beside a toast's pill). A press is now the window's only over a hitbox that
  takes presses (`Hitbox::takesPress`, `Div::takesPresses`: a click, mouse-down or drag listener,
  a focusable or a scrolling element, one that blocks the mouse); over a hover-only or a
  cursor-only one or over nothing the host ignores it, Qt Quick hands it to the items under, and
  its release goes there too (the item keeps no pressed button for it). A toast's pill takes no
  press either, as BToast (a Control lets them through to what is under it; only its buttons take
  them). A finger stays the item's whole
  (`tst_atrament_ui::pressTakenOnlyWhereSomethingTakesIt`,
  `tst_atrament_qt_input::pressOverNothingGoesThrough`,
  `tst_atrament_toasts::pressOnAPillGoesThrough`).

**M4's gate — the app runs with no QtGui / QtQuick loaded on Linux and Android — split**:
* **The lead (core, shell)**: M3's end — every view of the default journey and the shell drawn by
  Atrament —, then an app entry without Qt Quick: `brulion` built with `BRULION_ATRAMENT_APP`,
  its root view Atrament's (the shell), the app's C++ (Workspace, the models) reached directly,
  not through QML; QtCore stays (the app's core is Qt-typed: D2's line is the framework, not the
  app); the core's QtGui users (`QTextDocument` in io, `QImage` in the picture cache, `QColor` in
  looks) replaced or moved behind the platform.
* **Linux (stream 3)**: the app's window, input, IME, clipboard, drag and drop, decorations and
  accessibility (AccessKit) on Wayland and X11 under that entry; the gate's check on Linux: the
  process's maps hold no `libQt6Gui`/`libQt6Quick` (a test reading `/proc/self/maps`).
* **Android (stream 5)**: the same entry as a GameActivity's native library with its own
  `InputConnection`, AccessibilityNodeProvider, insets and lifecycle, the APK without Qt Quick's
  libraries; the gate's check there (the loaded libraries on the emulator).
* **GPU (stream 2)**: the renderer under both, no QRhi.
* **Views (stream 7) and extensions (stream 8)**: their views drawn by Atrament (the journey's
  first, the rest after); until then a QML view keeps Qt Quick loaded, so the gate waits for them.
The order: the shell and the entry first on Linux (the desktop the project is built on), Android
next.
**The app's entry** (agreed with the Android stream; on Android behind `android/androidprogram.h`):
`std::unique_ptr<atrament::App> brulion::app::makeApp(std::shared_ptr<atrament::Platform>,
const AppStart &)` and `OpenedApp brulion::app::openApp(atrament::App &, atrament::PlatformWindow &)`
returning `{atrament::Window *window; std::function<std::string()> saveState}`, in an app module
free of platform code: `AppStart` holds the notebook's path, the data and config folders, the
locale, a font loader (the APK's assets through a callback) and `savedState` — the app's own
string (its route, scroll, a draft) the platform keeps across a process's death (Android's
`onSaveInstanceState`) and gives back; Linux's entry gives none unless a session is restored.

**Built on Linux** (2026-11-30, stream 3; the shape agreed with the lead and the Android stream):
`src/app/entry/appentry.h` (`brulion_app_entry`) — `AppStart` as above, its notebook a UTF-8 string
(a folder; on Android a SAF tree's URI) and `loadFonts` a callback filling the collection (the
fallback families are the app's: makeApp sets them); `makeApp(platform, start)` returns an
`AppEntry {start, app, error, state}` — the framework's App beside the app's own state (the shell's
`Workspace` opened in C++, the days' `JournalListModel`, the root `JournalView` over the editor's
model), not inside the App: the App is the framework's environment; each platform's main keeps the
AppEntry. `openApp(entry, window)` opens the root in the window. The app's C++ is QtCore's (QTimer,
socket notifiers, queued signals, deleteLater) while the window is Atrament's: Qt's loop runs as the
platform's rounds — `qtloop/qtdispatcher.h` (`brulion_atrament_qtloop`, QtCore only), a
`QAbstractEventDispatcherV2` over a platform's loop (`qtloop/loophost.h`, Qt-free: post, timers,
an fd's two sides, one wait), here `freedesktop/qtloophost.h` over the platform's `EventLoop` (Qt's
timers its timers, socket notifiers its watched fds — the loop now watches an fd's writing side
too —, an event posted from any thread wakes its poll, a lost display ends the app). The same
dispatcher rides Android's main looper, where Qt's loop never runs (Java's does): a post wakes the
looper with a task that sends Qt's posted events, deleteLater's too — weighed by Qt's loop levels,
so an object that asked deleteLater and entered a nested loop lives until that loop returns
(`tst_atrament_qtloop`: the looper's rounds alone run timers, posts from other threads, deleteLater
and socket notifiers). `brulion-atrament --vault <folder>
[--profile <name>]` (`src/app/entry/linux`) is the entry on Wayland (X11 without a compositor):
the profile and names as the Qt app's, the fonts from the source tree's assets/fonts (or
BRULION_ATRAMENT_FONTS; `FontCollection::addFontFilesIn`), AT-SPI as the gallery's, SIGTERM / SIGINT
ending the loop as closing the window does; its fonts from BRULION_ATRAMENT_FONTS, else
<prefix>/share/brulion/fonts beside an installed program (`BRULION_INSTALL_ATRAMENT_ENTRY=ON`, off by
default: the packages ship the Qt Quick app), else the source tree's (`fontsFolder`); the app's words in the system's language (the Qt
app's translations, ":/i18n/", also in brulion-atrament); the journal's words are ContentJournalDay's
(translated; a touch-first device — `AppStart::touch`, Android's — taps, a desktop clicks) and its
days' long dates the app's language's (`tst_app_entry` wordsForTheDeviceAndLanguage, in Polish); its
window's app id is the Qt app's desktop id
(`WindowOptions::appId` = `ipc::kDesktopId`, io.github.januszbit.brulion: Wayland's xdg_toplevel app
id, X11's WM_CLASS both names; empty, the platform's default `brulion-atrament`). `saveState` (2026-11-30) keeps the journal's place —
`{"view":"journal","date":…,"offset":…}`, the day at the view's top and how far into it — and
`AppStart::savedState` restores it once that day is listed (a queued look at each listing until it
is, given up when the user scrolled first: theirs wins); a state it cannot use (not JSON, another
view's, no date, a day never listed) opens at today (`tst_app_entry`: a place down the stream
restored in a new process, today's own place, a user first, four unusable states). Tests: `tst_atrament_qtdispatcher` (timers on time and
stopped, an object's timers gone with it, each side of a socket, a post from another thread waking
a waiting loop, deleteLater — not under a nested loop —, the platform's tasks in Qt's loop, a lost
display),
`tst_atrament_eventloop` (an fd's two sides), `tst_app_entry` (a notebook's day drawn in the window,
read from its accessibility tree; a notebook that cannot open), `tst_app_entry_linux` (the command
line, the folders, the fonts' folder) and **`tst_atrament_m4gate`**: brulion-atrament on a headless
sway shows its window, its `/proc/<pid>/maps` is read for libQt6Gui / libQt6Quick, SIGTERM ends it
with code 0. The maps hold both today — an expected failure (`ATRAMENT_M4_GATE=enforce` makes it a
failure) until the edges below are cut. **What pulls Qt Quick in** (lld `--why-extract`, measured
2026-11-30; brulion-atrament needs Quick, Qml, Multimedia, OpenGL, poppler-qt6, LayerShellQt, Gui):
(E1) AUTOMOC's one `mocs_compilation.cpp.o` per library — one QObject of brulion_content pulls
every class's moc, through SearchResultModel the shell's, and through it AppController (Qml,
Multimedia via media::Transcriber, the tray's layer shell): per-file moc includes cut it;
(E2) `Workspace::attachAttachments` → workspacepdf → pdfview's PdfPagePictures → PdfViewImageProvider
(a QQuickImageProvider), and `platform::pdfAvailable` → poppler-qt6; (E3) `planning::EventSource`'s
moc → GraphItem / GraphScene (QQuickItem) — likely gone with E1; (E4) `shell/localai.cpp` →
`ui::MemoryPolicy` (Quick, Qml) → NearView (a QQuickItem); (E5) QtGui itself, the lead's part
(QImage, QColor, QTextDocument). The order proposed: E1, E4, E2, E3, each cut agreed with its
owner first. **E5 designed (2026-12-01, the lead)**: on Android the entry maps QtGui (≈ 2 MB PSS of
the app's 67 MB; M5's aim is 60) for, by the symbols libbrulionatrament.so takes from it:
QGuiApplication's clipboard, applicationState, allWindows, primaryScreen and platformName;
QClipboard; QDesktopServices::openUrl; QColor (fromString, name, redF…); QImage; QBrush and
QGradient — and, past E2, poppler-qt6 and the paper documents' QTextDocument. The cuts, in this
order, each a step with its test and the owner of its code:

1. *The platform's services*: the clipboard is ui/platform.h's already (`writeClipboard`,
   `readClipboard`); the application's state (active, background), opening a URL and the
   screen's size join it, so the core asks Atrament's platform and only the Qt host answers
   through QGuiApplication. The lead's (the core), each platform's stream its own answer.
2. *Colours*: QColor's parsing and naming in the code the entry runs (the theme's tokens,
   `lookmap`'s callers outside QML) become base/'s `Color` parse and format — pure, tested
   against QColor's results for every token the themes use; `lookmap.h` stays the Qt host's.
3. *Pictures*: QImage in what the entry draws (attachments' thumbnails, media covers, page
   icons) goes through raster/'s image data, decoded by the platform (Android's
   ImageDecoder, the browser's, a small decoder on the desktop) — the views' and media's
   streams, after their measurement.
4. *QBrush / QGradient*: what uses them (the drawing's and canvas's fills) paints through
   Atrament's own; then
5. *The paper documents and poppler*: brulion_core_io_paper (PDF, printing, DOCX) and
   poppler-qt6 stay out of the entry, their own library loaded when a document is exported
   or a PDF opened.

The gate: `tst_atrament_m4gate` reads `/proc/<pid>/maps` for libQt6Gui as well, enforced
once step 5 is in; each step's commit gives the entry's PSS on the emulator before and after.

**The Linux entry's share of QtGui** (2026-12-03, `brulion-atrament`, Debug, Clang; counted as the
dynamic symbols it takes from libQt6Gui, each object it links found with lld's `--why-extract`): 148
symbols — QImage 27, QPainter 18, QImageReader 18, QUndoStack 14, QColor 8, QWindow 7, QImageWriter 7,
QGuiApplication 7, QPainterPath 5, QClipboard 5, QTextDocument 4 and fewer of the rest. Two users the
cuts above do not name yet: **QUndoStack / QUndoCommand** (QtGui's since Qt 6: the editor model's
PageController) and **QWindow, QWindowSystemInterface, QHighDpiScaling** (`ui/uiscale.cpp`, which
AppSettings links for `cleanInterfaceScale`). Much of the rest comes through AUTOMOC's one moc file per
library (E1 again): linked for any QObject of its library, it pulls every class with a moc there. The
first such cut: FakeEditorHost, the editor's test double, keeps its moc in its own file
(`#include "moc_fakeeditorhost.cpp"`), so the model's moc file no longer pulls it — 148 → 125
symbols (QTextDocument, QPainterPath and the gradients gone, QPainter 18 → 11). Then the interface
scale's pure choices in their own file (`ui/uiscale_choices.cpp`: AppSettings links only them, not
uiscale.cpp's QHighDpiScaling and windows) — 125 → 120 (QWindowSystemInterface and QHighDpiScaling
gone); and the platform's startup notification (the one function of `platform.cpp` that needs a
window, the entry linking that file for `copySensitiveText`) in its own file — 120 → 114, QWindow
gone. And the first part of cut 1: the app's state (in front, behind a window, hidden,
suspended) through `platform/appactivity.h` (`AppActivity`, QtCore only), which the Qt app feeds
from QGuiApplication and the entry from its window's activity (`Window::onActiveChanged`) — the
page's save as the app leaves the front, sync, the devices' list and the notifications read it,
not QGuiApplication (whose state the entry never had: it counted itself always away) — 114 → 112.
The display's scale for the PDF's thumbnails through `platform/displayratio.h` (read when asked from
a source: the Qt app's primary screen, the entry's window) — 112 → 110, QScreen gone.
The clipboard through `platform/clipboard.h` (`Clipboard`, QtCore only: the clipboard and the
selection, `readsAtOnce`, `supportsSelection`): the Qt app installs QClipboard's
(`platform/qtclipboard.h`), the entry one over Atrament's platform (text only: what the app set is
given back with its formats while the system holds its text) — the editor's copies and pastes, Vim's
registers, PDF selections, secrets and exports go through it — 110 → 102: QClipboard and
QGuiApplication gone from the entry.
The editor's history in QtCore (`editor/undostack.h`: `UndoStack`, QUndoStack's behaviour for what
PageController uses — a pushed step done at once, the waiting redo steps dropped, steps of one id
merged, setIndex step by step) — 102 → 85: QUndoStack and QUndoCommand gone. Cut 2's first part:
colours read from text without QColor (`util/colors.h`: `parseColor` reads what QColor::fromString
reads, every name QColor knows and its hex forms, tested against QColor; `colorHex` writes QVariant's
text of a QColor; a QColor from QML reaches it as that text) in the look maps of the editor, the
views and the content models — 85 → 79; and the spelling underline's colour as text
(PageController's `spellMarkedHtml` takes QML's colour as a QVariant, read by `parseColor`) — 79 → 74,
QColor gone from the entry. Opening a URL (a note's link, a backup's or the logs' folder, a PDF in
another app) through `platform/openurl.h` (`openUrl`, an opener installed: QDesktopServices in the Qt
app, `platform/qturlopener.h`; in the entry Atrament's `Platform::openUrl` — xdg-open started detached
on Linux (`freedesktop/launch.h`), ShellExecute on Windows, `ACTION_VIEW` on Android, a new tab without
an opener in the browser; none in tests, which open nothing) — 74 → 73, QDesktopServices gone. What is
left: pictures (QImage, its reader and writer, QPainter: cut 3). `brulion_pdfview`'s classes keep
their moc in their own files (E1): the thumbnails the Workspace makes no longer bring the PDF viewer's
page pictures (`pdfpagepictures`, `pdfpicture`) — 773 → 770 objects linked, two picture users fewer.

**Cut 3, pictures (designed 2026-12-03, the lead)**: what is left of QtGui in the entry is QImage
and its reader, writer and painter in ten users — the picture cache and the pictures' sizes (the
editor), the AI's pictures and the web pictures (shell), the attachments' OCR and its Tesseract
backend, the PDF's thumbnails and pages (PDFium), the document scanner. In steps, each with its
test against QImage's results:

1. *Sizes from the headers* (done 2026-12-03): `util/pictureheader.h` reads a picture's size and
   EXIF orientation from its first bytes — PNG, JPEG (its frame within the first MB), GIF, BMP,
   WebP — as QImageReader's `size()` and `transformation()` give them (`tst_pictureheader`: every
   orientation in either byte order, Qt's own files, every truncation), so the editor's layout
   sizes them without an image plugin (the Qt app gains too: no plugin asked); any other format,
   and SVG, still through QImageReader, the platform's codec's in step 3.
2. *Pixels* (done 2026-12-03 but the scanner's warp, which comes with the scanner in step 3):
   `util/pixels.h`, RGBA8 premultiplied (Atrament's `DecodedImage`'s contract) and what the users
   do to them — scaled by area averaging (larger: bilinear), fitted as `QSize::scaled` fits, turned
   by an EXIF orientation as Qt's readers turn it, flattened on a colour as QPainter draws, grey as
   Qt 6's Grayscale8 (luminance in linear light, alpha left out), premultiplied as `qPremultiply`
   (`tst_pixels`, against QImage); a quadrilateral warped flat (the scanner) still to come.
3. *The codec*: `platform/picturecodec.h` decodes (bytes, the longer side wanted, turned upright)
   into pixels and encodes PNG and JPEG — the Qt app's over QImageReader / QImageWriter (every
   plugin it has), the entry's over Atrament's `Platform::decodeImage` (Android's ImageDecoder,
   WIC, the browser's) with PNG written by miniz and JPEG by a small encoder of our own; the users
   move over one by one (PDFium's pages go straight into pixels). First (2026-12-03): a picture
   pasted into a page or the AI chat comes from the clipboard as PNG (`Clipboard::imagePng`: the
   Qt app's encodes QMimeData's QImage, the entry's has none) — 73 → 68 symbols. Then the codec
   itself (`platform/picturecodec.h`, `pictureCodec()` shared, so a worker keeps the one it has):
   the Qt app's over QImageReader / QImageWriter (`qtpicturecodec.h`, installed by main.cpp and by
   the tests that decode), the entry's over Atrament's `decodeImage`, `decodesImageFormat` (each
   platform's list: the system's libraries on Linux, WIC's own codecs, ImageDecoder's, the
   browser's) and the SVG reader's size, PNG written by miniz (`util::encodedPng`); the AI's
   pictures (`Workspace::aiPicture`) are its first user — 68 → 67.
4. *Linux's decoder* for Atrament's own platforms (done 2026-12-03: `freedesktop/imagedecode.h`,
   `decodeImage` on Wayland and X11): the system's libpng (the simplified reader; a 16-bit file
   without gAMA taken as sRGB, as Qt and browsers take it), libjpeg-turbo (decoded at the smallest
   eighth that keeps the side asked, Adobe's CMYK, the first EXIF segment's orientation) and libwebp
   (scaled by its own rescaler; an animation left to the caller), each where pkg-config finds it —
   the libraries Qt's own plugins decode with on Linux, so untrusted notes meet the same code as in
   the Qt app (Wuffs, memory-safe, was the other candidate: no lossy WebP, a vendored decoder to
   keep up to date). At most 256 MB of pixels (Qt's allocation limit): a header claiming more costs
   nothing. `tst_atrament_imagedecode` against QImage: PNG of every kind exactly, JPEG in the eight
   orientations and fitted, WebP lossy and lossless, prefixes and broken bytes, eight threads at
   once; valgrind-clean. GIF stays QImageReader's in the picture cache (its animations too).

Then the entry's QtGui is none: `tst_atrament_m4gate` enforces QtGui's absence on Linux.
Next by the same
measure: the moc files of brulion_content (→ PageTools → Workspace), brulion_pdfview (→ the PDF
viewer's model), core sync, backup and github.

**Not yet**: the shell as the root (the lead's, slice 7), the journal's looks from the theme's
tokens (the defaults until the tokens come without QML), `BRULION_ATRAMENT_APP` making it
`brulion`.


### M4, step 1: Wayland without Qt (designed and built 2026-11-28)

The first platform of Atrament's own: `src/atrament/wayland/` (module `wayland`, built where
wayland-client, wayland-protocols, xkbcommon and wayland-scanner are found; no Qt), implementing
`ui/platform.h` as the Qt host and the test platform do:

* **WaylandPlatform**: connects to the compositor (`WAYLAND_DISPLAY`; none: `connect()` gives
  null), binds wl_compositor, wl_shm, wl_seat and xdg_wm_base (xdg-shell, generated by
  wayland-scanner from wayland-protocols), and runs the loop: `poll()` on the display's fd, an
  eventfd for `post()`ed tasks and the nearest `postDelayed()` timer as the timeout (the
  steady clock, cancelled by id). The clipboard is the process's own at first (wl_data_device
  next).
* **A window**: wl_surface + xdg_surface + xdg_toplevel (its title; the compositor's size from
  `configure`, the window's default before; `close` → Callbacks::closed). `requestFrame()` asks
  for the surface's frame callback (or draws at once before the first one); `present()`
  rasterizes the Scene with the CPU renderer (D6) into a RasterTarget and copies it into a
  wl_shm buffer (premultiplied RGBA → ARGB8888 in the compositor's byte order), attached, damaged
  and committed; two buffers, the free one drawn into (its `release`).
* **Input**: wl_pointer → MouseMove / MouseDown / MouseUp (Linux button codes: left, right,
  middle, back, forward) and ScrollWheel (axis values in surface px, a wheel's discrete steps as
  lines of 40 px), the pointer's enter / leave; wl_keyboard → its keymap compiled by xkbcommon,
  KeyDown / KeyUp as Keystrokes named as the Qt host names them (`enter`, `left`, `pageup`,
  `f5`, letters lower-case…) with the typed text (`xkb_state_key_get_utf8`, never control
  characters nor with Ctrl / Super), the modifiers from the keyboard's state, key repeat from
  `repeat_info` (a timer), the window active between `enter` and `leave`.
* **Not in step 1**: fractional scale (`wp_fractional_scale_v1`; the buffer is at scale 1, or the
  output's integer scale from `preferred_buffer_scale`), the cursor's shape
  (`wp_cursor_shape_v1`), text-input-v3 (input methods), touch, the data device, AccessKit.

The pure parts are their own functions, tested without a compositor (`tst_atrament_wayland`):
keysyms to Keystrokes, button codes to buttons, axis values to wheel deltas, a RasterTarget's
pixels into a shm buffer. With a compositor — a headless weston started by the test when
`weston` is on PATH (`nix shell nixpkgs#weston`; skipped otherwise, the Nix sandbox has none) —
the gallery's view opens in a window, gets its configure, presents frames and receives its frame
callbacks, the buffer committed being the frame the CPU renderer drew. The gallery's views move
into a Qt-free library (its fonts' loading stays with the Qt app), so
`atrament-gallery-wayland` shows the gallery with no Qt library loaded — M4's gate for Linux,
measured by its `ldd` and a run under the headless compositor.

**Built** (2026-11-28): `src/atrament/wayland/` — WaylandPlatform (xdg-shell from wayland-scanner,
two-or-more wl_shm buffers from a memfd, the frame callback, the loop) and InputRouter: the seat's
pointer and keyboard as Atrament's events, the Wayland listeners only unpacking their arguments
into it (the keymap by xkbcommon, a key repeating after the compositor's delay at its rate, a
window gone forgotten). The gallery's views are the Qt-free `brulion_atrament_galleryview`
(their fonts from Qt resources: `galleryfonts.cpp`, for the Qt apps); `atrament-gallery-wayland
[--section n] [--quit-after-frames n]` runs them. Tested by `tst_atrament_wayland` (40 checks):
keysyms (the Polish layout's letters, Shift, Ctrl, function keys), buttons, the wheel, double
clicks, UTF-8 both ways and broken sequences, pixels into a padded shm buffer, the router's
pointer (enter, drags, double clicks, leave, a window gone) and keyboard (a real "pl" keymap:
AltGr+a is ą, Ctrl, repeat after its delay and at its rate, stopped by its release, leaving or a
window gone) — and on a headless weston (`nix shell nixpkgs#weston`): a window configured, its
first frame's pixels in the committed buffer, a change drawn at the frame callback, posted tasks,
timers and a cancelled one; the gallery's four sections drawn by the program with no Qt library
(its `ldd`: libwayland-client, no libQt). **Not yet**: the gallery's input on a real compositor
(weston's headless backend has no seat: the router is tested directly), fractional scale, the
cursor's shape, text-input-v3, touch, the data device, AccessKit.

### M4, step 2: Android without Qt (designed 2026-11-30)

Atrament's own Android platform: `src/atrament/android/`, the gallery first as an APK with no Qt
library (`atrament-gallery.apk`), then the same platform under Brulion's own activity.

**No GameActivity.** GameActivity (AGDK) brings two things: its native glue, which runs the app
on a thread of its own, and GameTextInput, its own `InputConnection` over a plain text buffer.
Atrament wants neither: the input method's calls must reach the focused element's `InputHandler`
(D10) with the field's real text around the caret, and every call a `View` gets — the input
method's, the accessibility service's, the window insets, the touch and key events, the
surface's — arrives on the main thread. So the platform is a `View` of ours, `AtramentView` (a
`SurfaceView`, Kotlin, `src/atrament/android/kotlin/`), and everything runs on the main thread's
looper: one thread, one writer, no locks (as on Wayland). What GameActivity's glue did is a page of
NDK calls: `ANativeWindow_fromSurface`, `AChoreographer` for the frame, `ALooper` for tasks.

* **AndroidPlatform** (`androidplatform.{h,cpp}`, built for Android only): `post()` writes an
  eventfd the main looper watches (`ALooper_addFd`); `postDelayed()` keeps its timers by the
  steady clock with one timerfd armed for the nearest; the clipboard through the view
  (`ClipboardManager`, a JNI call). The double-click, slop and long-press values from
  `ViewConfiguration`, handed over when the view starts.
* **AndroidWindow**: the surface's `ANativeWindow` (`surfaceCreated` / `Changed` /
  `Destroyed`); `requestFrame()` posts an `AChoreographer` frame callback; `present()` rasterizes
  the Scene with the CPU renderer (D6) and copies its rows into the locked buffer
  (`WINDOW_FORMAT_RGBA_8888`, premultiplied — the renderer's own pixel order, so a row is a
  `memcpy`). The scale is the display's density (`DisplayMetrics.density`: a logical px is a dp),
  the content size the view's size in dp. Without a surface (the app in the background) a frame is
  not drawn, only remembered. The GPU renderer through gpu/'s `GpuPresenter` (WebGPU over
  wgpu-native, Vulkan only; `scripts/wgpu-native-android.sh` builds it, `scripts/atrament-android.sh`
  links it in statically when it is there) draws when `debug.atrament.renderer=gpu` asks for it,
  the CPU renderer otherwise or when it cannot (no Vulkan); its WebGPU surface goes before the
  window it is on. On the emulator (API 36, Vulkan through swangle) the gallery's frames are the
  GPU's and the 33 checks pass with it (`ATRAMENT_EMULATOR_RENDERER=gpu`).
* **Input** (`androidinput.{h,cpp}`, pure: built and tested everywhere): a `MotionEvent`'s action,
  pointer, tool type and buttons → MouseDown / MouseMove / MouseUp with `PointerKind::Touch`,
  `Pen` or `Mouse` (the first pointer only; a second finger cancels, as the window's touch
  gesture expects), a hover and a mouse wheel (`ACTION_SCROLL`, its axis values as lines);
  a `KeyEvent`'s key code and meta state → a Keystroke named as the other platforms name it
  (`enter`, `backspace`, `left`, `pageup`, letters lower-case) with its typed text.
* **The input method** (`imeconnection.{h,cpp}`, pure): Android's `InputConnection` over the
  focused element's `InputHandler`, offsets in UTF-16 units as Android's are —
  `commitText` and `setComposingText` with their `newCursorPosition` (after the text when > 0,
  before it when ≤ 0), `setComposingRegion` (marks text already there: Gboard's way of taking a
  word back after a Backspace), `finishComposingText`, `deleteSurroundingText` and its code-point
  form (never splitting a surrogate pair; a composition around keeps its marked range),
  `getTextBeforeCursor` / `getTextAfterCursor` / `getSelectedText` from the field's real text,
  `getExtractedText` (the whole text or its first `hintMaxChars`, with the selection),
  `setSelection`, the context menu's select all / cut / copy / paste, `beginBatchEdit` /
  `endBatchEdit`. After a change it tells the view the selection and the composing region
  (`InputMethodManager.updateSelection`, once per batch); a focus moving to another field, or text
  changed by something else than the input method, restarts the input (`restartInput`). The
  Kotlin `AtramentInputConnection` only forwards each call through JNI; `EditorInfo` from the
  handler's `Purpose` (text, URL, email, number, password, multiline, search: the IME's action and
  caps; a search field without suggestions, its action key "search").
* **Lifecycle**: the surface's loss draws nothing and frees no state; `onTrimMemory` gives back
  only on a real signal (`TRIM_MEMORY_BACKGROUND` and above: the atlas's pages, the renderer's
  target), never on a pause — "smoothness over memory". A process ended in the background comes
  back as it was: the program's state as text (`androidprogram.h`: `openAndroidProgram` takes
  `AndroidStart::savedState`, the program's `saveState()` gives it), kept by the activity's `onSaveInstanceState` (the gallery:
  its section; checked on the emulator with `am kill` in the background).
* **Next, in this order**: window insets (the system bars and the keyboard as the window's safe
  area; the focused field kept above the keyboard), the accessibility tree as an
  `AccessibilityNodeProvider` (ui/accessibility.h's nodes, their actions back as Atrament's), the
  clipboard and sharing, the checklist of M1 with Gboard and TalkBack on the emulator (API 36).

The APK: `src/atrament/android/apk/` — a Gradle project (AGP of Qt's template, its built-in
Kotlin) whose native part is a CMake project of its own over 3rdparty/harfbuzz and src/atrament
(no Qt, no Brulion core), the gallery's fonts as APK assets read through `AAssetManager`.
`scripts/atrament-android.sh` builds it with the SDK and NDK of `scripts/android-build.sh`.
Tested: the pure parts by `tst_atrament_android` on the desktop (a real `TextInput` on the test
platform driven by Gboard's call sequences); on the emulator the APK starts, draws the gallery's
frames (a screenshot's pixels), takes a tap and typed text, and its `.so` files hold no `libQt`.

**Built** (2026-11-30): the pure parts (`androidinput`, `imeconnection`; `tst_atrament_android`,
15 functions), AndroidPlatform and AndroidWindow, `jni.cpp`, `AtramentView` and
`AtramentInputConnection` (Kotlin), the gallery's APK (`src/atrament/android/apk`,
`scripts/atrament-android.sh [--check] [--install]`: 5.1 MB, debug, x86_64, the fonts included;
`libatramentgallery.so` needs libandroid, liblog, libm, libdl and libc only). On the emulator
(`scripts/atrament-android-emulator-test.sh`, API 36, a private AVD): the gallery starts and is in
front, its first frame goes into the surface (1080 × 2400 px at 2.62 px/dp), a tap on a section
draws it, the app comes back from the background drawn as it was and survives a trim of memory,
nothing crashes. Measured there: the CPU renderer draws a whole frame of 1080 × 2400 in 67–230 ms
(the emulator's CPU, every frame whole) — the GPU renderer (the GPU stream) and drawing only the
damage are what makes it smooth. Then the window's insets (`AtramentLayout`: the view padded by
the system bars', the cutout's and the keyboard's insets — Android 15 draws edge to edge and no
longer resizes for the keyboard) and the input method's path on the emulator: the gallery's debug
`ImeProbe` makes Gboard's calls on the focused note's InputConnection in one batch edit, as Gboard
does (the emulator's Gboard, told of a composition it did not start, finishes it between two
broadcasts) — a word composed and committed with its space, a Backspace taking a word back into a
composition, deletions around the caret — and InputMethodManager is told the selection once per
batch and restarted for a new field (18 checks). Then the semantic tree as virtual views
(`androidaccessibility.{h,cpp}`, pure, `tst_atrament_android_accessibility`: a node's class —
Button, Switch, SeekBar, EditText, TextView with heading… —, its text or content description, a
text input's name as its hint, its states, actions, range, list rows and bounds in the view's px;
ids that stay the same for a node's life; Android's actions as Atrament's requests; a frame's
changes as AccessibilityEvents) under the Kotlin `AtramentAccessibility` (an
AccessibilityNodeProvider: TalkBack's accessibility focus kept there, touch exploration's hover
events from a hit test), the tree built only while an accessibility service listens. On the
emulator UI Automator reads it as TalkBack would (24 checks). **Not yet**: Gboard's own typing (its
keys tapped) and TalkBack's speech (neither on the emulator's image: the phone), sharing.
Then Gboard's own keys, tapped where its window shows them: the emulator's Gboard composes nothing
— it commits letter by letter, in Android's own EditText as well (the gallery's debug `ImeProbe`
opens one to compare: `--es steps edittext`) — and corrects a misspelled word on the space bar
(`beginBatchEdit`, `deleteSurroundingText(3, 0)`, `commitCorrection`, `commitText("The ")`) in an
Atrament field as in EditText, leaving the same words alone; capitals after a full stop
(`getCursorCapsMode`) and its suggestions from the field's text work (25 checks; the input
method's calls traced with `adb shell setprop log.tag.AtramentIme VERBOSE`). Composition with
Gboard is left to the phone.

**What the platform needs from the core (for the lead, `ui/platform.h`).** Sharing has no place
in today's interface: Android's share sheet (`Intent.ACTION_SEND` / `ACTION_SEND_MULTIPLE` through
`Intent.createChooser`), the web's `navigator.share`, Windows' DataTransferManager and the
desktop portal's (`org.freedesktop.portal.OpenURI`, a file) all take the same request. Proposed,
an addition (a defaulted virtual, no existing call changes):

```cpp
struct ShareRequest {
    std::u16string title;              // the sheet's title ("Udostępnij notatkę")
    std::u16string text;               // plain text, may be empty
    std::vector<std::string> files;    // UTF-8 paths of files to attach, may be empty
    std::u16string mimeType;           // of the files ("text/markdown", "image/png"); empty: guessed
};
class Platform {
    // Shows the system's share sheet; false: the platform has none (the caller copies instead).
    virtual bool share(const ShareRequest &) { return false; }
};
```

On Android the files go out through a FileProvider (`content://` URIs with read permission
granted to the chosen app), as Brulion's `AndroidBridge::shareFile` (src/platform/android) does today; AtramentView's activity
starts the chooser. Second, the window's **safe area**: AtramentLayout pads the view today, so
Atrament never draws under the system bars; an app that wants its background behind the bars
(edge to edge with the content inset) needs `PlatformWindow::safeArea()` (insets in logical px,
`Callbacks::resized` when they change) and `Window::safeArea()` for its views. (Both built
2026-11-30, with the window's appearance and the fling's limits: "Architecture".)

The native audit of the gallery on the emulator (2026-11-30, impeccable's `audit.native.md` and
`android.md`, ui-ux-pro-max's rules: 48 dp targets, insets, TalkBack, Back) found, besides what
the platform now does itself (tabs' places, a toggle's class, bounds cut by their scrolling area,
the bars' icons by their colour's lightness, Back through `OnBackInvokedCallback`), what only the
core can give — for the lead:

* **A minimum hit size.** Touch targets below 48 dp come from the elements' defaults (the compact
  sidebar's tabs 45 × 38 dp 4 dp apart, the segmented choice and the switch's row 28 dp, the
  slider 28 dp, buttons 36 dp). Proposed: `Platform::minimumHitSize()` (48 on Android with touch,
  24 elsewhere) by which an interactive element's hitbox and its accessibility bounds grow around
  its drawn box (as Material's minimum interactive size), the drawing as it is.
* **The system's font size.** Only the density reaches Atrament; `Configuration.fontScale` (and
  Android 14's nonlinear scale) should scale text: `PlatformWindow::textScale()` with
  `Callbacks::resized` on a change, applied where a text size becomes px.
* **Live regions.** `AccessibilityNode` has no politeness: a count that changes ("Zapisano 0
  razy") is silent. Proposed `.ariaLive(Live::Polite | Assertive)` → `setLiveRegion`.
* **A value's text.** A slider gives its number only (`rangeValue`): its value text ("100 %",
  `ariaValueText`) would be its state description.
* **A text input's box.** Its node's bounds are its text line's, not its padded field's (the search
  field 17 dp tall): the field's box as the node's bounds, its placeholder as the hint.
* **The system's theme and reduced motion.** Night mode (`UI_MODE_NIGHT_MASK`, for "Systemowy")
  and `ValueAnimator.areAnimatorsEnabled()` as the window's appearance and a reduce-motion flag;
  the fling's velocities (`ui/touch.h`'s 50 and 8000) from `ViewConfiguration`'s scaled ones.
* **A pane's title.** A view that replaces the content (a section) has no name to announce:
  `.paneTitle(…)` → `setPaneTitle` and TYPE_WINDOW_STATE_CHANGED.

The lead gave these (a74f3061: `Appearance`, `safeArea`, `share`, `flingLimits`, live regions,
value words, panes, a field's box); Android's halves (2026-11-30): night mode, Remove animations
(its own listener on Android 13+: it changes no configuration) and the font's scale reach
`PlatformWindow::appearance()` at start and on every change; `flingLimits()` are
ViewConfiguration's scaled velocities; `share()` opens the system's chooser for text (files wait
for a content provider of the app's); a live region's politeness (`setLiveRegion`), a value's
words (the state description), a pane's title (`setPaneTitle`, TYPE_WINDOW_STATE_CHANGED). The
tree stays built half a minute after the last service leaves (UI Automator connects for each dump),
and nothing is sent to Android while none listens. The safe area stays AtramentLayout's padding
until a view draws behind the bars; the minimum hit size waits for the lead's core part.

**M5's part on Android** (2026-11-30): the picture decoders behind `Platform::decodeImage` (the
hook: `ui/platform.h`, added for M5) — Android's ImageDecoder (PNG, JPEG, WebP, GIF's first frame,
HEIF, AVIF where the device has it) into a software bitmap at the asked side, its premultiplied
RGBA rows copied out through `AndroidBitmap_lockPixels`; called from any thread (the class and
method found in `JNI_OnLoad`, with the app's class loader; a worker attached for the call). On the
emulator a PNG of 300 × 200 comes out 100 × 67 from a worker thread, its pixels RGBA. The file
pickers behind `Platform::pickFiles` through the Storage Access Framework: ACTION_OPEN_DOCUMENT
(one file, or several), ACTION_OPEN_DOCUMENT_TREE (a folder), ACTION_CREATE_DOCUMENT (a file to
save), the activity's result handed to the view (`AtramentView.onActivityResult`), what was chosen
kept readable and writable across restarts (`takePersistableUriPermission`), the answer —
content:// URIs, none when cancelled — on the main thread. On the emulator the folder's and the
file's pickers are DocumentsUI and Back answers with nothing chosen (37 checks). Choosing in
DocumentsUI is the phone's check. M4's gate on Android is checked by the emulator test: the gallery's
process maps no Qt library (its `/proc/<pid>/maps`; the libraries stored uncompressed in the APK are
mapped from base.apk, named by the APK's entry at the mapping's offset — and its own library must be
among them), and with `ATRAMENT_M4_APP_APK=<APK>` the app's own. **The app's entry on Android**
(2026-11-30, `src/app/entry/android`): `openAndroidProgram` (`android/androidprogram.h`) is
Brulion's program — Qt's application once per process, `QCoreApplication` never exec'ed, its
`qtloop::QtDispatcher` riding a `droid::Looper` of the process's (a view's platform lives only as
long as its view); `makeApp` / `openApp` over the view's platform, the notebook for now in the app's
files (`<filesDir>/notebook`), the fonts from the APK's assets. `scripts/atrament-android-app.sh`
builds `libbrulionatrament.so` with `scripts/android-build.sh` (`BRULION_ANDROID_TARGETS`), packs it
with what it needs (read from NEEDED: QtCore, QtNetwork, QtGui, libc++_shared, stripped) and
Qt6Android.jar (QtCore's JNI_OnLoad registers natives on its classes; `BrulionActivity` loads
QtCore by name first, so that JNI_OnLoad runs) into `src/app/entry/android/apk`. On the emulator
(x86_64, API 36) it opens its notebook and draws the day (`Displayed … +784ms`); it maps
libQt6Core, libQt6Network and libQt6Gui, no QtQuick, QtQml or Controls — the expected failure is
QtGui's, as on Linux (`tst_atrament_m4gate`), until the app's C++ leaves it (the clipboard, QColor,
QImage, QGuiApplication in the shell's objects); `ATRAMENT_M4_GATE=enforce` makes it a failure. M5 on
Android, measured on the emulator (x86_64, 2026-12-01): **the APK 26 MB** — the libraries compressed
in it (unpacked when installed), libbrulionatrament.so 35 MB uncompressed once its static
libraries' symbols are hidden (`--exclude-libs,ALL`: 44 MB with them exported, nothing collected),
then QtGui 8.3, QtCore 6.6, QtNetwork 1.9 MB, Qt's Java classes 2.7 MB of dex; the code is the
shell's whole Workspace (chats, agents, sync, extensions with Luau, CalDAV, code projects), reached
through it, and 6 MB of Qt resources (translations, guides) — about 19 MB without QtGui. **Memory
after the start 86–88 MB PSS** (`dumpsys meminfo`, the emulator test reports it): the code's pages
31 MB, the native heap 27.5 MB (the CPU renderer's frame at 1080 × 2400 alone is 10 MB), the Java
side 11 MB and the framework's boot image 10 MB (any app's). Then (2026-12-01): the CPU renderer draws
straight into the window's buffer (`RasterView`, no frame of its own: the native heap 27.5 → 19.8
MB), and the library is laid out by the order of its own start (`cmake/startup-order-atrament.txt`,
`scripts/startup-order.py --atrament`: brulion-atrament's start of the sample notebook under
callgrind on a headless sway; written again before a release, as the Qt app's; checked by
`tst_scripts_startup_order_atrament`): .text resident 12.1 MB with no order, 9.4 with the Qt app's,
6.9–7.7 with its own; PSS 68–72 MB. **Where the rest is** (`/proc/<pid>/smaps`, and `/proc/<pid>/pagemap`
for the pages per section): libbrulionatrament.so 12.7 MB resident (15.2 without the order) — .text
9.4 MB of 22 MB with the Qt app's order (12.1 without), .rodata 1.9 MB of 7.2, the relocations small (.rela.dyn 0.85 MB
read, .data.rel.ro / GOT 0.34 MB dirty), .data / .bss 0.06 MB; the native heap's large blocks
(scudo's secondary) 12.6 MB, its small ones 5.5 MB; QtCore 4.3, QtGui 2.0, QtNetwork 1.0,
libc++ 1.0 MB; the framework's boot images ≈ 10 MB and the JIT's 6 MB (any app's). The code a start
touches is spread over the library (pages are mapped 64 KB around a fault): the Workspace's parts
made at its start (extensions with Luau's compiler, agents, chats, code projects, sync, GitHub,
backups) next to the editor and markdown. Not making those parts' start (an experiment: their
attach and start left out) saved 2.9 MB of PSS — under the 8 MB that would call for a lazy
Workspace —, so the levers are the order (above) and the native heap; relocations are not. **The
native heap, part by part** (2026-12-01): beside the gallery on the same emulator (the same
platform and fonts, no app core) — the app's native heap 18.2 MB against 10.9 (its large blocks,
scudo's secondary, 12.7 against 7.8; its small ones 5.6 against 4.2), its Java heap 12.9 against
3.3 (Qt's Java classes and what ART makes of them), its PSS 62.9 against 42.8 MB: the 7.8 MB of
large blocks are any window's on this platform (the framework's hwui, the fonts' 1.6 MB copied from
the assets, the glyph atlas's 1 MB page), the app's core adds about 7 MB of native heap (below: where). heaptrack
of brulion-atrament's start on the desktop (the same core and notebook; peak 13.3 MB) names its
largest: the CPU frame of the Wayland window 3.5 MB (gone on Android), the fonts 1.5, the atlas's
page 1.0, the elements' arena 0.5, strings from UTF-8 (the notebook's files) 1.1 MB in 19 600
blocks; nothing else above 0.4 MB. By the deepest frame of ours in each stack at the peak (13.0
MB): the Wayland window's frame 3.4; **a WebGPU device 3.1** — instance, adapter and device made at
the start and kept after the window fell back to the CPU renderer ("the adapter cannot present to
this window": Linux only, Android's APK has no WebGPU); the fonts 1.6; **the built-in extensions'
sources 0.94** (`extensions::builtinExtensions`: every one of them read into a QString — UTF-16,
twice its UTF-8 — at the start, whether it runs or not); the atlas's page 1.0; the arena 0.5; the
scene 0.3; then the block model 0.17, the chats' secrets 0.16, the calendars 0.08, the search index
0.08, the sync's network information 0.06 MB… So on Android the core's own heap is the fonts, the
atlas, the arena and the scene (≈ 3.4 MB, any window's) plus ≈ 1 MB of the extensions' sources and
small parts; the rest of the 7 MB over the gallery is Qt's and libc++'s own (QCoreApplication,
static data) and the Workspace's index of the notebook. So under 60 MB asks for the Java side (Qt6Android.jar's 2.7 MB
of dex, and the ~9.6 MB of Java heap the app has over the gallery) as much as for the native heap.
**R8 on the app's Java** (2026-12-01, only this APK — the Qt Quick app's stays as it is until this
entry replaces it): `scripts/atrament-android-keep.py` writes the keep rules from the classes the
packed libraries name for JNI (QtCore's `org/qtproject/qt/android/…` nine, QtNetwork's one; ours,
`io.github.januszbit.**`, whole), and fails the build on a class a library names that the rules do
not keep (`tst_scripts_atrament_android_keep`); R8's mapping is kept beside the APK
(`build-atrament-android-app/brulion-atrament-mapping.txt`: a crash's stack read back). The dex
2.85 MB → 134 kB, the APK 26.5 → 23.8 MB; three alternating runs on one emulator, the same
library: Java heap 10.9 → 10.9 MB (the framework's and ART's, not Qt's classes'), code 27.6–28.6 →
25.4–25.9 MB, PSS 70.4–76.6 → 67.3–67.5 MB. The emulator test runs the app's whole path with it —
start, Polish, a tap and text into today's note (the input connection through JNI), the process
ended in the background and back at its place; the Play build's SAF folder, sync, the alarms'
notifications and sharing into the app are the Qt app's still, not this entry's, so they wait for
it. The Android job prints each APK's size
against M5's 20 MB. The GPU renderer's OpenGL ES fallback on the emulator (2026-11-30,
`debug.atrament.webgpu.backend=gl`, wgpu-native built with GLES): the APK builds (x86_64, 9.1 MB),
the gallery starts and aborts at its first present — `wgpuQueueSubmit` fails
(`QueueSubmitError`) and wgpu-native, with no error callback set, panics
(`handle_error_fatal`) instead of the presenter falling back to the CPU renderer; the trace is
with the GPU stream (an uncaptured-error and device-lost callback in WebGpuDevice, the submit's
cause). Fixed there (3f115bee: a rejected frame is not submitted, the CPU draws; 8bc7186d: the
uniforms padded to 16 bytes, as OpenGL ES without unaligned bindings wants; a failed presenter
lets go of its surface): with the GL backend the gallery's frames are the GPU's and the emulator
test passes its 40 checks.

**M5's "Multimedia leaves": the platform's players** (Android stream, 2026-11-30; approved by
the lead, 2026-11-30, with (a)–(d): (a) frames shared, not copied — `currentFrame()` is a
`std::shared_ptr<const DecodedImage>` the renderer keeps while it uploads; (b) no callback after
the player is destroyed, a frame decoded on another thread included; (c) `videoSize()` in the
video's own pixels; (d) the test platform's player in the same commit; the Qt host's side,
QMediaPlayer and QVideoSink until Multimedia leaves, the views stream's. Built in `ui/platform.h`
as below with those changes; `TestMediaPlayer` on the virtual clock): the platform's own players
behind a hook shaped as `decodeImage` is (a defaulted virtual, the test platform's side):

```cpp
// A player of the platform's own (Android's MediaPlayer, the browser's <audio>/<video>, the
// desktop's GStreamer or Media Foundation): audio, and video whose frames come as pictures.
class MediaPlayer {
public:
    enum class State : std::uint8_t { Loading, Ready, Playing, Buffering, Paused, Ended, Failed };
    struct Callbacks {                       // on the main thread
        std::function<void()> stateChanged;   // state(), duration() known, an error
        std::function<void()> frameReady;     // a new video frame for currentFrame()
    };
    virtual ~MediaPlayer() = default;
    virtual void setCallbacks(Callbacks) = 0;
    virtual State state() const = 0;
    virtual std::string error() const { return {}; }
    virtual void play() = 0;
    virtual void pause() = 0;
    virtual void seek(std::chrono::milliseconds) = 0;
    virtual std::chrono::milliseconds position() const = 0;
    virtual std::chrono::milliseconds duration() const = 0; // 0: unknown (a stream)
    virtual void setVolume(float) {}                           // 0..1
    virtual void setRate(float) {}                             // 1, 1.5, 2 (the bar's cycle)
    virtual float rate() const { return 1; }
    // Frames decoded only while the view shows them (no picture work for a video in the background).
    virtual void setFramesWanted(bool) {}
    virtual Size videoSize() const { return {}; }              // device px; empty: audio
    virtual std::optional<DecodedImage> currentFrame() { return std::nullopt; } // decodeImage's contract
};
// `source` (UTF-8: a path, a content:// URI, an https URL); nullptr: no player here (the view
// shows the file's card).
virtual std::unique_ptr<MediaPlayer> Platform::openMedia(const std::string &source) { return nullptr; }
// A file's card before anything plays: its length, whether it has a picture, its size and its
// poster (the first frame; empty for audio) — `done` later on the main thread, nullopt: unreadable.
struct MediaInfo {
    std::chrono::milliseconds duration{0};
    bool hasVideo = false;
    Size size;
    std::optional<DecodedImage> poster;
};
virtual bool Platform::probeMedia(const std::string &source, std::function<void(std::optional<MediaInfo>)> done)
{
    return false;
}
```

Android's side: `android.media.MediaPlayer`, a video's frames through an `ImageReader`'s surface
(RGBA_8888) as `currentFrame()`, the position read at the Choreographer's frames. The media view
(controls, the bar, the frame drawn as a picture, the file's card without a player) is the views
stream's (3af879a8; editor/atrament/mediasource.h, views/atrament/mediascreenview.h), which asked
for: buffering apart from playing (the spinner), the rate (1× / 1.5× / 2×), the file's card from a
probe (length, picture or sound, size, poster — today a second, muted player, MediaProber), the
failed state ("Cannot be played here"), frames only while shown; a fragment's start and end
(`#t=83,90`) it keeps itself with seek and position; no audio tracks nor subtitles. **Built on Android** (2026-11-30): `AtramentMedia` (Kotlin) over
android.media.MediaPlayer — its states (buffering from MEDIA_INFO_BUFFERING_*, a failure with
its error), rate, volume, a video's frames from an ImageReader (RGBA_8888) on a thread of its own
handed only while wanted, the position at its end its duration —, the card from
MediaMetadataRetriever on a worker (duration, a picture or not, size, the first frame as the
poster); the native AndroidMediaPlayer known by an id in a locked registry, so nothing reaches a
destroyed player, its frames shared. On the emulator a second of a WAV is probed as 1000 ms
without a picture and plays Ready → Playing → Ended at 1000 ms (43 checks); a video's frames and
the rate are the phone's checks.

### M4, Win32: Windows without Qt (built 2026-11-30)

Atrament's own Windows platform: `src/atrament/win32/` (module `win32`, built on Windows only; no
Qt), implementing `ui/platform.h` as the Wayland platform does:

* **Win32Platform**: a window class without `CS_DBLCLKS` (clicks are counted by the platform),
  the process per-monitor DPI aware (V2), and the loop: `MsgWaitForMultipleObjectsEx` until the
  nearest timer, the messages translated and dispatched, then `ui/taskqueue.h` — the queue of
  posted tasks and timers both own platforms can share (a message-only window wakes the loop for
  a task posted from any thread; inside a move or resize loop a timer runs the queue). The
  clipboard is Windows' (`CF_UNICODETEXT`, waited for a little while another program holds it).
* **A window**: `WS_OVERLAPPEDWINDOW`, its client area the size asked for at the monitor's scale
  (`AdjustWindowRectExForDpi`); `WM_DPICHANGED` takes Windows' suggested rectangle and the new
  scale. `requestFrame()` posts a message to the window (one at a time);
  `requestAnimationFrame()` asks again 16 ms on. `present()` rasterizes the Scene with the CPU
  renderer (D6) at the client area's device size and puts it on the screen with
  `SetDIBitsToDevice` (premultiplied RGBA → a top-down BGRA DIB); `WM_PAINT` and `WM_PRINTCLIENT`
  (PrintWindow) repaint the last frame. `WM_CLOSE` → Callbacks::closed; the HWND goes with the
  PlatformWindow. Cursors are the system's (`IDC_*`; no grabbing hand: the pointing one and the
  four arrows).
* **Input**: mouse messages → MouseMove / Down / Up (captured while a button is held; double and
  triple clicks in `GetDoubleClickTime` and the `SM_CXDOUBLECLK` rectangle), `WM_MOUSELEAVE` →
  MouseExit, wheels in lines of 40 px (`SPI_GETWHEELSCROLLLINES` / `…CHARS`; a page a notch).
  `WM_KEYDOWN` takes the `WM_CHAR`s `TranslateMessage` queued after it, so a KeyDown carries the
  typed text as on the other platforms; keys are named as the Qt host names them, AltGr (Ctrl+Alt
  typing printable text) is its character with neither modifier (ą, Ż on a Polish keyboard),
  Alt alone types nothing (`WM_SYSCHAR`), a `WM_CHAR` no key took (another program's, a surrogate
  pair) is typed as itself. Keys a view does not take with Alt go on to Windows (Alt+F4).
  A finger and a pen come as `WM_POINTER` (`GetPointerType`: PT_TOUCH, PT_PEN) — down, moves in
  contact (a pen's hover without a button), up, a capture lost as a cancelled release — with
  their pointer kind and time, so a finger's drag scrolls ("Touch"); the mouse messages Windows
  makes of them (`GetMessageExtraInfo`'s signature) are not given twice.
* **The input method (IMM32)**: `WM_IME_COMPOSITION` into the focused element's InputHandler —
  the result replaces the marked text (or the selection), the composition is marked with its
  caret — or with the clause the IME is converting selected in it (`GCS_COMPATTR`'s target: the
  part the candidates are for, as TSF's IMEs select it themselves) —, an emptied one or an end without a result removes what is marked; Windows' own
  composition window is not shown (`ISC_SHOWUICOMPOSITIONWINDOW` cleared), the candidate window
  is placed under the marked text or the caret (`CFS_EXCLUDE`), the IME context is associated
  only while a field that takes text (not a password) is focused, `VK_PROCESSKEY` is the IME's.
  IMM32 stays for the input methods that still use it.
* **TSF** (`win32tsf.h`): each window keeps a TSF document — the thread manager activated, a
  document manager with one context over a text store (`ITextStoreACP` over the focused element's
  InputHandler), focused with the window while a field takes text. The input methods built on TSF
  (Windows' own Japanese, Chinese and Korean IMEs, the touch keyboard, dictation) read the text
  around the caret and edit it under TSF's locks (read / read-write, synchronous or queued); their
  composition (`ITfContextOwnerCompositionSink`) is marked in the field and unmarked when it ends,
  its text left in place; the field's own changes are told to TSF outside its locks
  (`OnTextChange`, `OnSelectionChange`, `OnLayoutChange`), the caret's rectangle comes from the
  element (`GetTextExt`). No formatted text, embedded objects or attributes: a plain text field.

* **UI Automation** (`win32accessibility.h`): `exposeToUiAutomation(host, window)` answers
  `WM_GETOBJECT` with the window's tree (turned on when a client first asks): a provider per node
  with the control type of its role, its name, help text, states and heading level, navigation,
  bounds on the screen, hit test and focus, the Invoke, Toggle, Value and RangeValue patterns
  (the node's actions, run by the loop), ExpandCollapse (an expandable node: its click expands and
  collapses it), SelectionItem (a selectable one — a tab, a list's row: its click selects it; its
  container the node around it) and Scroll (a scrolling node: percents and view sizes per axis,
  `Scroll` by pages and tenths, `SetScrollPercent` — the core's ScrollTo), and UIA events from each
  frame's changes while a client listens (expanded, selected and scrolled among them; the calls an
  event makes are `uiaEventsFor`'s, tested without a client). A live region has its LiveSetting
  (polite, assertive) and raises LiveRegionChanged when it says something else; a pane's new title
  is a notification (said once, the newest); a slider whose words are more than its number
  ("100 %") gives them through Value too. The gallery exposes its tree. A text input has the Text pattern too: its text by
  ranges (characters as graphemes, words as the editor's, the layout's lines, paragraphs, the
  document), the selection as a range, moving and expanding by units, a search, the ranges'
  rectangles on the screen, a range selected; text and selection changes raised as UIA's text
  events — a reader's caret follows the field's. A text node (a paragraph, a label) has it as
  well, read-only and without a selection (`SupportedTextSelection_None`), so a reader's caret
  reads a view's text by words and lines with its attributes. TextPattern2's `GetCaretRange` gives
  the caret (a field's selection focus, active while it has focus; a text node has none). The
  ranges carry the text's attributes (font
  name, size in points, weight, italic, foreground colour, underline and strike-through:
  `GetAttributeValue`, mixed over runs that differ, and `FindAttribute`), and the Format unit is
  the runs of one look — all read from the core's `textAttributesAt()` (ui/accessibility.h: the
  run's own face and size, `LaidOutRun::face` / `fontSize`, and the node's paint styles,
  `AccessibilityNode::textStyles`), the one place AT-SPI and Android will read them too.
* **Drag and drop** (`win32dragdrop.h`): OLE's. Each window registers a drop target: what is
  dragged over it is offered to `Callbacks::dragEntered` / `dragMoved` as its MIME types
  (`CF_UNICODETEXT` as text/plain, `CF_HDROP` as text/uri-list) and the actions the source allows
  (DROPEFFECT copy, move, link), the element's choice told back as the effect where the source
  allows it; the drop reads the data (the text; the files as UTF-8 paths) into `dropped`.
  `startDrag` drags the app's data out (`DoDragDrop` with a data object of its text and files)
  during the press that began it — tested with real mouse input (`SendInput`: a press, moves, a
  release) dropping into a window's own target; a drop straight after entering takes the
  entering's choice.
* **M5's hook** (`win32system.h`): `Platform::decodeImage` decodes with WIC (any thread: COM
  initialised for a worker that has none) — the frame scaled so its longer side fits (never
  enlarged), turned as its EXIF Orientation says (`IWICBitmapFlipRotator`; JPEG's App1 IFD,
  TIFF's, HEIF's), converted to premultiplied RGBA8; nothing for broken bytes. `Platform::pickFiles`
  shows `IFileOpenDialog` / `IFileSaveDialog` from the loop (never inside the call), owned by the
  active window: one file, several, a folder or a name to save (a suggested path: its folder
  opened, its name proposed), filters from the request's MIME types (`image/*`, `application/pdf`,
  `text/markdown`… then any file); `done` gets the UTF-8 paths, nothing when cancelled.
* **Windows' appearance**: dark apps, a contrast theme, animations off and the text size (core's `Appearance`,
  read again on `WM_SETTINGCHANGE`); the title bar follows dark apps
  (`DWMWA_USE_IMMERSIVE_DARK_MODE`); the views get it through `PlatformWindow::appearance()` and
  `Callbacks::appearanceChanged`, told once a change.

The pure parts are their own functions (`win32input.h`, `win32accessibility.h`): virtual keys to Keystrokes, the
modifiers, button messages, wheel deltas, the click counter, pixels into a DIB, cursors, the
composition into an InputHandler and the candidate rectangle. `atrament-gallery-win32` shows the
gallery with no Qt (`gallery/standalone.h`: one main for every own platform; the platform's window
outlives the App).

**Testing.** `tst_atrament_win32` has a runner of its own (`tests/atrament/win32/check.h`, no
QtTest), so the same test runs in the Windows job (MSVC), in the quick workflow
`.github/workflows/atrament-win32.yml` (Atrament alone with MSVC — `scripts/atrament-cross`,
no Qt: about a minute; on a push to `diag/atrament-win32` or by hand) and on Linux under Wine:
`scripts/atrament-win32-cross.sh --test` cross-compiles Atrament alone with mingw-w64 from Nix
(static `.exe`) and runs it on a private Xvfb (`--run '<command>'` for anything else; ctest in
`build-win32` uses Wine as its emulator, so `quality.py mutate` works there). 51 tests: the pure
parts, then live windows — the frame on the screen (PrintWindow) equal to the CPU renderer's
frame of the same view and to its golden image (`goldens/sample.ppm`, binary PPM: no image
library; `BRULION_ATRAMENT_UPDATE_GOLDENS=1` writes it, `BRULION_ATRAMENT_WIN32_OUT=<dir>` keeps
the screen grabs), a resize, `WM_DPICHANGED` at 1.5×, clicks and a double click, characters and
a finger's tap injected as touch input (`InjectSyntheticPointerInput`; a click by a finger, once;
Windows only), an emoji typed through `WM_CHAR` and Backspace through `WM_KEYDOWN`, an IMM32 composition set on
the window's context and completed, tasks and timers (another thread, a cancelled one), the
clipboard with Polish text, `WM_CLOSE` ending `run()`, and the gallery's four sections run as a
program whose PE import table names no Qt DLL. Both the golden made under Wine (mingw-w64) and
MSVC's frame agree within the goldens' tolerance.

**M4's gate on Windows.** The gate names Linux and Android (the app with no QtGui / QtQuick
loaded); Windows' part of it is the same measure, met for the platform: `atrament-gallery-win32`
imports no Qt DLL (its PE import table: `user32`, `gdi32`, `imm32`, `dwmapi`, `advapi32`, `ole32`,
`oleaut32`, `uiautomationcore`, `shell32`, `windowscodecs`, `kernel32` and the C++ runtime —
checked by `galleryWithoutQt` in every Windows run) and the platform does everything the app
needs of a system without Qt: windows and frames (the CPU renderer or the GPU's through D3D12),
the mouse, the keyboard, touch and pen, input methods (IMM32 and TSF), the clipboard, drag and
drop, per-monitor DPI, the system's look and motion, UI Automation (with text ranges), pictures
decoded by WIC and the file dialog (M5's hook). The app's side is built too:
`brulion-atrament.exe` (`src/app/entry/windows`, 2026-12-01) is the app's entry on Win32 — Qt's
own loop for its QtCore C++ (QEventDispatcherWin32 dispatches the Atrament windows' messages; the
platform's tasks and timers run under any loop, its last window closed ends it), the fonts found
as on Linux, UI Automation — and `tst_app_entry_windows` starts it on a notebook in every Windows
run: its window shown, closed, exit code 0, Qt Quick and QML never loaded, the Qt libraries and
the memory once its window shows printed (M5's start-up memory on Windows), QtGui expected until
E5 (the lead's; `ATRAMENT_M4_GATE=enforce` makes it a failure, as on Linux). Measured 2026-12-02 on
GitHub's windows-2022 (a notebook folder of its own, after its first frames): working set 42.9 MB
(peak 42.9 MB), private bytes 17.1 MB — under M5's start-up gate of 60 MB; Qt loaded: Qt6Core,
Qt6Network, Qt6Gui and Qt6Pdf (no PDFium in the Windows build: platform/CMakeLists.txt's `auto`
takes aqt's Qt PDF there — M5's PDF step, the views stream's, names what that build would need). Left: E5, and the
share sheet (Windows' DataTransferManager is WinRT: its sheet cannot be driven by a test, so it
waits for a person to check it).

**The GPU renderer on Win32**: the window offers each frame to the GPU stream's `GpuPresenter`
first (`NativeSurface::Win32`: the HWND), behind `BRULION_ATRAMENT_RENDERER=gpu`; the DIB path draws
when it says no (not asked for, not built in, no adapter). The quick MSVC workflow builds
wgpu-native small (`scripts/wgpu-native-windows.sh`: D3D12 and WGSL, 3.4 MB, cached) and runs
`gpuFrameAsTheCpus` with the GPU required: on GitHub's runner (no GPU: D3D12's WARP adapter) the
frame on the screen (PrintWindow with PW_RENDERFULLCONTENT) is within 2 levels of the CPU
renderer's.

**Not yet**: a real TSF input method in a test (the runner has none that composes: Japanese on a
real Windows), reconversion's and display attributes (the composition's own underlines), a layered
window's own decorations, the app itself on it.

### M4: Wayland in full

After step 1, `src/atrament/wayland/` grows to what a desktop application needs on Wayland, one
protocol at a time, each behind the platform it is in (no Qt), each tested on a compositor:

* **The test bed** (2026-11-30): `tst_atrament_wayland_sway` runs a headless sway (wlroots'
  headless backend, the pixman renderer, no input devices; `tests/atrament/wayland/headlesssway.h`)
  and a second client that is its seat's user — a virtual pointer (wlr-virtual-pointer), a virtual
  keyboard with a real XKB layout (virtual-keyboard-v1) and an input method (input-method-v2), their
  XML in `tests/atrament/wayland/protocols/` (wlroots', MIT). Input reaches the window under test
  through the compositor, as a person's does: a click on an element, the Polish layout's AltGr+a
  typed as ą, Ctrl+A as a shortcut. Weston's headless backend has no seat, so it keeps step 1's
  tests (frames, buffers, the loop). The flake's dev shell has both compositors; the Nix sandbox and
  the Ubuntu jobs have neither, and the tests skip there. `atrament_wayland_protocol()`
  (src/atrament/wayland/CMakeLists.txt) generates a protocol's client code, for the platform and
  for the tests.
* **The cursor** (2026-11-30): cursor-shape-v1 — each CursorStyle by its name in the protocol
  (`cursorShapeOf`: the arrow `default`, the I-beam `text`, the hand `pointer`, `grab` /
  `grabbing`, the resizes, `not-allowed`, `wait`), set at the pointer's enter and whenever the
  window's cursor changes while the pointer is over it; `None` unsets the pointer's surface. A
  compositor without the protocol (weston, older GNOME) shows its own cursor: no cursor theme is
  loaded (libwayland-cursor) — **not yet**.
* **The scale** (2026-11-30): `surfacescale.h` — the compositor's preferred scale as a fraction
  in 120ths (wp_fractional_scale_v1, the buffer shown through a wp_viewport at the logical size) or
  a whole number (wl_surface 6's `preferred_buffer_scale`, else the largest scale of the outputs
  the surface is on, wl_output 2, set as the buffer's scale); `bufferGeometry` gives the buffer's
  device px (a fraction's rounded half away from zero), the Window paints at `scaleFactor()`.
  Tested: the geometry's rows (1, 1.25, 1.5, 2, 3, nonsense scales), on sway at 1.5 (800 × 600
  logical in a 1200 × 900 buffer, the band at 1.5 × its place in the buffer and on the screen — the
  test bed's screencopy of the output, wlr-screencopy —, a click on it in logical px; the output
  changed to 2 while shown: drawn again at it) and on weston at 2 (wl_compositor 5, no fractions:
  the output's scale).
* **The clipboard** (2026-11-30): `waylandclipboard.h` — the seat's selection through
  wl_data_device: a copy offers its text as `text/plain;charset=utf-8`, `UTF8_STRING` and
  `text/plain` with the latest input's serial and answers each `send` with UTF-8; a paste asks the
  selection's owner for the best text type it offers (`textMimeType`) and reads the pipe to its end
  (`readToEnd`, a second without data ends it). While this process owns the selection its own text
  is the answer (the compositor would ask this very loop to send it). Without a seat (weston's
  headless backend) the clipboard is the process's own. Tested: the types' choice, the pipe (more
  than a chunk, a writer that stops writing), and on sway the field's Ctrl+C read by `wl-paste`
  and `wl-copy`'s text pasted by Ctrl+V — Polish letters both ways (wl-clipboard is in the dev
  shell). **The primary selection** (what is selected, pasted with a middle click) works the same
  way through primary-selection-unstable-v1: `waylandselection.h`'s `Selection<Protocol>` is both,
  each protocol's objects and calls a small table (`DataDeviceProtocol`,
  `PrimarySelectionProtocol` in `waylandclipboard.h`), `Platform::writePrimarySelection` /
  `readPrimarySelection` the second; a compositor without the protocol: the process's own. Tested
  on sway: the primary selection read by `wl-paste --primary` and written by `wl-copy --primary`,
  the clipboard untouched by either. The text types offered and asked for are
  `freedesktop/mimedata.h`'s, X11's selections name the same.
* **Drag and drop** (2026-11-30): `waylanddrag.h`, both ends on the clipboard's wl_data_device
  (its enter, motion, leave and drop go to the `Drag` through `DataDeviceProtocol::Hooks`; the
  offers it introduces carry their source's actions). Into a window: at the enter the window's
  `dragEntered` gets the offer's types and its source's actions (`DragOffer`), at each motion
  `dragMoved` the point; each answer goes back to the source — `accept` with the type a drop
  would read (none: refused) and `set_actions` with the action; the compositor matches it with the
  source's and names the result (`wl_data_offer.action`), which is what a drop performs (none: the
  drop is a leave).
  At the drop the types it reads (`dropReadTypes`: the best text type, text/uri-list) come through
  non-blocking pipes the loop watches (`EventLoop::watch`), so a slow or stuck source never holds
  the app: the window's `dropped` once all have ended, or after two seconds with what came; then
  `finish` when it took the drop. The data: text as `"text/plain"`, text/uri-list as given and its
  local files decoded (`filesOfUriList`: file:// with no host or localhost, percent-encoded UTF-8;
  other hosts, schemes and bad escapes left out). Out of a window: `PlatformWindow::startDrag`
  during a press (none held — the pointer left, a drag's grab took it — : false) offers the
  drag's payloads by type (`dragPayloads`: its plain text under every copied text type, files as
  text/uri-list), its actions as Wayland's (copy, move; link has none: a drag of only links does
  not start), and answers each `send`; it ends — the origin window's `dragEnded` — with the action
  last chosen when the target finished, with none when cancelled (refused, or a target that did
  not take it). A drop of the
  process's own drag takes its data as it is —
  the pipes would be written by the very loop that reads them. Tested on sway: two clients (two
  platforms on one compositor, tiled side by side) — the drag from the first window entering its
  own (refused there) and leaving it, entering the second with the types and copy or move, moved,
  dropped: Polish text and a file with Polish letters in its name read through the pipes, Copy
  chosen and told to the source, whose drag then ends, the drop's pipes closed (as many fds open
  as before); a drag dropped in its own window (Move); a drop the element does not take (the drag
  ends with none). Pure parts (the types, uri-lists both ways, the payloads, the actions) without a
  compositor. **Not yet**: the drag's icon (`set_icon`: the dragged element's image), the
  compositor's `ask` action, the core's elements as drag sources and drop targets (the lead's).
* **The input method** (2026-11-30): zwp_text_input_v3 (`waylandtextinput.h`), enabled while the
  window it entered has a focused element with an InputHandler, disabled when none has; its state
  — the surrounding text, the caret's rectangle, the content type of the field's purpose — sent
  when it differs from what was sent (the Window reports its input state every frame). At each
  `done` the edits are applied by `imeedit.h` in the protocol's order: the old preedit removed,
  the text around the selection deleted (UTF-8 bytes counted against the field's UTF-16), the
  commit over the selection, the new preedit marked with its caret; then the state once. Tested:
  `tst_atrament_imeedit` on a real TextInput (offsets, commits, preedits, autocorrect,
  deletions at the edges, 10 000 bytes cut to the protocol's 4000) and on sway the test bed's
  input method (input-method-v2, as fcitx5 is one): enabled with the field's focus, a preedit
  "żó" shown marked, "żółw" committed and told back in bytes, "w" autocorrected to "ć", disabled
  when the field is gone; and fcitx5 itself (its keyboard engine, the Polish layout) composing
  Compose . z into "ż" in the field — a sequence the platform's own keyboard does not compose. A
  done gets one reply, from the frame after it (the caret's rectangle laid out); an empty done (the
  input method acknowledging the state sent) gets none unless it ends a preedit — replying to it
  made the field and fcitx5 answer each other forever, and fcitx5's commits then named old dones
  and were dropped. The rectangle alone is not sent. fcitx5 is in the dev shell. **Not yet**: the
  candidate popup's position checked on a compositor, text-input-v3's version 2 (actions, the
  language).
* **The frame** (2026-11-30): `PlatformWindow::decorations()` says who draws the title bar and
  the frame — the system (`Server`) or the app (`Client`) — and `startMove`, `startResize(edge)`,
  `minimize`, `setMaximized`, `isMaximized` let a client-side title bar act as the system's does
  (an interactive move or resize named by the latest press). On Wayland (`decorations.h`):
  xdg-decoration asked for server-side (sway, KDE, labwc, Hyprland draw it); no xdg-decoration
  (GNOME, weston) or a client-side configure: `Client`. xdg_toplevel's states are read
  (maximized, full-screen, activated, tiled); a configure of 0 × 0 restores the windowed size.
  Tested: the modes, the states and the edges' codes; on sway the frame is the compositor's and a
  floating window dragged by startMove (+120, +50) and by startResize from its corner (+50, +40);
  on weston the frame is the app's, maximized to the output's width and restored to 320 × 200.
  **Not yet**: the title bar itself — the app's root view draws it (the lead's shell; GNOME's
  look: the title centred, close at the right).
* **Touch** (2026-11-30): wl_touch's first finger is a pointer of kind Touch with the left button
  held (the Window's touch handling — a drag scrolls, a long press — applies as on Android), a
  double tap within a finger's width (24 px) and the click interval; other fingers are not used
  yet, a cancel (the compositor's own gesture) ends the press without a click. Tested by the
  router (`touchRouted`); no virtual touch device exists for a headless compositor, so the
  listeners are checked on a real touch screen only. **Not yet**: two-finger gestures (pinch, the
  touchpad's through pointer-gestures).
* **Shared with X11** (2026-11-30): the input that is not Wayland's — keysyms to Keystrokes, evdev's
  button codes, wheels, clicks counted, touch, the router with its xkbcommon keymap and repeat,
  ARGB8888 pixels, UTF-8 — moved to `src/atrament/freedesktop/` (`xkbinput.h`, tested without a
  display by `tst_atrament_xkbinput`); `wayland/cursorshape.h` keeps the cursor-shape names.
* **Lifetimes**: a platform's window outlives the app's window on it (the app's window detaches
  from it when the app or `closeWindow` ends it) — the gallery and the tests open the platform's
  window before the App.

### M4, the browser: Atrament on a canvas without Qt (built 2026-11-30)

Atrament's own browser platform: `src/atrament/web/`, Emscripten, no Qt — the gallery as
`atrament-gallery-web`, a static site of four files (`scripts/atrament-web-build.sh`; Atrament alone
through `scripts/atrament-cross`, the Qt-free build the Win32 platform shares). Two modules:

* **`web`** (pure, built everywhere, tested natively by `tst_atrament_web`): the DOM's
  `KeyboardEvent.key` / `code` as the Qt host's Keystrokes (`ArrowLeft` → `left`, `F5` → `f5`, a
  letter lower-case with its typed text; AltGr's letters — Windows browsers report AltGr as Ctrl+Alt
  — typed, not shortcuts; with Ctrl or Super on a layout whose key is no ASCII letter, the key's
  position: Ctrl+С on a Russian layout is `ctrl-c`; modifiers alone, dead keys and the input
  method's `Process` / `Unidentified` are none), mouse buttons, the wheel's three delta modes (lines
  of 40 px, pages of the view), CSS cursors — and **WebInput**, the page's events as PlatformInput
  (the mouse with the browser's own click count, the first finger as a touch pointer, a cancelled
  touch as a cancelled release) and the hidden textarea's text as InputHandler calls: a composition
  marked (`replaceAndMarkText`), its end or typed text committed (`replaceText`),
  `deleteContentBackward` as Backspace, a paste as the clipboard and then ctrl-v.
* **`webplatform`** (Emscripten only): **WebPlatform** — one window, the page's `<canvas
  id="atrament">` at its CSS size, its scale the canvas's own device pixels over its CSS pixels
  (a `ResizeObserver` of its `device-pixel-content-box`: a resize, the browser's zoom, another
  screen; `devicePixelRatio` where a browser lacks that box); frames at `requestAnimationFrame`; tasks
  and timers as `emscripten_set_timeout` (cancelled by id); the scene drawn by the CPU renderer (D6)
  into a RasterTarget at device pixels and shown with `putImageData` as it is (cleared to opaque
  white, a frame stays opaque, and an opaque pixel's premultiplied bytes are ImageData's straight
  ones: no copy), only what changed (`usesDamage`: the scene's damage rastered and put as
  `putImageData`'s dirty rectangle, `putRect`; a frame that changed nothing puts nothing) — and its
  page half, `atramentweb.js` (an Emscripten `--js-library`): the DOM's
  listeners hand their events over as numbers and UTF-16 strings.

**Text and the keyboard.** A hidden `<textarea>` takes the keyboard while an element takes text
(`inputStateChanged`: placed at the caret, so the input method's candidate window and a phone's
keyboard know where, with an `inputmode` from the element's purpose — a search field's "search" and
its `enterkeyhint` "search"); otherwise the focusable canvas
has it. It mirrors the field's text around the caret (`WebInput::mirror`: up to 256 code units on
each side, the selection as the textarea's; a sentinel space before the field's start, so a
Backspace there is an edit — Backspace as a key, which an editor joins blocks with): the context
Gboard's autocorrect and suggestions read. Its edits come back as the field's (`mirrorEdited`):
what differs from the mirror replaces its range of the field, the caret follows; inside a
composition, the composed text (compositionupdate's `data`, ending at the caret) is marked over what
it covers — a word the input method took back included —, and compositionend commits it. The mirror
is set again after each frame where it differs, never during a composition. A key that types on a
desktop keyboard is the keydown's (its default prevented); the input method's keys (`isComposing`,
keyCode 229) are left to it, and Android's keyboards in Chrome (no keys, only `input` events) edit
the mirror like any other.

**The clipboard**: ctrl-c lets the app copy (into
the platform's clipboard), then the browser's `copy` event takes that text (and
`navigator.clipboard.writeText` where the page may, for a menu's Copy); ctrl-v waits for the `paste`
event, whose text becomes the platform's clipboard before the app gets ctrl-v — the browser gives a
page the clipboard only in those events.

**Drag and drop** (2026-11-30; `WebInput::dragEnter` … `drop`, the window's drag callbacks): the
canvas's `dragenter` / `dragover` hand the DataTransfer's types (its files, "Files", as
`text/uri-list`, as the other platforms offer them) and `effectAllowed` (`dropActionsFromDom`; a
drag from another app is "uninitialized": any) to the window; the action the element under the
point takes — within what the source allows — is the event's `dropEffect`, and only then is the
browser's default prevented, so a drop where nothing takes it stays the browser's. At the drop its
texts are read by type, its files written under `/dropped/<n>/` (as the picker's, the same
`writeFiles`), and the window gets them with the action answered last. Tested natively
(`tst_atrament_web`: the effects, the types, what the window is told and answers, a refused or
left drag) and in Chromium (a DragEvent's DataTransfer with a text and a file: refused over the
gallery, which takes no drop, the file written); a drop onto an element that takes one waits for
the first such element (the app's attachments).

**Accessibility** (D13's browser half; `web/webaccessibility.h`): the browser's screen readers read
the page's DOM, so the window's tree becomes a hidden one — an element per node, absolutely placed
over the canvas where the node is (so a phone's touch exploration finds it), with its ARIA role
(`button`, `checkbox`, `tab`, `textbox`, `heading` with `aria-level`, `slider` with its values…;
static text as text), its name as `aria-label`, its states (`aria-checked`, `aria-selected`,
`aria-disabled`, `aria-expanded`, `aria-readonly`); the focused node is the canvas's
`aria-activedescendant` and names the textarea that takes its text. A screen reader's click on an
element and its focus come back as Click and Focus actions. C++ gives the page a snapshot (one line
a node, tab-separated, ids in hexadecimal: a JavaScript number has 53 bits) after each frame that
changed the tree; the page's script moves an element only when it is not where it belongs, so a
frame that changed nothing changes no DOM. No browser tells a page that a screen reader runs: the
tree is off until the page's "enable accessibility" button (the first thing a screen reader finds,
visually hidden; the page's own `#atrament-a11y-enable` in its language, else an English one) is
activated — what Flutter's web engine does. It shows where the keyboard reaches it (a skip link's
pattern); keys pressed while a screen reader's focus is on a node go to Atrament; the layer and the
textarea are `translate="no"` (a page translator would change names apart from the canvas's text).
The system's look and motion (`Platform::appearance()`): `prefers-color-scheme: dark`,
`prefers-reduced-motion: reduce` and `prefers-contrast: more` / `forced-colors: active` from the
page's media queries, a change of any of them `appearanceChanged` and a frame (no text scale: the
browser's zoom is the device pixel ratio's); checked in Chromium by a flick on the long list that
glides on, and ends at once with reduced motion emulated. The gallery's page: a service worker (`sw.js`: the site cached at its install, served from the
cache and refreshed in the background — a repeat visit's first frame in 0.1 s with nothing
downloaded), `color-scheme: dark`, `theme-color`, zoom never blocked, no rubber band with a
fine pointer, the canvas's gestures its own (`touch-action: none`).

**Tests.** `tst_atrament_web` (natively, 22 functions): keys, AltGr, Ctrl on another layout
(Russian, German, AZERTY's digits), the letters' lower case, buttons, wheel modes, cursors, WebInput
into a real TextInput on the test platform (Polish typing, a composition marked then committed or
cancelled, Android's text and Backspace, a paste), ARIA roles and the DOM snapshot of a real
window's tree (a checkbox clicked by its id unchecked in the next one), node ids both ways, the
gallery's font folder and options. In headless Chromium, `tests/atrament/web/atrament-web.mjs
--check` (CDP; 41 checks): the first frame, a click choosing a section, keys typing Polish letters,
Backspace, a composition (`Input.imeSetComposition`) shown then committed, the textarea mirroring the field around the caret
and an autocorrect replacing a word in it (a composition over a replacement range), Android's
`input` events,
ctrl-a ctrl-c and the `copy` event's text, a `paste` event, a drag and drop from outside (refused
where nothing takes it, its file written), the keyboard back on the textarea after the
page's focus left and came back (and a composition through it), the canvas at its device pixels
when zoomed, the wheel and a finger scrolling the
long list, and the browser's own accessibility tree (`Accessibility.getFullAXTree`: what a screen
reader reads) — the enable button (out of sight, shown when the keyboard reaches it), the gallery's tabs and heading once it is pressed, a tab chosen
by a click on its hidden element and marked selected.

**Measured** (docs/PERFORMANCE.md "Atrament in the browser"): the first visit is 1.03 MB with
brotli (the wasm 0.46 MB, the fonts 0.55 MB) against 13.5–17 MB of Qt for WebAssembly's Brulion,
its first frame 0.64 s after the navigation at 20 Mbit/s; with the CPU throttled 4×, a scroll
step's frame 6.8 ms and a keystroke's 21 ms (median), every frame the whole window's CPU raster —
WebAssembly SIMD (`-msimd128`) and `-O3` made them 4× and 9× faster than `-Os` without.

**The GPU** (2026-11-30, with the GPU stream's GpuPresenter, gpu/gpupresenter.h): a `--webgpu`
build (`scripts/atrament-web-build.sh --webgpu`, BRULION_ATRAMENT_WEBGPU_WEB: Emscripten's
emdawnwebgpu port, +26 kB brotli) presents through it first — the device requested
asynchronously at the first frame (the browser's promises; frames meanwhile only asked for again,
nothing drawn into the canvas WebGPU will take), then every frame on the GPU; no WebGPU, a failure
or the page's `?renderer=cpu` (`--renderer`, BRULION_ATRAMENT_RENDERER) leave the CPU renderer for
good. `atrament-web.mjs --gpu` compares the two on every section in headless Chromium (WebGPU on
SwiftShader's Vulkan): the GPU drew the frames, the pictures within 2 levels a channel.

**Pinch** (the core's PinchEvent): a touchpad's pinch, which browsers send as ctrl+wheel in small
fractional pixel steps (`isTouchpadPinch`; a mouse's ctrl+wheel in whole notches stays a wheel),
steps of `exp(−deltaY / 100)` ended after 150 ms without one, the page's own zoom prevented; two
fingers on the canvas, their distance's ratio from step to step around their middle, the first
finger's touch cancelled (no drag, no tap) and nothing more until every finger is up.

**The picture decoders** (`Platform::decodeImageAsync`, M5; the synchronous `decodeImage` has
none here): the bytes copied out at once, `createImageBitmap` (its EXIF orientation applied —
`imageOrientation: 'from-image'`, sRGB), else an `<img>`'s load; drawn at the size fitting
`maxSide` (`fitWithin`: both sides alike, never enlarged) on an `OffscreenCanvas`, read back as
ImageData and premultiplied (`premultiply`); a broken or unknown picture answers nullopt.
Checked in Chromium: a PNG with alpha premultiplied, scaled to `maxSide`, broken bytes, and a JPEG
stored sideways (the page's canvas encodes it, an EXIF Orientation 6 put after its SOI) decoded
upright.

**The file picker** (`Platform::pickFiles`, M5): the page's `<input type=file>` (`accept` from the
request's MIME types, `multiple` for several, `webkitdirectory` for a folder: every file under
it); the chosen files are written into the module's file system under `/picked/<n>/` (a page's
files have no paths; a folder's own folders kept, names without separators), those paths to
`done`; its `cancel` event an empty answer. SaveFile has no file input (the browser saves by
downloading): false.

**Fonts after the first frame** (2026-12-01, the web stream with the lead's agreement; the core's
part): `App::addFonts(std::vector<FontSource>)` — a font's bytes (`FontBytes`, what a fetch gives)
or its file (`FontFile`) — adds them to the text system's collection
(`FontCollection::addFonts`), and when that may change a text every window draws again with them.
`FontCollection::generation()` counts such changes (an addition of faces, other fallback
families; 0 for an empty collection, monotonic, unchanged by a call that changes nothing): what
caches a layout or shaping keys on it — `TextSystem` drops its layouts when it moves; the GPU
stream's row cache keys on it too. Face ids stay valid (faces are only added), so the atlas keeps
its glyphs. A font file the collection has already — the same bytes, compared whole, by any way —
gives the faces it gave then and adds nothing: since then `addFontData` / `addFontFile` with a
file added before return its faces instead of adding them again. The App's thread only.
Tested in `tst_atrament_text_fonts` (generation, the same font again, another of the same size,
malformed bytes), `tst_atrament_text_glyphs::layoutAfterFontsAdded` and
`tst_atrament_ui::fontsAddedDrawTheNextFrame` (a character Inter lacks: .notdef in the first frame,
the emoji face's glyph in the next).

**Not yet**: the pen, a second window, a drop onto an element that takes one (none does yet; the
drag's web side is above), the fonts after the first frame in the gallery (it shows every face at
once) and in the app's site (the page probe has them since 2026-12-01: its `.data` only Inter
Regular and Bold, Emoji and Math, the other ten faces fetched from its `fonts/` as the page runs
into `App::addFonts`, cached by its service worker — 5.59 instead of 5.94 MB before the first
frame, docs/PERFORMANCE.md), and on real devices: Gboard's autocorrect and gesture typing on the
mirror in Chrome on Android, Firefox's and Safari's input methods.

### M5 in the browser: measuring the first visit of the app without Qt Quick (plan, 2026-11-30)

M5's gate for the browser is a first visit under 6 MB (today 13.5 MB gzip for Qt for WebAssembly's
Brulion; docs/PERFORMANCE.md "web first visit"). The gallery's 1.03 MB brotli is the framework,
HarfBuzz and the fonts; the app adds what stays when Qt Quick, QML, Controls, Svg and Pdf are gone:
Brulion's core (with QtCore and QtNetwork, which M5 keeps), Luau, the views and their models, the
PDF renderer that replaces Qt Pdf, and what the browser needs of the platform (IndexedDB storage,
files, notifications). Measured in four steps, each a number in docs/PERFORMANCE.md:

1. **The core alone in wasm** (done 2026-11-30, `scripts/web-core-probe.sh`; docs/PERFORMANCE.md
   "The core in the browser without Qt Quick": every function kept, 6.09 MB brotli with QtGui,
   ≈ 4.3 MB without what M5 takes out — the bound, before the linker drops what the app does
   not reach). The lower side (`brulion-core-probe-reached`: a small notebook opened, indexed,
   its blocks rendered, a calculation, a Luau command — what the linker keeps when the app
   reaches it): 4.37 MB brotli with QtGui's start, ≈ 2.5 MB without what M5 takes out.
2. **The core and Atrament together** (done 2026-11-30, over the lead's `brulion_editor_model`:
   `scripts/web-core-probe.sh --page`, `tests/bench/web/pageprobe`; docs/PERFORMANCE.md "The
   app's page in the browser without Qt Quick"): the core as a notebook's opening reaches it, the
   editor's sample page through PageController drawn by PageView on Atrament's web platform, Qt
   Quick nowhere — 5.42 MB brotli with QtGui, a first visit of 6.10 MB and the page's first frame
   after 4.95 s at 20 Mbit/s; ≈ 4.56 MB for the first visit without what M5 takes out. The rows
   QML still draws (the header, tables) are the page's empty frames there. The builds: the editor's
   CMake adds only the model and PageView where Qt Quick is not (`src/app/editor/CMakeLists.txt`),
   Atrament's web platform links beside QtCore in this probe only (`BRULION_WEB_PAGE_PROBE`).
   Since 2026-12-01 the probe draws the page as the app does (its rows' switches on; only the
   properties a foreign row), checked in Chromium by `atrament-web.mjs --check-page`, and by the
   GPU (`BRULION_ATRAMENT_WEBGPU_WEB`: WebGPU, WebGL2 where it is not, `?renderer=cpu` the CPU's):
   `--check-page --gpu --webgl2` holds the page drawn by WebGPU and by WebGL2's fallback within 2
   levels of the CPU renderer.
3. **What leaves with Qt Quick** (done 2026-11-30; docs/PERFORMANCE.md "Today's browser app by Qt
   module": ≈ 64 % of today's code, the compiled QML alone 46 %): the same breakdown of today's
   `brulion.wasm` (a build with `--profiling-funcs`) by Qt module and by the QML compiled to C++ —
   the other side of the ledger, so the gate's estimate is a sum of measured parts, not a guess.
4. **The first visit** (reported by the Web workflow since 2026-11-30: its step "First visit
   against M5's gate", `scripts/web-first-visit-size.sh` on today's site and on Atrament's
   gallery, in the job's summary): `tests/atrament/web/atrament-web.mjs --bench` on the app's site (the same
   20 Mbit/s, 40 ms, brotli and 4× CPU), the fonts subset to what the UI needs (the gallery's
   0.55 MB of fonts is the second largest part), and the service worker's cache for repeat visits.

The budget the steps are checked against: Atrament with HarfBuzz ≈ 0.5 MB brotli and the fonts
≈ 0.55 MB (both measured), the rest — the core with QtCore and QtNetwork, Luau, the views, PDF —
under 4.9 MB brotli; QtCore with its Unicode tables is expected to be its largest single part.

### M5: Qt Quick out (plan, lead, 2026-11-30)

M4 ends with the app running on the own platforms with no QtGui / QtQuick loaded; M5 takes them
out of the build, so a package no longer carries them (the gate's sizes: APK < 20 MB, start-up
memory < 60 MB, a first browser visit < 6 MB):

* **What leaves**: `Gui`, `Qml`, `Quick`, `QuickControls2` and `Svg` from `find_package` (and
  `Multimedia`, whose players are QML: audio and video through the platform's own players, a
  video's frames into pictures), the 334 QML files, qmlcachegen and `tst_qml_compiled`, the Qt Quick host
  (`src/atrament/qt/`: kept as a build option for the gallery while anyone needs it, never in a
  package), `brulion_app_qml`'s bridge types (`AppController`, `QmlCall`, the models' QVariant
  API: the views reach the C++ directly since M4's entry).
* **What stays**: QtCore and QtNetwork (the app's core is Qt-typed: D2's line is the framework),
  the translations (`QTranslator` and its `.qm` files are QtCore's), QtTest.
* **Replaced first, in this order**: (1) the core's QtGui users M4 moved behind the platform —
  `QTextDocument` (rich text import and export in io: our own HTML reader over the importers'
  needs), `QImage` (the picture cache's decoding: the platform's decoders on Android and the
  web, stb_image-class decoders compiled in elsewhere), `QColor` (looks: Atrament's `Color`);
  (2) PDF (`QtPdf`) through PDFium into a picture per page, as the picture cache serves images —
  its first part built 2026-11-30 (the gate's edge E2): the pictures by id without Qt Quick
  (`src/app/pdf/pdfpicture.h`: the id, the pixels, the drawing) in `brulion_pdfview`, which no
  longer links Qt Quick; the QML provider "pdfview" alone in `brulion_pdfview_qml`, linked only by
  the Qt Quick app;
  (3) SVG: `VectorIcon::parseSvg` grown from icons to the documents notes embed (the subset
  browsers' `<img>` draws: no scripts, no external references) — anything beyond it shown as a
  file's card; (4) the dialogs QML still opens (folder, colour and font pickers, the system's
  share and file pickers): the platform's own (portals on Linux, the Storage Access Framework on
  Android, `<input type=file>` on the web) behind `Platform`.
* **SVG documents** (2026-11-30, the web stream; (3) above): `scene/svgdocument.h` —
  `SvgDocument::parse` over the one SVG reader icons use too (`scene/svgreader_p.h`, moved out of
  `vectoricon.cpp` with the icons' points unchanged); the shapes and paths with their own fill and
  stroke colours (CSS 2's keywords and the common ones, `#rgb`…`#rrggbbaa`, `rgb()`/`rgba()`,
  `currentColor` as black), opacities multiplied down the tree (a translucent group's overlapping
  shapes: an approximation), transforms (matrix, translate, scale, rotate, skewX, skewY; a stroke
  made in the shape's own units, then transformed: right under a non-uniform scale or a skew),
  the size an `<img>` gives it (width / height, one of them and the viewBox's ratio, the viewBox,
  300 × 150; an unreadable viewBox is none) and `preserveAspectRatio` (meet, slice cut to the box,
  none); stroke caps, joins, miter limit and dashes; presentation as attributes or inline `style`.
  `supported()` false — the file's card, `unsupported()` saying why — for text, gradients and
  patterns, `<use>`, `<image>`, filters, masks, clips, `<style>`, `<foreignObject>`, nested
  `<svg>`, any other element, an unknown colour or transform, a `fill-rule` other than `nonzero` or
  `evenodd`, `display: none` and `visibility: hidden`, more path data than its bound, and
  always scripts (`<script>`, `on…`, `javascript:`) and references outside the document: never a
  wrong picture. `paint(box)`: path primitives for the CPU and GPU
  renderers. Tested against goldens from the CPU renderer (`tst_atrament_svgdocument`), the same
  documents compared once with Chromium's `<img>`: `slice` identical, the others within its
  anti-aliasing at shape edges. The app's SVG attachments (2026-11-30): the picture cache draws an
  SVG it reads with Atrament's CPU renderer at the side asked (`svgpicture.h`, on its workers;
  scalable, transparent where nothing is drawn), one beyond the subset QImageReader's where Qt Svg
  is, else a failure — the file's card; the page probe links no Qt image plugin since.
  **Even-odd fills** (2026-12-02, the web stream, three steps the lead approved): base/coverage's
  `FillRule` (`CoverageRasterizer::setFillRule`: |winding area| folded into a triangle wave of
  period 2, so a contour wound once keeps non-zero's anti-aliasing), `PathPrimitive::fillRule`
  (the CPU renderer and the GPU frame builder's path tiles, keyed by it; damage when it changes),
  and `fill-rule` read as a presentation property (inherited; a stroke's outline stays non-zero).
  A pentagram and a ring as one path (`svg-evenodd.png`) against Chromium's `<img>`: the holes and
  interiors identical, the differences only at shape edges. Not yet: `<text>`.
* **The hook's asynchronous decoding** (2026-11-30, the web stream with the lead's agreement):
  `Platform::decodeImageAsync(bytes, maxSide, done)` — `decodeImage`'s contract, `done` always
  later on the main thread (through `post()`, never inside the call), the bytes the caller's for
  the call only. The browser cannot decode synchronously (its decoders are promises, its thread
  cannot wait), so the picture cache calls the asynchronous one; the default decodes with
  `decodeImage` and posts the answer, so a platform with a synchronous decoder (Android, the test
  platform) overrides nothing (`tst_atrament_platform_services::asynchronousDecodingByDefault`).
  The picture cache asks it (2026-11-30, the web stream: "PictureCache" in M2 step 5 above;
  `tst_atrament_picturecache`: the platform's still pictures on the workers, animations kept
  QImageReader's, the browser's answer later, a cache gone before it, huge headers never sent).
* **The scene's cost before the cut** (the GPU stream's measures): the rows that did not change
  keep their element tree, layout and scene fragment between frames (keyed by the list's row
  key, replayed into the scene; "M4: the core's part" above) — built in M4 as the core's work,
  measured again for M5's start-up memory.
* **The check**: a CI job building with `BRULION_QT_QUICK=OFF` (configure fails on a QtGui
  include anywhere but the Qt host), the APK's and the web build's sizes printed by their jobs
  against the gate, start-up memory measured by `tests/bench` (RSS after the first frame of the
  demo notebook's journal, desktop and the emulator).
* **Owners**: the lead (the core's QtGui users, the option, the check), the GPU stream (no QRhi:
  the own renderers only), the Android and web streams (their decoders and pickers, the sizes),
  views and extensions (their last QML views, which keep M5 waiting as they kept M4). Assigned
  2026-11-30 (the manager's proposal, the lead's approval): **(2) PDF through PDFium** — the views
  stream (the PDF viewer is its view), after the canvas; **(3) SVG documents** — the web stream,
  after its decoder and picker in the browser: one SVG reader for icons and documents
  (`scene/svgreader_p.h`, VectorIcon's reading parts moved there without a change), then
  `SvgDocument` (its paint, transforms, `supported()` false → the file's card), small commits; a
  change to an existing API (VectorIcon's) stays the lead's to approve.

### M5, step 1: the rich text conversions without QTextDocument (built 2026-11-30, Win32 stream)

The io module's HTML conversions — `htmlToMarkdown()` (the importers: Evernote, Trilium, OneNote,
HTML files, other apps' rich text; the Web Clipper) and `htmlToPlainText()` — read HTML through
QTextDocument (QtGui). They read it now with the module's own parser, QtCore only:

* **`io/htmldom.h`**: HTML parsed into a tree as browsers parse it, never loading anything — a
  tokenizer after HTML's (tags and attributes, comments, doctypes, CDATA, HTML 4's named and the
  numeric character references, raw text in script / style / iframe / noscript…, the end of the
  text inside a tag dropping the tag) and a tree builder with HTML's implicit ends (paragraphs,
  list items, cells, rows, sections, headings), void elements, stray end tags ignored, a depth past
  which tags are dropped and their text kept (a raw text element's text dropped with it). Linear
  time, also for the pathological inputs (unclosed quotes and tags in their thousands, 100 000
  nested elements).
* **`TreeReader`** (htmlmarkdown.cpp) walks the tree into the Markdown writers — which take runs and
  plain facts now, however they were read — or into plain text, as QTextDocument read the same
  HTML: block elements end the block before them, text collapses as in HTML (not in `<pre>`),
  inline elements and `style` attributes become the runs' styles, ordered lists count from
  `start` and skip empty items, a `<p>` right inside a list item is the item's text, Qt's own
  `<li class="checked">` is a task; and QTextDocument's joins the tests pin are kept (an image right
  after a closed paragraph, text after a closed `<div>`, go into it).
* **Gone with QTextDocument**: the list splitter that followed QTextHtmlParser to keep long lists
  linear, the margins and nesting limit `prepare()` added for it; the HTML export's tint reads its
  colour without QColor.

Every io and clipper test passes with no expected Markdown changed (the splitter's own tests went
with it; a property over 1 500 generated hostile documents checks that they convert and leak none
of the conversion's markers). Measured (`bench_io` htmlToMarkdown, Release, medians of 3,
docs/PERFORMANCE.md): 1.6–2.8 × faster (5 000 paragraphs, 832 KB: 190 → 113 ms; a 5 000-row table:
160 → 57 ms; a 20 000-item list, 980 KB: 239 → 127 ms), the process's peak during one conversion
lower (91 → 54 MB for the paragraphs).

**io without QtGui** (2026-11-30): the module is two libraries now. `brulion_core_io` links QtCore
and QtNetwork only — configure fails when it reaches QtGui, directly or through a module it
depends on (`src/core/io/CMakeLists.txt`) — and `brulion_core_io_paper` holds the paper documents:
PDF and printing (`paperdoc`, `export_paper`: QTextDocument laid out and painted with QPainter /
QPdfWriter), DOCX (`docx.cpp`) and `paperLayout()` (QPageLayout). The paper size is io's own (`io/papersize.h`, QtCore: the export
options choose it without the paper library); the "pdf" and "docx" exporters join io's list when
the paper library is asked to (`registerPaperExporters()`, once, after "html-single" — the app's
export controller does it; `tst_appio_export` checks the app's formats keep PDF and DOCX where they
were, `tst_io_export` the list with and without them).

**DOCX from the own tree** (2026-11-30): `docx.cpp` reads the paper document's HTML
(`PaperDocument::html()`) with `htmldom.h` and applies the paper style sheet's rules itself —
QTextDocument is no longer walked for Word. Every DOCX export test passes with no expected result
changed. Compared on `word/document.xml` over the 24 DOCX exports of `tst_io_paper`, the parts
differ only where Word shows no difference: neighbouring runs of the same properties are one run
(QTextDocument's fragments split where its import did), a tinted paragraph's runs no longer repeat
its shading, and a paragraph's trailing white space is dropped as a browser drops it. Next: PDF
through the own renderer (M5's PDF step), after which the paper library needs no QtGui either.

### M5's PDF step: PDFs read through PDFium's own C API (built 2026-11-30, views stream)

"Replaced first" (2): a backend of `platform::PdfReader` over PDFium's C API
(`src/platform/pdfpages_pdfium.cpp`: `fpdfview.h`, `fpdf_text.h`, `fpdf_doc.h`) — the library Qt
PDF wraps, without Qt PDF. Every `PdfReader` behaviour the other backends have, with the same
tests green (`tst_pdfpages`, `tst_pdfsearch`, `tst_pdftext`, `tst_pdfviewmodel`,
`tst_pdfthumbnails`, `tst_pdflayout`, `tst_pdftextlayer`, `tst_atrament_pdfpages`,
`tst_shell_workspace_pdf`): a page or a part of it drawn straight into the picture's pixels
(`FPDF_RenderPageBitmap` into a BGRA bitmap over the QImage's buffer, white under it, annotations
drawn), the text with a box per UTF-16 unit (`FPDFText`'s characters and their loose boxes —
one height per line; PDFium's generated spaces and line breaks without one) matched by `pdfsearch.h`
and selected by `pdftext.h` as poppler's, the outline (`FPDFBookmark_*`, walked with a set of the
entries seen: PDFium leaves a looping outline to its caller), the links (a /Dest or a GoTo action to
a page of this PDF, a URI action through `pdfLinkUrlAllowed`; GoToR, Launch and JavaScript never),
a page's /Rotate applied to every box (`PageFrame`), a password only when PDFium asks for one, in
UTF-8 (PDFium tries it in Latin-1 itself for RC4 / AES-128). PDFium is not thread-safe: every call,
from any reader on any thread (the viewer's pool runs two), holds one process-wide mutex; the file
is read through `FPDF_FILEACCESS` from a QFile the reader owns (no path handed over in an 8-bit
encoding, the file never read whole).

* **Where it is used**: `BRULION_PDF_BACKEND=pdfium`, and `auto` picks it first wherever CMake
  finds `PDFiumConfig.cmake` (target `pdfium`) — today the Nix package and dev shell: nixpkgs'
  `pdfium` (8110, built from source with the system's FreeType, ICU, OpenJPEG, lcms2) replaces
  poppler-qt6 in `nix/package.nix` (closure over qtbase's: +14.3 MiB — PDFium 4.9, libyuv 3.9,
  abseil 3.3, OpenJPEG 1.6, lcms2 0.5, highway 0.1 — against poppler's +25.9 MiB), poppler stays in
  the dev shell for `-DBRULION_PDF_BACKEND=poppler`. `pdfBackendName()` is "PDFium".
* **What the other builds still use, and what they would need**: Windows, the AppImage and CI's
  Linux job keep Qt PDF (aqt's `qtpdf`; no PDFium package there) — they move by downloading a
  pinned release of bblanchon's `pdfium-binaries` (it ships the same `PDFiumConfig.cmake` and
  target) and putting it on `CMAKE_PREFIX_PATH`, then dropping `qtpdf` from aqt's modules. Android
  keeps the system's `PdfRenderer` (no library in the APK; PDFium's prebuilt Android libraries
  would add some megabytes per ABI against the 20 MB gate, for the outline, links, selection and passwords
  `PdfRenderer` lacks). The browser stays `none` until a wasm build of PDFium (`pdfium-binaries`
  has one) is linked into the app's module. Not done here: no download was added to any CI job.
* **What is left of QtGui in it**: `PdfReader::render` still returns a `QImage` (only as the
  pixels' owner — no QPainter, unlike `onWhite`); the picture type changes with the picture cache's
  (M5's step (1)).

### M5, step 2: the editor's model without Qt Quick (design, lead, 2026-11-30)

M5's browser step 2 (the core and Atrament's PageView in wasm, no Qt Quick) waits on the editor's
model: `brulion_editor` links `Qt6::Quick` publicly and holds the model (BlockListModel,
PageController, the rows and the selection) beside the QQuickItems and the QML-facing models, so
PageView — `brulion_editor_atrament`, over the model — pulls Qt Quick in. Surveyed 2026-11-30:
of the editor's 45 headers, these include nothing of Qt Quick or QML: blocklistmodel, blockmove,
blockrender_p, blocktext, dayclock, editorhost, inputrules, lazyhtmlmimedata, markdownstyles,
notefind, pagecontroller, pagerows, picturesize, queryhost, richtext_p, rowheighttree,
scrollanchor, spellcheck, spellmarks, streamfind, streamselection, suggestionmodel, taskhelpers,
vimpagebuffer (`editorhost` is its own library already, `brulion_editorhost`: the precedent).

* **The split**: `brulion_editor_model` (QtCore, QtGui — QtGui until M5's first cut takes
  QTextDocument and QImage out of it) gets those files; `brulion_editor` (the items, the QML
  bridges: renderedtextitem, pageitem, journaldayitem, hostedrow, blockviews, editorinput, the
  result models) links it. The model library does not link Qt Quick or QML, so a QQuick or QQml
  include in it fails to compile — the line kept by the build, not by review.
* **The pure parts on the line** (found 2026-11-30 by following the model's includes, not only
  its direct Qt Quick ones): BlockListModel uses `tableCellLines` (a pure function, in
  `blockviews.h` beside the QML items of the block views) and `RenderedTextRef` (a gadget, in
  `renderedtextitem.h` beside the QQuickItem that paints it). The function moves to blocktext.h
  (the editor's pure helpers), the gadget to a header of its own (`renderedtextref.h`, the item's
  header including it) — the first commit, before any file moves.
* **The files on the line**, each split before it moves: `pagecontroller_properties.cpp` and
  `blockrowdata.cpp` read QML's arrays (`QJSValue`) — that conversion goes to the bridge
  (`QVariantList` in the model's API); `queryresultmodel` and `viewresultmodel` are
  `QQmlParserStatus`es — their `componentComplete` becomes a plain `start()` the QML calls, the
  QML-facing shell staying in `brulion_editor`. `markdownhighlighter`, `vimsession`,
  `vimsourcebuffer`, `sourcetextsync` and `sourceinputrules` serve the QML editor's TextEdit and
  stay with it (PageView has its own source editing).
* **PageView**: `brulion_editor_atrament` links `brulion_editor_model` and Atrament's ui only;
  what of it hosts Qt Quick children (the hosted rows) moves to a small `…_qt` part that the Qt
  host's builds add, so the browser's and the own platforms' builds link no Qt Quick.
* **The check**: `tst_editor_model` (a few of the model's existing tests built against
  `brulion_editor_model` alone) and the web probe (`scripts/web-core-probe.sh`) linking PageView.
* **Order and owner**: the lead, after the window of 2026-11-30 13:20, in four commits — the two
  pure parts out of their item headers, the files on the line split (PageController's property
  edits read QML's arrays through the converter QtQml registers for QJSValue, not its type; the
  result models lose `QQmlParserStatus` for `beginSetup()` / `finishSetup()`, which PageView's rows
  call, while QML makes `QueryResults` / `ViewResults`, their subclasses with the parser status —
  `QueryResultModel` and `ViewResultModel` uncreatable in QML, so none is made without it), the
  library, PageView's link — each with the whole editor's tests; the web stream builds step 2 on
  it. **Built**: the first three (2026-11-30) — `brulion_editor_model` holds 30 files and links
  QtCore and QtGui only (three QML items' headers got `Q_MOC_INCLUDE` for their properties' types,
  which moc had found in the same target before). Then `VimSession` (2026-11-30): the session —
  its engine, the page's buffer — is the model's, source mode's text an interface
  (`VimSourceText`: `attachSource`, `setSourceShown`), and the QML type VimSession is
  `QmlVimSession` (`vimsession_qml.h`), which owns VimSourceBuffer over the TextEdit and its
  `sourceEdit` (it detaches the buffer before it goes). Then the diagram blocks' words and data
  (`diagramwords.h`: `readChart` — ChartView and PageView did its steps twice —,
  `chartDataFromMap`, `mermaidErrorMessage`, `mermaidName`; their words in the QML items'
  translation contexts, written out for lupdate), and **PageView's link** (2026-11-30):
  `brulion_editor_atrament` links `brulion_editor_model` and Atrament's ui only; ForeignRowHost is
  `brulion_editor_atrament_qt` (the app and the hosting tests add it); the renderer's palette from
  QML's map moved from linkpreview.cpp (a QML item's) to blocklistmodel.cpp, where the other
  `blockrender_p.h` functions are — the one link-time reach the include check had not shown.
  Checked: `tst_atrament_editor` and `tst_atrament_vim` load no Qt Quick or QML library (ldd);
  step 2 of M5 in the browser can build PageView over the model.

### M5: when the GPU renderer can be the default (data, GPU stream, 2026-11-30)

M5 drops QRhi: the own platforms draw with the standalone WebGPU renderer (gpu/webgpurenderer.h)
through `GpuPresenter`, the CPU renderer behind it when there is no adapter (`Failed`: that
window's frames on the CPU, tested by `tst_atrament_gpupresenter`). What each platform has, what
it costs, and what keeps the GPU from being its default:

| | today's switch | measured | costs | before the default |
|---|---|---|---|---|
| Wayland | the default since 2026-11-30 (`=cpu` for the CPU; a GPU that would not start remembered a week in `~/.cache/brulion/atrament-gpu-unavailable`) | a scroll step 1.41 ms against the CPU's 3.21 (present 0.48 against 2.29; GPUI 1.74 / 0.59), the Intel iGPU and NVIDIA; `tst_atrament_wayland` presents through it | first frame +56 ms (the device and pipelines), RSS +5 MB (wgpu-native, the Vulkan driver) | done: `GpuPresenter(Preference::Gpu)`, `tst_atrament_wayland` gpuByDefaultOnHeadlessWeston (the GPU's frames with an adapter, the CPU's without); under headless sway (pixman) each window falls to the CPU (`tst_atrament_wayland_sway` green) |
| web | the default since the hook (`?renderer=cpu` for the CPU) | headless Chromium on SwiftShader: a scroll frame 4.0 ms against the CPU's 7.1, a keystroke 3.1 against 21.3 (×4 CPU) | +26 kB brotli (emdawnwebgpu, the renderer, the shaders) | browsers without WebGPU fall to the CPU today: the WebGL2 renderer (in progress, `t3/atrament-webgl2`) between them |
| Android | `debug.atrament.renderer=gpu` | the emulator's 31–33 checks with it (swangle: a software Vulkan, so no times worth reading); surface loss, background, a killed process, trim memory handled | wgpu-native static: +3.05 MB in the .so and in the APK (arm64 gallery: 8.55 MB with it, 5.50 without; the gate < 20 MB) | a real device (Pixel 9 Pro: Mali-G715, Vulkan 1.3 — frame times, memory, first frame, fling); minSdk 28 allows Vulkan 1.0-only or weak drivers on API 28–29 (Vulkan 1.1 is required only of devices launched with Android 10+): wgpu-native's GLES backend built in as the fallback (+454 KB in the .so: `BRULION_WGPU_BACKENDS=vulkan,gles scripts/wgpu-native-android.sh`, forced with `debug.atrament.webgpu.backend=gl`; draws on the emulator's GLES — swangle/ANGLE, 40/40 checks — after two fixes: the uniforms padded to 32 bytes, and a rejected frame no longer aborting the app (wgpu-native panics on any rejected submission: frames are encoded in an error scope and the presenter falls to the CPU)) or Vulkan 1.1 as the condition and the CPU as the rest; a list of known bad drivers; the inverted switch and a remembered `Failed` |
| Win32 | `BRULION_ATRAMENT_RENDERER=gpu` (the Win32 stream's hook, on main since 2026-11-30) | windows-2022's WARP: one frame on the GPU, `PrintWindow(PW_RENDERFULLCONTENT)` within 2 levels of the CPU's; `atrament-gpu-check` 34 primitives in 8 batches | wgpu_native.dll 3.4–3.6 MB (D3D12 + WGSL only, `scripts/wgpu-native-windows.sh`) | a real GPU's frame times; a resize of the swap chain measured |

Sources: docs/PERFORMANCE.md "Atrament's WebGPU renderer against its CPU renderer and GPUI" (Wayland),
the web stream's `tests/atrament/web/atrament-web.mjs --gpu` (web), the Android stream's gallery
build with `scripts/atrament-android.sh` (NDK r27c, Release, the Gradle debug variant without R8;
native libraries stored uncompressed, so an AAB on Play is smaller), the Win32 stream's
`atrament-win32.yml` run. In short: Wayland and the web can make the GPU their default now (the
web already has, with the CPU behind it until WebGL2 lands); Android after a real device and a
decision on old Vulkan; Windows after a real GPU.

### M4: a keystroke's frame — where it goes (GPU stream, 2026-12-01)

The keystroke's target (≤ 0.6 ms from the key to the frame presented, docs/PERFORMANCE.md) was
0.95 ms on Wayland with the WebGPU renderer, its UI thread 5.3 M instructions. Where they go, from
callgrind over `bench_atrament_page typing` (39 keystrokes in block 500 of a 1 000-block page,
TestPlatform, the scene not rasterized; 43 frames), per frame:

| part | instructions | |
|---|---:|---|
| the rows' layout (`layoutAsRoot`, ≈ 27 rows) | 1.36 M | ≈ 31 k a row in `LayoutEngine::compute` (flex: ≈ 9.5 flex computations a row — the wrapper column, the row's divs — at ≈ 3.2 k each; the text's measure only 0.31 M of it), ≈ 12 k a row in `requestLayout` |
| the rows' render (`PageView::renderRow`: the model's `data()`, the spans) | 0.78 M | |
| paint | 0.54 M | glyphs into sprites the most |
| prepaint of the rows shown | 0.21 M | |
| the key's dispatch (the field, `PageController`, the model's row) | 0.47 M a key | |
| the damage (`sceneDamage`, only where the platform draws the damage: the web, TestPlatform) | 1.45 M → 0.17 M | the shared start and end paired in order, the floats hashed without a call (2026-12-01) |

No single function holds the rest: it is the whole frame rebuilt for every row shown (D4), and
the flex algorithm's overhead per node more than the text in it. What can take a row out of the
frame — keeping what an unchanged row recorded (its primitives, hitboxes, listeners, nodes) and
replaying it — meets three things the frame relies on today: listeners are `Fn`s in the frame's
arena capturing their element (`self`), so a replayed row needs an arena of its own; a
`HitboxId` is the hitbox's index in the frame, captured by value; and a row that moved would move
the bounds its listeners captured. Before that, the layout's own cost per node is the cheaper
step (the lead's decision, 2026-12-01): measured again after it, on Wayland.

**The layout memo** (built 2026-12-01, `layout/memo.h`): a root laid out in a frame keeps its
nodes' rects; a next frame whose root has the same subtree — every style field of every node, the
children in order, each measured leaf's key — in the same available space (its kind and its size)
takes them back instead of running the flex algorithm. A text gives its runs, its paragraph style
and the fonts' generation as its key (`Window::requestMeasuredLayout(…, key)`); a measured leaf
without a key (a field, a picture whose size comes later) keeps its root out of the memo. The
fingerprint is 128 bits in two lanes mixed differently, a style packed into 64-bit words (−0 as +0,
`floatBits`); what a frame did not use is dropped at the next. `ATRAMENT_LAYOUT_MEMO_CHECK=1` lays a
kept root out again anyway and aborts on a differing rect, naming the node — on in the editor's,
the journal's, the page tree's and the list's tests. A text's runs are hashed once a frame
(`TextSystem::layout(…, runsKey)`).
Measured (callgrind, `Window::draw` only): a keystroke's frames 182.0 M → 155.4 M instructions
(−14.6 %) on TestPlatform; on Wayland with the WebGPU renderer (`bench_atrament_window`, 5 rounds
interleaved) the UI thread's instructions a scroll step 4.34 M → 3.79 M (−13 %), the scene's
3.58 M → 3.04 M; the times not compared — the machine at load 20–35. Again at load 2.5–3.6 (5
rounds interleaved, `taskset -c 0-11`; medians of the runs' medians, min–max): input to presented
0.95 (0.85–1.17) → 0.78 (0.67–1.68) ms a scroll step (the target 0.7), the scene 0.60 → 0.47 ms,
the present 0.36 → 0.30 ms; a keystroke in block 500 1.09 (1.00–2.08) → 1.11 (0.88–2.29) ms — no
change beyond the runs' spread, still over its 0.6 ms target: its frame's other parts (the edited
row, laid out every time, the rows' render and paint, the dispatch) are what is left. Its parts
(`bench_atrament_window`'s typing now reports them; 3 runs at load ~21, medians): the key's
dispatch 0.18 ms, the scene 0.50 ms (2.6 M instructions), the present 0.35 ms — 3.8 M instructions
of the UI thread a key. The present alone is over half the target; the scene the larger part.

### M5: QRhi out — what goes with the Qt host (inventory, GPU stream, 2026-11-30)

The QRhi renderer exists for one case: Atrament drawn inside Qt Quick's own render pass (an
`AtramentItem`'s `QSGRenderNode`, decision D12). When the Qt host goes (M5), nothing else needs
it: every own platform presents through `GpuPresenter` (WebGPU on Vulkan, D3D12, Metal, GL; WebGL2
in browsers without WebGPU), and the CPU renderer stays behind it. Measured on the same page, the
standalone renderer is already the faster present (docs/PERFORMANCE.md). What leaves, what moves,
and what has to be true first:

* **Deleted with the host** (`src/atrament/qt/`, ≈ 1 400 lines of the GPU's part):
  `qrhirenderer.{h,cpp}` (638 lines: pipelines, the atlases' and pictures' textures, the item's
  transform and scissor), `offscreenrhi.{h,cpp}` (an offscreen QRhi for tests and the gallery's
  `--screenshot --renderer gpu`), `shaders/*.vert|frag` (10 Vulkan GLSL files compiled by
  `qt_add_shaders`; their formulas live on in `gpu/shaders/atrament.wgsl` and `atrament.glsl`),
  the `QSGRenderNode` in `qthost.cpp`, and Qt Shader Tools as a build dependency.
* **Tests that move, not go**: `tst_atrament_qt`'s GPU-against-CPU cases run the shared scenes of
  `tests/atrament/gpucases.h`, which `tst_atrament_gpu` (WebGPU) and `tst_atrament_webgl2`
  already run, and its frames over time — two renderers on one atlas, path tiles kept between
  frames — run there too (`tests/atrament/gpu/framecases.h`, 2026-12-01) — nothing of the pixel
  coverage is lost (its `scaleFactors` and `busyFrame` draw scenes of the same primitives); `tst_atrament_qt_item` (the item's
  geometry, input, the render node) goes with the item. The QRhi backends it compared (Vulkan,
  OpenGL, lavapipe, llvmpipe) map onto wgpu-native's (`BRULION_WEBGPU_BACKEND=vulkan|gl`) and
  WebGL2's GLES 3 on EGL.
* **Tools to retarget first** (so the deletion is only deletion): the gallery's headless
  `--screenshot --renderer gpu` and its frame times draw through `WebGpuOffscreen` (gpu/webgpurenderer.h,
  the same `GpuFrameBuilder`) instead of `OffscreenRhi` — done 2026-11-30 (`--backend
  vulkan|opengl` picks wgpu-native's backend; section 1 on NVIDIA's Vulkan and GL differs from
  the CPU's screenshot only in the footer's timings), so `OffscreenRhi` has no user left but
  `tst_atrament_qt`; `bench_atrament_window --host qt` stays
  only as long as the Qt host does (its `wayland` and `wayland-gpu` variants are the measurement).
* **Comments that name it**: `gpu/gpuframe.h`, `gpu/pagesync.h`, `gpu/CMakeLists.txt`,
  `scene/scene.h`, `scene/vectorpath.h`, `tests/atrament/gpucases.h` ("the Qt host's QRhi one")
  — reworded when it goes.
* **What QRhi gave that the own platforms need from WebGPU** (all there): Windows (D3D11 in Qt →
  D3D12 through wgpu-native, `scripts/wgpu-native-windows.sh`, checked on WARP), macOS (Metal:
  wgpu-native's Metal backend, not built or tested yet — the one open platform), phones without
  Vulkan (Qt's GLES → wgpu-native's GLES backend, +454 KB, its rejected frames now fall to the CPU
  instead of aborting), the browser (Qt's WebGL → WebGPU, else WebGL2).
* **Before**: the app no longer hosts Atrament in Qt Quick (the lead's M5 steps); the own
  platforms' default renderer decided per platform ("M5: when the GPU renderer can be the
  default" above: Wayland's patch with the Linux stream); macOS's Metal build and a check.
* **Owner**: the GPU stream deletes the renderer, the shaders, `OffscreenRhi` and their tests, and
  retargets the gallery's screenshot; the lead removes the item and the render node with the host.

### M4: the desktop's appearance on Linux

`freedesktop/appearance.h` reads how the user set the desktop to look and move from
xdg-desktop-portal's Settings on the session bus, as GTK, Qt and Electron do:
`org.freedesktop.appearance` `color-scheme` (1: prefers dark) and `contrast` (1: high), and
`org.gnome.desktop.interface` `enable-animations` (false: reduced motion) and
`text-scaling-factor` — the core's `Appearance` (ui/platform.h), which the Wayland and X11 windows
give as their `appearance()` and views read through `Window::appearance()` (the lead's decision:
no second one on the platform). Read at the first ask (libdbus where the build finds it, the
defaults otherwise). Tested by `tst_atrament_appearance`: the mapping (a text scale too, nonsense
ones ignored), and a fake portal on a private bus (dark, high contrast, animations off, 1.5 × the
text; a portal with only the colour scheme; a value of another type; no portal). **Not yet**: the
portal's SettingChanged (a change while running: `Callbacks::appearanceChanged`).
The title bar's buttons (`titleBarButtons()`, for the core's `titleBar` where the frame is the
app's) come the same way from GNOME's `org.gnome.desktop.wm.preferences` `button-layout`
(`titleBarButtonsFrom`: before ':' leading, after it trailing; appmenu and other names left out;
none: minimize, maximize, close at the right).

### M4: the gallery on Linux, audited (2026-11-30)

The design skills' native audit (impeccable `audit`, its five dimensions) of
`atrament-gallery-wayland` on headless sway at scales 1 and 1.5, its four sections captured by
screencopy and driven by a virtual keyboard — the platform's part, 11/20 (acceptable):

| Dimension | Score | Key finding (owner) |
|---|---|---|
| Accessibility | 1 | No AT-SPI tree on the own platforms then (done since: "M4: AT-SPI", the gallery read whole by pyatspi). Tab moves no visible focus in the gallery (focus traversal and a focus-visible ring: the lead). Reduced motion is read (portal) but not followed yet (the lead). |
| Performance | 2 | The CPU renderer draws a whole 1200 × 900 frame in 30–67 ms (the GPU stream; damage-only redraws). |
| Appearance | 2 | The gallery is dark only; the desktop's colour scheme is read but not followed (the lead). |
| Platform conformance | 3 | The compositor's frames where it draws them, cursors by role, crisp at 1.5, fcitx5 composes; no title bar of the app's own on GNOME / weston yet (the lead's shell), no primary selection nor drag and drop (this stream). |
| Adaptivity | 3 | Resizes, maximizes, follows a scale changed while shown; one finger only (gestures: later). |

### M4: AT-SPI (screen readers on Linux)

`freedesktop/atspi.h` puts each window's accessibility tree (ui/accessibility.h) on the
accessibility bus as AT-SPI 2 — what Orca reads and Accerciser and pyatspi show — for the Wayland
and X11 platforms alike, with libdbus (no AccessKit: the Win32 and Android bridges speak their
systems' own protocols too). The application's root (org.a11y.atspi.Application) is embedded by
the registry (Socket.Embed; no registry: nothing exposed); each node is an object
`/org/a11y/atspi/accessible/<window>_<node>` with the interfaces its role needs — Accessible
(children, role, states, a heading's level), Component (window coordinates: Wayland has no
others; the hit test; GrabFocus), Action ("click"), Text (a field's text, the caret), Value (a
slider's range, set) — answered from tables of one function per method and per property. A
frame's changes become signals: the focus (StateChanged "focused" and Focus), "checked", the name
and the value changed, children added and removed. `LoopPlatform::exposeAccessibility(host,
window, appName)` connects at the first window (the bridge's fd watched by the loop) and the
platform windows forward their frames' changes; both galleries expose themselves.

Tested by `tst_atrament_atspi`: the roles (every one, a password field, a switch), the states,
the paths (and malformed ones), the interfaces, the signals; and on a private session bus with
at-spi2-core's launcher and registry, pyatspi (the dev shell's) reading a window of the test
platform as Orca would — application, frame, heading (level 1), button, check box, entry, slider
with their states; a click and a focus from pyatspi reaching the elements, a caret set in the
field, the slider's value read (40, 0–100, step 5) and set (75), Properties.GetAll, the hit test —
and hearing the focus move. `atrament-gallery-x11` on Xvfb read whole by pyatspi (by hand).
**Not yet**: text attributes and character extents, selections in lists, the relation set, Orca
itself on a real desktop.

### M4: X11

`src/atrament/x11/` (module `x11`: xcb, xcb-xkb, xcb-cursor, xkbcommon-x11; no Qt) for the
desktops still on X: a window (WM_DELETE_WINDOW closes it, _NET_WM_NAME and WM_CLASS name it)
whose frames the CPU renderer draws and xcb puts as images in bands a request holds, at most one
every 16 ms (no vertical blank to wait for); the pointer and the wheel's buttons, X's buttons as
evdev's for freedesktop's router; the keyboard's keymap read from the server (XKB) and given to
the router, its state from each key event's, the server's own repeat (XKB's detectable
auto-repeat: no release between); the cursor from the theme by its CSS name or X's old one
(`cursorNames`; None invisible); the scale from Xft.dpi (`scaleFromResources`). The loop and the
Platform are freedesktop's (`loopplatform.h`, shared with Wayland). `atrament-gallery-x11` shows
the gallery with no Qt library.

Tested by `tst_atrament_x11`: buttons, the wheel, the cursors' names, Xft.dpi's rows (none, 96,
144 among others, 192 on a last line, a fraction, nonsense); and on Xvfb (in the dev shell) a
window's first frame read back from the server, a change and a resize drawn again; XTEST's input
(the server's own devices): a click on the band, typing in the focused field with Shift,
Ctrl+A and Backspace; the hand and the I-beam over the band and the field; the window manager's
close; the gallery's four sections with no Qt (its `ldd`); valgrind: 0 errors.

The clipboard (`x11clipboard.h`) is the CLIPBOARD selection, as ICCCM has it: a copy owns it on
a window of its own and answers TARGETS, UTF8_STRING, text/plain;charset=utf-8 and STRING (UTF-8);
a paste converts it into a property of that window and reads it, the server's other events kept
for the loop meanwhile; while this process owns it, its own text. Tested on Xvfb with another
application on a thread of its own: the field's Ctrl+C read back, its Ctrl+V of the other's copy
("zażółć gęślą", "jaźń"). The primary selection (`writePrimarySelection` /
`readPrimarySelection`, the core's) is PRIMARY the same way, apart from the clipboard (tested both
ways with another application). Found by valgrind: an event sent is 32 bytes and SelectionNotify's
struct has 24 — sent from a zeroed 32-byte buffer.

Drag and drop (`xdnd.h`) is XDND version 5, both ends, its messages' words in `xdndmessages.h`
(pure, tested without a server). Each window of ours is XdndAware. Into a window: XdndEnter's types
(the first three, or the source's XdndTypeList) as names, at each XdndPosition the window's
`dragEntered` (the first) or `dragMoved` with the point in the window (the root's translated, in
logical px) and the action the source asks for, copy always allowed as XDND has it; the answer as
XdndStatus (refused: nothing it could read, or an action not allowed). At XdndDrop the types a
drop reads (`freedesktop/mimedata.h`, shared with Wayland) are converted from XdndSelection one
after another as the loop's events bring them (two seconds at most), then the window's `dropped`
and XdndFinished with the action. Out of a window: `startDrag` during a press owns XdndSelection,
sets XdndTypeList, grabs the pointer; at each motion the deepest XdndAware window under it (through
a window manager's frames) gets Enter / Position (one at a time: the next after its Status) /
Leave, at the release Drop when it accepted (else Leave); the conversions are answered with the
drag's payloads (and TARGETS); XdndFinished ends the drag — the origin window's `dragEnded` —
with its action (before version 5: the one it accepted), a refusal or two seconds without an
answer with none. Tested on Xvfb: two
clients side by side (the drag entering its own window, refused, leaving it, entering the other
with the four types, moved, dropped: Polish text and a file read, Copy told to the source) and a
drag dropped in its own window (Move asked, Copy and Move allowed). **Not yet**: XdndActionList and
XdndActionAsk, XdndProxy, the drag's cursor and its icon window. Large texts (2026-11-30): the
clipboard and PRIMARY take ICCCM's INCR — a paste reads the owner's pieces as it puts them (each
deleted to ask for the next, within the paste's timeout), a copy above a plain request's size
(the server's maximum without BIG-REQUESTS, 256 kB on Xvfb) is given in pieces of that size as the
requestor deletes each (its property's changes followed); tested on Xvfb with 380 kB of Polish
text both ways (another client's 64 kB pieces in, the app's own pieces out to two readers at once), and
owners that never answer, give 32-bit items or no property (no text, no crash). **Not yet** elsewhere:
XIM, MIT-SHM, the
window manager's frame states (_NET_WM_STATE), XInput 2 (touch, smooth scrolling), Xft.dpi
changing while running.

The input method (`freedesktop/ibus.h`) is IBus's D-Bus protocol through its portal
(`org.freedesktop.portal.IBus` on the session bus), which IBus and fcitx5's IBus frontend both
serve — the toolkits' way off XIM: an input context focused while a field of ours takes text, told
the surrounding text and the caret's rectangle on the screen; the field's keys go to it first
(ProcessKeyEvent, the keysym from the router's keymap) and what it answers — CommitText,
UpdatePreeditText, HidePreeditText, DeleteSurroundingText (characters, not bytes), a key given
back — becomes imeedit's edits (shared with Wayland's text-input-v3). Tested: the conversions
(`tst_atrament_ibus`: characters and bytes, commits, preedits, deletions past the ends, IBus's
state bits) and on Xvfb an input method of the test's own on a private bus (libdbus, a thread of
its own): created, focused with the field, told its text and caret, "x" let through, "z" taken
with a preedit and committed as "ż", "q" given back — "xżq" in the field. **Not yet**: checked with
fcitx5 or IBus themselves on X (fcitx5 on Xvfb kept its own keymap; by hand on a real session).

The frame is the window manager's (`decorations()` Server); a client-side title bar's requests go
to it as EWMH and ICCCM have them: `startMove` / `startResize(edge)` as _NET_WM_MOVERESIZE from the
press's place on the screen (the press's implicit grab released), `setMaximized` as _NET_WM_STATE,
`minimize` as WM_CHANGE_STATE; the manager's _NET_WM_STATE on the window is `isMaximized()` (a
change lays the view out again). Tested with the test's client as the manager hears them.

The keys that once came between a `focus()` and its frame (the tests waited for that frame) wait
for the frame now in the core (324747ec): the X11 and sway tests type right after the click.

## Risks

* **Input methods on Android** are the hardest single part (composition regions, autocorrect,
  gesture typing, selection handles, the magnifier). Hosted mode keeps Qt's implementation until
  M4; M4 does not ship on Android until Gboard and SwiftKey pass the same checklist.
* **Accessibility** has to work from the first view that ships (M2), not later.
* **WebGPU** is not in every browser (Firefox on Linux and Android only in test builds as of
  2026), hence the WebGL2 renderer of the same scene.
* **Breadth**: 334 QML files are a lot of UI. The hosted mode is what makes the migration
  survivable: every view moved ships on its own.
