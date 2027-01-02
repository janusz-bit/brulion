# WebAssembly Plugins (`wasmi`)

Brulion runs **all** plugins — built-in modules (`nawyki`, `silownia`, `fiszki`, `asystent`),
synced notebook plugin notes (`Plugins/`, `Wtyczki/`, `Erweiterungen/`), ephemeral session plugins
(`app load --wasm`), and desktop Blood Scratch / REPL snippets — inside one pure-Rust
**WebAssembly Plugin Kernel** (`brulion-wasm-plugins` over `wasmi`, ABI v1/v2) sharing one notebook
API (`Host`), one declarative UI tree (`brulion.ui` / `viewtree`), one permission model (`write`,
`ai`, `app`), and one suspend/resume model (`ask`, `choose`, `form`, `ai`). Legacy Luau scripting
(`mlua` / `luau0-src`) was retired in Plugin Kernel Stage 2 (`docs/PLUGIN-KERNEL.md`).

Because `wasmi` is 100% pure Rust with zero C/C++ dependencies, WASM plugins execute identically
across **Tauri desktop** (Linux/Windows/macOS), **Android**, **`brulion-cli`**, and the
**browser WebAssembly edition (`src-wasm`)**.

---

## Plugin Notes in the Special Folder

A WASM plugin is stored as a normal Markdown note inside the notebook's special plugin folder:

* English: `Plugins/<Name>.md`
* Polish: `Wtyczki/<Nazwa>.md`
* German: `Erweiterungen/<Name>.md`

Only notes inside this special folder are recognized as WASM plugins — regular notes elsewhere in
the vault are never treated as executable WebAssembly binaries.

### Format 1: Self-contained Markdown note (recommended)

The `.wasm` binary is stored directly inside the note as a base64-encoded fenced block (optionally
gzip-compressed with ```` ```wasm+gzip ```` so a ~100 KB binary takes ~40 KB of wrapped text):

````markdown
---
tags: [plugin, wasm]
description: My custom WASM plugin
permissions: [write]
sha256: 0123456789abcdef...
---

# My Plugin

Documentation, changelog, and `[[links]]` to notes live right here alongside the binary.
Editing prose around the code block never changes the plugin's approval hash.

```wasm+gzip
H4sIAAAAAAAAA...
```
````

Supported fenced block languages:
* ```` ```wasm ```` / ```` ```wasm-base64 ```` — raw `.wasm` binary encoded in base64 (whitespace ignored).
* ```` ```wasm+gzip ```` / ```` ```wasm-gzip ```` — gzip-compressed `.wasm` binary encoded in base64.
* ```` ```wasm+deflate ```` — raw DEFLATE-compressed `.wasm` binary encoded in base64.

### Format 2: Companion `.wasm` file in the same folder

For large binaries, the note can reference a `.wasm` file sitting beside it inside the same
special folder (`Plugins/` or `Wtyczki/`):

```markdown
---
tags: [plugin, wasm]
description: Large WASM plugin
permissions: [write]
wasm: my-plugin.wasm
---

# My Plugin

Loaded from `Plugins/my-plugin.wasm`.
```

Path traversal (`..`, absolute paths, or paths outside the special folder) is always rejected.

### Overriding a built-in plugin

Like legacy shadow pages, a WASM plugin note with `overrides: silownia` (`zastępuje: silownia`)
or a title matching a built-in plugin (`Siłownia`, `Gym`, `Nawyki`, `Habits`, `Fiszki`,
`Flashcards`, `Asystent AI`) runs instead of the built-in module and inherits its bundled data
catalogs (`brulion.data(...)`).

---

## How to Generate a WASM Plugin

AI agents creating or testing Brulion plugins should also load the shipped
`packaging/agent/brulion-extensions/SKILL.md` skill (installed to
`share/brulion/agent-skills/brulion-extensions/SKILL.md`).

### Option 1: Blood (`v0.0.30`, recommended — Blood-first rule)

Under the Blood-first engineering policy (`.claude/rules/blood.md`, `docs/DECISIONS.md`), **Blood
(`v0.0.30`)** is Brulion's default language for new plugins. The fastest path is to scaffold a
standalone ABI v2 package with `brulion-cli`:

```bash
brulion-cli plugin new my-plugin --lang blood --dir ./my-plugin
```

That generates a self-contained `package.blood` (`caps: []`), `abi.blood` (guest allocator + host
call shim), `plugin.blood`, `plugin_tests.blood`, and `README.md`:

```blood
namespace brulion_plugin_my_plugin

pub fn plugin_manifest_json() -> str {
    "{\"abiVersion\":2,\"id\":\"my-plugin\",\"name\":\"my-plugin\",\"version\":\"0.1.0\",\"sourceLang\":\"blood\",\"declaredCaps\":[],\"permissions\":[],\"commands\":[{\"name\":\"hello\",\"label\":\"Hello\"}]}"
}

pub fn plugin_dispatch_json(req_json: str) -> str {
    if req_json.contains("\"name\":\"hello\"") {
        return "{\"ok\":true,\"value\":{\"message\":\"Hello from Blood — Zażółć gęślą jaźń\"}}"
    }
    "{\"ok\":false,\"error\":\"unknown call\"}"
}

@export("brulion_abi_version")
pub fn brulion_abi_version() -> i32 { ABI_VERSION_V2 }
```

Test, audit, and compile/relink (`blood build --target wasm32-unknown --emit cdylib --opt=z --lto=full`
with `BLOOD_CPU=-mno-simd128` + Section-2 `env -> brulion` import relinking) in one step:

```bash
brulion-cli plugin test ./my-plugin
brulion-cli plugin check ./my-plugin
brulion-cli plugin apply ./my-plugin --vault-note --vault ~/Notes
# Or hot-swap into the running desktop app:
brulion-cli plugin apply ./my-plugin --app
```

Inside the Brulion monorepo, `blood/packages/brulion_plugin_sdk/` provides the full Blood ABI v2
SDK (`PluginManifestV2`, `host.blood`, `ui.blood`, `builtin_slot`, 5-cardinality
`slot_resolver.blood`, `wasm_relink.blood`) and `blood/wasm-plugins/` builds all four built-in
plugins cleanly (`./blood/scripts/build-blood-plugins.sh`).

### Option 2: Rust with `brulion-plugin-sdk`

Brulion ships a minimal Rust guest SDK in `plugins/brulion-plugin-sdk` (supporting both ABI v1 via
`export_plugin!` and ABI v2 via `export_plugin_v2!`) and a ready-to-copy example in
`plugins/example-hello`. You can scaffold a standalone ABI v2 crate with
`brulion-cli plugin new my-plugin --lang rust --dir ./my-plugin`, or set one up manually:

1. **Install the `wasm32-unknown-unknown` target** (already included in `nix develop`):

   ```bash
   rustup target add wasm32-unknown-unknown
   ```

2. **Create a library crate (`Cargo.toml`)**:

   ```toml
   [package]
   name = "my-plugin"
   version = "0.1.0"
   edition = "2024"

   [lib]
   crate-type = ["cdylib"]

   [dependencies]
   brulion-plugin-sdk = { path = "../brulion-plugin-sdk" }

   [profile.release]
   opt-level = "z"
   lto = true
   codegen-units = 1
   panic = "abort"
   strip = true
   ```

3. **Implement `Plugin` (`src/lib.rs`)**:

   ```rust
   #![deny(unsafe_code)]

   use brulion_plugin_sdk::prelude::*;

   #[derive(Default)]
   struct MyPlugin {
       runs: i64,
   }

   impl Plugin for MyPlugin {
       fn manifest(&mut self) -> Value {
           json!({
               "id": "my-plugin",
               "name": "My Plugin",
               "description": "Counts pages and logs a quick note.",
               "commands": [
                   { "name": "hello", "label": "Say hello (WASM)" },
                   { "name": "quick-note", "label": "Quick note" }
               ],
               "views": [
                   {
                       "name": "overview",
                       "label": "Overview",
                       "icon": "sparkles",
                       "actions": ["bump"]
                   }
               ],
               "macros": [
                   { "name": "page-count", "description": "Total pages", "args": [], "example": "" }
               ]
           })
       }

       fn call(&mut self, req: CallRequest) -> Result<Value, String> {
           match (req.kind.as_str(), req.name.as_str(), req.action.as_str()) {
               ("command", "hello", _) => {
                   self.runs += 1;
                   let today = brulion::today()?;
                   let pages = brulion::pages(None)?.len();
                   Ok(json!(format!("Hello! {today} — {pages} pages (run #{})", self.runs)))
               }
               ("command", "quick-note", _) => {
                   let text = brulion::ask("What should I note?")?;
                   if text.is_empty() {
                       return Ok(Value::Null);
                   }
                   let today = brulion::today()?;
                   brulion::append_to_journal(&today, &format!("- {text}"))?;
                   Ok(json!(format!("Saved to {today}")))
               }
               ("view", "overview", _) => {
                   let count = brulion::pages(None)?.len();
                   Ok(ui::column(vec![
                       ui::heading("My Plugin"),
                       ui::stats(vec![
                           json!({ "label": "Pages", "value": count, "tone": "accent" }),
                           json!({ "label": "Runs", "value": self.runs }),
                       ]),
                       ui::row(vec![ui::button(
                           "Bump counter",
                           "bump",
                           json!({}),
                           Some(json!({ "primary": true })),
                       )]),
                   ]))
               }
               ("action", "overview", "bump") => {
                   self.runs += 1;
                   Ok(json!(self.runs))
               }
               ("macro", "page-count", _) => {
                   Ok(json!(brulion::pages(None)?.len().to_string()))
               }
               _ => Err(format!("unknown call {}/{}", req.kind, req.name)),
           }
       }
   }

   brulion_plugin_sdk::export_plugin!(MyPlugin);
   ```

4. **Compile to `.wasm` with remapped paths** (and optionally shrink with `wasm-opt`):

   A plain `cargo build --release --target wasm32-unknown-unknown` embeds your local `CARGO_HOME`,
   home directory, and path-dependency locations in panic strings — leaking local paths when you
   share the `.wasm` and making builds non-reproducible across machines. Pass `--remap-path-prefix`
   through `CARGO_ENCODED_RUSTFLAGS` (matching `scripts/build-wasm-plugins.sh`) so spaces in paths
   are handled cleanly and any ambient `RUSTFLAGS` or `build.rustflags` are kept out of the build.
   Because `rustc` applies the **last** matching `--remap-path-prefix`, order prefixes from
   broadest (`$HOME`, when distinct) to project directory to `CARGO_HOME`:

   ```bash
   project_dir=$(pwd -P)
   home_dir=${HOME:-}
   home_dir=${home_dir%/}
   cargo_home=${CARGO_HOME:-$home_dir/.cargo}
   [[ $cargo_home == /* ]] || cargo_home="$project_dir/$cargo_home"

   rustflags=()
   if [[ -n "$home_dir" && "$home_dir" != "$project_dir" && "$home_dir" != "$cargo_home" ]]; then
     rustflags+=("--remap-path-prefix=$home_dir=/user")
   fi
   rustflags+=(
     "--remap-path-prefix=$project_dir=/plugin"
     "--remap-path-prefix=$cargo_home=/cargo"
   )

   env -u RUSTFLAGS \
     CARGO_ENCODED_RUSTFLAGS="$(IFS=$'\x1f'; printf '%s' "${rustflags[*]}")" \
     cargo build --release --target wasm32-unknown-unknown

   # Verify no local project, CARGO_HOME, or HOME paths remain in the binary:
   (
     wasm=target/wasm32-unknown-unknown/release/my_plugin.wasm
     for p in "$project_dir" "$cargo_home" "$home_dir"; do
       [[ ${#p} -gt 2 ]] || continue
       if LC_ALL=C grep -aqF -- "$p" "$wasm"; then
         echo "Local path still present in $wasm: $p" >&2
         exit 1
       fi
     done
   )

   # Optional size optimization (from Binaryen; omit for reproducible builds unless pinned):
   wasm-opt -Os target/wasm32-unknown-unknown/release/my_plugin.wasm -o my_plugin.wasm
   ```

   For a standalone plugin outside the `plugins/` workspace with a local path dependency (such as
   `brulion-plugin-sdk = { path = "../brulion-plugin-sdk" }`), `$home_dir=/user` already strips
   your home prefix; if the dependency lives outside `$HOME` or you want identical bytes across
   checkouts, add `"--remap-path-prefix=$(cd ../brulion-plugin-sdk && pwd -P)=/sdk"` before the
   `$cargo_home` entry (and include that path in the verification `for` loop). To test with the
   bundled example inside `plugins/`, pass `--locked -p example-hello` to `cargo build` and inspect
   `target/wasm32-unknown-unknown/release/example_hello.wasm`. See
   [Rebuilding the Built-in WASM Plugins](#rebuilding-the-built-in-wasm-plugins) for how Brulion
   builds and verifies its reproducible built-in `.wasm` modules.

5. **Pack the `.wasm` into a Markdown plugin note in your notebook's special folder**:

   ```bash
   # Self-contained gzip+base64 note inside Plugins/My Plugin.md:
   brulion-cli --vault ~/Notes wasm pack my_plugin.wasm \
     --title "My Plugin" \
     --description "Counts pages and logs a quick note." \
     --permissions write

   # Verify in a dry-run sandbox:
   brulion-cli --vault ~/Notes wasm check "Plugins/My Plugin.md"

   # Test a command right from the CLI:
   brulion-cli --vault ~/Notes wasm run "Plugins/My Plugin.md" hello
   ```

   Pass `--raw` to store uncompressed base64 (```` ```wasm ````), or `--link` to copy `my_plugin.wasm`
   into `Plugins/` and write a companion-file note (`wasm: my_plugin.wasm`).

### Option 2: Go (TinyGo)

TinyGo compiles directly to freestanding `wasm32` without WASI:

```go
package main

import (
    "unsafe"
)

//go:wasmimport brulion host_call
func hostCall(opPtr, opLen, argsPtr, argsLen uint32) uint64

//go:wasmimport brulion host_read_result
func hostReadResult(dstPtr, dstLen uint32) int32

//export brulion_abi_version
func brulionAbiVersion() int32 { return 1 }

//export brulion_alloc
func brulionAlloc(n uint32) uint32 {
    buf := make([]byte, n)
    return uint32(uintptr(unsafe.Pointer(&buf[0])))
}

//export brulion_manifest
func brulionManifest() uint64 {
    s := `{"commands":[{"name":"ping","label":"Ping (TinyGo)"}]}`
    b := []byte(s)
    return (uint64(uintptr(unsafe.Pointer(&b[0]))) << 32) | uint64(len(b))
}

//export brulion_call
func brulionCall(reqPtr, reqLen uint32) uint64 {
    s := `{"ok":true,"value":"Pong from TinyGo WASM!"}`
    b := []byte(s)
    return (uint64(uintptr(unsafe.Pointer(&b[0]))) << 32) | uint64(len(b))
}

func main() {}
```

Compile and pack:

```bash
tinygo build -target=wasm-unknown -no-debug -o ping.wasm main.go
brulion-cli --vault ~/Notes wasm pack ping.wasm --title "Ping"
```

### Option 3: Zig

```zig
const std = @import("std");

extern "brulion" fn host_call(op_ptr: i32, op_len: i32, args_ptr: i32, args_len: i32) i64;
extern "brulion" fn host_read_result(dst_ptr: i32, dst_len: i32) i32;

var scratch: [65536]u8 = undefined;

export fn brulion_abi_version() i32 {
    return 1;
}

export fn brulion_alloc(len: i32) i32 {
    if (len <= 0 or len > scratch.len) return 0;
    return @intCast(@intFromPtr(&scratch[0]));
}

fn pack(slice: []const u8) i64 {
    const ptr: u64 = @intFromPtr(slice.ptr);
    const len: u64 = slice.len;
    return @bitCast((ptr << 32) | len);
}

export fn brulion_manifest() i64 {
    return pack("{\"commands\":[{\"name\":\"hi\",\"label\":\"Hi (Zig)\"}]}");
}

export fn brulion_call(_: i32, _: i32) i64 {
    return pack("{\"ok\":true,\"value\":\"Hello from Zig WASM!\"}");
}
```

Compile and pack:

```bash
zig build-exe plugin.zig -target wasm32-freestanding -fno-entry -rdynamic -O ReleaseSmall -femit-bin=zig_plugin.wasm
brulion-cli --vault ~/Notes wasm pack zig_plugin.wasm --title "Zig Hello"
```

### Option 4: C (Clang)

```bash
clang --target=wasm32 -nostdlib -Oz \
  -Wl,--no-entry -Wl,--export=brulion_abi_version \
  -Wl,--export=brulion_alloc -Wl,--export=brulion_manifest \
  -Wl,--export=brulion_call -Wl,--allow-undefined \
  plugin.c -o c_plugin.wasm
brulion-cli --vault ~/Notes wasm pack c_plugin.wasm --title "C Plugin"
```

### Option 5: AssemblyScript (TypeScript)

```bash
npx asc plugin.ts --target release --noExportMemory=false -o as_plugin.wasm
brulion-cli --vault ~/Notes wasm pack as_plugin.wasm --title "AS Plugin"
```

---

## Rebuilding the Built-in WASM Plugins

All four built-in plugins (`nawyki`, `silownia`, `fiszki`, `asystent`) live in the `plugins/` Cargo
workspace (`plugins/{nawyki,silownia,fiszki,asystent}`) and compile to `wasm32-unknown-unknown`:

```bash
nix develop --command ./scripts/build-wasm-plugins.sh
```

The script compiles every built-in plugin (and the `example-hello` test fixture) with
`--locked --release --target wasm32-unknown-unknown`, stages the artifacts unchanged into `rust/crates/brulion-wasm-plugins/builtin/*.wasm` and
`rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm`, and writes a deterministic
`rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256` manifest (`sha256sum -c` compatible,
sorted by POSIX path). The manifest hashes every non-hidden source/config file under `plugins/`
(excluding `target/`, including `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, and `.cargo/`
if present) together with all five staged `.wasm` binaries.

The build is **reproducible**: the same sources and the toolchain pinned by
`plugins/rust-toolchain.toml` (the one of `nix develop` and of CI) give the same bytes on every
machine, whatever the checkout's path and `CARGO_HOME`:

* the checkout and `CARGO_HOME` are remapped with `--remap-path-prefix` to `/brulion` and `/cargo`,
  so no builder's absolute path (a home folder, a registry) lands in a panic location; workspace
  members already compile with paths relative to `plugins/`, and the standard library's read
  `/rustc/<commit>/`. The flags go through `CARGO_ENCODED_RUSTFLAGS`, which also keeps a builder's
  `RUSTFLAGS` and `build.rustflags` out of the build;
* there is no post-processing: the script does not run `wasm-opt` (Binaryen is in neither
  `nix develop` nor CI, and running it only where it happened to be on `PATH` gave different bytes
  per machine);
* a staged binary that still holds the checkout's, `CARGO_HOME`'s or `HOME`'s path fails the build.

At build time, `brulion-wasm-plugins/build.rs` compresses the four built-in `.wasm` binaries with
raw DEFLATE and embeds them lazily into every Brulion binary (desktop, Android, CLI, and browser
WASM).

### Freshness verification and CI

Whenever you edit anything under `plugins/`, re-run `./scripts/build-wasm-plugins.sh` and commit
both the rebuilt `.wasm` binaries and the updated `builtin/SOURCE_SHA256`. When a plugin's commands
or their labels changed, also rewrite `builtin/commands.json`, the list of the commands the app
offers of each built-in (it is read at start instead of compiling the plugins):

```bash
(cd rust && BRULION_WRITE_BUILTIN_COMMANDS=1 cargo test -p brulion-wasm-plugins --test builtin_commands)
```

That test, run without the variable, fails when the file is not what the plugins' own manifests
register, in every interface language.

* **Local freshness check:**
  ```bash
  (cd rust && cargo test -p brulion-wasm-plugins --test builtin_freshness)
  ```
  Verifies that `builtin/SOURCE_SHA256` matches every tracked file under `plugins/` (catching
  modified, added, or deleted files) and every committed `.wasm` binary byte-for-byte, and that no
  committed `.wasm` binary holds a builder's absolute path.
* **Reproducibility check:**
  ```bash
  nix develop --command bash tests/scripts/tst_build_wasm_plugins.sh
  ```
  Copies the workspace and the script into two checkouts at different paths (one with spaces and
  Polish letters), builds in each with an empty `CARGO_HOME` of its own, and expects the five
  `.wasm` files and `builtin/SOURCE_SHA256` of both builds to equal each other and the committed
  files byte-for-byte, with no checkout's, `CARGO_HOME`'s or `HOME`'s path in any binary. It needs
  the network for the crates.
* **CI workflow (`.github/workflows/plugins.yml`):** Triggered on changes to `plugins/**`,
  `scripts/build-wasm-plugins.sh`, `rust/crates/brulion-wasm-plugins/builtin/**`,
  `rust/crates/brulion-wasm-plugins/tests/fixtures/**`, `tests/scripts/tst_build_wasm_plugins.sh`,
  and the freshness verifier/workflow files. Runs `cargo metadata --locked`,
  `cargo fmt --all --check`, native and `wasm32-unknown-unknown` `cargo clippy -- -D warnings`,
  `cargo test --workspace`, then rebuilds the built-in plugins in place with
  `scripts/build-wasm-plugins.sh` and fails if any `.wasm` file or `builtin/SOURCE_SHA256` differs
  from the committed one, runs `tests/scripts/tst_build_wasm_plugins.sh`, and the
  `brulion-wasm-plugins` `builtin_freshness` test.

---

## ABI v1 Reference (`brulion_wasm_v1`)

### Host imports (module `"brulion"`)

| Import | Signature | Description |
|---|---|---|
| `host_call` | `(op_ptr: i32, op_len: i32, args_ptr: i32, args_len: i32) -> i64` | Invokes a host API operation with UTF-8 operation name and JSON argument object. High 32 bits of return value = status (`0` OK, `1` error); low 32 bits = byte length of host response buffer. |
| `host_read_result` | `(dst_ptr: i32, dst_len: i32) -> i32` | Copies the last host response (UTF-8 JSON on status `0`, UTF-8 error text on status `1`) into guest linear memory. |

### Guest exports

| Export | Signature | Required | Description |
|---|---|---|---|
| `memory` | Linear memory | Yes | Guest memory buffer read/written by the host. |
| `brulion_alloc` | `(len: i32) -> i32` | Yes | Allocates `len` bytes in guest memory for incoming request JSON. |
| `brulion_dealloc` | `(ptr: i32, len: i32)` | Optional | Frees buffers allocated by `brulion_alloc` or returned from manifest/call. |
| `brulion_abi_version` | `() -> i32` | Optional | Returns `1` (defaults to `1` if omitted). |
| `brulion_manifest` | `() -> i64` | Yes | Returns packed `(ptr << 32) \| len` pointing to UTF-8 manifest JSON. |
| `brulion_call` | `(req_ptr: i32, req_len: i32) -> i64` | Yes | Receives `{"kind","name","action","params"}` JSON and returns packed `(ptr << 32) \| len` pointing to `{"ok":true,"value":...}` or `{"ok":false,"error":"..."}`. |

### Reactions (`hooks`)

`"hooks": ["task", "save"]` in the manifest names the events the plugin reacts to — those of
`brulion.on` in [docs/EXTENSIONS.md](EXTENSIONS.md) "Hooks", with the same rules, fields and limits
(a call's time is bounded by instructions, below, not by seconds). Each is a call with `kind = "hook"`, the event as `name` and its fields as `params`:

```rust
("hook", "task", _) => {
    if req.params["task"] == "x" && req.params["source"] == "app" {
        let done = req.params["plain"].as_str().unwrap_or_default();
        brulion::append_to_journal(&brulion::today()?, &format!("- Done: {done}"))?;
    }
    Ok(Value::Null)
}
```

The desktop and the Android app make these calls; the browser edition makes none.

### Host operations (`op`)

* **Reading:** `pages`, `page`, `read`, `blocks`, `search`, `query`, `lines`, `attachments`, `links`, `revision`, `checkExtension`, `data`
* **Writing (`permissions: [write]`):** `write`, `appendToJournal`, `appendToPage`, `replaceBlock`, `insertBlock`, `removeBlock`, `setTask`, `setProperty`, `setProperties`, `replaceLine`, `insertLine`, `removeLine`
* **Helpers:** `today`, `now`, `daysBetween`, `addDays`, `addMonths`, `weekday`, `weekStart`, `weekdayName`, `monthName`, `sorted`, `fold`, `lower`, `plain`, `formatNumber`, `parseRecurrence`, `parseWeekdays`, `formatRecurrence`, `toUtc`, `fromUtc`, `lang`, `uiLang`, `log`, `status`, `timer`, `stopTimer`, `timer.set`, `timer.clear`, `timer.list`, `notify`, `setting`, `settings`, `setSetting`, `aiModel`
* **Suspending calls (via `wasmi` resumable host traps):** `ask`, `choose`, `form`, `ai` (`permissions: [ai]`). A plugin is in one call at a time: its next command cancels a question that still waits, and the call after a cancelled one gets a fresh instance (what the plugin kept in memory is gone, as after a trap)
* **App scripting (`permissions: [app]`):** `app.state`, `app.commands`, `app.settings`, `app.get`, `app.set`, `app.navigate`, `app.open`, `app.back`, `app.run`, `app.toast`, `app.theme`, `app.contribute`, `app.remove`, `app.contributions`, `app.decorate`, `app.decorators`, `app.inputRule`, `app.inputRules`, `app.tagStyle`, `app.tagStyles`, `app.replaceView`, `app.replacedViews`

---

## Sandbox and Limits

* **Zero WASI imports:** A WASM plugin cannot open files, sockets, environment variables, or the OS clock. All notebook access passes through `Host` and its permission checks.
* **Memory limit:** Each plugin runs in its own isolated `wasmi::Store` with a `StoreLimitsBuilder` cap (default **64 MiB** linear memory).
* **Instruction budget (unbypassable timeout):** `wasmi` fuel metering terminates infinite loops (`Status::Timeout`) cleanly without affecting other plugins or the UI: 500 000 000 a call (`DEFAULT_CALL_FUEL`), 50 000 000 a macro or a template variable (`DEFAULT_MACRO_FUEL`). A long answer of the host is the usual reason to run into it: `brulion_plugin_sdk::ffi::call_host_as::<T>` reads one into a type with the fields you need, for about a third of what a `Value` with all of them costs; a type that borrows its texts (`#[serde(borrow)] Cow<str>`) from the answer of `ffi::call_host_text` cuts that further (and avoids re-validating skipped UTF-8 bytes, since ABI v1 guarantees valid UTF-8 from `serde_json::to_vec`). With `serde_json` at `opt-level = "s"`, ten daily habits over a year take ~126 M instructions for `habit list` (down from 532 M). The other reason is a large view: `json!` copies a tree it is given, the builders of `ui` move it. Only `brulion-cli habit list`, with the built-in habits plugin, may take more (10 000 000 000).
* **Decompression cap:** Embedded `wasm+gzip` / `wasm+deflate` blocks are bounded to **16 MiB** decompressed to prevent decompression bombs.
* **Content-preserving writes:** Block and line writes require hashed `ItemRef` references (`file.md#L3@hash`) and reject stale writes (`stale:`) as well as non-note paths.
* **Approval hash:** `sha256` covers the decoded `.wasm` bytes and sorted permissions so synced or modified binaries are detected reliably.

---

## ABI v2 (Plugin Kernel Stage 1)

`brulion-wasm-plugins` negotiates `brulion_abi_version() -> 1` or `2` (rejecting any other value) and enforces a **64 KiB** cap on `brulion_manifest` (`MAX_MANIFEST_BYTES`):

* **Extended manifest fields (`#[serde(default)]`):** `abiVersion`, `version`, `icon`, `requires`, `defaultEnabled`, `sourceLang`, `declaredCaps`, `contributions`, `decorators`, `replaceViews`, `inputRules`, `tagStyles`, `theme`, `middleware`, `toolsets`, `seams`, and `docs` (`readme` + `topics`).
* **Capability & dependency validation:** `declaredCaps` are checked fail-closed against `granted_permissions` (`canonical_cap_permission`), and `requires` are checked for cycles (`validate_dependency_graph`) and missing dependencies (`missingRequires`).
* **Atomic stage-and-swap & `brulion_dispose`:** Reloading a plugin instantiates and stages the new generation (`gen_id`) before committing; if compilation, validation, instantiation, or `brulion_manifest` checks fail, the previous generation stays active untouched. When a new generation commits or a plugin unloads, the engine runs optional `brulion_dispose()` best-effort, stops tracked plugin timers (`timer.set`/`timer.clear`/`timer.list`), and atomically unwinds old effects.
* **Host extensions:** Adds `timer.set`, `timer.clear`, `timer.list`, `app.decorate`, `app.decorators`, and `app.remove` for `"decorate"`.
* **Live control & introspection:** Exposed via `app load --wasm <file>` (IPC `wasmBase64`), `runtime.inspect` / `runtimeInspect` / `brulion-cli wasm inspect [--app]`, and `plugin.docs.{list,read}` / `pluginDocsList` / `pluginDocsRead` / `brulion-cli wasm docs`.

---

## Dual-Track Self-Extension & Blood Scratch / REPL (Plugin Kernel Stage 5)

### Track 1: Ephemeral Session Plugins (`app load --wasm`)

* `brulion-cli app load <id> --wasm <file.wasm> [--permissions ...]` (or `--project <dir>` to compile and relink locally) loads a `.wasm` binary strictly in memory for the current session (`ephemeral: true`, cleared automatically on restart or notebook switch).
* Read-only plugins (no `write`/`ai`/`app` permissions or privileged `declaredCaps`) activate immediately.
* Privileged ephemeral plugins stage in memory (`pending_ephemeral`) and emit `brulion://ephemeral-plugin-approval`, opening `ShellExtensionApproval` in the desktop window to show the sender, short SHA-256, byte size, `sourceLang`, ABI version, requested permissions, `declaredCaps`, and declared commands/views/slots/decorators/toolsets/seams/middleware before execution. Approval (`ext_vm_approve_ephemeral`) and rejection (`ext_vm_reject_ephemeral`) are WebView-only Tauri commands — never reachable over the IPC socket.
* In **Extensions → Installed**, active ephemeral plugins display `Session only`, `gen #<N>`, and `ABI v2` badges alongside one-click **Export to notebook** (`ext_vm_export_ephemeral` / `brulion-cli plugin export <id>`, which writes a note under `Plugins/` without auto-approving it) and **Revert / Unload** (`ext_vm_unload_live`).

### Track 2: Durable Authoring (`plugin new` / `check` / `test` / `apply`)

* `brulion-cli plugin new <name> --lang blood|rust [--dir <path>]` scaffolds a standalone ABI v2 plugin package (manifest, command, view, toolset, unit tests, and `README.md`).
* `brulion-cli plugin check <path>` validates `package.blood` `caps` (for Blood projects), compiles/relinks or reads the `.wasm` binary, enforces zero WASI imports via the pure-Rust Section-2 relinker (`rust/crates/brulion-wasm-plugins/src/relink.rs`), validates `declaredCaps` against requested permissions, and dry-runs `brulion_manifest` + dependency-graph checks inside `wasmi`.
* `brulion-cli plugin test <path>` runs guest unit tests (`blood test` / `cargo test`), then executes the full `plugin check` audit and dry-run `wasmi` view/command smoke checks.
* `brulion-cli plugin apply <path>` compiles Blood (`blood build --target wasm32-unknown --emit cdylib --opt=z --lto=full` + Section-2 `env -> brulion` relink) or Rust (`wasm32-unknown-unknown` with `--remap-path-prefix`), repacks `--vault-note` files preserving surrounding prose without ever writing `ext-approvals.json`, or hot-swaps generations atomically via IPC `pluginApply` with rollback on failure.

* **Blood SDK (ABI v2, `v0.0.30`):** `blood/packages/brulion_plugin_sdk/` implements full ABI v2 (`PluginManifestV2`, `builtin_slot`, and the 5-cardinality `slot_resolver.blood`) under the Blood-first engineering rule (`.claude/rules/blood.md`, `.agents/skills/blood-dev/SKILL.md`). `blood/packages/brulion_shell/` implements all 9 Plugin Kernel RPCs natively (`231 NativeBlood + 12 RustCryptoFfi + 0 deferred` = `243` total RPCs).

### Optional Desktop Blood Scratch / REPL

* In **Extensions → Plugin console** (and `brulion-cli app eval`), desktop builds with an external `blood` toolchain on `PATH` (or configured per device in **Settings → Extensions → Blood toolchain path**, persisted in `shell-state.json` only) compile Blood snippets into zero-WASI `wasm32-unknown` modules inside an owner-only `0o700` cache directory and run them in `wasmi` (`timeout_ms = 2000`, `64 MiB`, read-only by default unless **Allow writes** / `--allow-write` is enabled).
* On Browser WASM, Android, or desktop machines without `blood`/`wasm-ld`, Brulion honestly reports `blood_toolchain_unavailable` in both UI and CLI.
