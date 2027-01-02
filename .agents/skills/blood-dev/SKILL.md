---
name: blood-dev
description: Write, port, test, lint, and wire Blood v0.0.30 packages, C11 ABI bindings, Tauri v2 blood-engine RPC routes, native client codegen, and guest WASM plugins in Brulion. Use it when adding or modifying code under blood/, wiring RPCs in src-tauri/src/blood_engine.rs, regenerating blood/native-clients/, building Blood WASM plugins, or checking Blood host parity.
---

# Blood Development in Brulion

Follow the **Blood-first rule** (`.claude/rules/blood.md`, `docs/DECISIONS.md` 2027-01-02): all new
domain logic, parsers, validators, codecs, state machines, orchestration controllers, CLI features,
and WASM plugins are written in **Blood (`v0.0.30`)** under `blood/packages/` (or
`blood/wasm-plugins/` for guest `wasm32-unknown` modules) unless technically impossible or covered
by an explicit exception in `.claude/rules/blood.md`.

## Verified Architecture State

- **Workspace (`blood/workspace.blood`)**: pinned to `0.0.30`; `38` workspace packages (`34/38`
  with `caps: []`), `253` `.blood` files, `180,679` `.blood` LOC, `352/352` workspace tests, and
  `0` `std.crypto` imports.
- **Canonical JSON-RPC contract**: `243` methods (`231 NativeBlood` + `12 RustCryptoFfi` + `0`
  deferred). Audited crypto/E2EE/App Lock/TLS stays in Rust (`blood/ffi-bridge/`,
  `contracts/brulion_ffi.h`, `docs/THREAT_MODEL.md`).
- **Host commands (`blood/packages/brulion_host/registry.blood` vs `src-tauri/src/lib.rs`)**: `285`
  non-`rpc` host commands (`144` `.NativeBlood`, `51` `.HostTlsRequired`, `63`
  `.HostRuntimeRequired`, `25` `.PlatformAdapter`, `2` `.RetireWebview`).
- **Live Tauri v2 Blood Engine (`src-tauri/src/blood_engine.rs`)**: `12` contract-exact RPCs
  routed through `libbrulion_blood` (`writing.diff`, `qr.encode`, `dates.parse`,
  `writing.presets`, `writing.request`, `writing.finish`, `editor.inputRule`, `editor.pasteHtml`,
  `io.formats`, `page.qr`, `tags.list`, `editor.headings`), plus `12` audited Rust TCB methods
  pinned. Verified with `531` C11 host assertions (`cdylib` and `staticlib`).
- **Plugin Kernel (ABI v2)**: pure-WASM `wasmi` after complete Luau removal (Stage 2). Guest SDK
  lives in `blood/packages/brulion_plugin_sdk/` (ABI v2 + 5-cardinality `slot_resolver.blood`).
- **Shell status (`docs/DECISIONS.md`)**: Tauri v2 + `web/` is the active shipped desktop and
  Android shell (2026-12-31). Native-shell cutover (`GTK4`, `SwiftUI`, `WinUI 3`, `Compose`) is
  paused side by side in CI; `blood/packages/brulion_desktop_ui/` is a paused reference artifact
  (2026-12-27).

## Allowed Non-Blood Exceptions (`.claude/rules/blood.md`)

New non-Blood code is allowed only for: (1) audited crypto/E2EE/App Lock/TLS, (2) thin UI and OS
shell chrome (`web/`, `src-tauri/`, `blood/native-shells/`, `mobile/`), (3) external native
runtimes/bridges (`wasmi`, PTY, STT, keychain/tray/WebView/watchers), (4) build/CI/test harnesses,
and (5) surgical bugfixes in legacy non-Blood modules. Name the exception number (1–5), rationale,
and follow-up wiring in the PR description.

## Toolchain Setup & Concurrent Isolation

Install Blood `v0.0.30` (matching `.github/workflows/blood.yml`) and fetch workspace packages:

```bash
export PATH="$HOME/.local/blood:$PATH"
# If ~/.local/blood/blood is missing:
gh release download v0.0.30 --repo anomalyco/blood --pattern "blood-*-linux-x86_64.tar.gz" -D /tmp/blood-dl
mkdir -p "$HOME/.local/blood" && tar -xzf /tmp/blood-dl/blood-*-linux-x86_64.tar.gz -C "$HOME/.local/blood"
blood --version
(cd blood && blood pkg fetch)
```

For concurrent workers or parallel commands inside `blood/`, pass a private `--db` directory so
processes never contend on the default store lock:

```bash
(cd blood && blood --db /tmp/blood-task --all-errors check)
(cd blood && blood --db /tmp/blood-task lint)
(cd blood && blood --db /tmp/blood-task test brulion_dates)
```

Clean up `/tmp/blood-task` when finished. Do not compile heavy Blood/Rust/Tauri suites on
memory-constrained hosts (e.g. Raspberry Pi 4); rely on `.github/workflows/blood.yml` there.

## Package Conventions

- Declare `caps: []` in `package.blood` by default; request ambient capabilities only in OS/host
  adapter packages and keep test-only capabilities in `test_caps`.
- **Never import `std.crypto` or `pkg/tls` inside `blood/packages/`.** Use non-cryptographic
  fingerprints for structural hashing and delegate real cryptography/TLS to audited Rust via
  `blood/ffi-bridge/`. Check with: `rg -n 'std\.crypto' blood/packages/`.
- Keep `0` `blood lint` findings across every touched package.
- Write **fail-first tests** (unit tests, property-based tests, and `pkg/verify` theorems/mutation
  gates) — confirm the new test fails when the fix or invariant is broken.
- Include **Polish UTF-8 text with diacritics (`ąćęłńóśźż`)**, empty/boundary inputs, and
  malformed inputs in parser, search, editor, and i18n tests.
- Keep user-visible native strings in `blood/packages/brulion_ui_state/i18n.blood` aligned with
  `en` / `pl` / `de` copy standards (`docs/UI-COPY.md`, `ui-copy` skill).

## Regenerating Native Client Codegen (`blood/native-clients/`)

When changing RPC definitions or host IR in `blood/packages/brulion_codegen/`, regenerate the
materialized GTK4, Swift, Kotlin, and C# files checked by
`blood/packages/brulion_codegen/codegen_tests.blood`:

```bash
(cd blood && BRULION_CODEGEN_WRITE=1 blood --db /tmp/blood-codegen test brulion_codegen)
```

Review the diff under `blood/native-clients/` and re-run without `BRULION_CODEGEN_WRITE=1` to
confirm byte-for-byte agreement.

## Verification Workflows

### 1. C11 ABI (`cdylib` & `staticlib`)

Builds `libbrulion_blood.so`, `libbrulion_blood.a`, and `blood/cabi/brulion_blood_ffi.h`, then
compiles and runs `blood/cabi/test_cabi_host.c` against both artifacts (`531` assertions):

```bash
BLOOD_DB=/tmp/blood-cabi ./blood/scripts/test-cabi.sh
```

### 2. Tauri v2 `Shadow` → `Active` Cutover (`src-tauri/src/blood_engine.rs`)

Verifies both the default `libloading` build and `--features blood-engine` linked C11 parity,
contract checks (`documented_events_and_commands_match_the_code`), `clippy -D warnings`, and
`cargo deny`. Pass `--desktop` to build `web/dist` and run the live Xvfb desktop smoke test:

```bash
./blood/scripts/test-tauri-blood.sh            # default + linked blood-engine parity
./blood/scripts/test-tauri-blood.sh --desktop  # also builds & runs real desktop E2E
```

### 3. Guest WASM Plugins (ABI v2)

Stages an isolated Blood workspace (`zero brulion_shell` coupling), compiles the built-in plugins
under `blood/wasm-plugins/`, relinks Section 2 (`wasm-ld`), and runs
`blood/wasm-plugins/test-blood-plugins-wasm.mjs`:

```bash
./blood/scripts/build-blood-plugins.sh
```

When changing plugin APIs or typed slot resolution, inspect
`blood/packages/brulion_plugin_sdk/slot_resolver.blood` and `docs/PLUGIN-KERNEL.md`.

### 4. Host Command Parity

Confirms 1:1 parity between `tauri::generate_handler![...]` in `src-tauri/src/lib.rs` and
`canonical_host_commands()` in `blood/packages/brulion_host/registry.blood`:

```bash
python3 tests/scripts/tst_blood_host_parity.py
```

### 5. Native Shells & Differential Parity (when touched)

- Native shell builds (paused for cutover, kept green in CI): `./blood/scripts/test-native-shells.sh`
- Cross-runtime differential parity harness: `blood/scripts/test-differential-parity.py`
