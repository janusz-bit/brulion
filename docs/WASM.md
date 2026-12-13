# Brulion Browser WebAssembly Shell (`src-wasm/`)

`src-wasm/` builds the standalone **`brulion-wasm`** crate (`cdylib` + `rlib`), wrapping Brulion's
shared pure-Rust `brulion-app-shell` crate (all **133 typed JSON-RPC methods** and **7 `ShellEvent`
variants**, identical to `src-tauri/` and `web/src/rpc/protocol.ts`) over `wasm-bindgen` as
Brulion's sole browser runtime (without a native Tauri host), including multi-notebook creation/deletion
and the embedded offline **Brulion Documentation** (`docs/guide/{en,pl,de}`).

`src-wasm/Cargo.toml` is its own Cargo workspace (`resolver = "3"`) so its `Cargo.lock` stays
isolated from `rust/Cargo.lock` (main pure-Rust workspace & Nix CLI builds) and
`src-tauri/Cargo.lock`.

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

### Re-entrant `Fn` Bridge (`install_global_bridge`)

`install_global_bridge` in `src-wasm/src/lib.rs` shares ownership of `WasmAppShell` behind
`Rc<RefCell<Option<WasmAppShell>>>` and exports every bridge method (`rpc`, `subscribe`, the
returned `unsubscribe` callback, `exportSnapshot`, `importSnapshot`, and `dispose`) using
`Closure<dyn Fn(...)>` (`Closure::own_assert_unwind_safe`) rather than `FnMut`:

- Inside `rpc` and `importSnapshot`, the `RefCell` mutable borrow guard is explicitly dropped
  *before* `dispatch_callbacks(events, callbacks)` invokes JavaScript listeners.
- Because `wasm-bindgen`'s `FnMut` wrapper rejects recursive calls with an abort/panic, using `Fn`
  closures with scoped `RefCell` borrows lets synchronous JS event listeners (such as a
  `vault.changed` handler triggering `refreshCoreData` → `rpc(...)` or `exportSnapshot()`) safely
  re-enter `window.__BRULION_WASM__` without triggering a recursive-use panic or borrow conflict.

## Browser Integration (`window.__BRULION_WASM__` & `wasmPersistence.ts`)

Production browser builds (`VITE_ENABLE_WASM_AUTOBOOT=true` in `scripts/wasm-web-pack.sh`, which
defaults to `BRULION_BASE=./` so the static bundle and `brulion-web-wasm-<ver>.zip` work under `/`,
any subpath such as `/notatki/`, and GitHub Pages `/brulion/`) use `web/src/rpc/wasmAutoBoot.ts` to
dynamically import `<base>wasm/brulion_wasm.js` at runtime (resolving relative bases against
`document.baseURI` so Vite-bundled chunks under `assets/` load `<page>/wasm/brulion_wasm.js`)
without affecting desktop/Android Vite builds. `web/src/rpc/wasmLoader.ts` (`bootstrapWasmModule`,
`initWebRuntime`) and `web/src/rpc/transports/wasm.ts` detect `window.__BRULION_WASM__` (or a lazy
`window.__BRULION_INIT_WASM__` hook) matching `WasmBridge`, then automatically wire
`web/src/rpc/wasmPersistence.ts` (`attachWasmSnapshotPersistence`, `createIndexedDbStorage`,
`createLocalStorage`):

- On startup, any saved vault snapshot is loaded from IndexedDB (database `brulion-wasm`, object
  store `vault-snapshots`, key `brulion:wasm:snapshot:v1`; falling back to `localStorage` and
  in-memory storage when unavailable) and restored via `importSnapshot`, falling back cleanly to
  the localized demo vault if missing or corrupt.
- Whenever `brulion-wasm` emits a `vault.changed` `ShellEvent` (other than `reason: "closed"`),
  `exportSnapshot()` is debounced (500 ms) and persisted automatically, with lifecycle flushes on
  `beforeunload`, `pagehide`, and `visibilitychange` (`hidden`).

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

`export_snapshot()` returns a versioned JSON document containing every file under the active user
vault root (default `/brulion-web`), plus optional `extraVaults` and `recentVaults` entries for
additional user notebooks created in the browser. The embedded offline documentation notebook under
`/brulion-docs/<lang>` is intentionally excluded from `recentVaults` and from snapshot exports so
reloading the page always restores the user's own notebooks cleanly:

```json
{
  "version": 1,
  "vaultPath": "/brulion-web",
  "files": {
    "Witaj w Brulionie.md": { "encoding": "utf8", "data": "..." },
    "assets/preview.png": { "encoding": "base64", "data": "iVBORw0..." }
  },
  "extraVaults": {
    "/brulion-web-projects": {
      "Start.md": { "encoding": "utf8", "data": "..." }
    }
  },
  "recentVaults": [
    { "path": "/brulion-web", "name": "Brulion", "lastOpened": "2026-12-08T12:00:00Z" }
  ]
}
```

`import_snapshot(json)` validates schema version, path safety (rejecting path traversal), and
base64 payloads before replacing the in-memory vault directories, restoring `recentVaults`, and
rebuilding the live `VaultIndex`, emitting a `vault.changed` (`reason: "opened"`) `ShellEvent`.

## `wasm32-unknown-unknown` Target Configuration

- **`getrandom 0.3`**: Enabled with `features = ["wasm_js"]` under
  `[target.'cfg(target_arch = "wasm32")'.dependencies]` together with
  `rustflags = ['--cfg', 'getrandom_backend="wasm_js"']` in `src-wasm/.cargo/config.toml`.
- **`jiff 1.1`**: Enabled with `features = ["std", "alloc", "js"]` on `wasm32` so browser clock
  and timezone APIs never panic.
- **`mlua-sys 0.14`**: Enabled with `features = ["external"]` on `wasm32` to skip the `luau0-src`
  C++ build script; `brulion-app-shell` never instantiates the Luau VM in the browser.
- **`wasmi 2.0` (`brulion-wasm-plugins`)**: Compiled natively into `brulion_wasm.wasm` (100% pure
  Rust, zero C/C++ dependencies), enabling live discovery and sandboxed execution of WebAssembly
  plugins stored as special-folder Markdown notes (`Plugins/`, `Wtyczki/`, `Erweiterungen/`) via
  `extensions.list` and `extensions.runCommand` directly inside the browser over `MemFs` (see
  [docs/WASM-PLUGINS.md](WASM-PLUGINS.md)).

## Building & Verifying

Three GitHub Actions workflows verify and ship the Rust+WASM browser edition (the sole browser
runtime following Phase 10 removal of legacy Qt/Emscripten):

- **`.github/workflows/wasm-shell.yml`** — validates `src-wasm/Cargo.lock`, formatting, native
  Clippy + integration tests (covering all 133 RPC methods, multi-vault deletion, offline
  documentation, and snapshot round-trips),
  `wasm32-unknown-unknown` Clippy, and the linked `brulion_wasm.wasm` cdylib artifact on every
  push.
- **`.github/workflows/wasm-pages.yml`** — builds the relocatable production browser bundle
  (`BRULION_BASE=./`) via `scripts/wasm-web-pack.sh` (`dist-wasm-web/site/` and
  `dist-wasm-web/brulion-web-wasm-<ver>.zip`) and runs a Node 22 ESM runtime smoke test against the
  staged WASM module. It does not deploy Brulion's GitHub Pages site (below).
- **`.github/workflows/fdroid.yml`** — deploys GitHub Pages after each stable release: the
  published `brulion-web-wasm-<ver>.zip` is unpacked into **`app/`**
  (`https://janusz-bit.github.io/brulion/app/`), next to the download page and Brulion's own
  F-Droid repository in `repo/`. Because the bundle is built with relative addresses, the same zip
  runs under `app/` unchanged; `scripts/fdroid-repo.sh` checks that it holds `index.html`,
  `404.html`, `sw.js`, `manifest.webmanifest`, `wasm/brulion_wasm.js` and
  `wasm/brulion_wasm_bg.wasm` before the site goes up.
- **`.github/workflows/web-e2e.yml`** — runs the headless Chromium Playwright E2E suite across
  Desktop and Mobile viewports against the production bundle (below).

Local Rust/WASM verification:

```sh
cd src-wasm
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo clippy --locked --target wasm32-unknown-unknown --lib -- -D warnings
cargo build --locked --target wasm32-unknown-unknown --lib
# Produces target/wasm32-unknown-unknown/debug/brulion_wasm.wasm
```

To generate the browser JS/TS wrapper bundle for `web/` via `wasm-pack`, or build the full static
site and release zip:

```sh
npm --prefix web run wasm:build               # quick wasm-pack build into web/src/wasm/
BRULION_BASE=./ bash scripts/wasm-web-pack.sh # relocatable site/ + brulion-web-wasm-<ver>.zip (default base)
```

## Headless Chromium Playwright E2E Suite

`tests/web/wasm-app.e2e.mjs` (configured by `tests/web/wasm-app.config.mjs`) verifies the real
production React/Vite + `brulion_wasm` site in headless Chromium across two viewport projects:
**`desktop`** (`1280×800`) and **`mobile`** (`390×844`, `hasTouch: true`, `isMobile: true`).

The suite starts an ephemeral local HTTP server (`127.0.0.1:0`) serving `$BRULION_WASM_SITE`
(default `dist-wasm-web/site`) and checks:

1. **Real WASM auto-boot & layout hygiene** — confirms `window.__BRULION_WASM__` is live (not the
   mock fallback), seeded starter journal notes (`Witaj w Brulionie`, `Architektura WASM`) render,
   zero `[object Object]`, boot, `pageerror`, or `console.error` regressions occur, and the mobile
   viewport has zero horizontal overflow.
2. **Full core navigation** — exercises all 12 core views (`Tasks`, `Calendar`, `Search`, `Habits`,
   `Flashcards`, `Canvas`, `All Pages`, `Tags`, `Graph`, `Attachments`, `Settings`, `Journal`) via
   the Desktop Rail and Mobile Pill/Drawer.
3. **Interactive mutations & IndexedDB reload persistence** — quick-captures a journal note, adds
   and completes a task, switches live Dark (`Nocny 2`) → Light (`Papier 2`) theme and Polish →
   English language, verifies the debounced IndexedDB snapshot (`brulion-wasm` / `vault-snapshots`
   / `brulion:wasm:snapshot:v1`) is written, and confirms both captured content and completed task
   state survive a full `page.reload()`.

Running locally via `scripts/web-test.sh` (which also handles NixOS `nix-ld` browser libraries
automatically):

```sh
BRULION_BASE=./ bash scripts/wasm-web-pack.sh
scripts/web-test.sh --install            # first run: npm ci + Playwright Chromium
scripts/web-test.sh                      # Desktop + Mobile Chromium E2E
scripts/web-test.sh -- --project=mobile  # single viewport project
```

HTML reports and failure traces are written to `tests/web/playwright-report-wasm-app/` and
`tests/web/test-results-wasm-app/`. In CI, `.github/workflows/web-e2e.yml` runs on pull requests
touching `web/**`, `src-wasm/**`, `scripts/wasm-web-pack.sh`, or the Playwright config/spec (and
on `workflow_dispatch`), reusing `.github/workflows/wasm-pages.yml` (`deploy: false`) to build the
`brulion-wasm-web` artifact before running `npx playwright test -c wasm-app.config.mjs` and
uploading `web-wasm-e2e-report`.

For browser release bundling (`scripts/wasm-web-pack.sh`), the GitHub Pages layout and who deploys
it (`.github/workflows/fdroid.yml`: download page, `repo/`, `app/`; `wasm-pages.yml`'s own `deploy`
input is refused on a site that holds the F-Droid repository), and unified release orchestration,
see [docs/RELEASE_TAURI.md](RELEASE_TAURI.md), "GitHub Pages". The page moved from the Pages root
to `app/` keeps its notes: IndexedDB belongs to the origin (`<owner>.github.io`), not to the path.
