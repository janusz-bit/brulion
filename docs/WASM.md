# Brulion Browser WebAssembly Shell (`src-wasm/`)

`src-wasm/` builds the standalone **`brulion-wasm`** crate (`cdylib` + `rlib`), wrapping Brulion's
shared pure-Rust `brulion-app-shell` crate over `wasm-bindgen` for in-browser execution without
Tauri or Qt.

`src-wasm/Cargo.toml` is its own Cargo workspace (`resolver = "3"`) so its `Cargo.lock` stays
isolated from `rust/Cargo.lock` (Nix / C++ Qt CMake builds) and `src-tauri/Cargo.lock`.

## Architecture

- **`src-wasm/src/bridge.rs`** — Platform-neutral `BrowserShell` wrapping `brulion_app_shell::AppShell`
  over `brulion_vault::MemFs` and `BrowserClock`. Compiles and runs natively (`cargo test`) as well
  as on `wasm32-unknown-unknown`.
- **`src-wasm/src/clock.rs`** — `BrowserClock` implementing `brulion_host::Clock` using
  `js_sys::Date` on `wasm32` and `std::time::SystemTime` (or fixed injected timestamps) on native
  hosts.
- **`src-wasm/src/demo.rs`** — Seeds a localized Polish or English starter notebook at
  `/brulion-web` with today's and yesterday's journals, welcome/architecture notes, frontmatter
  properties, tasks with due dates and alarms, nested `#tags`, `[[wikilinks]]`, and a daily
  template.
- **`src-wasm/src/lib.rs`** — Thin `#[cfg(target_arch = "wasm32")]` `#[wasm_bindgen]` bindings
  exposing `WasmAppShell` and `install_global_bridge`.

## Browser Integration (`window.__BRULION_WASM__`)

`web/src/rpc/transports/wasm.ts` detects `window.__BRULION_WASM__` matching `WasmBridge`:

```ts
import init, { WasmAppShell, install_global_bridge } from 'brulion-wasm';

await init();
const shell = new WasmAppShell(navigator.language);

// Optional: restore a persisted vault snapshot from IndexedDB / OPFS / localStorage.
const saved = localStorage.getItem('brulion:snapshot');
if (saved) {
  shell.import_snapshot(saved);
}

// Attaches `{ rpc, subscribe, dispose, exportSnapshot, importSnapshot }` onto
// `globalThis.__BRULION_WASM__` matching `web/src/rpc/transports/wasm.ts`.
install_global_bridge(shell);
```

Alternatively, wrap `WasmAppShell` directly without `install_global_bridge`:

```ts
import init, { WasmAppShell } from 'brulion-wasm';

await init();
const shell = new WasmAppShell(navigator.language);

window.__BRULION_WASM__ = {
  rpc: (method, paramsJson) => shell.rpc(method, paramsJson),
  subscribe: (listener) => {
    const id = shell.subscribe(listener);
    return () => shell.unsubscribe(id);
  },
  dispose: () => {
    shell.dispose();
    shell.free();
  },
};
```

## Snapshot Persistence Format

`export_snapshot()` returns a versioned JSON document containing every file under the active vault
root (`/brulion-web`):

```json
{
  "version": 1,
  "vaultPath": "/brulion-web",
  "files": {
    "Witaj w Brulionie.md": { "encoding": "utf8", "data": "..." },
    "assets/preview.png": { "encoding": "base64", "data": "iVBORw0..." }
  }
}
```

`import_snapshot(json)` validates schema version, path safety (rejecting path traversal), and
base64 payloads before replacing the in-memory vault directory and rebuilding the live
`VaultIndex`, emitting a `vault.changed` (`reason: "opened"`) `ShellEvent`.

## `wasm32-unknown-unknown` Target Configuration

- **`getrandom 0.3`**: Enabled with `features = ["wasm_js"]` under
  `[target.'cfg(target_arch = "wasm32")'.dependencies]` together with
  `rustflags = ['--cfg', 'getrandom_backend="wasm_js"']` in `src-wasm/.cargo/config.toml`.
- **`jiff 1.1`**: Enabled with `features = ["std", "alloc", "js"]` on `wasm32` so browser clock
  and timezone APIs never panic.
- **`mlua-sys 0.14`**: Enabled with `features = ["external"]` on `wasm32` to skip the `luau0-src`
  C++ build script; `brulion-app-shell` only reads static built-in extension metadata and never
  instantiates the Luau VM in the browser.

## Building & Verifying

```sh
cd src-wasm
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo clippy --locked --target wasm32-unknown-unknown --lib -- -D warnings
```
