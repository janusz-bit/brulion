# Brulion — Blood Workspace (Waves 1 & 2)

This directory contains the **Waves 1 & 2** pure-[Blood](https://github.com/anomalyco/blood)
(`v0.0.23`) port of Brulion's core domain, full §1–§11 Markdown AST, §10 Query & Obsidian Bases
engines, §15 FSRS-6 flashcards, §5 Gym analytics, persistent **100% pure-Blood SQLite 3 + FTS5 +
WAL** vault index (`bsqlite`, zero C FFI), formal verification suite (`pkg/verify`, Theorems 1–11),
standalone native CLI (`brulion-blood`), and isolated C11 ABI bridge to audited Rust cryptography
(`blood/ffi-bridge/`).

> **Architectural boundary:** Audited cryptography (`chacha20poly1305`, `argon2`, E2EE note/inline
> encryption) and TLS (`rustls`) remain in Rust behind `contracts/brulion_ffi.h` (`brulion-platform-ffi`)
> because Blood `v0.0.23`'s `std.crypto`, `std.hash`, and `pkg/tls` are explicitly unaudited.
> Unsupported Wave 3–5 JSON-RPC methods return an explicit `unsupported_in_wave2` error — there are
> no stub or fake handlers.

## Packages (11 workspace packages + isolated FFI bridge)

| Package | Wave | Capabilities (`caps`) | Responsibility |
| --- | :---: | --- | --- |
| `packages/brulion_vault` | 1 | `[]` | Provably total path jail (`resolve_in_vault`, `sanitize_title`), PL/DE/ASCII case & diacritic folding (`fold_case`, `fold_search`), ignored/conflict filters, capability-typed `MemFs`/`Fs` storage |
| `packages/brulion_dates` | 1 | `[]` | Hinnant Gregorian epoch-day bijection, ISO weeks, PL/EN/DE natural-language dates & non-date guards, recurrence rules, reminder/alarm state machine |
| `packages/brulion_calc` | 1 | `[]` | Brulion §9 calculator: calc blocks, variables, `ans`, `sum`/`avg`, `%` sugar, chained units, currencies, Polish decimal comma |
| `packages/brulion_markdown` | 1+2 | `[]` | Full §1–§11 AST: frontmatter, tasks, reminders, wikilinks, habits, GFM tables + `TBLFM`, Obsidian callouts, headings outline, fenced code blocks, block IDs, footnotes, math, coloured highlights, comments, inline calc, lossless round-trip |
| `packages/brulion_index` | 1 | `[]` | Case-insensitive `VaultIndex`, shortest-path & alias link resolution, exact backlinks, atomic `rename_and_rewrite`, diacritic-insensitive ranked search, open tasks, multi-year habit streaks |
| `packages/brulion_query` | 2 | `[]` | Brulion §10 Query lexer, recursive-descent boolean parser (`NOT > AND > OR`), and evaluator over Tasks, Pages, and Blocks |
| `packages/brulion_base` | 2 | `[]` | Obsidian Bases (`.base` / `base` blocks, §10): strict YAML-subset parser, topological formula evaluator, boolean filter lattice, views (`table`/`cards`/`list`/`kanban`/`map`), sorting, grouping, 11 summary kinds |
| `packages/brulion_fsrs` | 2 | `[]` | Exact §15 FSRS-6 scheduler (21 weights, `py-fsrs` 6.3.3 parity `tol=1e-9`), PL/EN/DE Markdown flashcard & `#review` parser, due queue, deck stats |
| `packages/brulion_gym` | 2 | `[]` | Brulion §5 Gym workout & bodyweight parser, 61-exercise trilingual PL/EN/DE catalog, Epley/Brzycki 1RM, ISO-week muscle volume, PRs, bodyweight trend |
| `packages/brulion_sqlite` | 2 | `[.Clock, .Fs, .Stdio]` | 100% pure-Blood `bsqlite` WAL persistent incremental vault index + FTS5 (`unicode61 remove_diacritics 2`) + compile-time `linear struct SqliteVaultIndex` |
| `packages/brulion_cli` | 1+2 | `[.Fs, .Env, .Stdio, .Clock]` | Native `brulion-blood` CLI (`version`, `init`, `info`, `capture`, `search`, `tasks`, `habits`, `ast`, `query`, `base`, `card`, `gym`, `sqlite`, `calc`, `date`, `rpc`, `bench-workload`), 19 native RPCs, and 9 `blood bench` kernels |
| `ffi-bridge/` (isolated) | 1 | `[]` + 8-symbol `ffi` | Linear-typed `RustSession` binding `contracts/brulion_ffi.h` for live audited Rust ChaCha20-Poly1305/Argon2id E2EE & Wave 3–5 RPC fallback |

## Reproduction commands

Install Blood `v0.0.23` (`https://github.com/anomalyco/blood/releases/tag/v0.0.23`) and ensure
`blood` is on `PATH`:

```bash
# 1. Typecheck, lint (0 findings), and run all 74 tests + 11 formal proofs
(cd blood && blood check && blood lint && blood test --show-output)

# 2. Run statistical micro-benchmarks (9 kernels, -O3)
(cd blood && blood bench --samples 15)

# 3. Inspect BIR static check-elimination proofs & allocation/leak profile
(cd blood && blood profile brulion_fsrs.review_card brulion_sqlite.hash_content brulion_markdown.parse_note brulion_calc.eval_block --prove)
(cd blood && blood profile brulion_cli.main --alloc --heap-live --no-checksum -- bench-workload 200)

# 4. Build standalone native CLI (-O3 or -Oz + full LTO; links only libc + libm)
(cd blood && blood build brulion_cli.main --opt=3 -o ./brulion-blood)
(cd blood && blood build brulion_cli.main --opt=z --lto=full -o ./brulion-blood-small)

# 5. Build audited Rust libbrulion_platform_ffi.so and run live Blood -> Rust C11 ABI E2EE tests
./blood/scripts/test-ffi-bridge.sh
```

See [docs/BLOOD-MIGRATION-REPORT.md](../docs/BLOOD-MIGRATION-REPORT.md) for the full benchmark,
binary size, memory/RSS, security, mathematical proof (Theorems 1–11), and Wave 3–5 migration
roadmap report.
