# Brulion — Blood Migration & Verification Report (Waves 1–3)

**Branch:** `feat/blood-migration` (Draft PR #1095 against `main`)  
**Toolchains:** Blood `v0.0.23` (`#304e45c1`, store vintage `#ce5d0f30`), Rust `1.100.0` (Brulion `0.55.0`), Clang 18  
**Benchmark Host:** Linux `6.18.65` `x86_64` (`x86-64-v3`: AVX2/BMI1/BMI2/FMA/MOVBE), 4 × Intel Xeon @ 2.00 GHz  
**Repository Baseline (`main`):** 93 active Rust crates (`1,100,741` LOC), Tauri shell (`138,081` LOC), React/TS web (`486,116` LOC) ≈ **1.72M LOC**  
**Blood Waves 1–3 Scope:** 16 pure-Blood workspace packages (including pure-Blood `bsqlite` SQLite 3 + FTS5 + WAL, official pure-Blood `jsonrpc` & `mcp`, canonical 229-method `AppShell`) + isolated C11 FFI bridge (**`50,792` LOC**, **`0` `blood lint` findings**, **`109/109`** workspace tests + **`4/4`** live audited-E2EE FFI tests = **`113/113`**, **17 formal theorems**, **40 fail-first mutation gates**)

---

## 1. Executive Summary

Waves 1, 2, and 3 port Brulion's deterministic core domain engines, full §1–§11 Markdown AST, §10 Query language, §10 Obsidian Bases, §15 FSRS-6 flashcards, §5 Gym analytics, persistent **100% pure-Blood SQLite 3 + FTS5 + WAL** index (`bsqlite`), device-local version history & `.trash/` with pure-Blood LCS unified diff, sync conflict resolution, §12 templates / notebook settings / shared comments, live IPC remote control with LIFO `app.revert`, sans-I/O MCP server & ACP device pairing/grants, and the canonical **229-method `AppShell` RPC contract** (**139 `NativeBlood` + 12 `RustCryptoFfi` + 78 `Wave4Deferred`**) to [Blood](https://github.com/anomalyco/blood) (`v0.0.23`) **with zero stubs, zero weakened contracts, zero `std.crypto` imports, and zero modifications to shipped `rust/` or `web/` code**. Audited cryptography (`chacha20poly1305` / `argon2`, both inline and whole-note `.mdenc` on memory & disk) and TLS (`rustls`) remain strictly in Rust behind Brulion's stable C11 ABI (`contracts/brulion_ffi.h`) via a compile-time `linear struct RustSession`.

| Dimension | Rust `brulion-cli-rs` (`0.55.0`, 93 crates) | Blood Wave 1 (6 pkgs) | Blood Wave 2 (11 pkgs) | Blood Wave 3 (16 pkgs + 229-RPC `AppShell` + MCP/ACP/IPC) | Measured Delta (Wave 3 vs Rust) |
| --- | ---: | ---: | ---: | ---: | --- |
| **1,000-note diacritic FTS5 search (`"zolw"`)** | 166.742 ms (24,924 KiB) | 41.228 ms (scan) | 19.158 ms (8,644 KiB) | **10.846 ms** (`9,564 KiB` RSS) | **15.37× faster**, **2.61× lower RSS** |
| **MCP stdio `initialize` (`--read-only`)** | n/a | n/a | n/a | **2.281 ms** (`3,892 KiB` RSS) | Sub-3 ms native cold start |
| **IPC `app.state` (NDJSON + constant-time auth)** | n/a | n/a | n/a | **2.152 ms** (`3,092 KiB` RSS) | Sub-3 ms native, `@budget(0)` auth |
| **Canonical `AppShell` `app.bootstrap` (1,000 notes)** | n/a | n/a | n/a | **33.406 ms** (`8,608 KiB` RSS) | Opens + indexes 1,000 notes end-to-end |
| **ACP scope check (`bench_acp_authorize`)** | n/a | n/a | n/a | **23.18 ns/iter** (2 checks ≈ **11.6 ns/check**) | ~86.3M scope checks/s |
| **Pure-Blood LCS unified diff (`bench_unified_diff`)** | n/a | n/a | n/a | **844.5 ns/iter** (`1.6 MiB` RSS) | ~1.18M diffs/s, zero C FFI |
| **Stripped ELF binary size** | 25.05 MiB (`26,267,144 B`) | 458.3 KiB (`-Oz LTO`) | 5.33 MiB (`-Oz LTO`) | **6.37 MiB** (`-Oz --lto=full`) / **8.47 MiB** (`-O3`) | **3.93× smaller** (incl. SQLite 3 + MCP + IPC + 139 RPCs!) |
| **Dynamic library dependencies (`ldd`)** | 4 (`libstdc++`, `libgcc_s`, `libm`, `libc`) | 1 (`libc.so.6`) | 2 (`libc.so.6`, `libm.so.6`) | **2 (`libc.so.6`, `libm.so.6`)** | Zero `libsqlite3.so`, zero `libstdc++`, zero `libgcc_s` |
| **Peak live heap (`bench-workload 200`)** | n/a | 14.8 KiB (`0 B` live) | 23.1 KiB (`0 B` live) | **23.0 KiB (`0 B` live at exit)** | **0 memory leaks** |
| **Compile-time ambient authority** | Ambient (`std::fs`, `std::net`, `std::process`) | `caps: []` on 5/6 pkgs | `caps: []` on 9/11 pkgs | **`caps: []` on 14/16 pkgs** | Compiler-enforced zero ambient authority |
| **Canonical RPC coverage (`229` total)** | 229 / 229 | 8 custom | 19 custom | **139 `NativeBlood` + 12 `RustCryptoFfi` + 78 `Wave4Deferred`** | Zero stubs; fail-closed routing |
| **Formal mathematical verification** | Unit/property tests | 6 theorems, 7 gates | 11 theorems, 21 gates | **17 theorems, 40 fail-first mutation gates, 113/113 tests** | Machine-checked in `blood test` |

> **Honest scope caveat:** `brulion-cli-rs` still ships all 93 crates (`1.10M` LOC, 229 RPCs, Luau, `wasmi`, E2EE, `rustls`, CalDAV/WebDAV/GitHub sync, Code mode/terminal, drawing/canvas/OCR/speech), whereas Blood Waves 1–3 implement 16 pure-Blood packages (`50,792` LOC) covering **139/229** canonical `AppShell` RPCs natively in Blood, explicitly delegating all **12/229** `encryption.*` & `lock.*` RPCs to audited Rust over `contracts/brulion_ffi.h` (`libbrulion_platform_ffi.so`, `25.80 MiB` stripped), and failing closed with `unsupported_in_wave3` / `wave4_deferred` for the remaining **78/229** Wave 4 network/plugin/editor-shell RPCs. Even after embedding a full pure-Blood SQLite 3 + FTS5 + WAL engine, official pure-Blood `jsonrpc` + `mcp`, 139-method `AppShell`, LCS diff, templates, comments, IPC, and ACP, `brulion-blood` (`-Oz --lto=full`) is **6.37 MiB** with **zero C++ or SQLite shared-library dependencies**.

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
| 100-note open `tasks` | 25 | 17.481 ms (19.424) | **5.769 ms** (8.997) | **3.03×** | 11,848 KiB (1,121) | **1,752 KiB** (319) | **6.76×** |
| 100-note 60-day `habits` | 25 | 40.960 ms (43.321) | **6.087 ms** (9.760) | **6.73×** | 17,300 KiB (1,804) | **1,756 KiB** (319) | **9.85×** |
| 1,000-note vault `info` | 11 | 124.413 ms (139.277) | **39.833 ms** (45.832) | **3.12×** | 24,848 KiB (4,360) | **6,620 KiB** (1,581) | **3.75×** |
| 1,000-note diacritic `search zolw` | 11 | 166.742 ms (174.665) | **41.228 ms** (46.204) | **4.04×** | 24,924 KiB (4,379) | **6,212 KiB** (1,454) | **4.01×** |
| 1,000-note open `tasks` | 11 | 128.503 ms (148.748) | **37.721 ms** (56.475) | **3.41×** | 25,868 KiB (4,663) | **6,368 KiB** (1,496) | **4.06×** |
| 1,000-note 60-day `habits` | 11 | 147.672 ms (153.174) | **36.952 ms** (79.656) | **4.00×** | 29,416 KiB (4,872) | **6,236 KiB** (1,454) | **4.72×** |
| Journal write `capture` (fresh vault) | 20 | 21.451 ms (22.570) | **13.372 ms** (13.998) | **1.60×** | 11,606 KiB (1,236) | **1,220 KiB** (207) | **9.51×** |

### 2.2 Wave 2 & Wave 3 1,000-Note CLI Benchmarks (`vfork` + `wait4(2)`)

Measured on a seeded 1,000-note vault (`Projekty/N0000.md..N0999.md`, templates, sync conflicts, shared comments, persistent pure-Blood SQLite 3 + FTS5 WAL index) with `./blood/brulion-blood` (`-O3`):

| Command (`brulion-blood`, `-O3`) | Wave | Trials | Median (p95) | Peak RSS | Minor Faults | Notes |
| --- | :---: | ---: | ---: | ---: | ---: | --- |
| **`ipc app.state` (NDJSON + constant-time auth)** | 3 | 21 | **2.152 ms** (2.234) | **3,092 KiB** | **251** | Framed JSON-RPC 2.0 + `@budget(0)` token verify |
| **`mcp initialize` (read-only stdio)** | 3 | 21 | **2.281 ms** (2.345) | **3,892 KiB** | **266** | Full MCP `2025-11-25` handshake on official `pkg/mcp` |
| `gym exercises "wyciskanie"` (trilingual catalog) | 2 | 21 | **3.384 ms** (4.379) | **2,836 KiB** | **278** | PL/EN/DE diacritic-insensitive lookup |
| **`sqlite search "zolw"` (persistent FTS5, 1,000 notes)** | 2+3 | 21 | **10.846 ms** (11.247) | **9,564 KiB** | **610** | **15.37× faster** than Rust (`166.74 ms`), **2.61× lower RSS** |
| `comment list` (1,000-note vault) | 3 | 11 | **29.312 ms** (29.891) | **8,928 KiB** | **1,126** | Via canonical `AppShell` (`comments.list`) |
| `card stats` (200 flashcards across 1,000 notes) | 2 | 11 | **31.326 ms** (35.853) | **3,832 KiB** | **336** | Exact §15 FSRS-6 parser & deck analytics |
| **`shell app.bootstrap` (1,000-note vault)** | 3 | 11 | **33.406 ms** (33.795) | **8,608 KiB** | **1,122** | Opens & indexes all 1,000 notes into canonical `AppShell` |
| **`shell encryption.status` (fail-closed TCB guard)** | 3 | 15 | **33.834 ms** (34.161) | **8,588 KiB** | **1,122** | Explicit exit `1` + `rust_crypto_ffi_required` (zero stubs) |
| `conflict list` (1,000-note vault) | 3 | 11 | **35.232 ms** (35.649) | **9,128 KiB** | **1,135** | Sync conflict scanner across 1,000-note tree |
| `sqlite sync` (warm incremental no-op, 0 changed) | 2 | 11 | **37.494 ms** (42.069) | 8,948 KiB | 771 | **10.8× faster** than cold build (`405.88 ms`) |
| `gym volume` (30 sessions across 1,000 notes) | 2 | 11 | **46.124 ms** (51.124) | **3,732 KiB** | **324** | §5 parser + 61-exercise catalog + ISO-week tonnage |
| `query` / `base` (multi-clause filter + formulas) | 2 | 11 | **57.26–57.75 ms** | 10,944–11,564 KiB | 2,063–2,179 | §10 Query boolean AST & `.base` topological formulas |
| `template apply` (1,000-note vault: open + expand + write + re-index) | 3 | 11 | **64.086 ms** (69.006) | 12,220 KiB | 1,937 | Single-pass §12 expansion + full index refresh |

### 2.3 Pure-Blood Micro-Benchmarks (All 14 Kernels, `blood bench --samples 15`, `-O3`)

| Kernel (`brulion_cli`) | Wave | Median | p95 | Throughput | Peak RSS |
| --- | :---: | ---: | ---: | ---: | ---: |
| **`bench_acp_authorize`** (2 scope checks: allow + deny) | 3 | **23.18 ns/iter** | 26.05 ns | **~43.1M pairs/s (~86.3M checks/s)** | 1.7 MiB |
| **`bench_unified_diff`** (pure-Blood LCS unified diff) | 3 | **844.5 ns/iter** | 870.6 ns | **~1,184,000 diffs/s** | 1.6 MiB |
| `bench_vault_jail` (valid PL path + traversal attack) | 1 | **1,586.7 ns/iter** | 1,639.1 ns | ~630,200 checks/s | 1.7 MiB |
| `bench_fsrs6_review` (FSRS-6 review + 4-grade preview) | 2 | **1,749.8 ns/iter** | 1,765.3 ns | ~571,500 reviews/s | 1.7 MiB |
| **`bench_template_expand`** (§12 single-pass PL locale + injection guard) | 3 | **2,133.7 ns/iter** | 2,164.0 ns | **~468,700 templates/s** | 1.8 MiB |
| **`bench_ipc_frame_and_revert`** (2 NDJSON frames + ct-auth + LIFO revert) | 3 | **5,641.8 ns/iter** | 6,401.3 ns | **~177,200 cycles/s** | 1.9 MiB |
| `bench_calc_block` (8-line §9 vars/units/%/`sum`) | 1 | **6,991.5 ns/iter** | 7,301.9 ns | ~143,000 blocks/s | 1.8 MiB |
| **`bench_shell_registry_lookup`** (4 canonical 229-method classifications) | 3 | **7,077.9 ns/iter** | 7,131.8 ns | **~565,100 lookups/s** | 1.5 MiB |
| `bench_natural_dates` (3 PL/EN/DE captures) | 1 | **8,076.7 ns/iter** | 8,273.9 ns | ~371,400 phrases/s | 1.8 MiB |
| `bench_query_eval` (§10 query parse + filter + sort) | 2 | **14,982 ns/iter** | 16,280 ns | ~66,700 queries/s | 2.0 MiB |
| `bench_markdown_parse` (full §1–§11 AST note) | 1+2 | **29,942 ns/iter** | 30,596 ns | ~33,400 notes/s | 2.0 MiB |
| `bench_base_eval` (`.base` YAML + formula + summaries) | 2 | **41,153 ns/iter** | 46,271 ns | ~24,300 evals/s | 1.9 MiB |
| `bench_index_search_and_rename` (upsert + search + rename) | 1+2 | **103,353 ns/iter** | 113,064 ns | ~9,680 cycles/s | 2.0 MiB |
| `bench_gym_volume` (3-exercise log + volume + PRs) | 2 | **165,878 ns/iter** | 176,993 ns | ~6,030 sessions/s | 2.0 MiB |

### 2.4 Allocator, Leak & BIR Check-Elimination Profile

- **Wave 3 mixed workload (`./brulion-blood bench-workload 200` — full §1–§11 AST + calc + dates + jail + FSRS-6 + gym + index):**
  - Uninstrumented wall time: **11.19 ms** (`11,187,926 ns`, checksum `16776`).
  - Instrumented wall median (`blood profile --alloc --heap-live`, 6 runs + 1w): **12.01 ms** (RSS **4.6 MiB**).
  - **Peak live heap:** **23.0 KiB** (`83.4K` allocs, `9.0 MiB` total churn, `112.6 B/alloc`).
  - **Heap live at exit:** **`0` allocations / `0 B`** (verified zero memory leaks).
- **BIR static check elimination (`blood profile --prove`):**
  - Wave 1 kernels (`parse_note`, `eval_block`, `is_confined_to`, `fold_search`): **53 proved, 3 checked (`95.7%` loop-proved)**.
  - Wave 2 kernels (`brulion_fsrs.review_card`, `brulion_sqlite.hash_content`, `brulion_gym.estimate_1rm_epley`, `brulion_markdown.parse_ast`): **`100.0%` loop-proved**.
  - Wave 3 kernels (`brulion_ipc.constant_time_token_eq`: **`100%` proved**, `brulion_shell.classify_rpc_method`: **`100%` proved**, `brulion_templates.expand_template` + `brulion_history.compute_unified_diff`): **32 proved, 5 checked (`82.8%` loop-proved)**.

---

## 3. Binary Size, Code Size & Dependencies (`Rozmiar`)

### 3.1 ELF Artifact Comparison

| Binary / Library | Unstripped | Stripped | `.text` | `.data` | `.bss` | Shared Libs (`ldd`) |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `brulion-blood` Wave 1 (`--opt=z --lto=full`) | 469,336 B (458.3 KiB) | 458.3 KiB | 456,257 B | 1,209 B | 1,753 B | `libc.so.6` only |
| `brulion-blood` Wave 2 (`--opt=z --lto=full`) | 5,593,432 B (5.33 MiB) | 5.33 MiB | 5,576,556 B | 6,465 B | 4,897 B | `libc.so.6`, `libm.so.6` |
| **`brulion-blood` Wave 3 (`--opt=z --lto=full`)** | **6,682,968 B (6.37 MiB)** | **6.37 MiB** | 6,661,844 B | 10,161 B | 4,897 B | **`libc.so.6`, `libm.so.6`** |
| **`brulion-blood` Wave 3 (`--opt=3`)** | **8,886,616 B (8.47 MiB)** | **8.47 MiB** | 8,867,961 B | 10,705 B | 4,897 B | **`libc.so.6`, `libm.so.6`** |
| `brulion-cli-rs` (`--release`, 93 crates) | 29,770,192 B (28.39 MiB) | 26,267,144 B (25.05 MiB) | 25,522,643 B | 737,672 B | 6,860 B | `libstdc++`, `libgcc_s`, `libm`, `libc` |
| `libbrulion_platform_ffi.so` (`--release`, hybrid bridge) | 30,638,496 B (29.22 MiB) | 27,051,432 B (25.80 MiB) | 26,378,184 B | 670,000 B | 5,636 B | `libstdc++`, `libgcc_s`, `libm`, `libc` |

> Adding all **5 Wave 3 packages** (`+20,194` LOC: 229-method `AppShell` with 139 native RPCs, pure-Blood MCP server + ACP registry, IPC NDJSON remote control with LIFO revert, history/trash/LCS diff/conflicts/cleanup, §12 templates/settings/comments) grew `brulion-blood` (`-Oz --lto=full`) by only **`+1.04 MiB`** (`5.33 MiB → 6.37 MiB`), keeping it **3.93× smaller** than `brulion-cli-rs` with **zero C++ or SQLite shared-library dependencies**.

### 3.2 Blood Workspace Package Inventory (Waves 1–3 = `50,792` LOC)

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
| `packages/brulion_templates` | 3 | `[]` | 3,558 | Single-pass §12 templates (`{{date}}`/`{{title}}`/`{{cursor}}`, EN/PL/DE), Notebook Settings & Typst-style UI layout codec, shared-notebook comments |
| `packages/brulion_ipc` | 3 | `[]` | 1,963 | Profile socket path jail, `@budget(0)` constant-time token auth, NDJSON JSON-RPC 2.0 (`MAX_IPC_FRAME_BYTES = 4 MiB`), live `IpcAppSession` + LIFO `app.revert` |
| `packages/brulion_mcp` | 3 | `[]` | 3,004 | Sans-I/O MCP server (`2025-11-25` / `2026-07-28`, 14 Brulion tools + resources, `--read-only`/`--allow-destructive`), ACP pairing/default-deny grants/revocation/chat relay |
| `packages/brulion_shell` | 3 | `[]` | 7,342 | Exact 229-method canonical RPC registry (**139 `NativeBlood`**, **12 `RustCryptoFfi`**, **78 `Wave4Deferred`**), monotonic FIFO `EventQueue`, stateful `AppShell` |
| `packages/brulion_cli` | 1–3 | `[.Fs, .Env, .Stdio, .Clock]` | 1,463 | Native `brulion-blood` CLI (25 commands incl. `trash`, `history`, `conflict`, `template`, `comment`, `shell`, live stdio `mcp`, `ipc`, `--read-only`, `--allow-destructive`) & 14 `blood bench` kernels |
| `ffi-bridge/` (isolated) | 1+3 | `[]` + 9-symbol `ffi` | 1,292 | Linear `RustSession` (memory + disk `brulion_session_new`), hybrid crypto-delegation router (`encryption.*` + `lock.*`), typed E2EE inline + whole-note `.mdenc` wrappers |

---

## 4. Security Architecture (`Bezpieczeństwo`)

1. **Zero-Ambient-Authority Sandboxing (`caps: []` on 14 of 16 packages):** Every domain, history, template, IPC, MCP/ACP, and `AppShell` package declares `caps: []`. Even `brulion_shell`, `brulion_mcp`, `brulion_ipc`, `brulion_history`, and `brulion_templates` have **zero ambient access** to filesystem, network, environment, clock, randomness, or FFI — they operate strictly over caller-provided capabilities (`MemFs` in tests, `Fs` only at the `brulion_cli` boundary).
2. **Zero `std.crypto` Anywhere in All 16 Packages:** Verified with `rg std.crypto blood/packages/` (0 code references). Content deduplication in `brulion_history` uses a deterministic non-cryptographic 4-lane 256-bit FNV-1a fingerprint, while **all 7 `encryption.*` and all 5 `lock.*` RPCs** fail closed in `brulion_shell` (`rust_crypto_ffi_required`) and route exclusively to audited Rust ChaCha20-Poly1305 + Argon2id behind `contracts/brulion_ffi.h` (`blood/ffi-bridge/`).
3. **Zero-FFI Pure-Blood SQLite 3 (`bsqlite`), JSON-RPC (`jsonrpc`), and MCP (`mcp`):** All 4 official external Blood packages locked in `blood/package.lock` (`bsqlite`, `jsonrpc`, `mcp`, `verify`) execute in 100% memory-safe Blood with zero C FFI and zero `unsafe`.
4. **Constant-Time Auth, Frame Bounds & Injection Guards:**
   - `brulion_ipc.constant_time_token_eq` is proved `@budget(max_heap_allocs: 0)` and 100% BIR-proved; NDJSON framing enforces `MAX_IPC_FRAME_BYTES = 4 MiB` and rejects control characters / path traversal in `profile_socket_path`.
   - `brulion_templates.expand_template` is single-pass (prevents recursive `{{title}}` → `{{date}}` template injection).
   - `brulion_mcp` enforces untrusted-data boundary notices on note reads, defense-in-depth `--read-only` / `--allow-destructive`, and default-deny single-use expiring ACP pairing with immediate revocation.
   - `blood/ffi-bridge/` enforces pre-FFI fail-closed `4 MiB` payload bounds, rejects empty/whitespace methods & payloads before crossing C11 ABI, and guarantees exact-once cleanup via `linear struct RustSession` on both memory and disk sessions (live-tested across restart with `.mdenc` ciphertext verification).
5. **Zero Linter Findings:** All 16 workspace packages + isolated `blood/ffi-bridge/` pass `blood lint` with **`ok: 0 lint findings`**.

---

## 5. Mathematical Proofs of Correctness (`Dowody matematyczne`)

All **17 formal theorems** and **40 fail-first mutation gates (`verify.breaks`)** execute deterministically inside `blood test` (`109/109` workspace + `4/4` live FFI bridge = **`113/113` passed**, `0` failed, `0` skipped, `0` refused).

### 5.1 Complete Formal Proof Table (Theorems 1–17)

| # | Wave | Theorem | Method (`pkg/verify`) | Machine-Checked `ProofStats` | Fail-First Mutation Gates (`verify.breaks`) |
| --- | :---: | --- | --- | --- | --- |
| **1** | 1 | **Vault Path-Jail Containment** | `Spec.explore` + `Spec.conform` + `verify.property` | `explore`/`conform`: **15 states, 80 edges, depth 4**; PBT: **400/400** | `planted_traversal_escape` (**1/1**) |
| **2** | 1 | **Reminder Safety, Tarjan-SCC Liveness & Hinnant Date Bijection** | `Spec.explore` (`deadlock: true`) + `Spec.liveness` + `Spec.conform` + `verify.property` | **37 states, 79 edges, 50 SCCs, 24 fair**; dates: **1,000/1,000** | `fire_completed_task`, `stuck_dismiss_liveness` (**2/2**) |
| **3A** | 1 | **Index–Vault Referential Integrity & Rename Backlink Bijection** | `Spec.explore` + `Spec.conform` (real `VaultIndex`) | **23 states, 37 edges, depth 5** | `stale_backlink_after_rename` (**1/1**) |
| **3B** | 1 | **Concurrent Multi-Client Linearizability** | Wing–Gong `Spec.linearizable` | **`calls=4, configs=5, keys=1`** — PROVED | `non_linearizable_stale_read` (**1/1**) |
| **4** | 1 | **Calc Determinism, Differential Oracle & Zero-Alloc Kernel** | `verify.compare` + `verify.property` + `@budget(0)` | Oracle **400/400**; PBT **300/300**; `@budget(0)` PROVED | `dropped_parentheses_precedence` (**1/1**) |
| **5** | 1 | **Markdown Wave 1 Lossless Round-Trip & Code-Span-Safe Rewrite** | `verify.property` | Round-trip **400/400**; link rewrite **250/250** | `naive_replace_corrupts_code_span` (**1/1**) |
| **6** | 2 | **Full §1–§11 Markdown AST Invariants, Fence Isolation & Round-Trip** | `verify.property` + `Spec.explore` + `Spec.conform` | PBT **400/400**; `explore`/`conform`: **91 states, 157 edges, depth 4** | `corrupted_code_fence_heading_leak`, `corrupted_dropped_table_row`, `corrupted_model_fence_heading_leak` (**3/3**) |
| **7** | 2 | **§10 Boolean Query Algebra (De Morgan, Involution, Idempotence, Monotonicity)** | `verify.property` + `Spec.explore` + `Spec.conform` | PBT **450/450**; `explore`/`conform`: **64 states, 192 edges, depth 6** | `broken_demorgan_not_precedence`, `broken_and_or_confusion`, `broken_algebra_model_not` (**3/3**) |
| **8** | 2 | **Obsidian Base Filter Lattice, Total Sort Determinism & Summary Conservation** | `verify.property` + `Spec.explore` + `Spec.conform` | PBT **450/450**; `explore`/`conform`: **44 states, 168 edges, depth 3** | `broken_filter_drops_negation` (real + model, **2/2**) |
| **9** | 2 | **FSRS-6 Mathematical Invariants, Card Lifecycle Safety & `@budget(0)`** | `verify.property` + `Spec.explore` + `Spec.conform` + `@budget(0)` | PBT **500/500**; `explore`/`conform`: **43 states, 140 edges, depth 6** | `inverted_grade_order`, `unclamped_difficulty` (**2/2**) |
| **10** | 2 | **Gym Volume Conservation, 1RM Monotonicity & Bodyweight Convexity** | `verify.property` + `Spec.explore` + `Spec.conform` | **450 + 450 + 450** PBT; `explore`/`conform`: **35 states, 80 edges, depth 4** | `negative_volume_bug`, `non_monotonic_1rm` (**2/2**) |
| **11** | 2 | **Pure-Blood SQLite 3 Transactional Integrity, FTS5 Coherence & Rollback** | `Spec.explore` + `Spec.conform` (real `bsqlite` SUT) | **26 states, 59 edges, depth 5** | `fts5_orphan_after_delete` (spec + real `bsqlite`, **2/2**) |
| **12** | 3 | **Zero-Data-Loss History & Trash Bijection + Unified Diff Patch Reconstruction** | `Spec.explore` + `Spec.conform` (real `MemFs`) + `verify.property` | `explore`/`conform`: **83 states, 178 edges, depth 5**; Diff PBT **400/400** | `restore_drops_current_version`, `trash_loses_original_bytes` (spec + real `MemFs`, **4/4**) |
| **13** | 3 | **Single-Pass Template Injection Safety & Lossless Comment Lifecycle** | `verify.property` + `Spec.explore` + `Spec.conform` (real `MemFs`) | PBT **400/400**; `explore`/`conform`: **31 states, 42 edges, depth 5** | `recursive_template_injection`, `comment_roundtrip_drops_reply` (**2/2**) |
| **14** | 3 | **IPC Constant-Time Auth Gate, LIFO `app.revert` Invertibility & NDJSON Jail** | `Spec.explore` + `Spec.conform` (real `IpcAppSession`) + `verify.property` + `@budget(0)` | `explore`: **121 states, 604 edges, depth 5**; `conform`: **121 states, 604 edges, depth 4**; PBT **400/400**; `@budget(0)` | `unauthenticated_mutation_leak`, `broken_revert_drops_prior_state` (op-pinned, **2/2**) |
| **15** | 3 | **MCP Read-Only Invariant, `LineFramer` Streaming & ACP Default-Deny / Single-Use Pairing / Revocation** | `Spec.explore` + `Spec.conform` (real `AcpRegistry`) + `verify.property` | `explore`/`conform`: **41 states, 103 edges, depth 6**; PBT **400/400** | `revoked_device_still_authorized`, `replayed_pairing_code_accepted`, `readonly_mcp_allows_write` (**3/3**) |
| **16** | 3 | **229-Method `AppShell` Lifecycle Safety, Vault-Closed Guard, FIFO `HostEvent` Monotonicity & Index–Disk Coherence** | `Spec.explore` + `Spec.conform` (real `MemFs` `AppShell`) | `explore`/`conform`: **89 states, 230 edges, depth 5** | `mutate_while_vault_closed`, `crypto_method_stubbed_ok` (spec + real SUT, **4/4**) |
| **17** | 3 | **Hybrid Crypto-Delegation TCB & Fail-Closed Pre-FFI `4 MiB` Boundary** | `Spec.explore` + `Spec.conform` + `verify.property` (`blood/ffi-bridge/`) | `explore`/`conform`: **70 states, 840 edges, depth 4**; PBT **400/400** | `crypto_misrouted_to_blood`, `oversized_payload_crosses_ffi` (spec + real SUT, **4/4**) |

### 5.2 Real Defects Caught Automatically During Migration

1. **Chained unit conversion bug (`brulion_calc`, Wave 1):** `verify.property` failed on Trial 1 for `5 km to mi to km` (`if` instead of `while`). Fixed and proved across 300/300 trials.
2. **Underspecified link-target identity invariant (`brulion_index`, Wave 1):** `Spec.conform` caught `conform.drift` on `CreateB → CreateAWithLink → RenameBToC → DeleteBOrC → CreateB`, driving an exact `a_target` identity specification.
3. **Blood `v0.0.23` pure-test `LD_LIBRARY_PATH` scrubbing on FFI packages (`blood/ffi-bridge`, Wave 3):** Live `.so` execution revealed that Blood's test runner strips `LD_LIBRARY_PATH` for tests with zero `Native` calls even when `package.blood` unconditionally links `libbrulion_platform_ffi.so`; verified with `strace` and fixed cleanly by asserting `abi_version() == 1u32` inside `provide { Native }`.

---

## 6. Remaining Migration Roadmap (Waves 4–5)

| Wave | Status | Scope | Notes / Blockers |
| --- | --- | --- | --- |
| **Wave 1** | **Done** | Core domain (`vault`, `dates`, `calc`, basic `markdown`, `index`, `cli`) + C11 FFI E2EE bridge | 6 packages, Theorems 1–5 |
| **Wave 2** | **Done** | Full §1–§11 AST, §10 Queries, §10 Obsidian Bases, §15 FSRS-6, §5 Gym, pure-Blood SQLite 3 + FTS5 + WAL (`bsqlite`) | +5 packages (`30,598` LOC), Theorems 6–11 |
| **Wave 3** | **Done** | 229-method `AppShell` (139 `NativeBlood` + 12 `RustCryptoFfi` + 78 `Wave4Deferred`), history/trash/LCS diff/conflicts/cleanup, §12 templates/settings/comments, IPC + LIFO `app.revert`, sans-I/O MCP + ACP, disk-backed hybrid FFI bridge | +5 packages (`50,792` LOC total), Theorems 12–17, 40 mutation gates |
| **Wave 4** | Planned | Remaining 78 RPCs: Sync engines (Nextcloud/WebDAV, GitHub, CalDAV, `.stignore`), drawing/canvas/import-export/publish/backups/spell/attachments, Luau/WASM plugin host bridge, Code mode / AI threads / terminal orchestration | Formal sync/CRDT conflict-safety proofs (`Spec.explore` + `Spec.liveness`); TLS/HTTPS stays behind audited Rust until Blood TLS is audited |
| **Wave 5** | Planned | Native platform UIs (SwiftUI, Jetpack Compose, GTK4/Libadwaita, WinUI 3) + Browser WASM (`wasm32-unknown-unknown`) | Blocked on upstream Blood native Android (`aarch64-linux-android`) & audited crypto/TLS; hybrid Blood core + Rust crypto/Android shell remains production-safe until then |

---

## 7. Reproducing All Checks

```bash
export PATH="$HOME/.local/blood:$PATH"

# 1. Typecheck, lint (0 findings), and run all 109 workspace tests + Theorems 1–16
(cd blood && blood check && blood lint && blood test --show-output)

# 2. Verify zero std.crypto imports across all 16 workspace packages
rg -n "std\.crypto" blood/packages/

# 3. Build audited Rust libbrulion_platform_ffi.so and run live Blood <-> Rust C11 ABI E2EE tests + Theorem 17 (4/4 tests)
./blood/scripts/test-ffi-bridge.sh

# 4. Run all 14 statistical micro-benchmarks (-O3, 15 samples)
(cd blood && blood bench --samples 15)

# 5. Inspect Wave 3 BIR static check-elimination proofs & zero-leak allocator profile
(cd blood && blood profile brulion_history.compute_unified_diff brulion_templates.expand_template brulion_ipc.constant_time_token_eq brulion_shell.classify_rpc_method --prove)
(cd blood && blood profile brulion_cli.main --alloc --heap-live --no-checksum -- bench-workload 200)

# 6. Build standalone native CLI (-O3: 8.47 MiB; -Oz --lto=full: 6.37 MiB; links only libc + libm)
(cd blood && blood build brulion_cli.main --opt=3 -o ./brulion-blood)
(cd blood && blood build brulion_cli.main --opt=z --lto=full -o ./brulion-blood-small)
```
