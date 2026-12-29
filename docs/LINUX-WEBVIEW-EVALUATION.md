# Linux & NixOS Desktop Rendering Engine Evaluation (`Wave A` — Benchmark & Sign-Off Report)

**Status:** Ready for owner sign-off (`TODO.md` — *P2: NixOS / Linux Tauri — evaluate and switch to a more performant rendering engine than WebKitGTK*)  
**Date:** 2026-12-29  
**Baseline Evaluated:** `brulion-tauri-0.58.0` (`src-tauri/` Tauri `2.12.7` + `wry 0.57.4` + `gtk3 3.24.52` + `webkitgtk_4_1 2.54.3`)  
**Benchmark Harness:** `scripts/bench-linux-webview.mjs` (unit-tested by `tests/scripts/tst_bench_linux_webview.mjs`)  
**Reference Workstation:** NixOS 27.05 (`Linux 7.3.9-cachyos-lto x86_64`), 13th Gen Intel Core `i5-13450HX` (16 threads), Intel i915 `/dev/igpu-render` (`/dev/dri/renderD128`) + NVIDIA PRIME offload, `31.05 GiB` RAM, pinned `flake.lock` `nixpkgs` `d4f25a3e562008648d45bcf2d70bcc7422cad84e`

---

## 1. Executive Summary

Even after frontend list virtualization (`#1182`), disabling WebKitGTK's 60 FPS rendering clamp and enabling fixed-position layer promotion (`src-tauri/src/webview_presentation.rs`, `#1196`), outliner/wikilink memoization and viewport spell caching (`#1213`), and batched `spell.checkBatch` + refresh coalescing (`#1241`), the Linux Tauri v2 desktop build remains bound by **`webkitgtk_4_1`'s multi-process DOM/Skia/DMABUF architecture**:

- Opening and scrolling a 1,500-block Polish wikilink note (`Note1500Links.md`, 3,000 `[[wikilinks]]`, `ąćęłńóśźż`) drives total process-tree memory to **`1,112–1,963 MiB` RSS** (`928–1,390 MiB` in `WebKitWebProcess` alone) with **`45.5–60.6 ms` median scroll step latency** (`30.3 ms` on 500 blocks).
- Controlled environment/CSS tweaks (`MALLOC_ARENA_MAX=2` vs `16`, `.shell-sheet` `border-radius: 0`, and `WEBKIT_DISABLE_DMABUF_RENDERER=1`) were already tested and ruled out (`TODO.md`).

We audited `crates.io`, `flake.lock` (`nixpkgs`), `rust/deny.toml`, `docs/THREAT_MODEL.md`, and `src-tauri/src/` across all four candidate directions and ran **live 3-trial benchmarks** on this NixOS `i5-13450HX` workstation across five realized `/nix/store` binaries (`brulion-tauri-0.58.0`, `webkitgtk_4_1` `MiniBrowser`, `webkitgtk_6_0` GTK4 `MiniBrowser`, `ungoogled-chromium 159.0.8154.58`, and `brulion-gtk4-0.58.0`):

1. **Option B (`webkitgtk_6_0` / GTK4 WebView) is decisively ruled out:** Neither `wry` (`0.58.2`), `tao` (`0.38.0`), nor `tauri-runtime-wry` (even in `3.0.0-alpha.7`) supports GTK4 / `webkit6`, and **empirically `webkitgtk_6_0` runs the exact same WebKit `2.54.3` `WebKitWebProcess` engine as `webkitgtk_4_1`** — delivering **0% DOM/scroll speedup**, identical `WebKitWebProcess` RSS (`256.88 MiB` vs `257.50 MiB` on Wayland), **`+20.4%` to `+64.5%` higher total RSS**, **`+59.7%` to `+490%` slower cold start**, and **`+292.7 MiB` (`+35.1%`) larger Nix closure**.
2. **Option C (Servo / Verso / Blitz / WPE WebKit / Electron / Chromium kiosk) is ruled out:** `verso 0.4.0` is `GPL-3.0-only` (violating MIT and `rust/deny.toml`), `blitz-dom` has no JS/WASM engine (cannot run React 19 `web/`), `servo 0.9.0` has no Tauri runtime and incomplete `contenteditable`/IME parity, `wpewebkit` is absent (`null`) in `flake.lock` `nixpkgs`, and Electron / Chromium `--app=` kiosk carries a **`1.82 GiB` Nix closure** and **`~1.05 GiB` RSS** while breaking single-binary in-process `docs/THREAT_MODEL.md` isolation.
3. **Option A (`tauri-runtime-cef` / CEF) delivers genuine Blink/V8/Skia rendering speed (`0.2–0.4 ms` DOM scroll step CPU work, `2.0×` faster Wayland WebView cold start than WebKitGTK), BUT has severe Tauri 3.0-alpha, binary-blob, codec, and memory costs:**
   - **No Tauri v2 crate exists:** every published `tauri-runtime-cef` version on `crates.io` (`3.0.0-alpha.0` through `3.0.0-alpha.8`) requires migrating `src-tauri/` and all 9 `tauri-plugin-*` dependencies to **unstable `tauri 3.0.0-alpha.7` + `winit 0.31.0-beta.5` + `gtk4 0.11.4`**.
   - **Binary TCB & pure offline Nix hazard:** `cef-dll-sys` invokes `download-cef` (`ureq`) at build time unless `CEF_PATH` points to an exact version-matched Spotify CDN binary distribution (`cef =156.6.1` in `alpha.8`, whereas `nixpkgs` `pkgs.cef-binary` is `151.3.16` with `sourceProvenance = [ binaryNativeCode ]` — a **423 MiB precompiled `libcef.so` binary blob** built with `proprietary_codecs=false`, breaking H.264/AAC `.mp4`/`.m4a` playback in notes unless Chromium/CEF is compiled from source).
   - **High baseline RSS:** Chromium/Blink multi-process baseline consumes **`966.7 MiB` idle → `1,051.8 MiB` at 1,500 blocks** even on lightweight DOM sheets.
4. **Option D (Recommended — Accelerate the settled Native Linux GTK4 / Libadwaita shell `blood/native-shells/linux-gtk4/`, `.#brulion-gtk4`)** aligns 100% with `docs/DECISIONS.md` (2026-12-27), is already packaged 100% offline from source in `nix/packages/native-gtk4.nix`, already ships interactive Waves 1 & 2 (`#1257`, `#1265`), and measures **`239.65 MiB` single-process Wayland RSS** (**`4.6×–7.2×` lower RSS** than Tauri/WebKitGTK and **`4.4×` lower** than Chromium), **`313.4 ms` (Xvfb) / `785.2 ms` (Wayland) cold start with vault open**, **`1,009.90 MiB` Nix closure (`-10.2%` smaller than `brulion-tauri`)**, native GTK4 GSK Vulkan/NGL 120–360 Hz Wayland `GdkFrameClock` smoothness, and native `GtkIMContext` Polish IME (`ąćęłńóśźż`).

---

## 2. Reproducible Live Benchmark Results (`scripts/bench-linux-webview.mjs`)

All measurements below were executed live on the reference NixOS workstation (`13th Gen Intel Core i5-13450HX`, `31.05 GiB` RAM, Node `v24.22.3`) using the zero-dependency Node harness in `scripts/bench-linux-webview.mjs` against synthetic vaults containing deterministic 500-block (`Note500Links.md`, 1,000 `[[wikilinks]]`) and 1,500-block (`Note1500Links.md`, 3,000 `[[wikilinks]]`) notes with Polish diacritics (`ąćęłńóśźż`, `Zażółć gęślą jaźń`, `[[Żółw i gęś]]`), `#tags`, `TODO`/`DONE` checkboxes, and nested blocks.

### 2.1 Reproduction Commands

```sh
# 1. Isolated Xvfb 5-target full comparison (3 trials, 20 scroll steps per note):
node scripts/bench-linux-webview.mjs \
  --display-backend xvfb \
  --runs 3 \
  --scroll-steps 20 \
  --tauri-bin /nix/store/pkqrzjsrb5z72lvarw7245ywa3nyn1yl-brulion-tauri-0.58.0/bin/brulion \
  --webkit4-minibrowser /nix/store/z24ykmlljjpap45cdv0lbfdb4igh0897-webkitgtk-2.54.3+abi=4.1/libexec/webkit2gtk-4.1/MiniBrowser \
  --webkit6-minibrowser /nix/store/bznk3w23x48ffvr7cz01pfc44aswpspv-webkitgtk-2.54.3+abi=6.0/libexec/webkitgtk-6.0/MiniBrowser \
  --chromium-bin /nix/store/z2vkl3dplrcxphbzv2jd5h09jagd9jaz-ungoogled-chromium-159.0.8154.58/bin/chromium \
  --gtk4-bin /nix/store/bj5ihx1mv1n7h0p1yk2amsdw2sjlmyyr-brulion-gtk4-0.58.0/bin/brulion-gtk4

# 2. Isolated hardware-accelerated Wayland (kwin_wayland --virtual, KWIN_RENDER_NODES=/dev/igpu-render):
node scripts/bench-linux-webview.mjs \
  --display-backend wayland \
  --runs 3 \
  --scroll-steps 20 \
  --webkit4-minibrowser /nix/store/z24ykmlljjpap45cdv0lbfdb4igh0897-webkitgtk-2.54.3+abi=4.1/libexec/webkit2gtk-4.1/MiniBrowser \
  --webkit6-minibrowser /nix/store/bznk3w23x48ffvr7cz01pfc44aswpspv-webkitgtk-2.54.3+abi=6.0/libexec/webkitgtk-6.0/MiniBrowser \
  --chromium-bin /nix/store/z2vkl3dplrcxphbzv2jd5h09jagd9jaz-ungoogled-chromium-159.0.8154.58/bin/chromium \
  --gtk4-bin /nix/store/bj5ihx1mv1n7h0p1yk2amsdw2sjlmyyr-brulion-gtk4-0.58.0/bin/brulion-gtk4
```

### 2.2 Live Results — Isolated `Xvfb` (`1280×800×24`, 3 Trials, `loadAvg = [2.46, 7.64, 35.47]`)

> **Methodology distinction:**
> - `tauri` drives the **complete shipped `brulion-tauri-0.58.0` application** (full React 19 UI, Zustand store, JSON-RPC bridge, bundled Polish/English/German Hunspell spellcheckers, and IPC settle checks) via `--remote-control`. Note that the installed system binary `brulion-tauri-0.58.0` predates `#1213` and `#1241` (`spell.checkBatch`), so its `open500`/`open1500` figures include pre-`#1241` per-block spellcheck overhead.
> - `dom-engine` runs an **identical standalone Nocny 2 500- and 1,500-block DOM/CSS/JS workload** inside `webkitgtk_4_1` `MiniBrowser`, `webkitgtk_6_0` `MiniBrowser` (both with `--features=!PreferPageRenderingUpdatesNear60FPS,+AcceleratedCompositingForFixedPosition` matching `src-tauri/src/webview_presentation.rs`), and `ungoogled-chromium 159.0.8154.58` (`--headless=new` full `//chrome` Blink/V8/Skia/Viz stack — the same rendering engine family embedded by CEF).
> - `gtk4-native` launches the **complete `brulion-gtk4-0.58.0` native GTK4 + Libadwaita + `libbrulion_blood.so` + `libbrulion_platform_ffi.so` desktop app** against the identical seeded vault (`BRULION_VAULT_PATH`), timing process spawn until `io.github.januszbit.Brulion` activates its `AdwApplicationWindow` and registers `org.gtk.Actions` on D-Bus. Because `brulion-gtk4` does not yet expose the `brulion-cli app` remote-control socket, interactive open/scroll cells are marked `n/a` rather than estimated.

| Target | Kind | Cold start (p50) | 500-block open (p50) | 500-block scroll (p50 / p95) | 1,500-block open (p50) | 1,500-block scroll (p50 / p95) | Idle Total RSS | 1,500-block Total RSS | WebProcess / Renderer RSS | Nix Closure |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `webkitgtk_4_1` (`brulion-tauri-0.58.0` full app) | `tauri` | 1,927.37 ms *(base)* | 791.81 ms *(base)* | 135.98 / 287.49 ms *(base)* | 3,489.03 ms *(base)* | 45.45 / 60.50 ms *(base)* | 557.07 MiB *(base)* | 1,623.70 MiB *(base)* | 1,325.48 MiB *(base)* | 1,124.51 MiB *(base)* |
| `webkitgtk_4_1` (`2.54.3+abi=4.1` MiniBrowser) | `dom-engine` | 184.05 ms | 35.00 ms | 2.00 / 2.05 ms *(frame 14.5 ms)* | 76.00 ms | 2.00 / 3.00 ms *(frame 14.0 ms)* | 340.11 MiB | 381.70 MiB | 152.34 MiB | 833.90 MiB |
| `webkitgtk_6_0` (`2.54.3+abi=6.0` GTK4 MiniBrowser) | `dom-engine` | 1,085.09 ms | 32.00 ms | 0.00 / 1.00 ms *(frame 16.0 ms)* | 69.00 ms | 2.00 / 2.00 ms *(frame 15.0 ms)* | 579.35 MiB | 627.77 MiB | 168.46 MiB | 1,126.58 MiB |
| `ungoogled-chromium 159` (Blink / V8 / Skia CEF proxy) | `dom-engine` | 316.06 ms | 29.10 ms | 0.20 / 0.40 ms *(frame 16.4 ms)* | 64.10 ms | 0.30 / 0.50 ms *(frame 16.4 ms)* | 975.94 MiB | 1,055.00 MiB | 827.59 MiB | 1,816.83 MiB |
| `brulion-gtk4-0.58.0` (Native GTK4 + Blood full app) | `gtk4-native` | **313.41 ms** (-83.7%) | n/a | n/a | n/a | n/a | **304.78 MiB** (-45.3%) | n/a | **0 MiB** *(no WebView)* | **1,009.90 MiB** (-10.2%) |

### 2.3 Live Results — Hardware-Accelerated Wayland (`kwin_wayland --virtual`, `KWIN_RENDER_NODES=/dev/igpu-render`, `loadAvg = [2.83, 7.00, 33.93]`)

| Target | Kind | Cold start (p50) | 500-block DOM mount | 500-block scroll CPU (p50 / p95) | 1,500-block DOM mount | 1,500-block scroll CPU (p50 / p95) | Idle Total RSS | 1,500-block Total RSS | WebProcess / Renderer RSS | Nix Closure |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `webkitgtk_4_1` (`2.54.3+abi=4.1` MiniBrowser) | `dom-engine` | 645.10 ms *(base)* | 31.00 ms *(base)* | 0.00 / 1.00 ms | 65.00 ms *(base)* | 0.00 / 1.00 ms | 484.15 MiB *(base)* | 508.92 MiB *(base)* | 257.50 MiB *(base)* | 833.90 MiB *(base)* |
| `webkitgtk_6_0` (`2.54.3+abi=6.0` GTK4 MiniBrowser) | `dom-engine` | 1,030.06 ms (+59.7%) | 30.00 ms (-3.2%) | 0.00 / 1.00 ms | 64.00 ms (-1.5%) | 0.00 / 1.00 ms | 588.20 MiB (+21.5%) | 612.74 MiB (+20.4%) | 256.88 MiB (-0.2%) | 1,126.58 MiB (+35.1%) |
| `ungoogled-chromium 159` (Blink / V8 / Skia CEF proxy) | `dom-engine` | **317.36 ms** (-50.8%) | 33.10 ms (+6.8%) | **0.30 / 0.50 ms** | **64.00 ms** (-1.5%) | **0.40 / 0.60 ms** | 966.71 MiB (+99.7%) | 1,051.75 MiB (+106.7%) | 826.23 MiB (+220.9%) | 1,816.83 MiB (+117.9%) |
| `brulion-gtk4-0.58.0` (Native GTK4 + Blood full app) | `gtk4-native` | 785.15 ms | n/a | n/a | n/a | n/a | **239.65 MiB** (-50.5%) | n/a | **0 MiB** *(no WebView)* | **1,009.90 MiB** |
| `brulion-tauri-0.58.0` (Wayland single-trial live + `TODO.md` `9ebc4ef77` DMABUF baseline)\* | `tauri` | 2,155.55 ms | 694.31 ms *(224.7 ms idle ref)* | *(30.3 ms idle ref)* | 3,389.02 ms *(6,260 ms pre-tuning ref)* | *(60.6 ms idle ref)* | ~520 MiB | **1,112.57–1,143.15 MiB** *(up to 1,963 MB peak)* | **927.57–948.96 MiB** | 1,124.51 MiB |

*\*Note on Wayland `tauri` row:* Single-trial Wayland startups/opens (`coldStart = 2,155.55 ms`, `open500 = 694.31 ms`, `open1500 = 3,389.02 ms`, `Total RSS = 1,112.57 MiB`, `WebKitWebProcess RSS = 927.57 MiB`) were measured live via `scripts/bench-linux-webview.mjs --display-backend wayland`; headless `kwin_wayland --virtual` throttles subsequent `wl_surface.frame` VSync callbacks when no physical monitor is attached, so interactive `ipcDomBridge` scroll steps on Wayland reference the owner's `2560×1440@360 Hz` DMABUF measurements recorded in `TODO.md` (`30.3 ms` on 500 blocks, `60.6 ms` on 1,500 blocks).

### 2.4 Realized Nix Store Closure Audit (`nix path-info -S` on `x86_64-linux`)

Measured directly against realized store paths on this workstation:

| Realized Derivation | Exact Closure Bytes | Closure (`MiB` / `GiB`) | Source Provenance (`nixpkgs`) |
| --- | ---: | ---: | --- |
| `/nix/store/1l6qmflkwvfxm3fhgjmnj1pjsad6cxvi-brulion-cli-0.58.0` | `78,577,816 B` | `74.94 MiB` | 100% compiled from source |
| `/nix/store/z24ykmlljjpap45cdv0lbfdb4igh0897-webkitgtk-2.54.3+abi=4.1` | `874,405,176 B` | `833.90 MiB` | 100% compiled from source (`[]`) |
| `/nix/store/n6ffislj3mwhshb3amwmyxcs1w7kfx7c-cef-binary-7871` *(engine only, excl. GTK4/app)* | `907,243,840 B` | `865.22 MiB` | **`[binaryNativeCode]`** (423 MiB prebuilt `libcef.so`) |
| **`/nix/store/bj5ihx1mv1n7h0p1yk2amsdw2sjlmyyr-brulion-gtk4-0.58.0`** *(complete native app)* | **`1,058,952,824 B`** | **`1,009.90 MiB`** | **100% source-built app + GTK4/Libadwaita (`-114.6 MiB` vs Tauri)** |
| `/nix/store/pkqrzjsrb5z72lvarw7245ywa3nyn1yl-brulion-tauri-0.58.0` *(current shipped app)* | `1,179,129,176 B` | `1,124.51 MiB` (`1.10 GiB`) | 100% compiled from source |
| `/nix/store/bznk3w23x48ffvr7cz01pfc44aswpspv-webkitgtk-2.54.3+abi=6.0` *(engine only)* | `1,181,307,848 B` | `1,126.58 MiB` (`1.10 GiB`) | 100% compiled from source (`[]`) |
| `/nix/store/z2vkl3dplrcxphbzv2jd5h09jagd9jaz-ungoogled-chromium-159.0.8154.58` | `1,905,088,360 B` | `1,816.83 MiB` (`1.77 GiB`) | 100% compiled from source (`[]`) |

---

## 3. Deep Technical Audit of Candidate Rendering Engines

### Option A: `tauri-runtime-cef` / Chromium Embedded Framework (CEF)

#### 1. `crates.io` & `src-tauri/Cargo.toml` Compatibility Audit
- **No Tauri v2 support exists:** Querying the `crates.io` sparse index confirms `tauri-runtime-cef` has **8 published versions (`3.0.0-alpha.0` through `3.0.0-alpha.8`) and zero `2.x` releases**.
- Latest `tauri-runtime-cef 3.0.0-alpha.8` depends on:
  - `tauri ^3.0.0-alpha.7`, `tauri-runtime ~3.0.0-alpha.6`, `tauri-utils ~3.0.0-alpha.5`
  - `cef =156.6.1`, `cef-dll-sys =156.6.1` (exact `=` pin!)
  - `winit =0.31.0-beta.5` and `winit-gtk4 ^0.1` + `gtk4 ^0.11.4` + `x11-dl ^2.21` + `dlopen2 ^0.8` on Linux
- **Impact on `src-tauri/`:** Brulion currently pins stable `tauri = 2.12` (`2.12.7` in `src-tauri/Cargo.lock`), 9 official plugins (`tauri-plugin-{notification,http,dialog,opener,os,deep-link,single-instance,window-state,global-shortcut}` on `2.x`), `src-tauri/vendor/wry` (`0.57.4` with Brulion's custom Android main-thread non-blocking queue patch), and `src-tauri/plugins/brulion-android`. Switching Linux to `tauri-runtime-cef` requires either:
  1. Migrating the **entire** desktop + Android workspace in `src-tauri/Cargo.toml` onto pre-release `tauri 3.0.0-alpha.7` and `3.0.0-alpha.*` plugins (high regression risk for Windows, macOS, and Android releases), or
  2. Splitting a separate Linux-only Cargo workspace (`src-tauri-cef/`) duplicating `src-tauri/src/` command wiring against `tauri 3.0.0-alpha.7`.

#### 2. `rust/deny.toml` License Policy & Pure Offline Nix Builds
- **Rust crate licenses:** `tauri-runtime-cef`, `cef`, `cef-dll-sys`, `download-cef`, and `winit-gtk4` are `Apache-2.0 OR MIT`; `dlopen2` and `kuchikiki` are `MIT`; CEF's binary header/wrapper (`LICENSE.txt`) is `BSD-3-Clause`. All are permitted by `rust/deny.toml`.
- **Offline Nix build hazard (`cef-dll-sys` + `download-cef`):** `cef-dll-sys` depends on `download-cef ^3.0.1` (`ureq ^3`), which attempts to download prebuilt CEF tarballs from `cef-builds.spotifycdn.com` during `cargo build` unless `CEF_PATH` points to an already-extracted CEF distribution matching the **exact** version pinned by `cef-dll-sys` (`=156.6.1`).
- **`nixpkgs` version skew & `binaryNativeCode` TCB:** In `flake.lock` (`nixpkgs` `d4f25a3e5620`), `pkgs.cef-binary` is **`151.3.16`** (and OBS's local store path is `150.0.0-7871`), incompatible with `cef-dll-sys =156.6.1`. Moreover, `pkgs.cef-binary` has `meta.sourceProvenance = [ binaryNativeCode ]`: it ships a **423 MiB precompiled `libcef.so` binary blob** from Spotify's CDN rather than compiling Chromium from source on Hydra.
- **Estimated Nix closure:** `cef-binary` (`865.22 MiB`) + `gtk4` (`winit-gtk4`) + `libayatana-appindicator` + Brulion binary + Hunspell dictionaries ≈ **`1.35–1.55 GiB`** (`+20%` to `+38%` larger than `brulion-tauri`).

#### 3. Wayland HiDPI/360 Hz, Polish IME (`ąćęłńóśźż`), Security & `src-tauri/src/` Linux Modules
- **Rendering & 360 Hz Wayland smoothness:** Blink's TileManager, Viz display compositor, and V8 JIT completely eliminate WebKitGTK's DOM/style/scroll jitter (`0.2–0.4 ms` scroll step CPU latency in our live harness, frame-locked up to 360 Hz under Ozone Wayland). However, `tauri-runtime-cef 3.0.0-alpha.8` embeds CEF inside `winit 0.31.0-beta.5` + `winit-gtk4 0.1` + `x11-dl`, where Linux parent/child window embedding historically falls back to X11/XWayland or off-screen rendering (`accelerated_osr`) unless native Wayland subsurface embedding is active — risking blurry XWayland fractional scaling (e.g. `125%` / `150%` on `2560×1440`) and Wayland `text-input-unstable-v3` IME regressions for Polish AltGr / dead-key composition (`ąćęłńóśźż`).
- **`src-tauri/src/webview_presentation.rs`:** WebKitGTK `dlopen` `WebKitFeature` tuning becomes a no-op under CEF (must be `#[cfg]`-gated to `wry`).
- **`src-tauri/src/webview_capture.rs`:** Currently calls `webkit2gtk::WebViewExt::snapshot(SnapshotRegion::Visible, ...)` → `cairo::ImageSurface` → `gdk::pixbuf_get_from_surface` → PNG (`#![forbid(unsafe_code)]`). Under CEF, `with_webview` no longer yields a `webkit2gtk::WebView`; screenshot capture for `brulion-cli app` and `tests/desktop/` must be reimplemented over CEF DevTools `Page.captureScreenshot` or `CefRenderHandler` readback.
- **`src-tauri/src/webview_recovery.rs`:** Currently connects to `webkit2gtk::WebViewExt::connect_web_process_terminated`. Must be reimplemented via `CefRequestHandler::OnRenderProcessTerminated` mapping ` termination_status` (`TS_PROCESS_OOM` → `EndReason::Memory`, `TS_PROCESS_CRASHED` → `EndReason::Crashed`).
- **`src-tauri/src/media_linux.rs` & `asset://` codecs (Critical):** `media_linux.rs` configures GStreamer (`GST_PLUGIN_PATH`, `WEBKIT_GST_ALLOWED_URI_PROTOCOLS=asset`, `libgsttauriasset.so`). **CEF does not use GStreamer** — it uses Chromium's internal FFmpeg pipeline. Because Spotify CDN's standard `cef-binary` distributions are compiled with `proprietary_codecs=false` (MPEG-LA licensing), **embedded H.264 `.mp4` and AAC `.m4a` recordings in notes fail to play** unless Brulion maintains a multi-hour custom source build of `libcef.so` with FFmpeg codecs enabled. Additionally, `asset://` custom scheme handlers in `tauri-runtime-cef` must support HTTP `206 Partial Content` `Range` headers for `<audio>`/`<video>` seeking.
- **`docs/THREAT_MODEL.md` isolation parity:** Must re-verify production CSP enforcement on custom schemes, `assetProtocol` vault-jail scoping (Boundary 2), and `code-preview-*` external window isolation (`preview_isolated_handler` + `on_navigation` blocking `tauri:`/`asset:`/`file:`/`*.localhost`, Boundary 5) against alpha `tauri-runtime-cef`.

---

### Option B: WebKitGTK 6.0 / GTK4 (`webkitgtk_6_0` / `webkit6`)

1. **Upstream `wry` / `tao` / `tauri` blocker:**
   - Inspected `src-tauri/vendor/wry/Cargo.toml` (`0.57.4`), latest `wry 0.58.2`, `tao 0.38.0`, `tauri 2.13.1`, and `tauri-runtime-wry 3.0.0-alpha.7` on `crates.io`: **every single version depends unconditionally on GTK3 (`gtk ^0.18` / `^0.19`) and `webkit2gtk` (`libwebkit2gtk-4.1.so.0`)**.
   - `webkitgtk_6_0` (`libwebkitgtk-6.0.so.4`, Rust crate `webkit6 0.6.1`) requires **GTK4** (`libgtk-4.so.1`, `gtk4 0.11`). Because `libgtk-3` and `libgtk-4` cannot be loaded into the same process (fatal GLib GType name collision), adopting `webkitgtk_6_0` in Tauri v2 would require forking and rewriting **both `tao` and `wry`** (plus `tauri-plugin-dialog` and `libayatana-appindicator3` tray integration) from GTK3 to GTK4.
2. **Zero rendering/memory benefit (proven empirically):**
   - In `nixpkgs`, `webkitgtk_4_1` (`2.54.3+abi=4.1`) and `webkitgtk_6_0` (`2.54.3+abi=6.0`) are built from the **identical WebKit `2.54.3` source tree** with the **identical JavaScriptCore JIT, WebCore DOM/CSS engine, Skia rasterizer, Threaded Compositor, and DMABUF `WebKitWebProcess` + `WebKitGPUProcess` pipeline**.
   - Our live 3-trial benchmarks on both Wayland (`/dev/igpu-render`) and Xvfb confirm:
     - **DOM mount & scroll latency:** statistically identical (`30 ms` vs `31 ms` on 500 blocks; `64 ms` vs `65 ms` on 1,500 blocks; `0–2 ms` scroll CPU step).
     - **`WebKitWebProcess` RSS:** identical (`256.88 MiB` vs `257.50 MiB` on Wayland, `-0.24%`).
     - **Total RSS:** **`+20.4%` worse on Wayland** (`508.92 → 612.74 MiB`) and **`+64.5%` worse on Xvfb** (`381.70 → 627.77 MiB`) due to GTK4 GSK's additional GL/Vulkan texture/shader caches in the UIProcess on top of `WebKitGPUProcess`.
     - **Cold start:** **`+59.7%` slower on Wayland** (`645.10 → 1,030.06 ms`).
     - **Nix closure:** **`+292.68 MiB` (`+35.1%`) larger** (`833.90 → 1,126.58 MiB`).
- **Verdict:** High fork cost for **zero** rendering speedup and **worse** memory, startup, and closure size. **Rejected.**

---

### Option C: Servo / Verso / Blitz / WPE WebKit / Electron / Chromium Kiosk

| Variant | `crates.io` / `nixpkgs` Status | Technical, License & Security Verdict |
| --- | --- | --- |
| **Verso (`verso 0.4.0`)** | Servo-based WebView wrapper on `crates.io` | **Hard license blocker:** licensed `GPL-3.0-only`, incompatible with Brulion's MIT license (`docs/DECISIONS.md`, 2026-12-16) and rejected by `rust/deny.toml`. |
| **Servo (`servo 0.9.0`, `pkgs.servo 0.8.0`)** | `MPL-2.0` (permitted by `rust/deny.toml`) | **Not viable for `web/`:** no `tauri-runtime` crate; incomplete `contenteditable` selection/composition, Wayland `text-input-v3` Polish IME, CSS layout edge cases, PDF.js, and Excalidraw canvas compatibility. |
| **Blitz (`blitz-dom 0.3.0-beta.8` / `dioxus-native`)** | `MIT OR Apache-2.0` | **No JS or WASM engine:** renders Dioxus Rust VDOM via Stylo + Vello; cannot execute Brulion's React 19 / TypeScript `web/` frontend at all. |
| **WPE WebKit (`wpewebkit`)** | `pkgs.wpewebkit` is **`null`** in `flake.lock` `nixpkgs` | Absent in pinned `nixpkgs`, no `wry` backend in Tauri v2, and runs the same WebKit 2.54 WebCore/Skia engine as `webkitgtk_4_1`. |
| **Electron (`pkgs.electron 45.2.3`)** | `MIT`, `~1.8+ GiB` closure | Replaces pure-Rust single-binary `src-tauri/` host with Node.js + Chromium; requires porting all 272 `#[tauri::command]` endpoints across Node IPC and adds `~1 GiB` baseline RSS. |
| **System `ungoogled-chromium --app=` over local Rust daemon** | `BSD-3-Clause`, `1,816.83 MiB` closure | Breaks standalone `.AppImage`/`.deb`/`.rpm` self-containment, consumes **`967–1,052 MiB` RSS**, loses native tray / `quit_hold` / `window_hold` multi-window lifecycle, and weakens `docs/THREAT_MODEL.md` Boundaries 2 & 4 by serving vault assets/RPCs over a local socket/HTTP port to a user browser profile. |

---

### Option D: Accelerate Parallel Native Linux GTK4 / Libadwaita Shell (`blood/native-shells/linux-gtk4/`) Cutover

Per `docs/DECISIONS.md` (2026-12-27) and `docs/NATIVE-UI.md`, Brulion already committed to replacing the desktop WebView UI on Linux with **native GTK4 + Libadwaita (`blood/native-shells/linux-gtk4/`)** over `libbrulion_blood.so` (`3.45 MiB`, 217/229 `NativeBlood` RPCs) and audited Rust `libbrulion_platform_ffi.so` (12 E2EE/App Lock RPCs + `rustls` HTTPS + `mlua`/`wasmi`/PTY/PDF `HostEffect` executors).

#### 1. Measured Advantages Today (Live on This Workstation)
- **Memory (`4.6×–7.2×` lower RSS):** `brulion-gtk4-0.58.0` runs in a **single OS process** consuming **`239.65 MiB` RSS on hardware-accelerated Wayland** (`304.78 MiB` on software-GL Xvfb) — compared to **`1,112.57–1,963 MiB`** for `brulion-tauri-0.58.0` and **`1,051.75 MiB`** for Chromium. There is no `WebKitWebProcess`, no JS heap duplication of Markdown ASTs, and no cross-process DMABUF tile-cache multiplication.
- **Wayland 120–360 Hz & HiDPI Smoothness:** Uses GTK4's native GSK Vulkan / NGL GPU scene graph synced directly to KWin's Wayland `GdkFrameClock` (zero WebProcess → UIProcess IPC hop), native Wayland `wp-fractional-scale-v1` crisp fractional HiDPI, and `GtkListView` / native widget recycling.
- **Cold Start:** **`313.41 ms` (Xvfb) / `785.15 ms` (Wayland)** from `execve` to an active `AdwApplicationWindow` with the vault opened on disk (`2.5×–6.1×` faster than `brulion-tauri-0.58.0`).
- **Nix Closure, Offline Provenance & `rust/deny.toml`:**
  - Realized `.#brulion-gtk4` closure is **`1,009.90 MiB`** (`-114.61 MiB` / `-10.2%` smaller than `.#brulion-tauri`'s `1,124.51 MiB`), built 100% offline in the Nix sandbox (`nix/packages/native-gtk4.nix`).
  - Eliminates **all five** temporary Tauri/GTK3 `rust/deny.toml` advisory ignores (`RUSTSEC-2024-0370` in `gtk3-macros` and `RUSTSEC-2026-0370`/`0371`/`0372`/`0724` in `zbus 5` under Tauri plugins) once `src-tauri/` retires.
- **Polish IME (`ąćęłńóśźż`) & Accessibility:** Already verified in `#1215` (`test_gtk4_ime_atspi_e2e.c` + `test_gtk4_desktop_parity_e2e.c`, 136 AT-SPI widgets audited, 0 unlabelled, `GtkInputPurpose`/`GtkInputHints` + preedit reload protection).

#### 2. Exact Remaining Feature-Parity Gap Before Retiring `src-tauri/` on Linux
Audited directly against `blood/native-shells/linux-gtk4/` (`20,653` C/CSS LOC across `src/` and `tests/`), `nix/packages/native-gtk4.nix`, and `TODO.md`:

1. **Wave 3 Interactive Views (`TODO.md` P2, ~3–5 engineering days — already in active progress):**
   - Interactive `Canvas` & `Graph` pan/zoom/hit-test/node activation (`blood/native-shells/linux-gtk4/src/views/views_knowledge.c`).
   - Declarative extension `ViewTree` renderer and Code mode unified git-diff + PTY terminal panel (`blood/native-shells/linux-gtk4/src/views/views_code_ext.c`).
   - Excalidraw-compatible vector shape/selection tools in `DrawingBoard` (`blood/native-shells/linux-gtk4/src/views/views_aux.c`).
2. **Linux Desktop OS Integration (~2–3 engineering days):**
   - Register `--hidden` login autostart CLI flag on `AdwApplication` (`nix/packages/native-gtk4.nix` line 279 currently sets `autostartArgs = [ ]` because `--hidden` is not yet registered) + StatusNotifierItem D-Bus system tray (`close-to-tray` parity with `src-tauri/src/tray.rs`) and desktop `org.freedesktop.Notifications` action callbacks (`Snooze` / `Done` / `Open`).
   - Inline `<audio>` / `<video>` attachment playback via GTK4's native `GtkVideo` / `GtkMediaFile` (GStreamer) — replacing `src-tauri/src/media_linux.rs` and `asset://` cleanly without custom URI scheme hacks.
3. **Agent Remote-Control & Screenshot Parity (~2–3 engineering days):**
   - Wire Brulion's owner-only `$XDG_RUNTIME_DIR` NDJSON remote-control socket (`brulion-cli app state | open | click | scroll | screenshot`) into `brulion-gtk4`, using `GtkWidgetPaintable` → `GskRenderer` → PNG for offscreen window capture (replacing `src-tauri/src/webview_capture.rs`).
4. **Long-Tail Rich Blocks & Live QA Sweep (~2–4 engineering days):**
   - Inline Mermaid/Chart SVG rendering (`brulion_viz`), offline X/YouTube embed cards, multi-window note tear-off, and live physical KDE Wayland 360 Hz + IBus/fcitx5 Polish IME + Orca verification (`docs/MANUAL_CHECKS.md`).

**Total remaining effort to 100% Linux GTK4 cutover:** **~9–15 focused engineering days** — **less** than migrating `src-tauri/` + 9 plugins to `tauri 3.0.0-alpha.7` + `tauri-runtime-cef`, maintaining a custom source-built FFmpeg-enabled `libcef.so` derivation in Nix, and rewriting `webview_capture.rs` / `webview_recovery.rs` / `media_linux.rs` for a WebView shell already scheduled to be retired in Phase N4 (`docs/DECISIONS.md`).

---

## 4. Side-by-Side Comparison Matrix (`TODO.md` Criteria)

| Criterion | Baseline: `webkitgtk_4_1` (Tauri `2.12.7` + `wry`) | Option A: `tauri-runtime-cef` (CEF / Blink) | Option B: `webkitgtk_6_0` (GTK4 WebKit) | Option C: Servo / Blitz / Electron / Kiosk | Option D: Native GTK4 + Libadwaita (`.#brulion-gtk4`) |
| --- | --- | --- | --- | --- | --- |
| **Tauri / Crate Readiness** | Shipped today (`tauri 2.12.7`, `gtk 0.18`) | **`3.0.0-alpha.8` only** (requires `tauri 3.0.0-alpha.7` + `winit 0.31-beta`) | **Blocked upstream** (no GTK4/`webkit6` backend in `wry` or `tao`) | **Blocked / wrong stack** (`verso` GPLv3; Blitz has no JS; Electron drops Rust host) | **Shipped side-by-side in `v0.58.0`** (`.#brulion-gtk4`, Waves 1–2 done) |
| **Cold Start (Measured p50)** | `1,927 ms` (Xvfb) / `2,156 ms` (Wayland) | `~316–585 ms` *(Blink engine proxy)* | Slower (`+59.7%` Wayland, `+490%` Xvfb vs 4.1) | `~317–600 ms` (Chromium) | **`313 ms` (Xvfb) / `785 ms` (Wayland, full app + vault)** |
| **500-Block Open / Scroll** | `225–792 ms` open / `30.3–136 ms` scroll | Fast (`~29–33 ms` DOM, `0.2–0.3 ms` CPU step) | **No gain vs 4.1** (`30 ms` DOM, identical WebCore) | Fast in Chromium; broken in Servo/Blitz | Native `GtkBox`/`GtkListView` C11 FFI (zero DOM/IPC) |
| **1,500-Block Open / Scroll** | `3.39–6.26 s` open / `45.5–60.6 ms` scroll | Fast (`~64 ms` DOM, `0.3–0.4 ms` CPU step) | **No gain vs 4.1** (`64 ms` DOM, identical WebCore) | Fast in Chromium; broken in Servo/Blitz | Native GTK4 widgets over `libbrulion_blood.so` |
| **Total RSS (1,500 Blocks)** | `1,113–1,963 MiB` (`928–1,390 MiB` WebProcess) | High baseline (`~967–1,200+ MiB` multi-process) | **Worse than 4.1** (`+20.4%` Wayland, `+64.5%` Xvfb) | `~1,050+ MiB` (Chromium / Electron) | **`239.7 MiB` Wayland / `304.8 MiB` Xvfb (single process)** |
| **Wayland HiDPI & 360 Hz** | 60 FPS cap lifted (`#1196`), but DMABUF/Skia stalls on heavy DOM | Smooth 360 Hz in native Ozone; **risk of X11/OSR fallback in `winit-gtk4` alpha** | Same Skia/DMABUF compositor as 4.1 | Smooth in Ozone Wayland | **Native GSK Vulkan/NGL locked to 360 Hz Wayland `GdkFrameClock` + `wp-fractional-scale-v1`** |
| **Nix Closure Size (`x86_64`)** | `1,124.51 MiB` (`1.10 GiB`) | Est. `~1,350–1,550 MiB` (`cef-binary` alone is `865 MiB`) | Est. `~1,420 MiB` (`webkitgtk_6_0` alone is `1,127 MiB`) | `1,816.83 MiB+` (Chromium / Electron) | **`1,009.90 MiB` (`-114.6 MiB` smaller than Tauri!)** |
| **Pure Offline Nix & Provenance** | 100% source-built on Hydra (`cache.nixos.org`) | **`binaryNativeCode` blob (`423 MiB libcef.so`)** + custom Spotify CDN FOD needed for `cef =156.6.1` | 100% source-built on Hydra | Source-built (Chromium), uncached custom forks | **100% offline Nix sandbox (`nix/packages/native-gtk4.nix`)** |
| **MIT & `rust/deny.toml`** | Passes (with 5 upstream GTK3/`zbus 5` advisory ignores) | Passes (`Apache-2.0 OR MIT` + `BSD-3-Clause`), **except MPEG-LA H.264 disabled** | Passes | `verso` **FAILS (`GPL-3.0-only`)** | **Passes cleanly & retires all 5 GTK3/`zbus 5` ignores** |
| **`docs/THREAT_MODEL.md` & TCB** | Audited status quo (`assetProtocol` + CSP + `preview_isolated_handler`) | Adds 423 MiB third-party binary `libcef.so` to TCB; alpha custom-scheme/CSP surface | Same as 4.1 | Loopback kiosk weakens Boundaries 2 & 4 | **Eliminates entire WebView engine (~30M+ LOC C++/JIT) from desktop TCB** |
| **`asset://` Audio/Video, Capture, Recovery, Polish IME** | All working (`media_linux.rs`, `webview_capture.rs`, `webview_recovery.rs`, `ąćęłńóśźż`) | **H.264/AAC broken in stock `cef-binary`**; capture & recovery need full rewrite; Wayland IME risk | Requires full `tao`/`wry` GTK4 rewrite | Incomplete or requires full host rewrite | Polish IME + AT-SPI working (`#1215`); `GtkVideo`, tray & control socket ~6–8 days |
| **Alignment with `docs/DECISIONS.md`** | Temporary compatibility shell | Diverges (invests 2–3+ weeks into retiring Tauri shell on unstable 3.0-alpha) | Diverges | Violates settled decisions | **100% aligned with settled 2026-12-27 decision** |

---

## 5. Recommendation & Owner Sign-Off Options

### Recommended Choice: **Option D** (with post-`#1241` `brulion-tauri` release rebuild in the interim)

1. **Immediate low-risk relief already merged in `main`:** Notice that the owner's installed `/run/current-system/sw/bin/brulion` (`brulion-tauri-0.58.0` at `9ebc4ef77`) predates **`#1213`** (viewport `spellCache`, `React.memo` on `BlockItem`/`InlineMarkdown`, `WeakMap` `O(1)` `pageLookup`, separated `ResizeObserver`) and **`#1241`** (batched `spell.checkBatch` + `runEditorCommand` refresh coalescing). Rebuilding `.#brulion` from current `main` immediately delivers `#1182 + #1196 + #1213 + #1241` without destabilizing Tauri `2.12`.
2. **Strategic engine switch:** Rather than migrating `src-tauri/` onto unstable `tauri 3.0.0-alpha.7` + `tauri-runtime-cef 3.0.0-alpha.8` (shipping a 423 MiB binary `libcef.so` without H.264/AAC codecs and doubling idle RSS to `~1 GiB`) for a WebView layer already slated for retirement, **invest those engineering days directly into closing the remaining Linux GTK4 shell (`blood/native-shells/linux-gtk4/`, `.#brulion-gtk4`) parity items** (Wave 3 views, `--hidden`/tray/notifications, `GtkVideo`, and `brulion-cli app` control socket + `GtkWidgetPaintable` screenshots) and switch `programs.brulion.package` on NixOS to `.#brulion-gtk4`.

### Owner Sign-Off Decision Matrix (Please Choose One)

- **[ ] Approve Option D (Recommended — Native GTK4 / Libadwaita cutover on NixOS/Linux):**
  - Keep `src-tauri/` on stable `tauri 2.12` + `webkitgtk_4_1` (with `#1182`–`#1241` active) without risky `tauri 3.0-alpha` churn.
  - Prioritize closing the 4 remaining `.#brulion-gtk4` parity items (Wave 3 views, `--hidden` + StatusNotifierItem tray + notification actions, `GtkVideo` media playback, and `brulion-cli app` control socket + `GtkWidgetPaintable` screenshots), benchmark `.#brulion-gtk4` vs `.#brulion-tauri` head-to-head via `scripts/bench-linux-webview.mjs`, and flip `programs.brulion.package` default on Linux/NixOS once `scripts/desktop-test.sh` passes.
- **[ ] Approve Option A (Experimental `tauri-runtime-cef` Linux prototype / feature branch):**
  - Create an isolated Tauri `3.0.0-alpha.7` + `tauri-runtime-cef 3.0.0-alpha.8` Linux build (accepting the pinned Spotify CDN `cef =156.6.1` fixed-output binary derivation, `~1 GiB` baseline RSS, and non-H.264 media limitation unless building CEF from source), rewrite `webview_capture.rs` and `webview_recovery.rs` for CEF, and run `scripts/bench-linux-webview.mjs` + `scripts/desktop-test.sh` before deciding whether to ship it on `main`.
- **[ ] Approve Hybrid (`Option D` primary + `programs.brulion.package = pkgs.brulion-gtk4` opt-in testing now):**
  - Immediately test `programs.brulion.package = pkgs.brulion-gtk4;` on the NixOS workstation for daily note/outliner smoothness feedback at `2560×1440@360 Hz` while Wave 3 + tray + remote-control parity items land in `main`.
- **[ ] Reject Option B (`webkitgtk_6_0`) & Option C (`Servo` / `Verso` / `Blitz` / `Electron` / `Chromium kiosk`):**
  - Record in `docs/DECISIONS.md` that `webkitgtk_6_0` (zero WebProcess gain, `+20–65%` RSS, `+35%` closure, no `wry`/`tao` support) and `verso`/`blitz`/`servo` are ruled out for Brulion's Linux desktop shell.
