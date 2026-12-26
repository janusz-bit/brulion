# Brulion — Blood Workspace (Waves 1–3)

This directory contains the **Waves 1–3** pure-[Blood](https://github.com/anomalyco/blood)
(`v0.0.23`) port of Brulion's core domain, full §1–§11 Markdown AST, §10 Query & Obsidian Bases
engines, §15 FSRS-6 flashcards, §5 Gym analytics, persistent **100% pure-Blood SQLite 3 + FTS5 +
WAL** vault index (`bsqlite`, zero C FFI), version history & `.trash/` with pure-Blood LCS unified
diff, sync conflicts & orphan cleanup, §12 templates / notebook settings / shared comments, live
IPC remote control with LIFO `app.revert`, sans-I/O MCP server & ACP pairing/grants (`pkg/mcp` +
`pkg/jsonrpc`), canonical **229-method `AppShell`** (**139 `NativeBlood` + 12 `RustCryptoFfi` + 78
`Wave4Deferred`**), formal verification suite (`pkg/verify`, **Theorems 1–17**, **40 fail-first
mutation gates**), standalone native CLI (`brulion-blood`), and isolated C11 ABI bridge to audited
Rust cryptography (`blood/ffi-bridge/`).

> **Architectural boundary:** Audited cryptography (`chacha20poly1305`, `argon2`, E2EE note/inline
> encryption, app lock) and TLS (`rustls`) remain in Rust behind `contracts/brulion_ffi.h`
> (`brulion-platform-ffi`) because Blood `v0.0.23`'s `std.crypto`, `std.hash`, and `pkg/tls` are
> explicitly unaudited. Zero workspace packages import `std.crypto`. All 12 `encryption.*` &
> `lock.*` RPCs fail closed in `brulion_shell` (`rust_crypto_ffi_required`) and delegate via
> `blood/ffi-bridge/`; Wave 4–5 RPCs fail closed with `unsupported_in_wave3` / `wave4_deferred`.

## Packages (16 workspace packages + isolated FFI bridge = `50,792` LOC)

| Package | Wave | Capabilities (`caps`) | Responsibility |
| --- | :---: | --- | --- |
| `packages/brulion_vault` | 1 | `[]` | Provably total path jail (`resolve_in_vault`, `sanitize_title`), PL/DE/ASCII case & diacritic folding, ignored/conflict filters, capability-typed `MemFs`/`Fs` storage |
| `packages/brulion_dates` | 1 | `[]` | Hinnant Gregorian epoch-day bijection, ISO weeks, PL/EN/DE natural-language dates & non-date guards, recurrence rules, reminder/alarm state machine |
| `packages/brulion_calc` | 1 | `[]` | Brulion §9 calculator: calc blocks, variables, `ans`, `sum`/`avg`, `%` sugar, chained units, currencies, Polish decimal comma |
| `packages/brulion_markdown` | 1+2 | `[]` | Full §1–§11 AST: frontmatter, tasks, reminders, wikilinks, habits, GFM tables + `TBLFM`, Obsidian callouts, headings outline, fenced code blocks, block IDs, footnotes, math, highlights, comments, inline calc, lossless round-trip |
| `packages/brulion_index` | 1 | `[]` | Case-insensitive `VaultIndex`, shortest-path & alias link resolution, exact backlinks, atomic `rename_and_rewrite`, diacritic-insensitive ranked search, open tasks, multi-year habit streaks |
| `packages/brulion_query` | 2 | `[]` | Brulion §10 Query lexer, recursive-descent boolean parser (`NOT > AND > OR`), and evaluator over Tasks, Pages, and Blocks |
| `packages/brulion_base` | 2 | `[]` | Obsidian Bases (`.base` / `base` blocks, §10): strict YAML-subset parser, topological formula evaluator, boolean filter lattice, views (`table`/`cards`/`list`/`kanban`/`map`), sorting, grouping, 11 summary kinds |
| `packages/brulion_fsrs` | 2 | `[]` | Exact §15 FSRS-6 scheduler (21 weights, `py-fsrs` 6.3.3 parity `tol=1e-9`), PL/EN/DE Markdown flashcard & `#review` parser, due queue, deck stats |
| `packages/brulion_gym` | 2 | `[]` | Brulion §5 Gym workout & bodyweight parser, 61-exercise trilingual PL/EN/DE catalog, Epley/Brzycki 1RM, ISO-week muscle volume, PRs, bodyweight trend |
| `packages/brulion_sqlite` | 2 | `[.Clock, .Fs, .Stdio]` | 100% pure-Blood `bsqlite` WAL persistent incremental vault index + FTS5 (`unicode61 remove_diacritics 2`) + compile-time `linear struct SqliteVaultIndex` |
| `packages/brulion_history` | 3 | `[]` | `.trash/` move/list/restore/empty, device-local version history (preserving current version on restore), pure-Blood LCS unified diff, sync conflict resolver, orphan cleanup |
| `packages/brulion_templates` | 3 | `[]` | Single-pass §12 template engine (EN/PL/DE locales, `{{cursor}}`, injection-safe), Notebook Settings & Typst-style UI layout codec, lossless shared-notebook comment threads (`.brulion/comments/`) |
| `packages/brulion_ipc` | 3 | `[]` | Profile socket path jail, `@budget(0)` constant-time token auth, NDJSON JSON-RPC 2.0 (`MAX_IPC_FRAME_BYTES = 4 MiB`), live `IpcAppSession` + transactional LIFO `app.revert` / `app.revertAll` |
| `packages/brulion_mcp` | 3 | `[]` | Sans-I/O MCP server (`2025-11-25` / `2026-07-28`, 14 Brulion tools + resources, `--read-only`/`--allow-destructive`) & `AcpRegistry` (single-use expiring pairing, default-deny scopes, revocation, chat relay codec) |
| `packages/brulion_shell` | 3 | `[]` | Exact 229-method canonical RPC registry (**139 `NativeBlood` + 12 `RustCryptoFfi` + 78 `Wave4Deferred`**), monotonic FIFO `EventQueue`, stateful `AppShell` |
| `packages/brulion_cli` | 1–3 | `[.Fs, .Env, .Stdio, .Clock]` | Native `brulion-blood` CLI (25 commands incl. `trash`, `history`, `conflict`, `template`, `comment`, `shell`, live stdio `mcp`, `ipc`, `--read-only`, `--allow-destructive`) and 14 `blood bench` kernels |
| `ffi-bridge/` (isolated) | 1+3 | `[]` + 9-symbol `ffi` | Linear-typed `RustSession` (memory + disk `brulion_session_new`) binding `contracts/brulion_ffi.h`, hybrid crypto-delegation router (`encryption.*` & `lock.*`), typed E2EE inline + whole-note `.mdenc` wrappers |

## Reproduction commands

Install Blood `v0.0.23` (`https://github.com/anomalyco/blood/releases/tag/v0.0.23`) and ensure
`blood` is on `PATH`:

```bash
# 1. Typecheck, lint (0 findings), and run all 109 workspace tests + Theorems 1–16
(cd blood && blood check && blood lint && blood test --show-output)

# 2. Run statistical micro-benchmarks (14 kernels, -O3)
(cd blood && blood bench --samples 15)

# 3. Inspect Wave 3 BIR static check-elimination proofs & zero-leak allocator profile
(cd blood && blood profile brulion_history.compute_unified_diff brulion_templates.expand_template brulion_ipc.constant_time_token_eq brulion_shell.classify_rpc_method --prove)
(cd blood && blood profile brulion_cli.main --alloc --heap-live --no-checksum -- bench-workload 200)

# 4. Build standalone native CLI (-O3: 8.47 MiB; -Oz --lto=full: 6.37 MiB; links only libc + libm)
(cd blood && blood build brulion_cli.main --opt=3 -o ./brulion-blood)
(cd blood && blood build brulion_cli.main --opt=z --lto=full -o ./brulion-blood-small)

# 5. Build audited Rust libbrulion_platform_ffi.so and run live Blood -> Rust C11 ABI E2EE tests + Theorem 17 (4/4 tests)
./blood/scripts/test-ffi-bridge.sh
```

See [docs/BLOOD-MIGRATION-REPORT.md](../docs/BLOOD-MIGRATION-REPORT.md) for the full benchmark,
binary size, memory/RSS, security, mathematical proof (Theorems 1–17, 40 mutation gates), and
Wave 4–5 migration roadmap report.
