# Brulion — Blood Workspace (Waves 1–5)

This directory contains the **Waves 1–5** pure-[Blood](https://github.com/anomalyco/blood)
(`v0.0.24`) port of Brulion across **28 workspace packages** (`25/28` with `caps: []`) + an
isolated C11 ABI bridge (`blood/ffi-bridge/`), totaling **`100,586` `.blood` LOC** (+ **`10,208`
LOC** of C11/JS/Swift/Kotlin/JNI/C#/XAML/CSS bindings and native UI shells = **`110,794` total
LOC**), with **`0` `blood lint` findings**, **`217/217`** passing Blood tests (**213** workspace +
**4** live audited-E2EE FFI), **29 formal `pkg/verify` theorems**, and **114 fail-first mutation
gates (`verify.breaks`)**.

All **229 canonical JSON-RPC methods** are accounted for with **zero stubs**:
- **`217 / 229` (`94.8%`)** execute natively in pure Blood (`NativeBlood`) inside `brulion_shell.AppShell` and are exposed across **native CLI (`6.84 MiB` `-Oz --lto=thin`)**, **C11 `cdylib`/`staticlib` (`libbrulion_blood.so` `3.27 MiB`, `libc.so.6` only)**, **freestanding Browser WebAssembly (`brulion-blood.wasm`, `986.4 KiB` gzip-9, `0` imports)**, **pure-Blood TUI**, **Android JNI/JVM**, and **Windows .NET P/Invoke**.
- **`12 / 229` (`5.2%`)** (`encryption.*` & `lock.*`) fail closed (`delegate_rust_ffi`) across every runtime and delegate exclusively to audited Rust ChaCha20-Poly1305 + Argon2id behind `contracts/brulion_ffi.h`.
- **`0 / 229`** remain deferred.

## Packages (28 workspace packages + isolated FFI bridge = `100,586` `.blood` LOC)

| Package | Wave | `caps` | Responsibility |
| --- | :---: | --- | --- |
| `packages/brulion_vault` | 1 | `[]` | Total path jail, PL/DE case & diacritic folding, ignored/conflict filters, `MemFs`/`Fs` storage |
| `packages/brulion_dates` | 1 | `[]` | Hinnant Gregorian bijection, ISO weeks, PL/EN/DE natural dates, recurrence, reminders/alarms |
| `packages/brulion_calc` | 1 | `[]` | §9 calculator: calc blocks, vars, `ans`, `sum`/`avg`, `%`, chained units, currencies, Polish comma |
| `packages/brulion_markdown` | 1+2 | `[]` | Full §1–§11 AST: frontmatter, tasks, reminders, links, habits, GFM tables+`TBLFM`, callouts, headings, fences, block IDs, footnotes, math, highlights, comments, inline calc |
| `packages/brulion_index` | 1 | `[]` | Case-insensitive `VaultIndex`, shortest-path & alias links, backlinks, atomic rename, diacritic search, habit streaks |
| `packages/brulion_query` | 2 | `[]` | §10 Query lexer, boolean parser (`NOT > AND > OR`), evaluator over Tasks, Pages, and Blocks |
| `packages/brulion_base` | 2 | `[]` | §10 Obsidian Bases `.base` strict YAML parser, topological formula engine, filter lattice, views, 11 summary kinds |
| `packages/brulion_fsrs` | 2 | `[]` | Exact §15 FSRS-6 scheduler (21 weights, `py-fsrs` 6.3.3 parity), Markdown flashcard & `#review` parser, due queue & stats |
| `packages/brulion_gym` | 2 | `[]` | §5 Gym workout & bodyweight parser, 61-exercise PL/EN/DE catalog, Epley/Brzycki 1RM, ISO-week muscle volume, PRs |
| `packages/brulion_sqlite` | 2 | `[.Clock, .Fs, .Stdio]` | 100% pure-Blood `bsqlite` WAL persistent incremental vault index + FTS5 (`unicode61 remove_diacritics 2`) + linear `SqliteVaultIndex` |
| `packages/brulion_history` | 3 | `[]` | `.trash/` move/list/restore/empty, device-local version history, pure-Blood LCS unified diff, sync conflict resolver, orphan cleanup |
| `packages/brulion_templates` | 3 | `[]` | Single-pass §12 templates (EN/PL/DE, `{{cursor}}`, injection-safe), Notebook Settings & UI layout codec, shared comments |
| `packages/brulion_ipc` | 3 | `[]` | Profile socket path jail, `@budget(0)` constant-time token auth, NDJSON JSON-RPC 2.0 (`<= 4 MiB`), live `IpcAppSession` + LIFO `app.revert` |
| `packages/brulion_mcp` | 3 | `[]` | Sans-I/O MCP server (`2025-11-25`/`2026-07-28`, 14 tools, `--read-only`/`--allow-destructive`), ACP pairing/default-deny grants/revocation/chat relay |
| `packages/brulion_editor` | 4 | `[]` | Block Outliner (`editor.*`), Modal Vim engine (`vim.*`), HTML-to-Markdown XSS sanitizer, Writing Assistant (`writing.*`) |
| `packages/brulion_canvas` | 4 | `[]` | JSON Canvas 1.0 (`canvas.*`), Vector Drawings & Excalidraw v2 + WCAG dark-ink (`drawing.*`), FSRS-6 21-param optimizer & Occlusion (`flashcards.{fitFsrs,saveOcclusion}`) |
| `packages/brulion_io` | 4 | `[]` | Tamper-evident FNV-256 Backups (`backups.*`), RFC 4180 CSV + XSS-safe HTML export + multi-format import (`io.*`), Attachments (`attachments.list`, `page.saveAttachment`) |
| `packages/brulion_tools` | 4 | `[]` | Pure-Blood ISO/IEC 18004 QR Code + GF(256) RS (`qr.*`, `page.qr`), Trilingual Damerau-Levenshtein Spellcheck (`spell.*`), Idempotent Widgets (`widgets.*`), Local Media registry (`media.*`) |
| `packages/brulion_sync` | 4 | `[]` | 3-Way Sync Planner, Local Folder Sync, Syncthing `.stignore`, strict `.brulion/chats/` exclusion, sans-I/O CalDAV RFC 5545 + WebDAV XML + GitHub Git-Tree planner (`sync.*`) |
| `packages/brulion_code` | 4 | `[]` | Cycle-guarded Macros (`macros.*`), Extensions Governance + TOCTOU approval gate + 4 Built-ins (`extensions.*`), Code Mode Projects (`projects.list`), Device-local AI Agent Threads (`agents.*`) |
| `packages/brulion_shell` | 3–5 | `[]` | Complete 229-method canonical RPC engine (**217 `NativeBlood` + 12 `RustCryptoFfi` + 0 deferred**), monotonic FIFO `EventQueue`, stateful `AppShell` |
| `packages/brulion_ui_state` | 5 | `[]` | Nocny 2 / Papier 2 Design Token Engine + WCAG 2.1, Trilingual EN/PL/DE CLDR i18n, UI Orchestration Store (Race Guard, Unsaved-Work Guard, Lock/Clipboard Scrubbing, Navigation/Bands) |
| `packages/brulion_cabi` | 5 | `[.Fs, .Clock]` + 9 `@export` | Native C11 ABI export (`libbrulion_blood.{so,a}` + `brulion_blood_ffi.h`), `std.hot` linear-leased handles (zero `std.Unsafe`), `MemoryVolume` + disk sessions, lossless two-phase retries |
| `packages/brulion_wasm` | 5 | `[]` + 13 `@export` | Freestanding `wasm32-unknown` browser shell (`0` imports, `991.1 KiB` gzip-9), EN/PL/DE demo seeder, atomic UTF-8/Base64 snapshot codec, `MemoryVolume`, `WasmBridge` parity |
| `packages/brulion_codegen` | 5 | `[]` | Pure-Blood multi-platform contract codegen emitting 13 typed client/token/CSS files across Swift 6, Kotlin/Compose, C11/GTK4, and C#/WinUI 3 |
| `packages/brulion_tui` | 5 | `[]` | Zero-C pure-Blood retained-frame 24-bit Nocny 2 / Papier 2 TUI engine, strict ESC/CSI/OSC 52/C0/C1/BiDi sanitizer, VT/UTF-8 decoder, interactive `TuiApp` |
| `packages/brulion_ui_shells` | 5 | `[]` | Cross-platform native UI shell parity auditor, responsive layout geometry solver (`LayoutToggles`), mobile `>= 44px` touch-target a11y & hybrid TCB verifier |
| `packages/brulion_cli` | 1–5 | `[.Fs, .Env, .Stdio, .Clock]` | Native `brulion-blood` CLI (**39 commands** across Waves 1–5) and **26 `blood bench` kernels** |
| `ffi-bridge/` (isolated) | 1+3 | `[]` + 9-symbol `ffi` | Linear-typed `RustSession` (memory + disk `brulion_session_new`) binding `contracts/brulion_ffi.h`, hybrid crypto-delegation router (`encryption.*` & `lock.*`), typed E2EE wrappers |

## Tauri v2 Integration & Native Bindings (`10,208` LOC)

- **`src-tauri/` Tauri v2 Integration (Chosen 2026-12-27, `docs/DECISIONS.md`)** — Keeps Tauri v2 + React 19 (`web/`) untouched and embeds `libbrulion_blood.{so,a}` inside `src-tauri/src/blood_engine.rs` (`--features blood-engine` with zero new Cargo crates + Linux `libloading` via `BRULION_BLOOD_LIB`), routing verified contract-exact RPCs (`writing.diff`, single-chunk `qr.encode`, timezone-anchored `dates.parse`) live with `Active`/`Shadow`/`Off` modes, keeping all 12 `encryption.*`/`lock.*` RPCs pinned to audited Rust, and exposing `blood_engine_status` + `app state.bloodEngine`.
- `blood/cabi/` — Generated `brulion_blood_ffi.h`, `compat_brulion_ffi.c` (100% `contracts/brulion_ffi.h` compatibility shim), and `test_cabi_host.c` (384 C11 assertions on both `cdylib` and `staticlib`).
- `blood/wasm/` — Zero-dependency ES module `brulion-blood-wasm.mjs` (`WasmBridge` drop-in for `web/src/rpc/transports/wasm.ts`) + `test-wasm-e2e.mjs` (98 live Node 22 assertions).
- `blood/native-clients/{swift,kotlin,gtk4,csharp}/` — 13 generated typed RPC/token/CSS files verified with `clang -Werror`, `gcc -Wpedantic`, and `.NET 10` (paused reference artifacts).
- `blood/native-shells/{linux-gtk4,apple-swiftui,android-compose,windows-winui3}/` — All 4 native platform UI shell prototypes wired to `libbrulion_blood`, paused as reference artifacts per the 2026-12-27 decision to keep Tauri v2.

## Reproduction commands

Install Blood `v0.0.24` (`https://github.com/anomalyco/blood/releases/tag/v0.0.24`) and ensure `blood` is on `PATH`:

```bash
# 1. Typecheck, lint (0 findings), and run all 213 workspace tests (Theorems 1–16, 18–29)
(cd blood && blood check && blood lint && blood test --show-output)

# 2. Build & verify native C11 cdylib + staticlib + contracts/brulion_ffi.h compat (384 + 384 assertions)
./blood/scripts/test-cabi.sh

# 3. Build libbrulion_blood.{so,a} & verify Tauri v2 integration (default + --features blood-engine)
./blood/scripts/test-tauri-blood.sh

# 4. Build freestanding Browser WASM (986.4 KiB gzip-9, 0 imports) & run live Node 22 E2E (98 assertions)
./blood/scripts/build-wasm.sh

# 5. Build & verify all 4 native platform shell prototypes live (Linux GTK4 C11, Apple header, Android JNI/JVM, Windows .NET 10 P/Invoke)
./blood/scripts/test-native-shells.sh

# 6. Build audited Rust libbrulion_platform_ffi.so and run live Blood -> Rust E2EE tests + Theorem 17 (4/4 tests)
./blood/scripts/test-ffi-bridge.sh

# 7. Run all 26 statistical micro-benchmarks (-O3, 15 samples) & Wave 5 BIR 100%-loop-proved check
(cd blood && blood bench --samples 15)
(cd blood && blood profile brulion_ui_state.plural_category brulion_ui_state.wcag_contrast_ratio brulion_tui.sanitize_terminal_text brulion_codegen.escape_c_string brulion_ui_shells.solve_shell_layout --prove)
```

See [docs/BLOOD-MIGRATION-REPORT.md](../docs/BLOOD-MIGRATION-REPORT.md) for the complete benchmark, binary size, security, and 29-theorem formal proof report.
