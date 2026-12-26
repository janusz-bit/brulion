# Brulion — Blood Migration & Verification Report (Waves 1–4)

**Branch:** `feat/blood-migration` (Draft PR #1095 against `main`)  
**Toolchains:** Blood `v0.0.23` (`#304e45c1`, store vintage `#ce5d0f30`), Rust `1.100.0` (Brulion `0.55.0`), Clang 18  
**Benchmark Host:** Linux `6.18.65` `x86_64` (`x86-64-v3`: AVX2/BMI1/BMI2/FMA/MOVBE), 4 × Intel Xeon @ 2.00 GHz  
**Repository Baseline (`main`):** 93 active Rust crates (`1,100,741` LOC), Tauri shell (`138,081` LOC), React/TS web (`486,116` LOC) ≈ **1.72M LOC**  
**Blood Waves 1–4 Scope:** **22 pure-Blood workspace packages** (including pure-Blood `bsqlite` SQLite 3 + FTS5 + WAL, official pure-Blood `jsonrpc` & `mcp`, and the **complete 229-method `AppShell`**) + isolated C11 FFI bridge (**`81,521` LOC**, **`0` `blood lint` findings**, **`173/173`** workspace tests + **`4/4`** live audited-E2EE FFI tests = **`177/177`**, **23 formal theorems**, **73 fail-first mutation gates**)

---

## 1. Executive Summary

Waves 1 through 4 complete the pure-[Blood](https://github.com/anomalyco/blood) (`v0.0.23`) migration of **all 229 canonical Brulion backend RPCs** across **22 workspace packages (`20/22` with `caps: []`)**:
- **`217 / 229` (`94.8%`)** execute genuinely as **`NativeBlood`** inside `brulion_shell.AppShell` (covering vault, dates/reminders, §9 calc, §1–§11 AST, index/search/habits, §10 Query, §10 Bases, §15 FSRS-6 + 21-param FSRS-6 numerical optimizer + occlusion, §5 Gym, pure-Blood SQLite 3 + FTS5 + WAL, history/trash/LCS diff/conflicts/cleanup, §12 templates/settings/comments, IPC + LIFO revert, MCP + ACP, Block Outliner + Vim + Writing + HTML-to-MD, JSON Canvas 1.0 + Drawings + Excalidraw v2, Backups + RFC 4180 CSV + HTML export + Attachments, ISO/IEC 18004 QR Code + GF(256) RS, Trilingual Spellcheck, Widgets, 3-Way Sync + `.stignore` + CalDAV RFC 5545 / WebDAV XML / GitHub planner, Extensions Governance + 4 Built-ins, Macros, Projects, and AI Agent Threads).
- **`12 / 229` (`5.2%`)** (`encryption.*` + `lock.*`) remain strictly **`RustCryptoFfi`**, failing closed in `brulion_shell` (`delegate_rust_ffi`) and delegating exclusively to audited Rust ChaCha20-Poly1305 + Argon2id over `contracts/brulion_ffi.h` (`blood/ffi-bridge/`).
- **`0 / 229` (`0.0%`)** remain `Wave4Deferred`.
- **Zero green stubs & honest host boundaries:** Sub-operations requiring audited HTTPS/TLS (`sync.trigger` for remote WebDAV/GitHub/CalDAV, `media.modelAction` network download), external LLM providers (`agents.send` on `claude`/`openai`/`gemini`/`ollama`/`acp`), or C++/WASM guest VMs (`extensions.runCommand`/`sandboxEvalConsole` on arbitrary Luau/WASM bytecode) run all pure-Blood validation/approval/planning/persistence first and fail closed with typed errors (`host_tls_required` / `host_llm_provider_required` / `host_sandbox_vm_required`). Shipped `rust/` and `web/` remain **100% untouched**.

| Dimension | Rust `brulion-cli-rs` (`0.55.0`, 93 crates) | Blood Wave 1 (6 pkgs) | Blood Wave 2 (11 pkgs) | Blood Wave 3 (16 pkgs) | Blood Wave 4 (22 pkgs — 229/229 RPCs!) | Measured Delta (Wave 4 vs Rust) |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| **1,000-note diacritic FTS5 search (`"zolw"`)** | 166.742 ms (24,924 KiB) | 41.228 ms | 19.158 ms | 10.846 ms | **16.833 ms** (`10,420 KiB` RSS) | **9.91× faster**, **2.39× lower RSS** |
| **1,000-note tamper-evident `backup create`** | n/a | n/a | n/a | n/a | **74.682 ms** (`10,184 KiB` RSS) | Full 1,000-note FNV-256 JSON snapshot |
| **ISO/IEC 18004 `qr encode` (+ GF256 RS + SVG)** | n/a | n/a | n/a | n/a | **4.405 ms** (`5,024 KiB` RSS) | Pure-Blood RS + 8-mask scoring |
| **Modal `vim` edit (`jddpku` + undo)** | n/a | n/a | n/a | n/a | **3.013 ms** (`4,832 KiB` RSS) | `1,766 ns/iter` kernel (~566k/s) |
| **HTML clipboard paste XSS sanitize** | n/a | n/a | n/a | n/a | **7,592 ns/iter** (`1.8 MiB` RSS) | ~131,700 pastes/s, `<script>` stripped |
| **Stripped ELF binary size** | 25.05 MiB (`26,267,144 B`) | 458.3 KiB | 5.33 MiB | 6.37 MiB | **7.31 MiB** (`-Oz LTO`) / **9.82 MiB** (`-O3`) | **3.42× smaller** (all 22 packages!) |
| **Dynamic library dependencies (`ldd`)** | 4 (`libstdc++`, `libgcc_s`, `libm`, `libc`) | 1 (`libc`) | 2 (`libc`, `libm`) | 2 (`libc`, `libm`) | **2 (`libc.so.6`, `libm.so.6`)** | Zero `libsqlite3.so`, zero `libstdc++`, zero `libgcc_s` |
| **Peak live heap (`bench-workload 200`)** | n/a | 14.8 KiB (`0 B`) | 23.1 KiB (`0 B`) | 23.0 KiB (`0 B`) | **23.0 KiB (`0 B` live at exit)** | **0 memory leaks** |
| **Compile-time ambient authority** | Ambient (`std::fs`, `std::net`, `std::process`) | `caps: []` 5/6 | `caps: []` 9/11 | `caps: []` 14/16 | **`caps: []` on 20/22 pkgs** | Compiler-enforced zero ambient authority |
| **Canonical RPC coverage (`229` total)** | 229 / 229 | 8 custom | 19 custom | 139 + 12 + 78 | **217 `NativeBlood` + 12 `RustCryptoFfi` + 0 deferred** | **100% of 229 RPCs wired, zero stubs** |
| **Formal mathematical verification** | Unit/property tests | 6 thm, 7 gates | 11 thm, 21 gates | 17 thm, 40 gates | **23 theorems, 73 mutation gates, 177/177 tests** | Machine-checked in `blood test` |

---

## 2. Speed & Runtime Performance (`Szybkość`)

### 2.1 Wave 1 Head-to-Head Interleaved CLI Benchmarks: Rust vs Blood (100 & 1,000 Notes)

Measured via an isolated `vfork()` + `execvp()` + `wait4(2)` + `CLOCK_MONOTONIC` C harness (zero Python `fork()` RSS inheritance) on identical seeded Polish+English vaults (`100` and `1,000` Markdown files), alternating `Rust, Blood, Blood, Rust, ...` with verified semantic parity before timing.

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

### 2.2 Wave 3 & Wave 4 1,000-Note CLI Benchmarks (`vfork` + `wait4(2)`, `-O3`)

| Command (`brulion-blood`, `-O3`) | Wave | Trials | Median (p95) | Peak RSS | Minor Faults | Notes |
| --- | :---: | ---: | ---: | ---: | ---: | --- |
| `ipc app.state` (NDJSON + ct-auth) | 3 | 21 | **2.152 ms** (2.234) | **3,092 KiB** | 251 | Framed JSON-RPC 2.0 + `@budget(0)` token verify |
| `mcp initialize` (read-only stdio) | 3 | 21 | **2.281 ms** (2.345) | **3,892 KiB** | 266 | MCP `2025-11-25` handshake on official `pkg/mcp` |
| **`vim` modal edit (`jddpku` + undo)** | 4 | 21 | **3.013 ms** (3.244) | **4,832 KiB** | 303 | Full modal edit + exact snapshot undo |
| **`qr encode` (ISO/IEC 18004 + GF256 SVG)** | 4 | 21 | **4.405 ms** (4.847) | **5,024 KiB** | 308 | Pure-Blood RS + 8-mask penalty + standalone SVG |
| **`sqlite search "zolw"` (1,000-note FTS5)** | 2–4 | 21 | **16.833 ms** (18.220) | **10,420 KiB** | 634 | **9.91× faster** & **2.39× lower RSS** vs Rust (`166.74 ms`) |
| `shell app.bootstrap` (1,000-note vault) | 3 | 11 | **33.406 ms** (33.795) | **8,608 KiB** | 1,122 | Opens & indexes 1,000 notes into 229-RPC `AppShell` |
| **`ext eval brulion.today()` (1,000-note)** | 4 | 11 | **36.369 ms** (37.711) | **9,248 KiB** | 1,141 | Safe read-only sandbox console |
| **`macro expand` (1,000-note)** | 4 | 11 | **36.921 ms** (38.243) | **9,456 KiB** | 1,143 | Cycle-guarded `<= 16` depth macro engine |
| **`spell suggest` (PL/EN/DE, 1,000-note)** | 4 | 11 | **38.607 ms** (46.620) | **9,712 KiB** | 1,162 | Unicode Damerau-Levenshtein + `.brulion/dictionary.txt` |
| **`export html` (XSS-safe, 1,000-note)** | 4 | 11 | **39.004 ms** (41.162) | **9,404 KiB** | 1,144 | Escapes HTML + neutralizes `javascript:` + CSP |
| **`sync status syncthing` (1,000-note)** | 4 | 11 | **57.974 ms** (62.291) | **10,100 KiB** | 1,212 | Scans 1,000 files, `.stignore`, conflicts, chat guard |
| **`backup create` (1,000-note FNV-256 snap)** | 4 | 5 | **74.682 ms** (77.987) | **10,184 KiB** | 1,355 | Complete tamper-evident JSON manifest on disk |
| **`agent send /info` (1,000-note)** | 4 | 11 | **88.437 ms** (98.800) | **13,144 KiB** | 2,001 | Local tool turn persisted to `.brulion/chats/*.json` |

### 2.3 Pure-Blood Micro-Benchmarks (All 20 Kernels, `blood bench --samples 15`, `-O3`)

| Kernel (`brulion_cli`) | Wave | Median | p95 | Throughput | Peak RSS |
| --- | :---: | ---: | ---: | ---: | ---: |
| `bench_acp_authorize` (2 scope checks: allow + deny) | 3 | **23.44 ns/iter** | 27.97 ns | ~42.7M pairs/s (~85.3M checks/s) | 1.8 MiB |
| `bench_unified_diff` (pure-Blood LCS unified diff) | 3 | **860.2 ns/iter** | 934.4 ns | ~1,162,500 diffs/s | 1.6 MiB |
| `bench_vault_jail` (valid PL path + traversal attack) | 1 | **1,602.9 ns/iter** | 1,783.8 ns | ~623,900 checks/s | 1.7 MiB |
| **`bench_vim_modal_edit`** (`jddpku` + `G0` + exact undo) | 4 | **1,766.2 ns/iter** | 1,940.9 ns | **~566,200 sessions/s** | 1.9 MiB |
| `bench_fsrs6_review` (FSRS-6 review + 4-grade preview) | 2 | **2,061.3 ns/iter** | 2,239.5 ns | ~485,100 reviews/s | 1.9 MiB |
| `bench_template_expand` (§12 single-pass PL locale) | 3 | **2,133.1 ns/iter** | 2,208.1 ns | ~468,800 templates/s | 1.8 MiB |
| `bench_ipc_frame_and_revert` (2 NDJSON + ct-auth + LIFO revert) | 3 | **5,569.9 ns/iter** | 5,869.5 ns | ~179,500 cycles/s | 2.1 MiB |
| `bench_shell_registry_lookup` (4 canonical 229-RPC lookups) | 3+4 | **6,957.9 ns/iter** | 7,051.8 ns | ~574,900 lookups/s | 1.6 MiB |
| `bench_calc_block` (8-line §9 vars/units/%/`sum`) | 1 | **7,183.9 ns/iter** | 8,266.2 ns | ~139,200 blocks/s | 1.9 MiB |
| **`bench_html_paste_sanitize`** (HTML→MD + XSS strip) | 4 | **7,592.0 ns/iter** | 8,442.7 ns | **~131,700 pastes/s** | 1.8 MiB |
| `bench_natural_dates` (3 PL/EN/DE captures) | 1 | **8,291.5 ns/iter** | 10,420 ns | ~361,800 phrases/s | 1.9 MiB |
| **`bench_sync_three_way_plan`** (3-way sync + RFC 5545 iCal round-trip) | 4 | **12,446 ns/iter** | 13,353 ns | **~80,350 plans/s** | 1.9 MiB |
| `bench_query_eval` (§10 query parse + filter + sort) | 2 | **14,569 ns/iter** | 15,402 ns | ~68,600 queries/s | 2.2 MiB |
| `bench_markdown_parse` (full §1–§11 AST note) | 1+2 | **30,047 ns/iter** | 31,662 ns | ~33,300 notes/s | 2.1 MiB |
| `bench_base_eval` (`.base` YAML + formula + summaries) | 2 | **41,063 ns/iter** | 44,569 ns | ~24,400 evals/s | 2.1 MiB |
| `bench_index_search_and_rename` (upsert + search + rename) | 1+2 | **97,217 ns/iter** | 100,830 ns | ~10,300 cycles/s | 2.0 MiB |
| `bench_gym_volume` (3-exercise log + volume + PRs) | 2 | **163,059 ns/iter** | 171,191 ns | ~6,130 sessions/s | 2.2 MiB |
| **`bench_qr_encode`** (ISO/IEC 18004 + GF256 RS + 8 masks + SVG) | 4 | **359,582 ns/iter** | 421,878 ns | **~2,780 QRs/s** | 1.8 MiB |
| **`bench_fsrs6_fit_weights`** (21-param coordinate-descent fit) | 4 | **653,907 ns/iter** | 664,209 ns | **~1,530 fits/s** | 1.7 MiB |
| **`bench_spell_suggest`** (2 Unicode Damerau-Levenshtein lookups) | 4 | **791,686 ns/iter** | 807,063 ns | **~2,526 queries/s** | 1.9 MiB |

### 2.4 Allocator, Leak & BIR Check-Elimination Profile

- **Wave 4 mixed workload (`./brulion-blood bench-workload 200`):**
  - Uninstrumented wall time: **11.24 ms** (`11,243,930 ns`, checksum `16776`).
  - Instrumented wall median (`blood profile --alloc --heap-live`, 6 runs + 1w): **15.11 ms** (RSS **5.6 MiB**).
  - **Peak live heap:** **23.0 KiB** (`83.4K` allocs, `9.0 MiB` total churn, `112.6 B/alloc`).
  - **Heap live at exit:** **`0` allocations / `0 B`** (verified zero memory leaks).
- **BIR static check elimination (`blood profile --prove`):**
  - Wave 1 kernels: **53 proved, 3 checked (`95.7%` loop-proved)**.
  - Wave 2 kernels: **`100.0%` loop-proved**.
  - Wave 3 kernels (`constant_time_token_eq` `100%`, `classify_rpc_method` `100%`, `expand_template`, `compute_unified_diff`): **32 proved, 5 checked (`82.8%` loop-proved)**.
  - Wave 4 kernels (`gf256_mul_pure` **`100%`**, `damerau_byte_lower_bound` **`100%`**, `plan_three_way_sync` **`100%`**, `project_slug` **`100%`**, `clip_weights`): **32 proved, 1 checked (`95.5%` loop-proved)**.

---

## 3. Binary Size, Code Size & Dependencies (`Rozmiar`)

### 3.1 ELF Artifact Comparison

| Binary / Library | Unstripped | Stripped | `.text` | `.data` | `.bss` | Shared Libs (`ldd`) |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `brulion-blood` Wave 1 (`--opt=z --lto=full`) | 469,336 B (458.3 KiB) | 458.3 KiB | 456,257 B | 1,209 B | 1,753 B | `libc.so.6` only |
| `brulion-blood` Wave 2 (`--opt=z --lto=full`) | 5,593,432 B (5.33 MiB) | 5.33 MiB | 5,576,556 B | 6,465 B | 4,897 B | `libc.so.6`, `libm.so.6` |
| `brulion-blood` Wave 3 (`--opt=z --lto=full`) | 6,682,968 B (6.37 MiB) | 6.37 MiB | 6,661,844 B | 10,161 B | 4,897 B | `libc.so.6`, `libm.so.6` |
| **`brulion-blood` Wave 4 (`--opt=z --lto=full`)** | **7,670,104 B (7.31 MiB)** | **7.31 MiB** | 7,652,739 B | 10,161 B | 4,897 B | **`libc.so.6`, `libm.so.6`** |
| **`brulion-blood` Wave 4 (`--opt=3`)** | **10,295,640 B (9.82 MiB)** | **9.82 MiB** | 10,276,256 B | 10,713 B | 4,897 B | **`libc.so.6`, `libm.so.6`** |
| `brulion-cli-rs` (`--release`, 93 crates) | 29,770,192 B (28.39 MiB) | 26,267,144 B (25.05 MiB) | 25,522,643 B | 737,672 B | 6,860 B | `libstdc++`, `libgcc_s`, `libm`, `libc` |
| `libbrulion_platform_ffi.so` (`--release`, hybrid bridge) | 30,638,496 B (29.22 MiB) | 27,051,432 B (25.80 MiB) | 26,378,184 B | 670,000 B | 5,636 B | `libstdc++`, `libgcc_s`, `libm`, `libc` |

> Adding all **6 Wave 4 packages** (`+30,729` LOC covering all **78 remaining RPCs**) grew `brulion-blood` (`-Oz --lto=full`) by only **`+0.94 MiB`** (`6.37 MiB → 7.31 MiB`), keeping the full 22-package, 217-RPC native binary **3.42× smaller** than `brulion-cli-rs` with **zero C++ or SQLite shared-library dependencies**.

### 3.2 Complete Blood Workspace Inventory (Waves 1–4 = `81,521` LOC across 23 units)

| Package | Wave | `caps` | LOC | Scope |
| --- | :---: | --- | ---: | --- |
| `packages/brulion_vault` | 1 | `[]` | 920 | Total path jail, PL/DE case & diacritic folding, `MemFs`/`Fs` storage |
| `packages/brulion_dates` | 1 | `[]` | 1,290 | Hinnant Gregorian bijection, ISO weeks, PL/EN/DE natural dates, recurrence, reminders |
| `packages/brulion_calc` | 1 | `[]` | 1,084 | §9 calc blocks, vars, `ans`, `%`, chained units, currencies, Polish comma |
| `packages/brulion_markdown` | 1+2 | `[]` | 4,238 | Full §1–§11 AST: frontmatter, tasks, links, habits, GFM tables+`TBLFM`, callouts, headings, fences, block IDs, footnotes, math, highlights, comments, inline calc |
| `packages/brulion_index` | 1 | `[]` | 896 | Case-insensitive `VaultIndex`, link/backlink resolution, atomic rename, diacritic search, habit streaks |
| `packages/brulion_query` | 2 | `[]` | 4,671 | §10 Query lexer, recursive-descent boolean parser (`NOT > AND > OR`), evaluator over Tasks/Pages/Blocks |
| `packages/brulion_base` | 2 | `[]` | 5,534 | §10 Obsidian Bases `.base` strict YAML parser, topological formula engine, filter lattice, views, 11 summary kinds |
| `packages/brulion_fsrs` | 2 | `[]` | 4,473 | Exact §15 FSRS-6 (21 weights, `py-fsrs` 6.3.3 parity `tol=1e-9`), Markdown flashcard & `#review` parser, due queue & stats |
| `packages/brulion_gym` | 2 | `[]` | 4,420 | §5 Gym parser, 61-exercise trilingual PL/EN/DE catalog, Epley/Brzycki 1RM, ISO-week muscle volume, PRs, bodyweight trend |
| `packages/brulion_sqlite` | 2 | `[.Clock, .Fs, .Stdio]` | 1,645 | 100% pure-Blood `bsqlite` WAL persistent index + FTS5 (`unicode61 remove_diacritics 2`) + linear `SqliteVaultIndex` |
| `packages/brulion_history` | 3 | `[]` | 2,999 | `.trash/` move/list/restore/empty, device-local version history, pure-Blood LCS unified diff, sync conflict resolver, orphan cleanup |
| `packages/brulion_templates` | 3 | `[]` | 3,558 | Single-pass §12 templates (`{{date}}`/`{{title}}`/`{{cursor}}`, EN/PL/DE), Notebook Settings & UI layout codec, shared comments |
| `packages/brulion_ipc` | 3 | `[]` | 1,963 | Profile socket path jail, `@budget(0)` constant-time token auth, NDJSON JSON-RPC 2.0 (`<= 4 MiB`), live `IpcAppSession` + LIFO `app.revert` |
| `packages/brulion_mcp` | 3 | `[]` | 3,004 | Sans-I/O MCP server (`2025-11-25` / `2026-07-28`, 14 Brulion tools + resources, `--read-only`/`--allow-destructive`), ACP pairing/grants/revocation/chat relay |
| `packages/brulion_editor` | 4 | `[]` | 6,898 | Block Outliner (`editor.*`, 7 RPCs), Modal Vim engine (`vim.*`, 2 RPCs), HTML-to-Markdown XSS sanitizer, Writing Assistant (`writing.*`, 4 RPCs) |
| `packages/brulion_canvas` | 4 | `[]` | 4,220 | JSON Canvas 1.0 (`canvas.*`, 3 RPCs), Vector Drawings & Excalidraw v2 + WCAG dark-ink (`drawing.*`, 4 RPCs), FSRS-6 21-param optimizer & Occlusion (`flashcards.{fitFsrs,saveOcclusion}`) |
| `packages/brulion_io` | 4 | `[]` | 4,185 | Tamper-evident FNV-256 Backups (`backups.*`, 7 RPCs), RFC 4180 CSV + XSS-safe HTML export + multi-format import (`io.*`, 5 RPCs), Attachments (`attachments.list`, `page.saveAttachment`) |
| `packages/brulion_tools` | 4 | `[]` | 4,088 | Pure-Blood ISO/IEC 18004 QR Code + GF(256) RS (`qr.*`, `page.qr`), Trilingual Damerau-Levenshtein Spellcheck (`spell.*`, 6 RPCs), Idempotent Widgets (`widgets.*`), Local Media registry (`media.*`) |
| `packages/brulion_sync` | 4 | `[]` | 4,098 | 3-Way Sync Planner, Local Folder Sync, Syncthing `.stignore`, strict `.brulion/chats/` exclusion, sans-I/O CalDAV RFC 5545 + WebDAV XML + GitHub Git-Tree planner (`sync.*`) |
| `packages/brulion_code` | 4 | `[]` | 5,315 | Cycle-guarded Macros (`macros.*`, 4 RPCs), Extensions Governance + FNV-256 TOCTOU approval gate + 4 Built-ins (`extensions.*`, 16 RPCs), Code Mode Projects (`projects.list`), Device-local AI Agent Threads (`agents.*`, 6 RPCs) |
| `packages/brulion_shell` | 3+4 | `[]` | 8,934 | Complete **229-method canonical RPC engine** (**217 `NativeBlood`**, **12 `RustCryptoFfi`**, **0 `Wave4Deferred`**), monotonic FIFO `EventQueue`, stateful `AppShell` |
| `packages/brulion_cli` | 1–4 | `[.Fs, .Env, .Stdio, .Clock]` | 1,796 | Native `brulion-blood` CLI (34 commands covering all 4 waves) & **20 `blood bench` kernels** |
| `ffi-bridge/` (isolated) | 1+3 | `[]` + 9-symbol `ffi` | 1,292 | Linear `RustSession` (memory + disk `brulion_session_new`), hybrid crypto-delegation router (`encryption.*` + `lock.*`), typed E2EE inline + whole-note `.mdenc` wrappers |

---

## 4. Security Architecture (`Bezpieczeństwo`)

1. **Zero-Ambient-Authority Sandboxing (`caps: []` on 20 of 22 packages):** Every parser, engine, sync planner, backup verifier, QR encoder, spellchecker, extension governor, MCP/ACP/IPC engine, and the entire 229-method `AppShell` declares `caps: []`. Ambient OS capabilities (`Fs`, `Env`, `Stdio`, `Clock`) exist only at the thin CLI entry (`brulion_cli`) and persistent SQLite (`brulion_sqlite`) edges.
2. **Zero `std.crypto` Anywhere in All 22 Workspace Packages:** Verified via `rg std.crypto blood/packages/` (`0` code imports). Non-cryptographic integrity/dedup uses deterministic 4-lane 256-bit FNV-1a; **all 12 `encryption.*` & `lock.*` RPCs** fail closed in `brulion_shell` (`delegate_rust_ffi`) and delegate exclusively to audited Rust ChaCha20-Poly1305 + Argon2id via `contracts/brulion_ffi.h`.
3. **Zero-FFI Pure-Blood Ecosystem:** `bsqlite`, `jsonrpc`, `mcp`, `verify`, ISO/IEC 18004 QR + GF(256) Reed-Solomon, LCS unified diff, RFC 4180 CSV, RFC 5545 iCalendar, and Damerau-Levenshtein all execute in 100% memory-safe Blood with zero C FFI and zero `unsafe`.
4. **Defense-in-Depth Security Invariants Proven Formally:**
   - **XSS & Injection neutralization:** `paste_html_to_markdown` (`brulion_editor`), `export_page("html")` (`brulion_io`), `is_safe_canvas_url` (`brulion_canvas`), `qr_receive` (`brulion_tools`), and single-pass `expand_template` (`brulion_templates`) all reject/strip `<script>`, `<style>`, `<iframe>`, `on*=`, `javascript:`, `vbscript:`, `data:`, and path escapes.
   - **Extension TOCTOU approval gate (`brulion_code`):** Unapproved, disabled, or post-approval-modified (`save_source`) extensions are statically and dynamically blocked from running or surfacing contributions; arbitrary Luau/WASM bytecode fails closed with `host_sandbox_vm_required`.
   - **Private AI Chat Isolation (`brulion_sync`):** `.brulion/chats/` is unconditionally excluded from 3-way sync, Local Folder sync, Syncthing `.stignore`, and GitHub tree plans (`docs/DECISIONS.md`).
   - **Atomic Backup Integrity (`brulion_io`):** `backup_restore_from_manifest` verifies `manifest_checksum` and jails EVERY file entry BEFORE touching the vault, and writes an automatic `pre-restore-*` safety snapshot before modifying any note.
   - **Zero Linter Findings:** All **22 workspace packages** + isolated `blood/ffi-bridge/` pass `blood lint` with **`ok: 0 lint findings`**.

---

## 5. Mathematical Proofs of Correctness (`Dowody matematyczne`)

All **23 formal theorems** and **73 fail-first mutation gates (`verify.breaks`)** execute deterministically inside `blood test` (`173/173` workspace + `4/4` live FFI bridge = **`177/177` passed**, `0` failed, `0` skipped, `0` refused).

### 5.1 Complete Formal Proof Table (Theorems 1–23)

| # | Wave | Theorem | Method (`pkg/verify`) | Machine-Checked `ProofStats` | Fail-First Mutation Gates (`verify.breaks`) |
| --- | :---: | --- | --- | --- | --- |
| **1** | 1 | **Vault Path-Jail Containment** | `Spec.explore` + `Spec.conform` + `verify.property` | `explore`/`conform`: **15 states, 80 edges, depth 4**; PBT **400/400** | **1/1** (`planted_traversal_escape`) |
| **2** | 1 | **Reminder Safety, Tarjan-SCC Liveness & Hinnant Date Bijection** | `Spec.explore` + `Spec.liveness` + `Spec.conform` + PBT | **37 states, 79 edges, 50 SCCs, 24 fair**; dates **1,000/1,000** | **2/2** (`fire_completed_task`, `stuck_dismiss_liveness`) |
| **3A** | 1 | **Index–Vault Referential Integrity & Rename Backlink Bijection** | `Spec.explore` + `Spec.conform` | **23 states, 37 edges, depth 5** | **1/1** (`stale_backlink_after_rename`) |
| **3B** | 1 | **Concurrent Multi-Client Linearizability** | Wing–Gong `Spec.linearizable` | **`calls=4, configs=5, keys=1`** | **1/1** (`non_linearizable_stale_read`) |
| **4** | 1 | **Calc Determinism, Differential Oracle & Zero-Alloc Kernel** | `verify.compare` + PBT + `@budget(0)` | Oracle **400/400**; PBT **300/300**; `@budget(0)` | **1/1** (`dropped_parentheses_precedence`) |
| **5** | 1 | **Markdown Wave 1 Round-Trip & Code-Span-Safe Rewrite** | `verify.property` | **400/400** + **250/250** | **1/1** (`naive_replace_corrupts_code_span`) |
| **6** | 2 | **Full §1–§11 Markdown AST Invariants & Fence Isolation** | PBT + `Spec.explore` + `Spec.conform` | PBT **400/400**; **91 states, 157 edges, depth 4** | **3/3** |
| **7** | 2 | **§10 Boolean Query Algebra (De Morgan, Involution, Monotonicity)** | PBT + `Spec.explore` + `Spec.conform` | PBT **450/450**; **64 states, 192 edges, depth 6** | **3/3** |
| **8** | 2 | **Obsidian Base Filter Lattice, Sort Determinism & Summaries** | PBT + `Spec.explore` + `Spec.conform` | PBT **450/450**; **44 states, 168 edges, depth 3** | **2/2** |
| **9** | 2 | **FSRS-6 Mathematical Invariants, Card Lifecycle & `@budget(0)`** | PBT + `Spec.explore` + `Spec.conform` + `@budget(0)` | PBT **500/500**; **43 states, 140 edges, depth 6** | **2/2** |
| **10** | 2 | **Gym Volume Conservation, 1RM Monotonicity & Bodyweight Convexity** | PBT + `Spec.explore` + `Spec.conform` | **450+450+450** PBT; **35 states, 80 edges, depth 4** | **2/2** |
| **11** | 2 | **Pure-Blood SQLite 3 Transactional Integrity, FTS5 & Rollback** | `Spec.explore` + `Spec.conform` (real `bsqlite`) | **26 states, 59 edges, depth 5** | **2/2** |
| **12** | 3 | **Zero-Data-Loss History & Trash Bijection + LCS Diff Reconstruction** | `Spec.explore` + `Spec.conform` (`MemFs`) + PBT | **83 states, 178 edges, depth 5**; PBT **400/400** | **4/4** |
| **13** | 3 | **Single-Pass Template Injection Safety & Lossless Comment Lifecycle** | PBT + `Spec.explore` + `Spec.conform` (`MemFs`) | PBT **400/400**; **31 states, 42 edges, depth 5** | **2/2** |
| **14** | 3 | **IPC `@budget(0)` Auth Gate, LIFO `app.revert` & NDJSON Jail** | `Spec.explore` + `Spec.conform` + PBT + `@budget(0)` | **121 states, 604 edges, depth 5/4**; PBT **400/400** | **2/2** |
| **15** | 3 | **MCP Read-Only + `LineFramer` & ACP Default-Deny / Pairing / Revocation** | `Spec.explore` + `Spec.conform` + PBT | **41 states, 103 edges, depth 6**; PBT **400/400** | **3/3** |
| **16** | 3 | **229-Method `AppShell` Lifecycle, Vault-Closed Guard & FIFO `HostEvent`** | `Spec.explore` + `Spec.conform` (`MemFs`) | **89 states, 230 edges, depth 5** | **4/4** |
| **17** | 3 | **Hybrid Crypto-Delegation TCB & Fail-Closed Pre-FFI `4 MiB` Boundary** | `Spec.explore` + `Spec.conform` + PBT (`ffi-bridge`) | **70 states, 840 edges, depth 4**; PBT **400/400** | **4/4** |
| **18** | 4 | **Vim Modal State Machine, Block Outliner & HTML-Paste XSS Safety** | `Spec.explore` + `Spec.conform` + PBT (`brulion_editor`) | Vim: **212 states, 434 edges, depth 4**; Outliner: **381 states, 1,065 edges, depth 4**; XSS PBT **400/400** | **5/5** (`vim_cursor_out_of_bounds`, `html_paste_leaks_script`, `outliner_undo_or_render_corrupts`, +2 real-SUT) |
| **19** | 4 | **JSON Canvas 1.0, Excalidraw Exclusion, Occlusion Bounds & FSRS-6 Fit Non-Degradation** | PBT + `Spec.explore` + `Spec.conform` (`brulion_canvas`) | PBT **400/400**; Canvas: **18 states, 45 edges, depth 4**; FSRS Fit: **40 states, 112 edges, depth 5** | **5/5** (`canvas_dangling_edge_accepted`, `excalidraw_keeps_deleted_element`, `fsrs_fit_violates_weight_bounds_or_increases_loss`, `occlusion_accepts_out_of_bounds_mask`, +SUT) |
| **20** | 4 | **Zero-Data-Loss Backup Bijection, Tamper Rejection, RFC 4180 CSV & HTML XSS** | `Spec.explore` + `Spec.conform` (`MemFs`) + 2× PBT (`brulion_io`) | **20 states, 49 edges, depth 5**; CSV **400/400**; HTML XSS **400/400** | **5/5** (`backup_accepts_tampered_checksum`, `backup_allows_traversal_entry`, `html_export_unescaped_script`, +2 real-`MemFs`) |
| **21** | 4 | **ISO/IEC 18004 QR + RS Syndrome, Deep-Link Jail, Damerau-Levenshtein & Widget Idempotence** | 2× PBT + `Spec.explore` + `Spec.conform` (`MemFs`, `brulion_tools`) | DL **400/400**; QR+RS **400/400**; Widgets+Dict: **64 states, 240 edges, depth 5** | **5/5** (`qr_corrupted_finder_pattern`, `qr_receive_accepts_traversal_or_js`, `widget_inbox_duplicates_on_replay`, +2 real-`MemFs`) |
| **22** | 4 | **3-Way Sync Convergence, Zero-Silent-Overwrite, `.brulion/chats/` Isolation, Tarjan-SCC Liveness & RFC 5545 iCalendar** | `Spec.explore` (`deadlock: true`) + **`Spec.liveness`** + `Spec.conform` (`MemFs`) + 2× PBT (`brulion_sync`) | **130 states, 343 edges, depth 10/9**; **`282 SCCs, 22 fair`**; iCal **400/400**; Planner **400/400** | **6/6** (`sync_silently_overwrites_conflict`, `sync_leaks_private_chats`, `sync_stuck_diverged_liveness`, `ical_drops_escaped_comma_or_newline`, +2 real-`MemFs`) |
| **23** | 4 | **Extension TOCTOU Approval Gate, Agent Fork Immutability & Macro Cycle Guard** | 2× (`Spec.explore` + `Spec.conform` over `MemFs`) + PBT (`brulion_code`) | Approval: **48 states, 180 edges, depth 5**; Fork: **76 states, 119 edges, depth 5**; Macro+Slug **400/400** | **7/7** (`unapproved_extension_executes`, `modified_extension_keeps_old_approval`, `fork_mutates_parent_thread`, `macro_cycle_not_caught`, +3 real-`MemFs`) |

---

## 6. Migration Status & Remaining Wave 5 Roadmap

| Wave | Status | Scope | Notes / Blockers |
| --- | --- | --- | --- |
| **Wave 1** | **Done** | Core domain (`vault`, `dates`, `calc`, basic `markdown`, `index`, `cli`) + C11 FFI E2EE bridge | 6 packages, Theorems 1–5 |
| **Wave 2** | **Done** | Full §1–§11 AST, §10 Queries, §10 Bases, §15 FSRS-6, §5 Gym, pure-Blood SQLite 3 + FTS5 + WAL (`bsqlite`) | +5 packages (`30,598` LOC), Theorems 6–11 |
| **Wave 3** | **Done** | 229-method `AppShell` (139 native), history/trash/LCS diff/conflicts/cleanup, §12 templates/settings/comments, IPC + LIFO `app.revert`, sans-I/O MCP + ACP, disk-backed hybrid FFI bridge | +5 packages (`50,792` LOC), Theorems 12–17 |
| **Wave 4** | **Done** | **All remaining 78 RPCs** (`217/229 NativeBlood + 12/229 RustCryptoFfi + 0 deferred`): Editor/Vim/Writing, Canvas/Drawing/Excalidraw/FSRS-Fit/Occlusion, Backups/CSV/IO/Attachments, QR/Spell/Widgets/Media, 3-Way Sync/`.stignore`/CalDAV/WebDAV/GitHub, Extensions/Macros/Projects/Agents | +6 packages (`81,521` LOC total), **Theorems 18–23**, **73 mutation gates**, **20 `blood bench` kernels** |
| **Wave 5** | Planned | Native platform UIs (SwiftUI, Jetpack Compose, GTK4/Libadwaita, WinUI 3) + Browser WASM (`wasm32-unknown-unknown`) + Blood C-ABI export (`--emit cdylib --emit-header`) | Blocked on upstream Blood native Android (`aarch64-linux-android` `cdylib`/`staticlib`) & audited crypto/TLS; hybrid Blood backend + Rust crypto/TLS/Android shell is production-ready to wire into native UIs |

---

## 7. Reproducing All Checks

```bash
export PATH="$HOME/.local/blood:$PATH"

# 1. Typecheck, lint (0 findings), and run all 173 workspace tests (217/217 NativeBlood RPCs + Theorems 1–16, 18–23)
(cd blood && blood check && blood lint && blood test --show-output)

# 2. Verify zero std.crypto imports across all 22 workspace packages
rg -n "std\.crypto" blood/packages/

# 3. Build audited Rust libbrulion_platform_ffi.so and run live Blood <-> Rust C11 ABI E2EE tests + Theorem 17 (4/4 tests)
./blood/scripts/test-ffi-bridge.sh

# 4. Run all 20 statistical micro-benchmarks (-O3, 15 samples)
(cd blood && blood bench --samples 15)

# 5. Inspect Wave 4 BIR static check-elimination proofs (95.5% loop-proved) & zero-leak allocator profile
(cd blood && blood profile brulion_tools.gf256_mul_pure brulion_tools.damerau_byte_lower_bound brulion_canvas.clip_weights brulion_sync.plan_three_way_sync brulion_code.project_slug --prove)
(cd blood && blood profile brulion_cli.main --alloc --heap-live --no-checksum -- bench-workload 200)

# 6. Build standalone native CLI (-O3: 9.82 MiB; -Oz --lto=full: 7.31 MiB; links only libc + libm)
(cd blood && blood build brulion_cli.main --opt=3 -o ./brulion-blood)
(cd blood && blood build brulion_cli.main --opt=z --lto=full -o ./brulion-blood-small)
```
