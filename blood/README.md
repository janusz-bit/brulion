# Brulion — Blood Workspace (Waves 1–4)

This directory contains the **Waves 1–4** pure-[Blood](https://github.com/anomalyco/blood)
(`v0.0.23`) port of Brulion's backend across **22 workspace packages** (`20/22` with `caps: []`) +
an isolated C11 ABI bridge (`blood/ffi-bridge/`), totaling **`81,521` LOC** with **`0` `blood lint`
findings**, **`177/177`** passing tests (**173** workspace + **4** live audited-E2EE FFI),
**23 formal `pkg/verify` theorems**, and **73 fail-first mutation gates (`verify.breaks`)**.

All **229 canonical JSON-RPC methods** are accounted for with **zero stubs**:
- **`217 / 229` (`94.8%`)** execute natively in pure Blood (`NativeBlood`) inside `brulion_shell.AppShell`.
- **`12 / 229` (`5.2%`)** (`encryption.*` & `lock.*`) fail closed (`delegate_rust_ffi`) and route exclusively to audited Rust ChaCha20-Poly1305 + Argon2id behind `contracts/brulion_ffi.h`.
- **`0 / 229`** remain `Wave4Deferred`.
- Sub-operations requiring audited HTTPS/TLS (`sync.trigger` for remote WebDAV/GitHub/CalDAV, `media.modelAction` download), external LLM providers (`agents.send` external), or C++/WASM guest VMs (`extensions.*` arbitrary Luau/WASM bytecode) perform full Blood governance/validation/planning first and return explicit typed errors (`host_tls_required` / `host_llm_provider_required` / `host_sandbox_vm_required`).

## Packages (22 workspace packages + isolated FFI bridge = `81,521` LOC)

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
| `packages/brulion_shell` | 3+4 | `[]` | Complete 229-method canonical RPC engine (**217 `NativeBlood` + 12 `RustCryptoFfi` + 0 deferred**), monotonic FIFO `EventQueue`, stateful `AppShell` |
| `packages/brulion_cli` | 1–4 | `[.Fs, .Env, .Stdio, .Clock]` | Native `brulion-blood` CLI (34 commands across Waves 1–4) and **20 `blood bench` kernels** |
| `ffi-bridge/` (isolated) | 1+3 | `[]` + 9-symbol `ffi` | Linear-typed `RustSession` (memory + disk `brulion_session_new`) binding `contracts/brulion_ffi.h`, hybrid crypto-delegation router (`encryption.*` & `lock.*`), typed E2EE inline + `.mdenc` wrappers |

## Reproduction commands

Install Blood `v0.0.23` (`https://github.com/anomalyco/blood/releases/tag/v0.0.23`) and ensure
`blood` is on `PATH`:

```bash
# 1. Typecheck, lint (0 findings), and run all 173 workspace tests (217/217 NativeBlood RPCs + Theorems 1–16, 18–23)
(cd blood && blood check && blood lint && blood test --show-output)

# 2. Run statistical micro-benchmarks (20 kernels, -O3)
(cd blood && blood bench --samples 15)

# 3. Inspect Wave 4 BIR static check-elimination proofs & zero-leak allocator profile
(cd blood && blood profile brulion_tools.gf256_mul_pure brulion_tools.damerau_byte_lower_bound brulion_canvas.clip_weights brulion_sync.plan_three_way_sync brulion_code.project_slug --prove)
(cd blood && blood profile brulion_cli.main --alloc --heap-live --no-checksum -- bench-workload 200)

# 4. Build standalone native CLI (-O3: 9.82 MiB; -Oz --lto=full: 7.31 MiB; links only libc + libm)
(cd blood && blood build brulion_cli.main --opt=3 -o ./brulion-blood)
(cd blood && blood build brulion_cli.main --opt=z --lto=full -o ./brulion-blood-small)

# 5. Build audited Rust libbrulion_platform_ffi.so and run live Blood -> Rust C11 ABI E2EE tests + Theorem 17 (4/4 tests)
./blood/scripts/test-ffi-bridge.sh
```

See [docs/BLOOD-MIGRATION-REPORT.md](../docs/BLOOD-MIGRATION-REPORT.md) for the full benchmark,
binary size, memory/RSS, security, mathematical proof (Theorems 1–23, 73 mutation gates), and
Wave 5 migration roadmap report.
