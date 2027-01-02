---
name: brulion-extensions
description: "Create, edit, test, audit, package, and deploy Brulion extensions as pure WebAssembly plugins (Plugin Kernel ABI v2) in Blood v0.0.30 or Rust (brulion-plugin-sdk), including commands, declarative UI views, 5-cardinality UI slot decorators, macros, template variables, hooks, capability seams (toolsets, prompt-sections, importer, exporter, webhook-trigger), and bounded middleware. Use it when the user asks to write, fix, inspect, port, or customize a Brulion plugin or extension."
---

# Creating Brulion Extensions (WASM Plugin Kernel ABI v2)

Brulion executes extensions exclusively as sandboxed **WebAssembly (WASM)** modules inside a
pure-Rust `wasmi` runtime across desktop, Android, `brulion-cli`, and the browser edition.
Legacy Luau scripting was completely removed in Plugin Kernel Stage 2 (`luau_removed`).

- **Recommended language**: **Blood `v0.0.30`** (`--lang blood`, `caps: []`) — Brulion's primary
  language.
- **Alternative language**: **Rust `edition 2024`** (`--lang rust`, `brulion-plugin-sdk` with
  `export_plugin_v2!`).
- **Full wire schemas, all host ops, all 15 contribution slots, all 24 decorator targets, seam
  JSON payloads, and middleware contracts**: see `references/abi-v2-reference.md` beside this skill.

## Hard security & architecture invariants (never violate)

1. **Strict zero-WASI sandbox (Section-2 import allowlist):** A plugin `.wasm` may ONLY import
   `brulion.host_call` and `brulion.host_read_result`. Any `wasi_snapshot_preview1`, `env`, or
   other import is rejected fail-closed by `wasmi` and `plugin check`.
2. **Blood packages declare zero ambient authority:** In `package.blood`, ALWAYS keep `caps: []`
   (test-only capabilities go in `test_caps`).
3. **Least-privilege permissions:** Keep `declaredCaps` and `permissions` empty (`[]`) for
   read-only plugins. Request only what the plugin genuinely needs from `"write"`, `"ai"`, `"app"`.
4. **Device-local approval is sacred:** NEVER create, edit, or forge `.brulion/ext-approvals.json`.
   `plugin apply --vault-note` and `plugin export` write unapproved plugin notes in `Plugins/` (or
   `Wtyczki/` / `Erweiterungen/`); the user approves the exact SHA-256 digest and permissions
   explicitly inside Brulion (**Read and run**).
5. **Protected UI slots:** `settings` and `extensions` can NEVER be replaced, wrapped, or
   decorated. Built-in fenced block renderers (`calc`, `dataview`, `mermaid`, `chart`, `base`,
   `view`) can NEVER be overridden by `note.blockRenderer`.
6. **Compare-and-swap writes:** Never clobber concurrent sync edits — pass the exact block/line
   `ref` from reads (`blocks`, `query`, `search`, `lines`) into `replaceBlock`, `insertBlock`,
   `removeBlock`, `setTask`, `setProperty`, `replaceLine`, etc.

## End-to-end authoring workflow

Follow this exact loop whenever building or modifying a plugin:

### Step 1: Read live docs and inspect the runtime
```sh
brulion-cli extension docs sections                 # list host API doc headings
brulion-cli extension docs Views                    # read a specific host API section
brulion-cli plugin docs                             # list plugins with embedded README/topics
brulion-cli wasm list                               # list built-ins and vault Plugins/ notes
brulion-cli wasm inspect --app                      # inspect live generations, ABI, effect graph
brulion-cli wasm seams --app                        # inspect registered capability seams
brulion-cli wasm profile --app                      # inspect 4-layer profile & active toolsets
```
(Omit `--app` when working offline against `--vault <dir>` without a running desktop app.)

### Step 2: Scaffold a standalone ABI v2 plugin
```sh
# Blood v0.0.30 (recommended; self-contained abi.blood, compiles standalone outside Brulion repo)
brulion-cli plugin new my-plugin --lang blood --permissions write

# Or Rust (wasm32-unknown-unknown + export_plugin_v2!)
brulion-cli plugin new my-plugin --lang rust --permissions write
```
`plugin new` creates a manifest with `abiVersion: 2`, starter `hello` command, `summary` view,
disabled-by-default `tools` toolset, embedded `docs.readmeMarkdown`, and unit tests covering
Polish UTF-8 (`ąćęłńóśźż`).

### Step 3: Implement `brulion_manifest` and `brulion_call`

#### Blood `v0.0.30` template (`plugin.blood` + scaffolded `abi.blood`)
```blood
namespace brulion_plugin_my_plugin

pub fn plugin_manifest_json() -> str {
    "{\"abiVersion\":2,\"id\":\"my-plugin\",\"name\":\"My Plugin\",\"version\":\"0.1.0\",\"sourceLang\":\"blood\",\"declaredCaps\":[\"write\"],\"permissions\":[\"write\"],\"commands\":[{\"name\":\"daily-note\",\"label\":\"Log daily summary\",\"palette\":true}]}"
}

pub fn plugin_dispatch_json(req_json: str) -> str needs { WasmBrulionHost } {
    if req_json.contains("\"name\":\"daily-note\"") {
        let today = host_call_json("today", "{}")
        let _ = host_call_json("log", "{\"text\":\"daily-note invoked\"}")
        return "{\"ok\":true,\"value\":{\"today\":" + today + "}}"
    }
    "{\"ok\":false,\"error\":\"unknown call\"}"
}

@export("brulion_abi_version")
pub fn brulion_abi_version() -> i32 { ABI_VERSION_V2 }

@export("brulion_alloc")
pub fn brulion_alloc(len: i32) -> i32 {
    provide { BloodRtAlloc } { guest_alloc(len) }
}

@export("brulion_dealloc")
pub fn brulion_dealloc(ptr: i32, len: i32) {
    provide { BloodRtAlloc } { guest_dealloc(ptr, len) }
}

@export("brulion_manifest")
pub fn brulion_manifest() -> i64 {
    provide { BloodRtAlloc, std.Unsafe } { leak_guest_str(plugin_manifest_json()) }
}

@export("brulion_call")
pub fn brulion_call(req_ptr: i32, req_len: i32) -> i64 {
    provide { BloodRtAlloc, WasmBrulionHost, std.Unsafe } {
        let req = read_guest_utf8(req_ptr, req_len)
        leak_guest_str(plugin_dispatch_json(req))
    }
}

@export("brulion_dispose")
pub fn brulion_dispose() -> i32 { 0i32 }
```

#### Rust `edition 2024` template (`src/lib.rs` with `brulion-plugin-sdk`)
```rust
#![forbid(unsafe_code)]
use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
struct MyPlugin;

impl Plugin for MyPlugin {
    fn manifest(&mut self) -> Value {
        json!({
            "abiVersion": 2,
            "id": "my-plugin",
            "name": "My Plugin",
            "version": "0.1.0",
            "sourceLang": "rust",
            "declaredCaps": ["write"],
            "permissions": ["write"],
            "commands": [{ "name": "hello", "label": "Hello", "palette": true }],
            "views": [{ "name": "summary", "label": "Summary", "icon": "sparkles", "actions": ["ping"] }],
            "docs": { "readme": "README.md", "readmeMarkdown": "# My Plugin\n" }
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        match (req.kind.as_str(), req.name.as_str(), req.action.as_str()) {
            ("command", "hello", _) => Ok(json!(format!("Today is {}", brulion::today()?))),
            ("view", "summary", _) => Ok(ui::column(vec![
                ui::heading("Summary"),
                ui::button("Ping", "ping", json!({}), Some(json!({ "primary": true }))),
            ])),
            ("action", "summary", "ping") => Ok(json!({ "message": "Pong", "tone": "success" })),
            _ => Err(format!("unknown call {}/{}/{}", req.kind, req.name, req.action)),
        }
    }

    fn dispose(&mut self) {}
}

brulion_plugin_sdk::export_plugin_v2!(MyPlugin);
```

### Step 4: Test and audit before touching any vault or app
```sh
# Runs `blood test` or `cargo test` + zero-WASI import audit + wasmi manifest & view/command dry-run
brulion-cli plugin test ./my-plugin --permissions write

# Runs Section-2 zero-WASI check, 64 KiB manifest check, declaredCaps check, package.blood caps audit
brulion-cli plugin check ./my-plugin --permissions write
```
Write real unit tests inside the plugin (including UTF-8 Polish/German diacritics `ąćęłńóśźż`,
`äöüß`, empty/missing pages, and unknown call rejection).

### Step 5: Dry-run against a notebook or test live in the desktop app
```sh
# Dry-run an already packed vault note or built-in plugin (writes returned as unified diffs)
brulion-cli --vault ~/Notes wasm check "Plugins/My Plugin.md"
brulion-cli --vault ~/Notes wasm run "Plugins/My Plugin.md" hello --args '{"page":"Home"}'
brulion-cli --vault ~/Notes wasm run "Plugins/My Plugin.md" --view summary

# Ephemeral hot-load in the running desktop app (remote control enabled; memory-only, clears on quit)
brulion-cli app load my-plugin --project ./my-plugin --title "My Plugin" --permissions write
brulion-cli wasm inspect --app
brulion-cli app console --since 0 --limit 50
brulion-cli app screenshot /tmp/plugin-check.png
brulion-cli app unload my-plugin
```
- Read-only ephemeral plugins activate immediately; privileged (`write`, `ai`, `app`) ephemeral
  plugins stage in the UI for explicit approval.
- For quick desktop REPL checks (requires external `blood` toolchain): `brulion-cli app eval
  'brulion.today()'` (read-only by default; pass `--allow-write` only when asked).

### Step 6: Package into the vault and hand off for user approval
```sh
# Compile, relink, audit, and pack/update a vault note in Plugins/ (preserves surrounding prose)
brulion-cli --vault ~/Notes plugin apply ./my-plugin --vault-note --permissions write

# Or promote an active ephemeral session plugin from the running app into Plugins/
brulion-cli plugin export my-plugin --title "My Plugin"

# Or pack a prebuilt .wasm directly (supports --overrides silownia|nawyki|fiszki|asystent)
brulion-cli --vault ~/Notes wasm pack ./my_plugin.wasm --title "My Plugin" --permissions write
```
Default storage is a compressed ```` ```wasm+gzip ```` base64 fence inside `Plugins/<Title>.md`
(or `Wtyczki/` / `Erweiterungen/`). Pass `--raw` for uncompressed ```` ```wasm ```` or `--link` to
copy a companion `.wasm` file beside the note (`wasm: file.wasm`).

Always tell the user:
1. Where the plugin note was written (`Plugins/...`),
2. Which permissions it requests (`[]`, `write`, `ai`, `app`),
3. Its SHA-256 digest and that they need to click **Read and run** in Brulion to approve it.

## Choosing the right ABI v2 surface

| What you want to build | Manifest field | `brulion_call` dispatch (`kind` / `name` / `action`) |
|---|---|---|
| Palette or button command | `commands` | `"command"` / `<cmd>` / `""` |
| Standalone, embedded (`view`), or side-panel view | `views` | `"view"` / `<view>` / `""` |
| View button/control callback | `views[].actions` | `"action"` / `<view>` / `<action>` |
| Inline note value (`{{ext:id/macro args}}`) | `macros` | `"macro"` / `<macro>` / `""` (read-only, 250 ms) |
| Template expansion (`{{id/var}}`) | `variables` | `"variable"` / `<var>` / `""` (read-only, 1 s) |
| Event reaction (`save`, `change`, `task`, `journal`, `open`, `day`, `timer`, `route`) | `hooks` | `"hook"` / `<event>` / `""` |
| UI button/entry in 15 slots (`toolbar`, `statusbar`, `slash`, `page.footer`, etc.) | `contributions` or `brulion.app.contribute` | Fires declared `command`, `view`, `page`, `run`, or `insert` |
| Typed UI slot decorator (`single`, `list`, `keyed`, `chain`, `wrap` + `builtinSlot`) | `decorators` or `brulion.app.decorate` | `"view"` / `<decorator.view>` / `""` |
| Agent toolset (switchable per global/notebook/project/thread) | `toolsets` | `"tool"` / `<tool_name>` / `<toolset_id>` |
| Context injection, custom importer/exporter, webhook parser | `seams` (`prompt-sections`, `importer`, `exporter`, `webhook-trigger`) | `"seam"` / `<seam_kind>` / `<seam_key>` |
| Bounded agent/tool middleware (`agent/pre-step`, `tools/pre-execute`, `tools/post-execute`, `agent/turn-stopping`) | `middleware` + `middlewarePriority` | `"middleware"` / `<stage>` / `""` |
| Replace a built-in plugin (`silownia`, `nawyki`, `fiszki`, `asystent`) | Frontmatter `overrides: <id>` | Same ABI v2 contract |

### Managing toolsets, profiles, and presets
- Plugin toolsets default to `defaultEnabled: false` so new plugins never silently expand an agent's
  tool surface.
- Enable/disable at a specific scope:
  `brulion-cli wasm toolset my-plugin:tools --scope notebook --enable`
  (`--scope global|notebook|project|thread`, `--scope-id <id>` for project/thread, `--enable |
  --disable | --inherit`, add `--app` for live app).
- Inspect resolved 4-layer config (built-in → notebook `.brulion/profile.toml` / ```` ```brulion-plugins ````
  → device/project → thread/preset):
  `brulion-cli wasm profile [--project <id>] [--thread <id>] [--preset <id>] [--app]` and
  `brulion-cli wasm presets [--app]`.

## Troubleshooting common failures

- **`zero-WASI violation` / forbidden import**: A Rust crate pulled in `std::fs`/`std::time`/WASI,
  or a Blood build wasn't relinked. Use `brulion_plugin_sdk` host calls (no `std::time::SystemTime`
  or filesystem crates), ensure `package.blood` has `caps: []`, and build via `plugin apply` /
  `plugin check` (which runs Section-2 relinking automatically for Blood).
- **`blood_toolchain_unavailable`**: External `blood` (`v0.0.30`) or `wasm-ld` is missing on
  desktop (or you ran on Android/browser). Install Blood or build on desktop / fall back to `--lang
  rust` (`wasm32-unknown-unknown`) when Blood isn't installed on that machine.
- **`permission denied: write|ai|app`**: Add the permission to BOTH manifest `declaredCaps` /
  `permissions` AND note frontmatter, re-apply, and have the user re-approve in Brulion.
- **`stale: the block changed since it was read`**: Re-read the block/line (`blocks`/`lines`/`query`)
  and use the fresh `ref`.
- **`luau_removed`**: Do not use legacy `extension eval` / `extension write` / ```` ```luau ````
  notes; write a Blood or Rust WASM plugin instead.
- **`out of fuel` / `timeout`**: Replace full-vault scans (`pages()` + `read()` loop) with
  filtered `query(..., limit, offset)`, and cache derived view data against `brulion.revision()`.
