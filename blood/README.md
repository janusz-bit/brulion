# Brulion — Blood Wave 1 Workspace

This directory contains the **Wave 1** pure-[Blood](https://github.com/anomalyco/blood) (`v0.0.23`)
port of Brulion's core domain, formal verification suite (`pkg/verify`), standalone native CLI
(`brulion-blood`), and isolated C11 ABI bridge to audited Rust cryptography (`blood/ffi-bridge/`).

> **Architectural boundary:** Audited cryptography (`chacha20poly1305`, `argon2`, E2EE note/inline
> encryption) and TLS (`rustls`) remain in Rust behind `contracts/brulion_ffi.h` (`brulion-platform-ffi`)
> because Blood `v0.0.23`'s `std.crypto`, `std.hash`, and `pkg/tls` are explicitly unaudited.
> Unsupported Wave 2–5 JSON-RPC methods return an explicit `unsupported_in_wave1` error — there are
> no stub or fake handlers.

## Packages

| Package | Capabilities (`caps`) | Responsibility |
| --- | --- | --- |
| `packages/brulion_vault` | `[]` (zero ambient authority) | Provably total path jail (`resolve_in_vault`, `sanitize_title`), PL/DE/ASCII case folding, ignored/conflict filters, capability-typed `MemFs`/`Fs` storage |
| `packages/brulion_dates` | `[]` | Hinnant Gregorian epoch-day bijection, ISO weeks, PL/EN/DE natural-language dates & non-date guards, recurrence rules, reminder/alarm state machine |
| `packages/brulion_calc` | `[]` | Brulion §9 calculator: calc blocks, variables, `ans`, `sum`/`avg`, `%` sugar, chained units (`km`/`mi`/`m`/`kg`/`g`/`h`/`min`/`s`), currencies (`zł`/`EUR`/`USD`), Polish decimal comma |
| `packages/brulion_markdown` | `[]` | Frontmatter, `key:: value`, `zadania:: ignoruj`, blocks, Obsidian/Logseq tasks, `⏰`/`⏰!` reminders, `[[wikilinks]]`, `![[embeds]]`, `((blockrefs))`, `#tags`, habits, lossless render & code-span-safe link rewrite |
| `packages/brulion_index` | `[]` | Case-insensitive `VaultIndex`, shortest-path & alias link resolution, exact backlinks, atomic `rename_and_rewrite`, Polish-aware ranked search, open task list, multi-year habit streaks |
| `packages/brulion_cli` | `[.Fs, .Env, .Stdio, .Clock]` | Native `brulion-blood` CLI (`version`, `init`, `info`, `capture`, `search`, `tasks`, `habits`, `calc`, `date`, `rpc`, `bench-workload`) and `blood bench` suite |
| `ffi-bridge/` (isolated package) | `[]` + narrow 8-symbol `ffi` | Linear-typed `RustSession` binding `contracts/brulion_ffi.h` for live audited Rust ChaCha20-Poly1305/Argon2id E2EE & 229-method RPC fallback |

## Reproduction commands

Install Blood `v0.0.23` (`https://github.com/anomalyco/blood/releases/tag/v0.0.23`) and ensure
`blood` is on `PATH`:

```bash
# 1. Typecheck, totality-check contracts, and run all 24 unit tests + formal proofs
(cd blood && blood check && blood test --show-output)

# 2. Run statistical micro-benchmarks (-O3)
(cd blood && blood bench --samples 15)

# 3. Inspect BIR static check-elimination proofs & allocation/leak profile
(cd blood && blood profile brulion_markdown.parse_note brulion_calc.eval_block brulion_vault.is_confined_to --prove)
(cd blood && blood profile brulion_cli.main --alloc --heap-live --no-checksum -- bench-workload 200)

# 4. Build standalone native CLI (-O3 or -Oz + full LTO)
(cd blood && blood build brulion_cli.main --opt=3 -o ./brulion-blood)
(cd blood && blood build brulion_cli.main --opt=z --lto=full -o ./brulion-blood-small)

# 5. Build audited Rust libbrulion_platform_ffi.so and run live Blood -> Rust C11 ABI E2EE tests
./blood/scripts/test-ffi-bridge.sh
```

See [docs/BLOOD-MIGRATION-REPORT.md](../docs/BLOOD-MIGRATION-REPORT.md) for the full benchmark,
binary size, memory/RSS, security, mathematical proof, and Wave 2–5 migration roadmap report.
