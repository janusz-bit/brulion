//! ABI v2 Blood and Rust plugin package scaffolds for `brulion-cli plugin new`.

/// One generated file inside a scaffolded plugin project directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScaffoldFile {
    pub rel_path: String,
    pub content: String,
}

fn rust_crate_ident(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
        format!("plugin_{out}")
    } else {
        out
    }
}

fn blood_namespace_ident(id: &str) -> String {
    format!("brulion_plugin_{}", rust_crate_ident(id))
}

fn json_string_array(items: &[String]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("[{}]", quoted.join(", "))
}

/// Generates a standalone ABI v2 Rust WebAssembly plugin crate (`wasm32-unknown-unknown`).
pub(crate) fn rust_plugin_scaffold(id: &str, permissions: &[String]) -> Vec<ScaffoldFile> {
    let crate_name = rust_crate_ident(id);
    let perms_json = json_string_array(permissions);
    let sdk_version = env!("CARGO_PKG_VERSION");
    let toolset_id = "tools";

    let cargo_toml = format!(
        r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2024"
description = "Brulion ABI v2 WebAssembly plugin ({id})"

[lib]
crate-type = ["cdylib"]

[dependencies]
brulion-plugin-sdk = {{ version = "{sdk_version}" }}
serde_json = "1"

[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
"#
    );

    let lib_rs = format!(
        r##"//! Brulion ABI v2 WebAssembly plugin: `{id}`.

#![forbid(unsafe_code)]

use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
pub struct StarterPlugin {{
    runs: i64,
}}

impl Plugin for StarterPlugin {{
    fn manifest(&mut self) -> Value {{
        json!({{
            "abiVersion": 2,
            "id": "{id}",
            "name": "{id}",
            "version": "0.1.0",
            "sourceLang": "rust",
            "description": "ABI v2 Brulion plugin ({id}).",
            "declaredCaps": {perms_json},
            "permissions": {perms_json},
            "commands": [
                {{ "name": "hello", "label": "Hello ({id})", "palette": true }}
            ],
            "views": [
                {{
                    "name": "summary",
                    "label": "{id} Summary",
                    "icon": "sparkles",
                    "actions": ["refresh"]
                }}
            ],
            "toolsets": [
                {{
                    "id": "{toolset_id}",
                    "label": "{id} Tools",
                    "defaultEnabled": false,
                    "tools": [
                        {{
                            "name": "ping",
                            "description": "Return plugin status and note count (read-only).",
                            "mutates": false,
                            "inputSchema": {{
                                "type": "object",
                                "properties": {{}},
                                "additionalProperties": false
                            }}
                        }}
                    ]
                }}
            ],
            "docs": {{
                "readme": "README.md",
                "readmeMarkdown": "# {id}\n\nABI v2 Rust WebAssembly plugin for Brulion.\n"
            }}
        }})
    }}

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {{
        match (req.kind.as_str(), req.name.as_str(), req.action.as_str()) {{
            ("command", "hello", _) => {{
                self.runs += 1;
                let today = brulion::today().unwrap_or_else(|_| "unknown".into());
                Ok(json!({{
                    "plugin": "{id}",
                    "today": today,
                    "runs": self.runs,
                    "message": format!("Hello from {id} (#{{}}) — Zażółć gęślą jaźń", self.runs)
                }}))
            }}
            ("view", "summary", _) => {{
                let pages = brulion::pages(None).unwrap_or_default();
                Ok(ui::column(vec![
                    ui::heading("{id}"),
                    ui::stats(vec![
                        json!({{ "label": "Pages", "value": pages.len(), "tone": "accent" }}),
                        json!({{ "label": "Runs", "value": self.runs }}),
                    ]),
                ]))
            }}
            ("action", "summary", "refresh") => {{
                self.runs += 1;
                Ok(json!({{ "runs": self.runs }}))
            }}
            ("tool", "ping", _) => Ok(json!({{
                "ok": true,
                "plugin": "{id}",
                "runs": self.runs
            }})),
            _ => Err(format!(
                "unknown call: {{}}/{{}}/{{}}",
                req.kind, req.name, req.action
            )),
        }}
    }}

    fn dispose(&mut self) {{
        self.runs = 0;
    }}
}}

brulion_plugin_sdk::export_plugin_v2!(StarterPlugin);

#[cfg(test)]
mod tests {{
    use super::*;

    #[test]
    fn manifest_declares_abi_v2_command_view_and_toolset() {{
        let mut plugin = StarterPlugin::default();
        let m = plugin.manifest();
        assert_eq!(m["abiVersion"], 2);
        assert_eq!(m["id"], "{id}");
        assert_eq!(m["sourceLang"], "rust");
        assert_eq!(m["commands"][0]["name"], "hello");
        assert_eq!(m["views"][0]["name"], "summary");
        assert_eq!(m["toolsets"][0]["id"], "{toolset_id}");
        assert_eq!(m["toolsets"][0]["defaultEnabled"], false);
    }}

    #[test]
    fn dispatch_handles_polish_utf8_and_dispose_resets_state() {{
        let mut plugin = StarterPlugin::default();
        let ping = plugin
            .call(CallRequest {{
                kind: "tool".into(),
                name: "ping".into(),
                action: String::new(),
                params: json!({{ "uwaga": "Zażółć gęślą jaźń — ąćęłńóśźż" }}),
            }})
            .expect("ping tool succeeds");
        assert_eq!(ping["ok"], true);

        let err = plugin
            .call(CallRequest {{
                kind: "command".into(),
                name: "nieznane-ąćęłńóśźż".into(),
                action: String::new(),
                params: Value::Null,
            }})
            .expect_err("unknown command fails");
        assert!(err.contains("nieznane-ąćęłńóśźż"));

        plugin.dispose();
        assert_eq!(plugin.runs, 0);
    }}
}}
"##
    );

    let readme = format!(
        r#"# {id}

Brulion ABI v2 WebAssembly plugin written in Rust (`wasm32-unknown-unknown`).

## Development

```bash
brulion-cli plugin test .
brulion-cli plugin check .
brulion-cli plugin apply . --vault-note --vault /path/to/notebook
# Or hot-swap into the running desktop app:
brulion-cli plugin apply . --app
```

> Note: `plugin apply --vault-note` packs the binary into `Plugins/` and never writes
> `.brulion/ext-approvals.json`. Approve the plugin explicitly in Brulion before running.
"#
    );

    vec![
        ScaffoldFile {
            rel_path: "Cargo.toml".into(),
            content: cargo_toml,
        },
        ScaffoldFile {
            rel_path: "src/lib.rs".into(),
            content: lib_rs,
        },
        ScaffoldFile {
            rel_path: "README.md".into(),
            content: readme,
        },
    ]
}

/// Generates a standalone ABI v2 Blood WebAssembly plugin package (`wasm32-unknown`)
/// with a self-contained `abi.blood` shim so it compiles outside the Brulion monorepo.
pub(crate) fn blood_plugin_scaffold(id: &str, permissions: &[String]) -> Vec<ScaffoldFile> {
    let ns = blood_namespace_ident(id);
    let perms_json = json_string_array(permissions);
    let toolset_id = "tools";

    let package_blood = format!(
        r#"Package {{
    name: "{ns}"
    version: "0.1.0"
    caps: []
    test_caps: [.Clock, .Stdio]
    ffi: Ffi {{
        symbols: [
            "brulion_abi_version"
            "brulion_alloc"
            "brulion_dealloc"
            "brulion_manifest"
            "brulion_call"
            "brulion_dispose"
        ]
        common: Link {{
            ld_flags: [
                "--allow-undefined"
                "--export-memory"
            ]
        }}
    }}
    test_deps: [
        Dep {{ name: "verify", source: .Blood }}
    ]
}}
"#
    );

    let abi_blood = format!(
        r#"namespace {ns}

// =============================================================================
// Self-contained Brulion WASM Plugin ABI v2 Guest Shim (`wasm32-unknown`)
// Zero external path dependencies — builds standalone outside the Brulion repo.
// =============================================================================

pub const ABI_VERSION_V2: i32 = 2i32
pub const GUEST_ALLOC_ALIGN: i32 = 16i32
pub const MAX_IPC_BYTES: u64 = 16777216u64
pub const HOST_STATUS_OK: u32 = 0u32

pub extern service WasmBrulionHost {{
    fn host_call(op: [u8], args: [u8]) -> i64 = "host_call"
    fn host_read_result(mut dst: [u8]) -> i32 = "host_read_result"
}}

pub extern service BloodRtAlloc {{
    fn alloc(size: i32, align: i32) -> i32 = "blood_alloc"
    fn free(ptr: i32, size: i32) = "blood_free"
}}

pub fn pack_u32_pair(high: u32, low: u32) -> i64 {{
    ((high.to_u64() << 32u64) | low.to_u64()).to_i64()
}}

pub fn unpack_u32_pair(packed: i64) -> (u32, u32) {{
    let bits = packed.to_u64()
    ((bits >> 32u64).to_u32(), (bits & 0xFFFFFFFFu64).to_u32())
}}

pub fn guest_alloc(len: i32) -> i32 needs {{ BloodRtAlloc }} {{
    if len <= 0i32 || len.to_u64() > MAX_IPC_BYTES {{
        return 0i32
    }}
    BloodRtAlloc.alloc(len, GUEST_ALLOC_ALIGN)
}}

pub fn guest_dealloc(ptr: i32, len: i32) needs {{ BloodRtAlloc }} {{
    if ptr <= 0i32 || len <= 0i32 {{
        return
    }}
    BloodRtAlloc.free(ptr, len)
}}

pub fn read_guest_utf8(ptr: i32, len: i32) -> str needs {{ std.Unsafe }} {{
    if ptr <= 0i32 || len <= 0i32 {{
        return ""
    }}
    let n = len.to_u64()
    if n > MAX_IPC_BYTES {{
        return ""
    }}
    let src = std.ffi.Ptr.from_raw<u8>(ptr.to_u32().to_u64())
    let out = std.bytes.Bytes.with_capacity(n)
    for i in 0..n {{
        out.push_byte(src.read_at(i))
    }}
    std.bytes.Bytes.into_str_lossy(move out)
}}

pub fn leak_guest_str(text: str) -> i64 needs {{ BloodRtAlloc, std.Unsafe }} {{
    let raw: [u8] = text
    let n = raw.len()
    if n == 0u64 || n > MAX_IPC_BYTES {{
        return 0i64
    }}
    let ptr = BloodRtAlloc.alloc(n.to_i32(), GUEST_ALLOC_ALIGN)
    if ptr <= 0i32 {{
        return 0i64
    }}
    let dst = std.ffi.MutPtr.from_raw<u8>(ptr.to_u32().to_u64())
    for i in 0..n {{
        dst.write_at(i, raw[i])
    }}
    pack_u32_pair(ptr.to_u32(), n.to_u32())
}}

pub fn host_call_json(op: str, args_json: str) -> str needs {{ WasmBrulionHost }} {{
    let op_bytes: [u8] = op
    let args_str = if args_json.is_empty() {{ "{{}}" }} else {{ args_json }}
    let args_bytes: [u8] = args_str
    let packed = WasmBrulionHost.host_call(op_bytes, args_bytes)
    let (status, len_u32) = unpack_u32_pair(packed)
    let len = len_u32.to_u64()
    if status != HOST_STATUS_OK || len == 0u64 || len > MAX_IPC_BYTES {{
        return ""
    }}
    let buf = std.bytes.Bytes.zeroed(len)
    let copied = WasmBrulionHost.host_read_result(mut buf.slice_mut(0u64, len))
    if copied <= 0i32 {{
        return ""
    }}
    let actual = std.num.min<u64>(copied.to_u64(), len)
    buf.truncate(actual)
    std.bytes.Bytes.into_str_lossy(move buf)
}}
"#
    );

    let manifest_json_escaped = format!(
        r##"{{"abiVersion":2,"id":"{id}","name":"{id}","version":"0.1.0","sourceLang":"blood","description":"ABI v2 Blood plugin ({id}).","declaredCaps":{perms_json},"permissions":{perms_json},"commands":[{{"name":"hello","label":"Hello ({id})","palette":true}}],"views":[{{"name":"summary","label":"{id} Summary","icon":"sparkles","actions":["refresh"]}}],"toolsets":[{{"id":"{toolset_id}","label":"{id} Tools","defaultEnabled":false,"tools":[{{"name":"ping","description":"Return plugin status (read-only).","mutates":false,"inputSchema":{{"type":"object","properties":{{}},"additionalProperties":false}}}}]}}],"docs":{{"readme":"README.md","readmeMarkdown":"# {id}\n\nABI v2 Blood WebAssembly plugin for Brulion.\n"}}}}"##
    )
    .replace('\\', "\\\\")
    .replace('"', "\\\"");

    let plugin_blood = format!(
        r#"namespace {ns}

// =============================================================================
// Brulion WASM Plugin ABI v2 Entrypoints — `{id}`
// =============================================================================

pub fn plugin_manifest_json() -> str {{
    "{manifest_json_escaped}"
}}

pub fn plugin_dispatch_json(req_json: str) -> str {{
    if req_json.contains("\"name\":\"hello\"") {{
        return "{{\"ok\":true,\"value\":{{\"plugin\":\"{id}\",\"message\":\"Hello from Blood ({id}) — Zażółć gęślą jaźń\"}}}}"
    }}
    if req_json.contains("\"name\":\"summary\"") {{
        return "{{\"ok\":true,\"value\":{{\"type\":\"column\",\"children\":[{{\"type\":\"heading\",\"text\":\"{id}\"}},{{\"type\":\"text\",\"text\":\"ABI v2 Blood plugin — ąćęłńóśźż\"}}]}}}}"
    }}
    if req_json.contains("\"name\":\"ping\"") {{
        return "{{\"ok\":true,\"value\":{{\"ok\":true,\"plugin\":\"{id}\"}}}}"
    }}
    "{{\"ok\":false,\"error\":\"unknown call\"}}"
}}

@export("brulion_abi_version")
pub fn brulion_abi_version() -> i32 {{
    ABI_VERSION_V2
}}

@export("brulion_alloc")
pub fn brulion_alloc(len: i32) -> i32 {{
    provide {{ BloodRtAlloc }} {{
        guest_alloc(len)
    }}
}}

@export("brulion_dealloc")
pub fn brulion_dealloc(ptr: i32, len: i32) {{
    provide {{ BloodRtAlloc }} {{
        guest_dealloc(ptr, len)
    }}
}}

@export("brulion_manifest")
pub fn brulion_manifest() -> i64 {{
    provide {{ BloodRtAlloc, std.Unsafe }} {{
        leak_guest_str(plugin_manifest_json())
    }}
}}

@export("brulion_call")
pub fn brulion_call(req_ptr: i32, req_len: i32) -> i64 {{
    provide {{ BloodRtAlloc, std.Unsafe }} {{
        let req_json = read_guest_utf8(req_ptr, req_len)
        leak_guest_str(plugin_dispatch_json(req_json))
    }}
}}

@export("brulion_dispose")
pub fn brulion_dispose() -> i32 {{
    0i32
}}
"#
    );

    let tests_blood = format!(
        r#"namespace {ns}

@test
pub fn test_manifest_declares_abi_v2_and_toolset() {{
    let m = plugin_manifest_json()
    assert m.contains("\"abiVersion\":2")
    assert m.contains("\"id\":\"{id}\"")
    assert m.contains("\"sourceLang\":\"blood\"")
    assert m.contains("\"defaultEnabled\":false")
}}

@test
pub fn test_dispatch_handles_polish_utf8() {{
    let hello = plugin_dispatch_json("{{\"kind\":\"command\",\"name\":\"hello\"}}")
    assert hello.contains("\"ok\":true")
    assert hello.contains("Zażółć gęślą jaźń")

    let view = plugin_dispatch_json("{{\"kind\":\"view\",\"name\":\"summary\"}}")
    assert view.contains("ąćęłńóśźż")

    let ping = plugin_dispatch_json("{{\"kind\":\"tool\",\"name\":\"ping\"}}")
    assert ping.contains("\"ok\":true")
}}
"#
    );

    let readme = format!(
        r#"# {id}

Brulion ABI v2 WebAssembly plugin written in Blood (`wasm32-unknown`, `caps: []`).

## Development

```bash
brulion-cli plugin test .
brulion-cli plugin check .
brulion-cli plugin apply . --vault-note --vault /path/to/notebook
# Or hot-swap into the running desktop app:
brulion-cli plugin apply . --app
```

> Note: `plugin apply --vault-note` packs the binary into `Plugins/` and never writes
> `.brulion/ext-approvals.json`. Approve the plugin explicitly in Brulion before running.
"#
    );

    vec![
        ScaffoldFile {
            rel_path: "package.blood".into(),
            content: package_blood,
        },
        ScaffoldFile {
            rel_path: "abi.blood".into(),
            content: abi_blood,
        },
        ScaffoldFile {
            rel_path: "plugin.blood".into(),
            content: plugin_blood,
        },
        ScaffoldFile {
            rel_path: "plugin_tests.blood".into(),
            content: tests_blood,
        },
        ScaffoldFile {
            rel_path: "README.md".into(),
            content: readme,
        },
    ]
}
