# Brulion — Blood Migration & Verification Report (Waves 1–8 Baseline & Post-Wave 8 `v0.0.30` Status)

**Current Status (post-`v0.60.0` & PR #1367):** Toolchain pinned to **Blood `v0.0.30`**, **38 workspace packages** (`34/38` with `caps: []`), **`253` `.blood` files**, **`180,679` `.blood` LOC**, **`352/352` workspace tests**, **`0` `std.crypto` imports**, **`243` canonical JSON-RPC methods** (**`231 NativeBlood` + `12 RustCryptoFfi` + `0 deferred`**), **`285` non-`rpc` host commands** (`brulion_host`, 1:1 with `src-tauri/src/lib.rs`), **ABI v2 `brulion_plugin_sdk` + 5-cardinality `slot_resolver.blood`**, PR #1367 domain parsers (`embeds.blood`, `link_preview.blood`, `archive.blood`), **12 contract-exact live RPCs** inside `src-tauri/src/blood_engine.rs` (`+editor.headings`), and **`531` C11 host assertions** (`cdylib` & `staticlib`). **Blood-first rule (`2027-01-02`):** `.claude/rules/blood.md`. **Shipping shell (`2026-12-31`):** stay on Tauri v2 + `web/` while all 4 native shells remain CI-verified (`docs/DECISIONS.md`).  
**Historical Waves 1–8 Baseline (`main`, PR #1095):** Merged Waves 1–8 (`v0.0.24`), followed by Phases N1–N4 four-platform native UI shells (`#1102`–`#1120`, shipped side-by-side in `v0.58.0`; see `docs/NATIVE-UI.md`).  
**Historical Baseline Toolchains:** Blood `v0.0.24` (`store vintage #e480e909`), Rust `1.100.0` (Brulion `0.55.0`), Clang 18, GCC 13, OpenJDK 21 (`javac`/`java`), .NET 10 (`10.0.115`), Node.js `v22.23.5`  
**Benchmark Host (`v0.0.24` baseline):** Linux `6.18.65` `x86_64` (`x86-64-v3`: AVX2/BMI1/BMI2/FMA/MOVBE), 4 × Intel Xeon @ 2.00 GHz  
**Repository Baseline at PR #1095:** 93 active Rust crates (`1,100,741` LOC), Tauri shell (`138,081` LOC), React/TS web (`486,116` LOC) ≈ **1.72M LOC**  
**Waves 1–8 Baseline Scope (`v0.0.24`):** **36 pure-Blood workspace packages** (`33/36` with `caps: []`) + isolated C11 FFI bridge (`blood/ffi-bridge/`) + 6 isolated WASM32 plugin cdylib/relink packages (`blood/wasm-plugins/`) = **`155,989` `.blood` LOC** + **`10,208+` LOC** native bindings/harnesses, **`0` `blood lint` findings**, **`307/307`** workspace tests + **`4/4`** live audited-E2EE FFI tests + **`1/1`** `brulion_wasm_relink` = **`312/312` Blood tests**, **37 formal mathematical theorems**, **178 fail-first mutation gates**, **`50` CLI commands**, **`32` `blood bench` kernels**, **4 built-in WASM plugins compiled from Blood (`1,707,816 B`, `-1.0%` vs Rust) executed live inside unmodified Rust `wasmi 2.0.5`**, and **11 contract-exact live RPCs inside the real Linux Tauri v2 desktop app (`34/34` desktop E2E tests PASS under `Xvfb`)**

---

## 1. Executive Summary

> **Note on baseline numbers:** Sections 2–5 preserve the reproducible **Blood `v0.0.24` Waves 1–8 benchmark, binary-size, and 37-theorem proof baseline** (PR #1095, `229` RPCs, `36` packages, `155,989` `.blood` LOC, `312/312` tests, `11` live Tauri RPCs). See **Section 6 ("Post-Wave 8 Updates (`v0.0.30`, PRs #1343, #1366, #1367)")** for current `main` counts (`38` packages, `253` files, `180,679` `.blood` LOC, `352/352` tests, `243` RPCs, `285` host commands, `12` live Tauri RPCs, `531` C11 assertions, Luau retired).

Waves 1 through 8 delivered the pure-[Blood](https://github.com/anomalyco/blood) (`v0.0.24` baseline) port of Brulion while honoring the settled decision to keep Tauri v2 + React 19 (`web/`) and audited Rust cryptography/TLS (`docs/DECISIONS.md`): **all 229 baseline canonical RPCs** (since expanded to **243**), **all remaining pure auxiliary domain crates** (charts, diagrams, web pictures, PDF outlines, document scanning, UTF-8/UTF-16 offsets, BM25/TF-IDF, stats, periodic notes, scheduling, AI usage/limits/reports, VT100 terminal, git CLI parser, codefiles/codethreads, static publishing, Web Clipper, automation, webhooks, cloud/MS-ToDo/SecretDrop/SemVer, and byte-identical `protocol.generated.ts` codegen), **all 4 built-in WASM plugins compiled from pure Blood and executing live inside unmodified Rust `wasmi 2.0.5`**, and **11 contract-exact live RPCs** wired inside the real Linux Tauri v2 desktop app (`34/34` desktop E2E tests PASS under `Xvfb`; since expanded to **12** with `editor.headings`):

- **Current (`v0.0.30`, post-PR #1367):** **`231 / 243` (`95.1%`)** canonical RPCs execute genuinely as **`NativeBlood`** inside `brulion_shell.AppShell`, **`12 / 243` (`4.9%`)** (`encryption.*` + `lock.*`) remain strictly **`RustCryptoFfi`**, and **`0 / 243`** remain deferred. *(Waves 1–8 `v0.0.24` baseline: `217 / 229` `NativeBlood`, `12 / 229` `RustCryptoFfi`, `0 / 229` deferred.)*
- **Byte-for-byte TypeScript RPC codegen parity (`brulion_tsgen`, Wave 6 baseline):** Pure Blood regenerated `web/src/rpc/protocol.generated.ts` (`151,439` bytes at PR #1095, 229 RPCs, 585 types, 8 Input splits) **100% byte-for-byte identical** to Rust `brulion-rpc-tsgen` in `3.89 ms`.
- **All 4 built-in WASM plugins compiled from pure Blood (Wave 7 baseline):** `nawyki.wasm`, `silownia.wasm`, `fiszki.wasm`, and `asystent.wasm` total **`1,707,816 B`** raw (**`-1.0%` smaller than Rust's `1,725,596 B`**), import only `brulion.{host_call,host_read_result}` (0 WASI, 0 SIMD128), and run **live inside unmodified Rust `wasmi 2.0.5`** (`brulion-wasm-plugins`) with EN/PL/DE manifests, live views/commands, and path-traversal blocking.
- **Zero green stubs & honest host boundaries:** Sub-operations requiring audited HTTPS/TLS (`sync.trigger` remote WebDAV/GitHub/CalDAV, `media.modelAction` download, `publish` password encryption, offline archive fetches in `archive.blood`), external LLM providers, or the `wasmi` WASM guest VM fail closed with typed errors (`host_tls_required` / `HostCryptoRequired` / `host_llm_provider_required` / `host_sandbox_vm_required`). *(Historical note: Luau was completely retired in Plugin Kernel Stage 2, PR #1357.)*

| Dimension (`v0.0.24` Waves 1–8 Baseline) | Rust Baseline (`0.55.0`) | Blood Wave 5 (`v0.0.24`, 28 pkgs) | Blood Waves 6–8 (`v0.0.24`, 36 pkgs + 4 WASM plugins) | Measured Delta vs Rust |
| --- | ---: | ---: | ---: | --- |
| **1,000-note diacritic FTS5 search (`"zolw"`)** | 166.742 ms (`24,924 KiB`) | **11.525 ms** (`11,044 KiB` RSS) | **11.525 ms** (`11,044 KiB` RSS) | **14.47× faster**, **2.26× lower RSS** |
| **C11 Shared Library (`cdylib`) size** | `25.80 MiB` (`libbrulion_platform_ffi.so`, 4 libs) | `3.27 MiB` (`28` pkgs) | **`3.45 MiB`** (`3,619,000 B`, `-Oz --lto=thin`, **`libc.so.6` ONLY!**) | **7.48× smaller**, zero `libstdc++`/`libm` |
| **Native CLI ELF (`-Oz --lto=thin`)** | `25.05 MiB` (`brulion-cli-rs`, 4 libs) | `6.84 MiB` (`28` pkgs, `39` cmds) | **`7.69 MiB`** (`8,063,392 B`, `36` pkgs, `156k` LOC, `50` cmds, `32` benches) | **3.26× smaller** across all 36 packages |
| **4 Built-in WASM Plugins (Total raw)** | `1,725,596 B` (`plugins/` Rust `wasm32`) | n/a | **`1,707,816 B`** (`nawyki` + `silownia` + `fiszki` + `asystent`, 2 imports, 0 SIMD128) | **`-1.0%` smaller** (`fiszki` `-21.5%`, `asystent` `-43.4%`), live in Rust `wasmi 2.0.5` |
| **Browser WebAssembly (`wasm32-unknown`)** | `brulion-wasm` (requires `wasm-bindgen` glue) | `2.60 MiB` raw / `986.4 KiB` gz9 | **`2.60 MiB` raw / `986.4 KiB` gzip-9** (**0 imports**, Node 22 `p50=0.33 ms`) | **Sub-1 MiB gzipped freestanding full backend** |
| **Live Tauri v2 Desktop Engine (`src-tauri/`)** | 229 RPCs in Rust | 3 live RPCs (`25/25` E2E) | **11 contract-exact live RPCs** + App Lock & `.mdenc` guards (**`34/34` E2E PASS**) | 3-way `Off`/`Active`/`Shadow` 0 mismatches (`dylib` & `static`) |
| **RPC TypeScript Codegen (`229` RPCs, `585` types)** | `brulion-rpc-tsgen` (`151,439 B`) | n/a | **`3.89 ms/iter`** (`brulion_tsgen`, **`151,439 B` 100% byte-identical!**) | Exact byte parity with `web/src/rpc/protocol.generated.ts` |
| **Compile-time ambient authority** | Ambient (`std::fs`, `std::net`) | `caps: []` on `25/28` | **`caps: []` on `33/36` workspace packages** | Compiler-enforced zero ambient authority |
| **Formal verification & live runtimes** | Unit/property tests | 29 thm, 114 gates, 217 tests | **37 theorems, 178 mutation gates, 312/312 Blood tests + `wasmi` + `34/34` Tauri E2E** | Machine-checked in `blood test` + 7 live runtimes |

---

## 2. Speed & Runtime Performance (`Szybkość`)

### 2.1 Wave 1 Head-to-Head Interleaved CLI Benchmarks: Rust vs Blood (100 & 1,000 Notes)

Measured via an isolated `vfork()` + `execvp()` + `wait4(2)` + `CLOCK_MONOTONIC` C harness on identical seeded Polish+English vaults (`100` and `1,000` Markdown files), alternating `Rust, Blood, Blood, Rust, ...` with verified semantic parity before timing.

| Benchmark Scenario | Trials | Rust Median (p95) | Blood Wave 1 Median (p95) | Speedup | Rust RSS (minflt) | Blood RSS (minflt) | RSS Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold start (`version`) | 25 | 6.077 ms (6.942) | **2.428 ms** (3.281) | **2.50×** | 6,196 KiB (719) | **1,076 KiB** (192) | **5.76×** |
| Stateless calc (`100 zł + 23%`) | 25 | 6.420 ms (8.129) | **2.584 ms** (2.729) | **2.48×** | 7,276 KiB (738) | **1,212 KiB** (198) | **6.00×** |
| Natural PL date (`jutro o 9`) | 25 | 13.720 ms (17.754) | **2.700 ms** (3.342) | **5.08×** | 9,856 KiB (1,200) | **1,224 KiB** (194) | **8.05×** |
| 100-note vault `info` | 25 | 17.152 ms (19.560) | **5.792 ms** (6.674) | **2.96×** | 11,916 KiB (1,099) | **1,756 KiB** (322) | **6.79×** |
| 100-note diacritic `search zolw` | 25 | 18.257 ms (21.112) | **5.979 ms** (6.340) | **3.05×** | 12,120 KiB (1,105) | **1,752 KiB** (318) | **6.92×** |
| 100-note 60-day `habits` | 25 | 40.960 ms (43.321) | **6.087 ms** (9.760) | **6.73×** | 17,300 KiB (1,804) | **1,756 KiB** (319) | **9.85×** |
| 1,000-note vault `info` | 11 | 124.413 ms (139.277) | **39.833 ms** (45.832) | **3.12×** | 24,848 KiB (4,360) | **6,620 KiB** (1,581) | **3.75×** |
| 1,000-note diacritic `search zolw` | 11 | 166.742 ms (174.665) | **41.228 ms** (46.204) | **4.04×** | 24,924 KiB (4,379) | **6,212 KiB** (1,454) | **4.01×** |
| 1,000-note open `tasks` | 11 | 128.503 ms (148.748) | **37.721 ms** (56.475) | **3.41×** | 25,868 KiB (4,663) | **6,368 KiB** (1,496) | **4.06×** |
| 1,000-note 60-day `habits` | 11 | 147.672 ms (153.174) | **36.952 ms** (79.656) | **4.00×** | 29,416 KiB (4,872) | **6,236 KiB** (1,454) | **4.72×** |

### 2.2 Wave 3–5 1,000-Note CLI & Browser WASM Benchmarks (`wait4(2)`, `-O3`)

| Command / Runtime (`brulion-blood`, `-O3`) | Wave | Median (min / p95) | Peak RSS | Notes |
| --- | :---: | ---: | ---: | --- |
| **Browser WASM RPC (`brulion-blood.wasm`, Node 22)** | 5 | **0.33 ms** (`avg 1.79 ms`, `p95 15.36 ms`) | V8 heap | 29 live RPCs incl. search/FSRS/QR/backups/snapshots |
| `ipc app.state` (NDJSON + `@budget(0)` ct-auth) | 3 | **2.152 ms** (p95 2.234) | **3,092 KiB** | Framed JSON-RPC 2.0 |
| `mcp initialize` (read-only stdio) | 3 | **2.281 ms** (p95 2.345) | **3,892 KiB** | MCP `2025-11-25` on official `pkg/mcp` |
| **`tokens wcag #ededf0 #000000`** | 5 | **2.596 ms** (min 2.575) | **11,044 KiB** | Exact sRGB WCAG 2.1 contrast & AA/AAA verdict |
| **`i18n pl count.tasks 23`** | 5 | **2.607 ms** (min 2.505) | **11,044 KiB** | Polish CLDR pluralization + single-pass interpolation |
| **`shells-audit` (4 native platforms × 229 RPC)** | 5 | **2.648 ms** (min 2.595) | **11,044 KiB** | Verifies Linux/Apple/Android/Windows manifests & TCB |
| `vim` modal edit (`jddpku` + undo) | 4 | **3.013 ms** (p95 3.244) | **4,832 KiB** | Full modal edit + exact snapshot undo |
| **`tokens` export (full Nocny 2 / Papier 2 JSON)** | 5 | **3.458 ms** (min 3.326) | **11,044 KiB** | Complete `contracts/design-tokens.v1.json` export |
| `qr encode` (ISO/IEC 18004 + GF256 RS + SVG) | 4 | **4.405 ms** (p95 4.847) | **5,024 KiB** | Pure-Blood RS + 8-mask scoring + standalone SVG |
| **`codegen all` (Swift + Kotlin + GTK4 + C# × 229 RPC)** | 5 | **4.623 ms** (min 4.549) | **11,044 KiB** | Emits all 13 typed client files across 4 languages |
| **`sqlite search "zolw"` (1,000-note FTS5)** | 2–5 | **11.525 ms** (min 11.094) | **11,044 KiB** | **14.47× faster** & **2.26× lower RSS** vs Rust (`166.74 ms`) |
| **`tui 120 40 t` (1,000-note vault snapshot)** | 5 | **35.166 ms** (min 33.823) | **11,044 KiB** | Opens 1,000 notes, toggles to Tasks, renders 120×40 Nocny 2 |
| `export html` (XSS-safe, 1,000-note) | 4 | **39.004 ms** (p95 41.162) | **9,404 KiB** | Escapes HTML + neutralizes `javascript:` + CSP |
| `sync status syncthing` (1,000-note) | 4 | **57.974 ms** (p95 62.291) | **10,100 KiB** | Scans 1,000 files, `.stignore`, conflicts, chat guard |
| `backup create` (1,000-note FNV-256 snap) | 4 | **74.682 ms** (p95 77.987) | **10,184 KiB** | Complete tamper-evident JSON manifest on disk |

### 2.3 Pure-Blood Micro-Benchmarks (All 32 Kernels, Blood `v0.0.24`, `blood bench --samples 15`, `-O3`)

| Kernel (`brulion_cli`) | Wave | Median (`v0.0.24`) | p95 | Throughput | Peak RSS |
| --- | :---: | ---: | ---: | ---: | ---: |
| **`bench_shell_layout_solver`** (Phone + Tablet + Desktop solve) | 5 | **16.58 ns/iter** | 16.86 ns | **~60.3M triples/s** | 1.4 MiB |
| `bench_acp_authorize` (2 scope checks: allow + deny) | 3 | **23.08 ns/iter** | 23.43 ns | ~43.3M pairs/s | 1.6 MiB |
| **`bench_i18n_polish_plural`** (PL CLDR 1/12/23 + template) | 5 | **135.1 ns/iter** | 136.5 ns | **~7.40M ops/s** | 1.6 MiB |
| `bench_unified_diff` (pure-Blood LCS unified diff) | 3 | **808.0 ns/iter** | 848.7 ns | ~1.24M diffs/s | 1.7 MiB |
| **`bench_ui_store_dispatch`** (4 JSON UI store actions + relock) | 5 | **943.9 ns/iter** | 997.6 ns | **~1.06M bursts/s** | 1.6 MiB |
| **`bench_wcag_contrast_matrix`** (4× sRGB WCAG 2.1 contrast) | 5 | **1,409.0 ns/iter** | 1,475.3 ns | **~709,700 matrices/s** | 1.5 MiB |
| `bench_vault_jail` (valid PL path + traversal attack) | 1 | **1,559.5 ns/iter** | 1,586.9 ns | ~641,200 checks/s | 1.7 MiB |
| `bench_fsrs6_review` (FSRS-6 review + 4-grade preview) | 2 | **1,796.0 ns/iter** | 2,068.2 ns | ~556,800 reviews/s | 1.7 MiB |
| `bench_template_expand` (§12 single-pass PL locale) | 3 | **2,208.2 ns/iter** | 2,349.8 ns | ~452,900 templates/s | 1.8 MiB |
| `bench_vim_modal_edit` (`jddpku` + `G0` + exact undo) | 4 | **2,261.2 ns/iter** | 2,330.5 ns | ~442,200 sessions/s | 1.9 MiB |
| **`bench_analytics_schedule_and_quota`** (day scheduler + microdollar quota) | **6** | **2.46 µs/iter** | — | **~406,500 plans/s** | — |
| `bench_ipc_frame_and_revert` (2 NDJSON + ct-auth + LIFO revert) | 3 | **5,370.7 ns/iter** | 5,668.4 ns | ~186,200 cycles/s | 2.0 MiB |
| **`bench_docs_offsets_and_semantic`** (UTF-8↔UTF-16 + BM25 search) | **6** | **5.42 µs/iter** | — | **~184,500 queries/s** | — |
| `bench_natural_dates` (3 PL/EN/DE captures) | 1 | **6,466.4 ns/iter** | 6,761.7 ns | ~463,900 phrases/s | 1.9 MiB |
| `bench_calc_block` (8-line §9 vars/units/%/`sum`) | 1 | **6,663.5 ns/iter** | 6,704.5 ns | ~150,100 blocks/s | 1.8 MiB |
| `bench_html_paste_sanitize` (HTML→MD + XSS strip) | 4 | **6,751.7 ns/iter** | 11,470 ns | ~148,100 pastes/s | 1.8 MiB |
| `bench_shell_registry_lookup` (4 canonical 229-RPC lookups) | 3+4 | **6,824.9 ns/iter** | 6,962.9 ns | ~586,100 lookups/s | 1.7 MiB |
| `bench_sync_three_way_plan` (3-way sync + RFC 5545 iCal) | 4 | **12,260 ns/iter** | 12,511 ns | ~81,570 plans/s | 1.9 MiB |
| `bench_query_eval` (§10 query parse + filter + sort) | 2 | **13,836 ns/iter** | 14,079 ns | ~72,300 queries/s | 2.3 MiB |
| `bench_markdown_parse` (full §1–§11 AST note) | 1+2 | **25,842 ns/iter** | 27,180 ns | ~38,700 notes/s | 2.2 MiB |
| **`bench_devtools_vt100_and_gitignore`** (VT100 + OSC52 block + gitignore + porcelain v2) | **6** | **31.60 µs/iter** | — | **~31,650 parses/s** | — |
| `bench_base_eval` (`.base` YAML + formula + summaries) | 2 | **38,891 ns/iter** | 39,384 ns | ~25,700 evals/s | 2.2 MiB |
| **`bench_publish_bundle_and_semver`** (XSS/CSP site bundle + Native Messaging + SemVer) | **6** | **57.07 µs/iter** | — | **~17,520 bundles/s** | — |
| `bench_index_search_and_rename` (upsert + search + rename) | 1+2 | **89,994 ns/iter** | 114,629 ns | ~11,100 cycles/s | 2.3 MiB |
| **`bench_tui_sanitize_and_render`** (OSC52/CSI strip + 120×40 ANSI diff) | 5 | **92,070 ns/iter** | 93,351 ns | **~10,860 frames/s** | 2.0 MiB |
| **`bench_viz_flowchart_svg`** (cyclic Mermaid flowchart layout + XSS-safe SVG) | **6** | **121.45 µs/iter** | — | **~8,230 diagrams/s** | — |
| `bench_gym_volume` (3-exercise log + volume + PRs) | 2 | **158,498 ns/iter** | 173,288 ns | ~6,310 sessions/s | 2.4 MiB |
| `bench_qr_encode` (ISO/IEC 18004 + GF256 RS + 8 masks + SVG) | 4 | **343,155 ns/iter** | 358,167 ns | ~2,914 QRs/s | 1.6 MiB |
| `bench_fsrs6_fit_weights` (21-param coordinate-descent fit) | 4 | **576,340 ns/iter** | 753,198 ns | ~1,735 fits/s | 1.7 MiB |
| `bench_spell_suggest` (2 Unicode Damerau-Levenshtein lookups) | 4 | **764,140 ns/iter** | 771,599 ns | ~2,617 queries/s | 1.9 MiB |
| **`bench_codegen_all_4_targets`** (Swift + Kotlin + GTK4 + C# × 229 RPC) | 5 | **1,051,780 ns/iter** | 1,101,934 ns | **~951 full builds/s** | 2.4 MiB |
| **`bench_tsgen_canonical_229`** (full `151,439 B` `protocol.generated.ts` + parity audit) | **6** | **3.89 ms/iter** | — | **~257 full codegens/s** | — |

### 2.4 Allocator, Leak & BIR Check-Elimination Profile (Blood `v0.0.24`)

- **Wave 5 mixed workload (`blood profile brulion_cli.main --alloc --heap-live --no-checksum -- bench-workload 200`):**
  - Wall median (6 runs + 1w): **11.57 ms** (instrumentation RSS **4.4 MiB**, `-1.0 MiB` vs `v0.0.23`).
  - **Peak live heap:** **23.1 KiB** (`83.4K` allocs, `9.0 MiB` churn, `112.6 B/alloc`).
  - **Heap live at exit:** **`0` allocations / `0 B`** (verified zero memory leaks).
- **BIR static check elimination (`blood profile --prove`):**
  - Wave 1 kernels: **53 proved, 3 checked (`95.7%` loop-proved)**.
  - Wave 2 kernels: **`100.0%` loop-proved**.
  - Wave 3 kernels: **32 proved, 5 checked (`82.8%` loop-proved)**.
  - Wave 4 kernels: **32 proved, 1 checked (`95.5%` loop-proved)**.
  - **Wave 5 kernels (`escape_c_string`, `sanitize_terminal_text`, `solve_shell_layout`, `plural_category`, `wcag_contrast_ratio`):** **59 proved, 4 checked (`100.0%` loop-proved!)** — `100%` of loop bounds & integer ops proved safe in `escape_c_string` (7/7), `sanitize_terminal_text` (27/27), and `plural_category` (2/2).

---

## 3. Binary Size, Code Size & Multi-Runtime Artifacts (`Rozmiar`)

### 3.1 Artifact Comparison Across Native ELF, C11 `cdylib`/`staticlib`, Browser WASM & 4 Built-in WASM Plugins (`v0.0.24`)

| Artifact | Target / Flags | Raw Size (`v0.0.24`) | Compressed / Stripped | Shared Libs / Imports / Delta vs Rust |
| --- | --- | ---: | ---: | --- |
| **`brulion-blood.wasm`** (`brulion_wasm`, Wave 5) | `wasm32-unknown --emit cdylib --opt=z --lto=full` | **2,722,575 B (2.60 MiB)** | **1,010,045 B (`986.4 KiB` gzip-9)** | **0 WASM imports** (freestanding!) |
| **`asystent.wasm`** (Blood Wave 7 built-in plugin) | `BLOOD_CPU=-mno-simd128 wasm32 --opt=z --lto=full` | **230,460 B** | **80,239 B** gzip-9 | **2 imports** (`brulion.*`), **0 SIMD128**, **`-43.4%`** vs Rust (`406,835 B`) |
| **`fiszki.wasm`** (Blood Wave 7 built-in plugin) | `BLOOD_CPU=-mno-simd128 wasm32 --opt=z --lto=full` | **462,149 B** | **183,947 B** gzip-9 | **2 imports** (`brulion.*`), **0 SIMD128**, **`-21.5%`** vs Rust (`588,784 B`) |
| **`nawyki.wasm`** (Blood Wave 7 built-in plugin) | `BLOOD_CPU=-mno-simd128 wasm32 --opt=z --lto=full` | **485,007 B** | **190,508 B** gzip-9 | **2 imports** (`brulion.*`), **0 SIMD128** (vs Rust `260,257 B`) |
| **`silownia.wasm`** (Blood Wave 7 built-in plugin) | `BLOOD_CPU=-mno-simd128 wasm32 --opt=z --lto=full` | **530,200 B** | **206,965 B** gzip-9 | **2 imports** (`brulion.*`), **0 SIMD128** (vs Rust `469,720 B`) |
| **Total 4 Built-in WASM Plugins (Blood vs Rust)** | `blood/scripts/build-blood-plugins.sh` | **1,707,816 B** | **661,659 B** gzip-9 | **`-1.0%` smaller than Rust `1,725,596 B`**; live in Rust `wasmi 2.0.5`! |
| **`libbrulion_blood.so`** (`brulion_cabi`, Wave 8, 36 pkgs) | `linux-x64 --emit cdylib --opt=z --lto=thin` | **3,619,000 B (3.45 MiB)** | **3.45 MiB** | **`libc.so.6` ONLY** (**7.48× smaller** than Rust FFI `.so`!) |
| **`brulion-blood`** CLI Wave 8 (`36` pkgs, `156k` LOC, `50` cmds) | `linux-x64 --opt=z --lto=thin` | **8,063,392 B (7.69 MiB)** | **7.69 MiB** | **`libc.so.6`, `libm.so.6`** (**3.26× smaller** than Rust CLI!) |
| `libbrulion_blood.so` (`brulion_cabi`, Wave 5, 28 pkgs) | `linux-x64 --emit cdylib --opt=z --lto=thin` | 3,430,584 B (3.27 MiB) | 3.27 MiB | `libc.so.6` ONLY |
| `brulion-blood` CLI Wave 5 (`28` pkgs, `100.6k` LOC) | `linux-x64 --opt=z --lto=thin` | 7,174,560 B (6.84 MiB) | 6.84 MiB | `libc.so.6`, `libm.so.6` |
| `brulion-cli-rs` (`--release`, 93 Rust crates) | `linux-x64 --release` | 29,770,192 B (28.39 MiB) | 26,267,144 B (25.05 MiB) | `libstdc++`, `libgcc_s`, `libm`, `libc` |
| `libbrulion_platform_ffi.so` (`--release`, Rust) | `linux-x64 --release` | 30,638,496 B (29.22 MiB) | 27,051,432 B (25.80 MiB) | `libstdc++`, `libgcc_s`, `libm`, `libc` |

> Even after adding **+55,403 `.blood` LOC across Waves 6–8** (+8 workspace packages, 11 new CLI commands, 6 new benches, canonical Tauri RPC adapters, and all 4 built-in WASM plugins), `brulion-blood` stays at **`7.69 MiB` (`3.26×` smaller than Rust)**, `libbrulion_blood.so` stays at **`3.45 MiB` (`7.48×` smaller than Rust, linking ONLY `libc.so.6`)**, and the 4 pure-Blood WASM plugins total **`1,707,816 B` (`-1.0%` smaller than the shipped Rust `.wasm` blobs)**!

### 3.2 Complete Blood Workspace, WASM Plugins & Native Bindings Inventory (Waves 1–8 = `167,636` Total LOC)

| Unit | Wave | `caps` | LOC | Scope |
| --- | :---: | --- | ---: | --- |
| `packages/brulion_vault` | 1 | `[]` | 920 | Total path jail, PL/DE case & diacritic folding, `MemFs`/`Fs` storage |
| `packages/brulion_dates` | 1 | `[]` | 1,290 | Hinnant Gregorian bijection, ISO weeks, PL/EN/DE natural dates, recurrence, reminders |
| `packages/brulion_calc` | 1 | `[]` | 1,084 | §9 calc blocks, vars, `ans`, `%`, chained units, currencies, Polish comma |
| `packages/brulion_markdown` | 1+2 | `[]` | 4,238 | Full §1–§11 AST: frontmatter, tasks, links, habits, tables+`TBLFM`, callouts, headings, fences, block IDs, footnotes, math, highlights, comments, inline calc |
| `packages/brulion_index` | 1 | `[]` | 896 | Case-insensitive `VaultIndex`, link/backlink resolution, atomic rename, diacritic search, habit streaks |
| `packages/brulion_query` | 2 | `[]` | 4,671 | §10 Query lexer, recursive-descent boolean parser (`NOT > AND > OR`), evaluator over Tasks/Pages/Blocks |
| `packages/brulion_base` | 2 | `[]` | 5,534 | §10 Obsidian Bases `.base` strict YAML parser, topological formula engine, filter lattice, views, 11 summary kinds |
| `packages/brulion_fsrs` | 2 | `[]` | 4,473 | Exact §15 FSRS-6 (21 weights, `py-fsrs` 6.3.3 parity), Markdown flashcard & `#review` parser, due queue & stats |
| `packages/brulion_gym` | 2 | `[]` | 4,420 | §5 Gym parser, 61-exercise trilingual PL/EN/DE catalog, Epley/Brzycki 1RM, ISO-week muscle volume, PRs, bodyweight trend |
| `packages/brulion_sqlite` | 2 | `[.Clock, .Fs, .Stdio]` | 1,645 | 100% pure-Blood `bsqlite` WAL persistent index + FTS5 (`unicode61 remove_diacritics 2`) + linear `SqliteVaultIndex` |
| `packages/brulion_history` | 3 | `[]` | 2,999 | `.trash/` move/list/restore/empty, device-local version history, pure-Blood LCS unified diff, sync conflict resolver, orphan cleanup |
| `packages/brulion_templates` | 3 | `[]` | 3,558 | Single-pass §12 templates (`{{date}}`/`{{title}}`/`{{cursor}}`, EN/PL/DE), Notebook Settings & UI layout codec, shared comments |
| `packages/brulion_ipc` | 3 | `[]` | 1,963 | Profile socket path jail, `@budget(0)` constant-time token auth, NDJSON JSON-RPC 2.0 (`<= 4 MiB`), live `IpcAppSession` + LIFO `app.revert` |
| `packages/brulion_mcp` | 3 | `[]` | 3,004 | Sans-I/O MCP server (`2025-11-25`/`2026-07-28`, 14 tools + resources, `--read-only`/`--allow-destructive`), ACP pairing/grants/revocation/chat relay |
| `packages/brulion_editor` | 4 | `[]` | 6,898 | Block Outliner (`editor.*`, 7 RPCs), Modal Vim engine (`vim.*`, 2 RPCs), HTML-to-Markdown XSS sanitizer, Writing Assistant (`writing.*`, 4 RPCs) |
| `packages/brulion_canvas` | 4 | `[]` | 4,220 | JSON Canvas 1.0 (`canvas.*`, 3 RPCs), Vector Drawings & Excalidraw v2 + WCAG dark-ink (`drawing.*`, 4 RPCs), FSRS-6 21-param optimizer & Occlusion |
| `packages/brulion_io` | 4 | `[]` | 4,185 | Tamper-evident FNV-256 Backups (`backups.*`, 7 RPCs), RFC 4180 CSV + XSS-safe HTML export + multi-format import (`io.*`, 5 RPCs), Attachments |
| `packages/brulion_tools` | 4 | `[]` | 4,088 | Pure-Blood ISO/IEC 18004 QR Code + GF(256) RS (`qr.*`, `page.qr`), Trilingual Damerau-Levenshtein Spellcheck (`spell.*`), Idempotent Widgets, Local Media |
| `packages/brulion_sync` | 4 | `[]` | 4,098 | 3-Way Sync Planner, Local Folder Sync, Syncthing `.stignore`, strict `.brulion/chats/` exclusion, sans-I/O CalDAV RFC 5545 + WebDAV XML + GitHub planner |
| `packages/brulion_code` | 4 | `[]` | 5,315 | Cycle-guarded Macros (`macros.*`), Extensions Governance + FNV-256 TOCTOU approval + 4 Built-ins (`extensions.*`), Code Mode Projects, AI Agent Threads |
| `packages/brulion_shell` | 3–8 | `[]` | **14,163** | Complete **229-method canonical RPC engine** (**217 `NativeBlood`**, **12 `RustCryptoFfi`**, **0 deferred**), monotonic FIFO `EventQueue`, stateful `AppShell`, Wave 8 contract-exact canonical RPC adapters (`canonical_rpc.blood`, `canonical_html_paste.blood`) |
| `packages/brulion_ui_state` | 5 | `[]` | 5,485 | Nocny 2 / Papier 2 Design Tokens + WCAG 2.1, Trilingual EN/PL/DE CLDR i18n, UI Orchestration Store (Race Guard, Unsaved-Work Guard, Lock Scrubbing, Navigation/Bands) |
| `packages/brulion_cabi` | 5 | `[.Fs, .Clock]` + 9 `@export` | 2,448 | Native C11 ABI (`cdylib`/`staticlib`/`--emit-header`), `std.hot` linear-leased `u64` handles (zero `std.Unsafe`), `MemoryVolume` & disk sessions, lossless two-phase buffer retry |
| `packages/brulion_wasm` | 5 | `[]` + 13 `@export` | 2,614 | Freestanding `wasm32-unknown` browser shell (`0` imports), EN/PL/DE demo seeder, atomic UTF-8/Base64 snapshot codec, `MemoryVolume` persistence, `WasmBridge` parity |
| `packages/brulion_codegen` | 5 | `[]` | 2,985 | Pure-Blood multi-platform contract codegen emitting 13 typed client/token/CSS files for Swift 6, Kotlin/Compose, C11/GTK4, and C#/WinUI 3 (229/229 RPCs) |
| `packages/brulion_tui` | 5 | `[]` | 3,645 | Pure-Blood retained-frame 24-bit Nocny 2 / Papier 2 TUI engine, strict ESC/CSI/OSC 52/C0/C1/BiDi sanitizer, VT/UTF-8 input decoder, interactive `TuiApp` over `AppShell` |
| `packages/brulion_ui_shells` | 5 | `[]` | 1,655 | Cross-platform native UI shell parity engine, responsive layout geometry solver (`LayoutToggles`), mobile `>= 44px` a11y audit, hybrid TCB crypto verification |
| **`packages/brulion_viz`** | **6** | `[]` | **7,899** | Pure-Blood SVG charts (`brulion-chart`), cycle-safe Mermaid diagrams (`brulion-diagram`: flowchart/sequence/state/pie/gantt/er/mindmap), SSRF/XSS-safe web pictures (`brulion-webpicture`) |
| **`packages/brulion_docs`** | **6** | `[]` | **6,006** | PDF outline extractor (`brulion-pdfoutline`), Otsu/Sobel/quad/homography document scanner (`brulion-docscan`), UTF-8↔UTF-16 bijection (`brulion-text-offsets`), BM25/TF-IDF (`brulion-semantic`) |
| **`packages/brulion_analytics`** | **6** | `[]` | **6,421** | Vault stats (`brulion-stats`), 5-granularity periodic notes with ISO 52/53 bijection (`brulion-periodic`), non-overlapping day scheduler (`brulion-schedule`), exact integer microdollar AI usage/limits/reports |
| **`packages/brulion_devtools`** | **6** | `[]` | **6,573** | VT100/truecolor terminal with strict OSC 52 block (`brulion-term`), injection-safe git porcelain v2/diff/log (`brulion-gitcli`), `.gitignore` + `@`-mention fuzzy picker (`brulion-codefiles`), `brulion-codethreads` |
| **`packages/brulion_publish`** | **6** | `[]` | **6,628** | XSS/CSP HTML/RSS/sitemap static publisher (`brulion-publish`, excludes `.brulion/chats/` & `.mdenc`, `HostCryptoRequired` on password), Web Clipper + `<= 1 MiB` Native Messaging, cycle-guarded (`<= 8`) automation, SSRF-safe webhooks, cloud/MS-ToDo/SecretDrop/SemVer |
| **`packages/brulion_tsgen`** | **6** | `[]` | **3,693** | Pure-Blood TypeScript RPC codegen (`brulion-rpc-tsgen`) — verified **100% byte-for-byte identical** (`151,439 B`, 229/229 RPCs, 585 types, 8 Input splits) to `web/src/rpc/protocol.generated.ts` |
| **`packages/brulion_plugin_sdk`** | **7** | `[]` | **4,904** | Guest WASM plugin SDK (ABI v1 wire types, `ui.*` viewtree builders, `PluginHost`/`FakePluginHost`) + pure-Blood WebAssembly Section-2 import relinker (`env` → `brulion`, fail-closed on WASI/unknown imports) |
| **`packages/brulion_plugins_builtin`** | **7** | `[]` | **5,662** | Pure-Blood implementations of all 4 built-in plugins (`nawyki`, `silownia`, `fiszki`, `asystent`, EN/PL/DE) reusing `brulion_{dates,markdown,index,fsrs,gym}` |
| `packages/brulion_cli` | 1–6 | `[.Fs, .Env, .Stdio, .Clock]` | **3,773** | Native `brulion-blood` CLI (**50 commands** across Waves 1–6) & **32 `blood bench` kernels** |
| `ffi-bridge/` (isolated) | 1+3 | `[]` + 9-symbol `ffi` | 1,292 | Linear `RustSession` (memory + disk `brulion_session_new`), hybrid crypto-delegation router (`encryption.*` + `lock.*`), typed E2EE inline + `.mdenc` wrappers |
| **`wasm-plugins/` (isolated, 6 pkgs)** | **7** | `[]` / `relink` | **644** | Standalone `wasm32-unknown` cdylibs (`nawyki`, `silownia`, `fiszki`, `asystent`) + ABI/relinker (`1,707,816 B` total, `-1.0%` vs Rust), executed live in Node v22 (`541` assertions) & unmodified Rust `wasmi 2.0.5` |
| `blood/{cabi,wasm,wasm-plugins/*.mjs,native-clients,native-shells,scripts}` | 5–7 | — | **11,647** | C11 compat & host tests (`1,280`), Browser WASM JS/E2E (`934`), WASM plugin Node E2E & build script (`1,439`), 13 generated clients (`3,116`), 4 native UI shell prototypes (`4,631`), scripts (`247`) |

---

## 4. Security Architecture (`Bezpieczeństwo`)

1. **Zero-Ambient-Authority Sandboxing (`caps: []` on 33 of 36 workspace packages):** Every domain engine, auxiliary Wave 6 package, guest plugin SDK, built-in plugin implementation, UI state store, contract codegen, TUI renderer, native-shell parity verifier, freestanding WASM shell, and the entire 229-method `AppShell` declares `caps: []`. Ambient OS capabilities exist only at thin edge packages (`brulion_cli`, `brulion_sqlite`, `brulion_cabi` disk sessions).
2. **Zero `std.crypto` Anywhere in All 36 Workspace Packages & Zero `std.Unsafe` in C-ABI / WASM Exports:** Verified via `rg std.crypto blood/packages/` (`0` non-comment imports). Both `brulion_cabi` and `brulion_wasm` manage opaque `u64` session handles exclusively through Blood's safe, generation-tagged, linear-leased `std.hot.BoxKey` / `BoxTicket` / `BoxLease` runtime — eliminating raw pointer casts, use-after-free, and double-free across C11, Rust (`src-tauri`), Swift, Kotlin/JNI, C#/P/Invoke, and JavaScript/WASM.
3. **Audited Hybrid TCB Enforced Across Every Runtime + Tauri v2 App Lock & `.mdenc` Guards:** All **12 `encryption.*` & `lock.*` RPCs** fail closed with `delegate_rust_ffi` across `brulion_cli`, `libbrulion_blood.so`/`.a`, `brulion-blood.wasm`, Tauri v2 (`src-tauri/src/blood_engine.rs`), Linux GTK4 C11, Android JNI/JVM, and Windows .NET 10 P/Invoke. In Wave 8, `src-tauri/src/backend.rs` adds an explicit App Lock guard (`!self.shell.is_locked()`) and symlink-safe cached on-disk `.mdenc` TCB detection (`dir_contains_encrypted_notes`) so locked vaults and encrypted notes never touch Blood.
4. **Waves 5–8 Defense-in-Depth Proofs:**
   - **Terminal Escape-Sequence & OSC 52 Immunity (`brulion_tui` & `brulion_devtools`):** `sanitize_terminal_text` and VT100 `Terminal` strictly block OSC 52 clipboard exfiltration, CSI/DCS/APC/PM/SOS, C0/C1, and BiDi overrides (`400/400` PBT).
   - **SSRF, XSS, Private-Data Exclusion & Injection Immunity (`brulion_viz`, `brulion_devtools`, `brulion_publish`):** Mermaid/SVG/webpicture/static-publish escape all HTML/SVG contexts and reject private/loopback/link-local SSRF URLs; static publishing unconditionally strips `.brulion/chats/`, `.mdenc`, and `publish: false` notes and fails closed (`HostCryptoRequired`) on password-protected publishing; `brulion_devtools` rejects git flag/option injection (`-`, NUL, newlines).
   - **WASM Plugin Import Jail & Path-Traversal Blocking (`brulion_plugin_sdk`, `brulion_plugins_builtin`, `wasm-plugins/`):** The pure-Blood WebAssembly Section-2 relinker rewrites ONLY `env.{host_call,host_read_result}` → `brulion.*` and fails closed on any WASI or unexpected import; compiled `asystent.wasm` blocks vault path-traversal attacks live inside Rust `wasmi 2.0.5`.
   - **Atomic WASM Snapshot Jail, Lock/Clipboard Scrubbing & Codegen Escaping (`brulion_wasm`, `brulion_ui_state`, `brulion_codegen`, `brulion_tsgen`):** Verified across `400/400` PBT suites and live host runners.
   - **Zero Linter Findings:** All **36 workspace packages** + isolated `blood/ffi-bridge/` + `blood/wasm-plugins/` pass `blood lint` with **`ok: 0 lint findings`**.

---

## 5. Mathematical Proofs of Correctness (`Dowody matematyczne`)

All **37 formal theorems** and **178 fail-first mutation gates (`verify.breaks`)** execute deterministically inside `blood test` (**307/307** workspace + **4/4** live FFI bridge + **1/1** `brulion_wasm_relink` = **`312/312` passed**, `0` failed, `0` skipped, `0` refused).

### 5.1 Complete Formal Proof Table (Theorems 1–37)

| # | Wave | Theorem | Method (`pkg/verify`) | Machine-Checked `ProofStats` | Fail-First Mutation Gates (`verify.breaks`) |
| --- | :---: | --- | --- | --- | --- |
| **1–5** | 1 | Vault Path-Jail, Reminders + Tarjan-SCC + Hinnant Dates, Index + Wing–Gong Linearizability, Calc Oracle `@budget(0)`, Markdown Round-Trip | `Spec.{explore,liveness,conform,linearizable}` + `verify.compare` + PBT | 6 proofs across `brulion_{vault,dates,index,calc,markdown}` | **7/7** |
| **6–11** | 2 | Full §1–§11 AST, §10 Boolean Query Algebra, Bases Filter Lattice, FSRS-6 `@budget(0)`, Gym Volume/1RM/Weight, Pure-Blood SQLite 3 + FTS5 (`bsqlite`) | `Spec.{explore,conform}` + PBT + `@budget(0)` | 6 proofs across `brulion_{markdown,query,base,fsrs,gym,sqlite}` | **14/14** |
| **12–17** | 3 | History/Trash + LCS Diff, §12 Templates + Comments, IPC `@budget(0)` + LIFO Revert, MCP + ACP, 229-RPC `AppShell`, Hybrid `4 MiB` FFI TCB | `Spec.{explore,conform}` (`MemFs` & FFI) + PBT + `@budget(0)` | 6 proofs across `brulion_{history,templates,ipc,mcp,shell}` + `ffi-bridge` | **19/19** |
| **18–23** | 4 | Vim/Outliner/HTML-XSS, Canvas/Excalidraw/FSRS-Fit/Occlusion, FNV-256 Backups/CSV/HTML-XSS, ISO QR+GF(256) RS/DL/Widgets, 3-Way Sync + Tarjan-SCC Liveness + RFC 5545, Extension TOCTOU/Agent Fork/Macro Cycle | `Spec.{explore,liveness,conform}` (`MemFs`) + 10× PBT | 6 proofs across `brulion_{editor,canvas,io,tools,sync,code}` | **33/33** |
| **24–29** | 5 | UI Race-Order/Lock/WCAG/PL-CLDR (`brulion_ui_state`), C11 `std.hot` Handle Lifecycle (`brulion_cabi`), Browser WASM Snapshot Bijection & Atomic Jail (`brulion_wasm`), 4-Platform Codegen (`brulion_codegen`), TUI Escape Immunity (`brulion_tui`), Responsive Shell Layout & `>= 44px` A11y (`brulion_ui_shells`) | `Spec.{explore,conform}` + 8× PBT | 6 proofs across Wave 5 (`60/292`, `39/96`, `118/240`, `17/33`, `153/254`, `179/828`) | **41/41** |
| **30** | **6** | **Cycle-Safe Mermaid Flowchart Layout, Chart Geometry Bounds & SVG/WebPicture SSRF/XSS Immunity** (`brulion_viz`) | `Spec.explore` + `Spec.conform` + 2× PBT | **48 states, 192 edges**; 2×**400/400** PBT | **7/7** |
| **31** | **6** | **UTF-8↔UTF-16 Bijection, PDF Outline Cycle Guard, Otsu/Homography DocScan Bounds & BM25/TF-IDF Determinism** (`brulion_docs`) | `Spec.explore` + `Spec.conform` + 2× PBT | **28 states, 94 edges**; 2×**400/400** PBT | **7/7** |
| **32** | **6** | **ISO 52/53 Periodic Bijection, Non-Overlapping Day Scheduler & Exact Integer Microdollar Quota Enforcement** (`brulion_analytics`) | `Spec.explore` + `Spec.conform` + 3× PBT | **262 states, 787 edges**; 3×**400/400** PBT | **8/8** |
| **33** | **6** | **VT100 OSC 52 Block, Injection-Safe Git Argv, `.gitignore` Negation Order & Fuzzy CodeFiles/CodeThreads Safety** (`brulion_devtools`) | `Spec.explore` + `Spec.conform` + 4× PBT | **111 states, 295 edges**; 4×**400/400** PBT | **8/8** |
| **34** | **6** | **Static Publish XSS/CSP & Private-Note Exclusion (`.brulion/chats/`, `.mdenc`, `HostCryptoRequired`), Native Messaging `<= 1 MiB`, Automation Cycle Limit `<= 8` & Webhook SSRF Block** (`brulion_publish`) | `Spec.explore` + `Spec.conform` + 4× PBT | **97 states, 345 edges**; 4×**400/400** PBT | **8/8** |
| **35** | **6** | **229-RPC TypeScript Contract Codegen Completeness, Determinism & Byte-for-Byte `protocol.generated.ts` (`151,439 B`) Parity** (`brulion_tsgen`) | `Spec.explore` + `Spec.conform` + PBT | **17 states, 29 edges**; **400/400** PBT + live `151,439 B` diff = 0 | **7/7** |
| **36** | **7** | **WASM Plugin ABI v1 Wire Fidelity, ViewTree Bounds & Fail-Closed WebAssembly Section-2 Import Relinker (`env` → `brulion`, 0 WASI)** (`brulion_plugin_sdk`) | `Spec.explore` + `Spec.conform` + 3× PBT | **80 states, 297 edges**; 3×**400/400** PBT | **9/9** |
| **37** | **7** | **All 4 Built-in Pure-Blood Plugins (`nawyki`, `silownia`, `fiszki`, `asystent`) EN/PL/DE Manifest & Command Parity + Path-Traversal Blocking** (`brulion_plugins_builtin`) | `Spec.explore` + `Spec.conform` + PBT | **111 states, 393 edges**; **400/400** PBT | **10/10** |

### 5.2 Live Multi-Runtime Integration Verification (Beyond Unit & Model-Checking Tests)

| Runtime / Bridge | Toolchain Executed Live | Result |
| --- | --- | --- |
| **C11 `cdylib` (`libbrulion_blood.so`)** | `clang -std=c11 -Wall -Wextra -Werror` (`test-cabi.sh`) | **384 assertions passed, 0 traps** (raw ABI + `contracts/brulion_ffi.h` compat + TempDir disk restart + 2-thread concurrency + push callbacks) |
| **C11 `staticlib` (`libbrulion_blood.a`)** | `clang` & `gcc -std=c11 -Wall -Wextra -Werror` (`test-cabi.sh`) | **384 assertions passed, 0 traps** |
| **Browser WebAssembly (`brulion-blood.wasm`)** | `blood build --target wasm32-unknown` + **Node v22.23.5** (`build-wasm.sh`) | **98 assertions passed, 29 live RPCs** (`p50=0.33ms`), EN/PL/DE demo, binary+UTF-8 snapshots, re-entrant listeners, atomic jail attacks |
| **4 Pure-Blood Built-in WASM Plugins (`nawyki`, `silownia`, `fiszki`, `asystent`)** | `BLOOD_CPU=-mno-simd128` + `brulion_wasm_relink` + **Node v22.23.5** + **Unmodified Rust `wasmi 2.0.5` (`brulion-wasm-plugins`)** | **PASS live**: **`541` Node v22 assertions PASS** (`1,707,816 B` total, `-1.0%` vs Rust, only 2 `brulion.*` imports, 0 WASI, 0 SIMD128) AND executed **live inside unmodified Rust `wasmi 2.0.5`** (`live_blood_compiled_wasm_plugins_execute_inside_rust_wasmi`: PL/EN/DE manifests, simultaneous `WasmEngine` load, live views/commands, `asystent.wasm` path-traversal rejection) |
| **Tauri v2 Desktop Shell (`src-tauri`, `--features blood-engine`)** | Linux `brulion` (`libbrulion_blood.so` + `libbrulion_blood.a` + `libloading`) + **`Xvfb` + `dbus-run-session`** | **PASS live**: **`12/12`** Rust↔Blood 3-way `Off`/`Active`/`Shadow` parity + App Lock + `.mdenc` + `wasmi` tests (both `dylib` & `static`, 0 mismatches), `9/9` default + `libloading`, and **`34/34` real desktop E2E tests** across 8 suites (`blood-engine` 2/2, `dates` 2/2 in `TZ=Pacific/Kiritimati`, `encrypted-notes` 3/3 on audited Rust E2EE, `html-paste` 3/3, `import-export` 4/4, `input-rules` 2/2, `writing-help` 8/8, `remote-control` 10/10) |
| **Linux GTK4 C11 Controller** | `clang -std=c11 -Wall -Wextra -Werror -Wpedantic` (`test-native-shells.sh`) | **PASS live** (`abi=1 version=0.55.0 tokens_bytes=21225 rev=3 tcb_verified=true`) |
| **Android Compose JNI Bridge** | `javac 21` + `gcc -shared -Werror -Wpedantic` + **live OpenJDK 21 `java`** (`test-native-shells.sh`) | **PASS live** (`abi=1 version=0.55.0 rev=3 eventsBytes=278 cryptoTcb=delegate_rust_ffi`) |
| **Windows WinUI 3 .NET P/Invoke Bridge** | **`.NET 10.0.115`** `dotnet build` (`0` warnings) + **live `dotnet run`** (`test-native-shells.sh`) | **PASS live** (`abi=1 version=0.55.0 rev=4 eventsBytes=346 cryptoTcb=delegate_rust_ffi`) |
| **Apple SwiftUI C11 FFI Header** | `clang -std=c11 -Wall -Wextra -Werror -Wpedantic -fsyntax-only` | **PASS** (`0 warnings, 0 errors`; SwiftUI compilation requires macOS Xcode SDK — documented honestly) |

---

## 6. Complete Migration Status (Waves 1–8) & Architectural Decision

| Wave | Status | Scope | Notes / Honest Boundaries |
| --- | --- | --- | --- |
| **Wave 1** | **Done** | Core domain (`vault`, `dates`, `calc`, basic `markdown`, `index`, `cli`) + C11 FFI E2EE bridge | 6 packages, Theorems 1–5 |
| **Wave 2** | **Done** | Full §1–§11 AST, §10 Queries, §10 Bases, §15 FSRS-6, §5 Gym, pure-Blood SQLite 3 + FTS5 + WAL (`bsqlite`) | +5 packages (`30,598` LOC), Theorems 6–11 |
| **Wave 3** | **Done** | 229-method `AppShell` (139 native), history/trash/LCS diff/conflicts/cleanup, §12 templates/settings/comments, IPC + LIFO `app.revert`, sans-I/O MCP + ACP, disk-backed hybrid FFI bridge | +5 packages (`50,792` LOC), Theorems 12–17 |
| **Wave 4** | **Done** | All remaining 78 RPCs (**217 `NativeBlood` + 12 `RustCryptoFfi` + 0 deferred**): Editor/Vim/Writing, Canvas/Drawing/Excalidraw/FSRS-Fit/Occlusion, Backups/CSV/HTML/Attachments, QR/Spell/Widgets/Media, 3-Way Sync/CalDAV/WebDAV/GitHub, Extensions/Macros/Projects/Agents | +6 packages (`81,521` LOC), Theorems 18–23, 73 gates |
| **Wave 5** | **Done** | UI State/Tokens/i18n (`brulion_ui_state`), Native C11 `cdylib`/`staticlib` (`brulion_cabi`), Freestanding Browser WASM (`brulion_wasm`), 4-Platform Codegen (`brulion_codegen`), Pure-Blood TUI (`brulion_tui`), 4 Native UI Shell prototypes (`brulion_ui_shells`) | +6 packages (`100,586` `.blood` LOC), Theorems 24–29, 114 gates; native shells paused 2026-12-27 |
| **Wave 6** | **Done** | **All remaining pure auxiliary domain crates (`brulion_viz`, `brulion_docs`, `brulion_analytics`, `brulion_devtools`, `brulion_publish`, `brulion_tsgen`) + CLI expansion (`50` commands, `32` bench kernels)** | +6 `caps: []` packages (`+37,220` LOC), **Theorems 30–35**, **+45 gates**, **`brulion_tsgen` 100% byte-identical (`151,439 B`) to `web/src/rpc/protocol.generated.ts`** |
| **Wave 7** | **Done** | **Pure-Blood WASM Plugin SDK + WebAssembly Section-2 relinker (`brulion_plugin_sdk`) + all 4 built-in WASM plugins (`brulion_plugins_builtin`, `blood/wasm-plugins/{nawyki,silownia,fiszki,asystent}`)** | +2 `caps: []` workspace pkgs + 6 isolated `wasm-plugins` pkgs, **Theorems 36–37**, **+19 gates**, **`1,707,816 B` (`-1.0%` vs Rust)**, **executed LIVE in unmodified Rust `wasmi 2.0.5`** |
| **Wave 8** | **Done (Chosen 2026-12-27)** | **Expanded Tauri v2 (`src-tauri/`) Live Blood Engine Cutover from 3 → 11 contract-exact RPCs** (`writing.{diff,presets,request,finish}`, `qr.encode`, `page.qr`, `dates.parse`, `editor.{inputRule,pasteHtml}`, `io.formats`, `tags.list`) + App Lock & symlink-safe `.mdenc` TCB guards | **`12/12` `dylib` & `static` parity + `wasmi` tests PASS**, **`34/34` real Linux Tauri v2 desktop E2E tests PASS under `Xvfb`**; `rust/`, `web/`, `contracts/`, and all lockfiles remain **0 bytes diff** |

### Post-Wave 8 Updates (`v0.0.30`, PRs #1343, #1366, #1367)

* **Workspace & toolchain (`v0.0.30`):** Pinned to Blood `v0.0.30` across **38 workspace packages** (`34/38` with `caps: []`; adding `brulion_host` in Phase N1 and keeping `brulion_desktop_ui` as a paused reference artifact per `2026-12-27`), **`253` `.blood` files**, **`180,679` `.blood` LOC**, **`352/352` passing workspace tests**, **`0` `std.crypto` imports**, and **`0` `blood lint` findings**.
* **Canonical RPC & host command parity (`0` deferred):** **`243` canonical JSON-RPC methods** (**`231 NativeBlood` + `12 RustCryptoFfi` + `0 deferred`**) — `blood/packages/brulion_shell/` implements all 9 Plugin Kernel RPCs, 3 folder CRUD RPCs (`folder.{rename,move,delete}`), and `flashcards.undo` natively. `blood/packages/brulion_host/` covers all **285 non-`rpc` host commands** (`144` `.NativeBlood`, `51` `.HostTlsRequired`, `63` `.HostRuntimeRequired`, `25` `.PlatformAdapter`, `2` `.RetireWebview`) verified 1:1 against `src-tauri/src/lib.rs` (`tests/scripts/tst_blood_host_parity.py`).
* **Plugin Kernel ABI v2 (Luau retired in Stage 2, `#1357`):** `blood/packages/brulion_plugin_sdk/` upgraded to ABI v2 (`PluginManifestV2`, `builtin_slot`, and 5-cardinality `slot_resolver.blood` with `MAX_WRAP_DEPTH = 4`, protected views, cycle guard, and Restricted Mode). Luau (`mlua` / `luau0-src`) is completely removed.
* **Domain parsers ported (PR #1367):** `blood/packages/brulion_markdown/embeds.blood` (media & social/dev embeds), `blood/packages/brulion_viz/link_preview.blood` (OpenGraph/Twitter/oEmbed HTML & JSON parser reusing SSRF guards), and `blood/packages/brulion_publish/archive.blood` (offline web archiving planner & XSS sanitizer with explicit `HostTlsRequired` boundary).
* **Live Tauri v2 Blood Engine & C11 ABI (`src-tauri/src/blood_engine.rs`):** Expanded from 11 → **12 contract-exact routed RPCs** (adding `editor.headings`, while keeping all 12 `encryption.*`/`lock.*` RPCs pinned to audited Rust) and **`531` C11 host assertions** on both `cdylib` and `staticlib`.
* **Settled policy (`docs/DECISIONS.md`):** **Blood-first rule (`2027-01-02`)** documented in `.claude/rules/blood.md` — all new code in Brulion is written in Blood unless technically impossible or explicitly excepted. **Shipping shell (`2026-12-31`)** — Brulion stays on Tauri v2 + `web/` for now while native-shell cutover is paused and all 4 native shells stay CI-verified.

**What Intentionally Stays Outside Blood (Honest Technical & Security Boundaries):**
1. **Audited Cryptography & TLS (`brulion-crypto`, 12 `encryption.*` & `lock.*` RPCs, remote HTTPS/TLS sync, password-protected publish, offline archive fetches):** Blood `v0.0.30`'s `std.crypto` and `pkg/tls` are explicitly unaudited upstream; all cryptographic operations stay unconditionally pinned to audited Rust (`RUST_TCB_PINNED_METHODS` + App Lock & `.mdenc` guards + fail-closed `delegate_rust_ffi` / `HostCryptoRequired` / `HostTlsRequired`).
2. **Shipped Tauri v2 + React 19 UI (`src-tauri/` shell chrome, `web/`, `src-tauri/plugins/brulion-android/` Kotlin):** Retained as the active shipping shell per the `2026-12-31` decision (`docs/DECISIONS.md`).
3. **External Native Runtimes & OS Bridges:** `wasmi` host runtime (`brulion-wasm-plugins`), Whisper/Sherpa ONNX STT inference, PTY/OS process spawning (`portable-pty`), OS keystore/tray/filesystem watchers, and platform WebView bindings remain host-side in Rust/Kotlin. *(Luau / `mlua` was removed completely in Stage 2, PR #1357.)*
4. **Incremental Contract-Exact Tauri Cutover:** Additional RPCs in `src-tauri/src/blood_engine.rs` migrate strictly once their wire DTOs match `web/src/rpc/protocol.generated.ts` 1:1 with zero `Shadow`-mode mismatches.

---

## 7. Reproducing All Checks

```bash
export PATH="$HOME/.local/blood:$PATH"

# 1. Typecheck, lint (0 findings), and run all 352 workspace tests (Theorems 1–40)
(cd blood && blood --all-errors check && blood lint && blood test --show-output)

# 2. Verify zero std.crypto imports across all 38 workspace packages & 1:1 host command parity
rg -n "std\.crypto" blood/packages/
python3 tests/scripts/tst_blood_host_parity.py

# 3. Build all 4 pure-Blood built-in WASM plugins & run live Node v22 E2E (541 assertions)
./blood/scripts/build-blood-plugins.sh

# 4. Build & run live C11 cdylib (libbrulion_blood.so) + staticlib (libbrulion_blood.a) + brulion_ffi.h compat tests (531 + 531 assertions)
./blood/scripts/test-cabi.sh

# 5. Build libbrulion_blood.{so,a} & verify src-tauri integration (12 live RPCs + live Rust wasmi 2.0.5 check, dylib & static)
./blood/scripts/test-tauri-blood.sh
(cd src-tauri && BRULION_BLOOD_LINK_KIND=static cargo test --locked --features blood-engine --lib blood_engine::)

# 6. Build real Linux Tauri v2 desktop binary with Blood and run all 8 desktop E2E suites (34/34 PASS) under Xvfb
npm --prefix web ci && npm --prefix web run build
(cd src-tauri && cargo build --locked --bin brulion --features tauri/custom-protocol,blood-engine)
./scripts/desktop-test.sh --app src-tauri/target/debug/brulion -- \
  blood-engine.test.mjs dates.test.mjs encrypted-notes.test.mjs html-paste.test.mjs \
  import-export.test.mjs input-rules.test.mjs writing-help.test.mjs remote-control.test.mjs

# 7. Build freestanding Browser WASM (brulion-blood.wasm, 986.4 KiB gzip-9, 0 imports) & run live Node 22 E2E (98 assertions)
./blood/scripts/build-wasm.sh

# 8. Build & run live 4-platform native shell verifications (Linux GTK4 C11, Apple SwiftUI header, Android JNI/JVM, Windows .NET 10 P/Invoke)
./blood/scripts/test-native-shells.sh

# 9. Build audited Rust libbrulion_platform_ffi.so and run live Blood -> Rust E2EE tests + Theorem 17 (4/4 tests, 4 mutation gates)
./blood/scripts/test-ffi-bridge.sh

# 10. Run all 32 statistical micro-benchmarks (-O3, 15 samples)
(cd blood && blood bench --samples 15)

# 11. Build standalone native CLI (-Oz --lto=thin: 7.69 MiB) & C11 shared library (-Oz --lto=thin: 3.45 MiB, libc only)
(cd blood && blood build brulion_cli.main --opt=z --lto=thin -o ./brulion-blood)
(cd blood && blood build brulion_cabi --emit cdylib --opt=z --lto=thin -o ./libbrulion_blood.so)
```
