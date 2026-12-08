//! Brulion WASM Plugin ABI v1 wire types and conversions between `brulion_extensions::Variant`
//! and `serde_json::Value`.

use brulion_extensions::{Variant, VariantMap};
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Number as JsonNumber, Value as JsonValue};

/// Supported ABI version.
pub const ABI_VERSION: i32 = 1;

/// Host import module name.
pub const HOST_MODULE: &str = "brulion";
/// Host import function: `host_call(op_ptr, op_len, args_ptr, args_len) -> i64`.
pub const HOST_CALL_FN: &str = "host_call";
/// Host import function: `host_read_result(dst_ptr, dst_len) -> i32`.
pub const HOST_READ_RESULT_FN: &str = "host_read_result";

/// Guest export names.
pub const EXPORT_MEMORY: &str = "memory";
pub const EXPORT_ALLOC: &str = "brulion_alloc";
pub const EXPORT_DEALLOC: &str = "brulion_dealloc";
pub const EXPORT_ABI_VERSION: &str = "brulion_abi_version";
pub const EXPORT_MANIFEST: &str = "brulion_manifest";
pub const EXPORT_CALL: &str = "brulion_call";

/// Maximum nesting depth when converting JSON <-> Variant.
pub const MAX_JSON_DEPTH: usize = 64;

/// Maximum bytes transferred across the WASM boundary in a single request or response (16 MiB).
pub const MAX_IPC_BYTES: usize = 16 << 20;

/// Status code packed into the high 32 bits of `host_call` return value.
pub const HOST_STATUS_OK: u32 = 0;
pub const HOST_STATUS_ERR: u32 = 1;

/// Packs `(high, low)` `u32` values into a single WASM `i64`.
pub fn pack_u32_pair(high: u32, low: u32) -> i64 {
    ((u64::from(high) << 32) | u64::from(low)) as i64
}

/// Unpacks a WASM `i64` into `(high, low)` `u32` values.
pub fn unpack_u32_pair(packed: i64) -> (u32, u32) {
    let bits = packed as u64;
    ((bits >> 32) as u32, (bits & 0xFFFF_FFFF) as u32)
}

/// Manifest returned by `brulion_manifest()` as UTF-8 JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub commands: Vec<ManifestCommand>,
    #[serde(default)]
    pub views: Vec<ManifestView>,
    #[serde(default)]
    pub hooks: Vec<String>,
    #[serde(default)]
    pub macros: Vec<ManifestMacro>,
    #[serde(default)]
    pub variables: Vec<ManifestVariable>,
    #[serde(default)]
    pub settings: Vec<JsonValue>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestCommand {
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub block: bool,
    #[serde(default = "default_true")]
    pub palette: bool,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub chat: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestView {
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub panel: String,
    #[serde(default)]
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestMacro {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub example: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestVariable {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub args: Vec<String>,
}

/// Request sent to `brulion_call`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRequest {
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
    #[serde(default)]
    pub params: JsonValue,
}

/// Response returned from `brulion_call`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallResponse {
    pub ok: bool,
    #[serde(default)]
    pub value: JsonValue,
    #[serde(default)]
    pub error: String,
}

/// Converts a `brulion_extensions::Variant` to a `serde_json::Value`.
pub fn variant_to_json(v: &Variant) -> JsonValue {
    variant_to_json_depth(v, 0)
}

fn variant_to_json_depth(v: &Variant, depth: usize) -> JsonValue {
    if depth > MAX_JSON_DEPTH {
        return JsonValue::Null;
    }
    match v {
        Variant::Null => JsonValue::Null,
        Variant::Bool(b) => JsonValue::Bool(*b),
        Variant::Int(n) => JsonValue::Number(JsonNumber::from(*n)),
        Variant::Double(d) => JsonNumber::from_f64(*d)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        Variant::String(s) => JsonValue::String(s.clone()),
        Variant::StringList(list) => {
            JsonValue::Array(list.iter().cloned().map(JsonValue::String).collect())
        }
        Variant::List(list) => JsonValue::Array(
            list.iter()
                .map(|item| variant_to_json_depth(item, depth + 1))
                .collect(),
        ),
        Variant::Map(map) => {
            let mut out = JsonMap::with_capacity(map.len());
            for (k, val) in map {
                out.insert(k.clone(), variant_to_json_depth(val, depth + 1));
            }
            JsonValue::Object(out)
        }
        Variant::Date(d) => JsonValue::String(brulion_dates::iso_date(*d)),
        Variant::DateTime(dt) => JsonValue::String(format!(
            "{} {:02}:{:02}",
            brulion_dates::iso_date(dt.date()),
            dt.hour(),
            dt.minute()
        )),
    }
}

/// Converts a `VariantMap` to a `serde_json::Value::Object`.
pub fn variant_map_to_json(map: &VariantMap) -> JsonValue {
    let mut out = JsonMap::with_capacity(map.len());
    for (k, v) in map {
        out.insert(k.clone(), variant_to_json(v));
    }
    JsonValue::Object(out)
}

/// Converts a `serde_json::Value` to a `brulion_extensions::Variant`.
pub fn json_to_variant(v: &JsonValue) -> Result<Variant, String> {
    json_to_variant_depth(v, 0)
}

fn json_to_variant_depth(v: &JsonValue, depth: usize) -> Result<Variant, String> {
    if depth > MAX_JSON_DEPTH {
        return Err("value is nested too deeply (max 64 levels)".into());
    }
    Ok(match v {
        JsonValue::Null => Variant::Null,
        JsonValue::Bool(b) => Variant::Bool(*b),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Variant::Int(i)
            } else if let Some(u) = n.as_u64() {
                if let Ok(i) = i64::try_from(u) {
                    Variant::Int(i)
                } else {
                    Variant::Double(u as f64)
                }
            } else if let Some(f) = n.as_f64() {
                Variant::Double(f)
            } else {
                Variant::Null
            }
        }
        JsonValue::String(s) => Variant::String(s.clone()),
        JsonValue::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(json_to_variant_depth(item, depth + 1)?);
            }
            Variant::List(out)
        }
        JsonValue::Object(map) => {
            let mut out = VariantMap::new();
            for (k, val) in map {
                out.insert(k.clone(), json_to_variant_depth(val, depth + 1)?);
            }
            Variant::Map(out)
        }
    })
}

/// Converts a `serde_json::Value` (must be an object or null) into a `VariantMap`.
pub fn json_to_variant_map(v: &JsonValue) -> Result<VariantMap, String> {
    match v {
        JsonValue::Null => Ok(VariantMap::new()),
        JsonValue::Object(map) => {
            let mut out = VariantMap::new();
            for (k, val) in map {
                out.insert(k.clone(), json_to_variant(val)?);
            }
            Ok(out)
        }
        _ => Err("expected a JSON object".into()),
    }
}
