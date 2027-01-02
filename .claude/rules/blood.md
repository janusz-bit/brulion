---
paths:
  - "blood/packages/**"
  - "blood/wasm-plugins/**"
  - "rust/crates/**"
  - "plugins/**"
  - "src-tauri/src/**"
---

# Blood-first rule: where new code lives and how it is verified

Owner policy (settled **2027-01-02**, recorded in `docs/DECISIONS.md`):

> **All new code in Brulion MUST be written in Blood (`v0.0.30`, under `blood/packages/`, `caps: []`
> by default, zero `std.crypto` imports, `0` `blood lint` findings, fail-first
> unit/property/`pkg/verify` tests) unless it is technically impossible or covered by an explicit
> exception below.**

`docs/THREAT_MODEL.md` defines the Trusted Computing Base (TCB) boundaries and
`docs/BLOOD-MIGRATION-REPORT.md` / `docs/NATIVE-UI.md` describe the existing Blood workspace layout.

## Default implementation rules

* Place new domain logic, parsers, validators, codecs, state machines, orchestration controllers,
  plugin SDKs, and WASM plugins under `blood/packages/` (or `blood/wasm-plugins/` for guest
  `wasm32-unknown` modules).
* Declare `caps: []` in `package.blood` by default; request ambient capabilities only when strictly
  required by an OS/host adapter package, and keep test-only capabilities in `test_caps`.
* **Never import `std.crypto` or `pkg/tls` inside `blood/packages/`** while upstream marks them
  unaudited. Use non-cryptographic fingerprints (e.g., seeded FNV-1a lanes) for structural hashing
  and delegate real cryptography, E2EE, and TLS to audited Rust via `blood/ffi-bridge/`.
* Keep `0` `blood lint` findings and write fail-first unit tests, property tests, and `pkg/verify`
  checks (mutation gates / theorems) proving each new invariant fails when broken.
* Wire new Blood capabilities through `libbrulion_blood` / `src-tauri/src/blood_engine.rs` whenever
  feasible so the running app executes them directly without green stubs or fake fallbacks.

## Explicit allowed exceptions

New non-Blood code is permitted **only** when technically impossible in Blood or covered by one of
these five exceptions:

1. **Audited cryptography, E2EE, App Lock, and TLS.**
   `encryption.*`, `lock.*`, `brulion-crypto` (`rust/crates/brulion-crypto`),
   `brulion-encryption` (`rust/crates/brulion-encryption`),
   `brulion-applock` (`rust/crates/brulion-applock`), `rustls`, encrypted `publish`
   (`rust/crates/brulion-publish`), and remote HTTPS/TLS sync MUST remain in audited Rust
   (`rust/crates/brulion-platform-ffi`, `blood/ffi-bridge/`) until Blood's crypto/TLS is formally
   audited and approved by the owner.
2. **Thin UI & OS shell chrome.**
   Shipped React 19/TypeScript/CSS views (`web/`), thin Tauri v2/OS glue (`src-tauri/`,
   `src-tauri/plugins/brulion-android/` Kotlin), and native platform UI chrome
   (`blood/native-shells/`, `mobile/`) — rendering and OS integration only; new domain logic,
   parsers, validators, state machines, and orchestration go in Blood.
3. **External native runtimes & OS bridges.**
   Host `wasmi` runtime (`rust/crates/brulion-wasm-plugins`), PTY (`portable-pty`), Whisper/Sherpa
   STT inference, OS keychain/tray/WebView/filesystem watchers.
4. **Build, CI, packaging & test harnesses.**
   `nix/`, `.github/workflows/`, and minimal shell/Python/Node harness scripts.
5. **Surgical bugfixes in legacy non-Blood modules.**
   Small targeted fixes in existing Rust/TS files where rewriting the surrounding module is out of
   scope — any new feature module, parser, engine, CLI command, or WASM plugin MUST be written in
   Blood first (and wired through `libbrulion_blood` / `src-tauri/src/blood_engine.rs` whenever
   feasible).

## Exception hygiene (PR requirement)

When a pull request adds new non-Blood code under an exception above, state in the PR description:

* which exception number (1–5) applies,
* why implementing it in Blood was not used (e.g., audited crypto TCB, WebView chrome, external
  runtime, or surgical legacy bugfix), and
* any follow-up wiring needed through `blood/ffi-bridge/` or `src-tauri/src/blood_engine.rs`.

## Required verification commands

Run from the repository root (with `export PATH="$HOME/.local/blood:$PATH"`):

* Type/effect check: `(cd blood && blood --all-errors check)`
* Lint (must report `0` findings): `(cd blood && blood lint)`
* Tests (scoped to touched packages or full workspace): `(cd blood && blood test)`
* Zero unaudited crypto imports: `rg -n 'std\.crypto' blood/packages/` (comments explaining the ban
  are fine; zero actual `import std.crypto` / usage)
* Blood host parity check: `python3 tests/scripts/tst_blood_host_parity.py`
* C11 ABI verification: `./blood/scripts/test-cabi.sh`

When running concurrent `blood` commands inside `blood/`, pass a private database directory via
`--db /tmp/blood-<task>` so separate workers do not contend on the default store lock.
