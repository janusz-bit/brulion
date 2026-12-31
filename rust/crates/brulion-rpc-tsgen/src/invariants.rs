//! Checks of what the emitter assumes of the schemas and the Rust types behind them, run as
//! tests against both real contracts (and against deliberately broken fixtures, to show that each
//! check catches what it is for).
//!
//! * **Optional output keys never carry `null`** ([`check_optional_output_nulls`],
//!   [`scan_skip_serializing_if`]). The emitter drops `null` from an optional output key
//!   (`reason?: string`), which is right only when Rust leaves the key out instead of writing
//!   `null`: every `skip_serializing_if` on an `Option` field is `Option::is_none`, and the field is
//!   one `Option` layer around a type that is not itself nullable inline.
//! * **64-bit integers are reviewed** ([`check_wide_integers`]). Integers are emitted as `number`,
//!   exact only below 2^53; a `u64`/`i64` (or wider) is allowed only on a key whose meaning keeps
//!   it far below that ([`reviewed_wide_integer`]).
//! * **Nothing is left out** ([`check_complete`]): every method, every definition of both
//!   contracts and every `ShellEvent` variant is in the generated TypeScript.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::{Contract, Contracts, name_definitions, property_key, ref_name, string_literal};

/// One schema to walk: where it comes from (for messages) and the schema.
struct Root<'a> {
    path: String,
    schema: &'a Value,
}

/// Every schema of one contract: its definitions, then the methods' params (input) or results
/// (output) and, for the output, the event union.
fn roots(contracts: &Contracts, contract: Contract) -> Vec<Root<'_>> {
    let defs = match contract {
        Contract::Input => &contracts.input_defs,
        Contract::Output => &contracts.output_defs,
    };
    let mut roots: Vec<Root<'_>> = defs
        .iter()
        .map(|(name, schema)| Root {
            path: name.clone(),
            schema,
        })
        .collect();
    for m in &contracts.methods {
        let (what, schema) = match contract {
            Contract::Input => ("params", &m.params),
            Contract::Output => ("result", &m.result),
        };
        roots.push(Root {
            path: format!("{}.{what}", m.name),
            schema,
        });
    }
    if contract == Contract::Output {
        roots.push(Root {
            path: "event".to_string(),
            schema: &contracts.event,
        });
    }
    roots
}

/// Calls `f(path, key, node)` for every schema node under `schema`, `key` being the name of the
/// nearest property the node belongs to (`None` above any property). Does not follow `$ref`s
/// (their definitions are roots of their own).
fn walk_nodes(
    schema: &Value,
    path: &str,
    key: Option<&str>,
    f: &mut impl FnMut(&str, Option<&str>, &Value),
) {
    match schema {
        Value::Object(map) => {
            f(path, key, schema);
            for (k, v) in map {
                match k.as_str() {
                    "properties" => {
                        if let Value::Object(props) = v {
                            for (name, prop) in props {
                                walk_nodes(prop, &format!("{path}.{name}"), Some(name), f);
                            }
                        }
                    }
                    "$defs" | "definitions" | "const" | "enum" | "default" | "examples" => {}
                    _ => walk_nodes(v, path, key, f),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| walk_nodes(v, path, key, f)),
        _ => {}
    }
}

/// Calls `f(path, key, required, schema)` for every property of every object schema under
/// `schema` (not following `$ref`s).
fn walk_properties(schema: &Value, path: &str, f: &mut impl FnMut(&str, &str, bool, &Value)) {
    walk_nodes(schema, path, None, &mut |path, _, node| {
        let Some(props) = node.get("properties").and_then(Value::as_object) else {
            return;
        };
        let required: BTreeSet<&str> = node
            .get("required")
            .and_then(Value::as_array)
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for (key, prop) in props {
            f(
                &format!("{path}.{key}"),
                key,
                required.contains(key.as_str()),
                prop,
            );
        }
    });
}

/// Whether a schema lets `null` through in its own text (not through a `$ref`, whose TypeScript
/// name carries the `null` itself).
fn admits_null_inline(schema: &Value) -> bool {
    let Value::Object(map) = schema else {
        return false; // `true` is `unknown`, which keeps `null` anyway
    };
    let typed_null = match map.get("type") {
        Some(Value::String(t)) => t == "null",
        Some(Value::Array(ts)) => ts.iter().any(|t| t == "null"),
        _ => false,
    };
    typed_null
        || map.get("const").is_some_and(Value::is_null)
        || map
            .get("enum")
            .and_then(Value::as_array)
            .is_some_and(|values| values.iter().any(Value::is_null))
        || ["anyOf", "oneOf"].iter().any(|k| {
            map.get(*k)
                .and_then(Value::as_array)
                .is_some_and(|variants| variants.iter().any(admits_null_inline))
        })
}

/// The schema with one `Option` layer taken off (`{"type": [T, "null"]}` → `{"type": T}`,
/// `{"anyOf": [S, {"type": "null"}]}` → `S`), or `None` when its `null` is not such a layer.
fn strip_option_layer(schema: &Value) -> Option<Value> {
    let map = schema.as_object()?;
    if let Some(Value::Array(types)) = map.get("type") {
        let position = types.iter().position(|t| t == "null")?;
        let mut rest: Vec<Value> = types.clone();
        rest.remove(position);
        let mut stripped: Map<String, Value> = map.clone();
        let rest = if rest.len() == 1 {
            rest.remove(0)
        } else {
            Value::Array(rest)
        };
        stripped.insert("type".to_string(), rest);
        return Some(Value::Object(stripped));
    }
    if let Some(Value::Array(variants)) = map.get("anyOf") {
        let null = serde_json::json!({ "type": "null" });
        let position = variants.iter().position(|v| *v == null)?;
        let rest: Vec<&Value> = variants
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != position)
            .map(|(_, v)| v)
            .collect();
        return match rest.as_slice() {
            [one] => Some((*one).clone()),
            _ => None,
        };
    }
    None
}

/// (a) Every optional output key that lets `null` through — whose `null` the emitter drops — is
/// an `Option` field that Rust leaves out with `Option::is_none` (`is_none_keys`: the JSON names
/// of such fields, from [`scan_skip_serializing_if`]), one `Option` layer around a schema that
/// does not let `null` through again.
pub(super) fn check_optional_output_nulls(
    contracts: &Contracts,
    is_none_keys: &BTreeSet<String>,
) -> Vec<String> {
    let mut violations = Vec::new();
    for root in roots(contracts, Contract::Output) {
        walk_properties(
            root.schema,
            &root.path,
            &mut |path, key, required, schema| {
                if required || !admits_null_inline(schema) {
                    return;
                }
                if !is_none_keys.contains(key) {
                    violations.push(format!(
                        "{path}: optional output key lets `null` through, but no `Option` field \
                     serialized as `{key}` is skipped with `Option::is_none`"
                    ));
                }
                match strip_option_layer(schema) {
                    None => violations.push(format!(
                        "{path}: optional output key lets `null` through other than as one \
                     `Option` layer: {schema}"
                    )),
                    Some(inner) if admits_null_inline(&inner) => violations.push(format!(
                        "{path}: optional output key is nullable inside its `Option` (Rust can \
                     write `null`, the TypeScript says the key is left out): {schema}"
                    )),
                    Some(_) => {}
                }
            },
        );
    }
    violations.sort();
    violations
}

/// What [`scan_skip_serializing_if`] found in a Rust source.
#[derive(Debug, Default)]
pub(super) struct SkipScan {
    /// JSON names (the field's `rename`, else its name and its camelCase) of the `Option` fields
    /// skipped with `Option::is_none`.
    pub is_none_keys: BTreeSet<String>,
    /// `file:line` and what is wrong.
    pub violations: Vec<String>,
}

fn camel_case(snake: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in snake.chars() {
        if c == '_' {
            upper = !out.is_empty();
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The value of `name = "…"` in attribute text.
fn attribute_value<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attributes;
    loop {
        let at = rest.find(name)?;
        let before = rest[..at].chars().next_back();
        rest = &rest[at + name.len()..];
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue; // `rename` inside `rename_all`, …
        }
        let Some(value) = rest
            .trim_start()
            .strip_prefix('=')
            .and_then(|v| v.trim_start().strip_prefix('"'))
        else {
            continue; // `rename_all = …` read as `rename` followed by `_all`
        };
        return value.find('"').map(|end| &value[..end]);
    }
}

/// A field declaration line (`pub name: Type,`): its name and type.
fn field_declaration(line: &str) -> Option<(&str, &str)> {
    let line = line
        .strip_prefix("pub(crate) ")
        .or_else(|| line.strip_prefix("pub "))
        .unwrap_or(line);
    let (name, ty) = line.split_once(':')?;
    let name = name.strip_prefix("r#").unwrap_or(name);
    if name.is_empty()
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || ty.starts_with(':')
    {
        return None;
    }
    Some((name, ty.trim().trim_end_matches(',').trim()))
}

/// (a) Scans Rust source (`file` names it in messages) for the fields of serialized types: a
/// field of type `Option<…>` may be skipped only with `Option::is_none`, and an
/// `Option<Option<…>>` may not be skipped at all (its `Some(None)` is written as `null`, which
/// the TypeScript of an optional key does not allow).
pub(super) fn scan_skip_serializing_if(file: &str, source: &str) -> SkipScan {
    let mut scan = SkipScan::default();
    let mut attributes = String::new();
    for (index, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.starts_with("#[") {
            attributes.push_str(line);
            attributes.push('\n');
            continue;
        }
        if line.starts_with("//") || line.is_empty() {
            continue;
        }
        let field = field_declaration(line);
        let skip = attribute_value(&attributes, "skip_serializing_if");
        if let (Some((name, ty)), Some(predicate)) = (field, skip) {
            let at = format!("{file}:{}", index + 1);
            let is_option = ty.starts_with("Option<");
            if is_option && predicate != "Option::is_none" {
                scan.violations.push(format!(
                    "{at}: `{name}: {ty}` is skipped with `{predicate}`, not `Option::is_none`, \
                     so Rust may write it as `null`"
                ));
            } else if ty.starts_with("Option<Option<") {
                scan.violations.push(format!(
                    "{at}: `{name}: {ty}` is skipped when `None` but written as `null` when \
                     `Some(None)`"
                ));
            } else if is_option {
                match attribute_value(&attributes, "rename") {
                    Some(renamed) => {
                        scan.is_none_keys.insert(renamed.to_string());
                    }
                    None => {
                        scan.is_none_keys.insert(name.to_string());
                        scan.is_none_keys.insert(camel_case(name));
                    }
                }
            }
        }
        attributes.clear();
    }
    scan
}

/// (b) Whether a 64-bit integer under this key was reviewed to stay far below 2^53, where a
/// JavaScript `number` stops being exact:
///
/// * `…Ms` — milliseconds: a timestamp reaches 2^53 ms in the year 287 396.
/// * `…Bytes` — sizes of files and folders: 2^53 bytes is 8 PiB.
/// * `…Seconds`, `seconds` — durations (time clocked on tasks).
/// * `mtime` — a modification time (seconds or milliseconds since 1970).
/// * `revision`, `serial`, `generation` — counters raised by one per change, question, or plugin load.
///
/// `usize`/`isize` (`"format": "uint"`/`"int"`) are lengths, counts, lines and indices of what
/// is in memory, and are not checked. An id or hash must never be a 64-bit integer: send it as a
/// string.
pub(super) fn reviewed_wide_integer(key: &str) -> bool {
    const SUFFIXES: [&str; 3] = ["Ms", "Bytes", "Seconds"];
    const KEYS: [&str; 5] = ["seconds", "mtime", "revision", "serial", "generation"];
    KEYS.contains(&key)
        || SUFFIXES
            .iter()
            .any(|s| key.len() > s.len() && key.ends_with(s))
}

/// Whether a schema node is an integer that may not fit 53 bits.
fn wide_integer(node: &Value) -> bool {
    let integer = match node.get("type") {
        Some(Value::String(t)) => t == "integer",
        Some(Value::Array(ts)) => ts.iter().any(|t| t == "integer"),
        _ => false,
    };
    integer
        && match node.get("format").and_then(Value::as_str) {
            // `u8`…`u32`, `i8`…`i32`, `usize`, `isize`
            Some("uint8" | "uint16" | "uint32" | "int8" | "int16" | "int32" | "uint" | "int") => {
                false
            }
            // `u64`, `i64`, `u128`, `i128`, or an integer of no stated width
            _ => true,
        }
}

/// (b) Every 64-bit (or wider, or unstated) integer of both contracts sits under a key
/// [`reviewed_wide_integer`] allows.
pub(super) fn check_wide_integers(contracts: &Contracts) -> Vec<String> {
    let mut violations = Vec::new();
    for contract in [Contract::Input, Contract::Output] {
        for root in roots(contracts, contract) {
            walk_nodes(root.schema, &root.path, None, &mut |path, key, node| {
                if !wide_integer(node) {
                    return;
                }
                let format = node
                    .get("format")
                    .and_then(Value::as_str)
                    .unwrap_or("no format");
                match key {
                    Some(key) if reviewed_wide_integer(key) => {}
                    Some(key) => violations.push(format!(
                        "{contract:?} {path}: `{key}` is a {format} integer, emitted as `number` \
                         (exact only below 2^53), and its key is not on the reviewed list"
                    )),
                    None => violations.push(format!(
                        "{contract:?} {path}: a {format} integer outside any key, emitted as \
                         `number` (exact only below 2^53)"
                    )),
                }
            });
        }
    }
    violations.sort();
    violations
}

/// The text of the declaration of `name` in generated TypeScript.
fn declaration<'a>(ts: &'a str, name: &str) -> Option<&'a str> {
    let at = [
        format!("export interface {name} {{\n"),
        format!("export type {name} =\n"),
        format!("export type {name} = "),
    ]
    .iter()
    .find_map(|start| ts.find(start.as_str()))?;
    let rest = &ts[at..];
    Some(rest.find("\n\n").map_or(rest, |end| &rest[..end]))
}

/// (c) Every method (in `RpcMethods` and `RPC_METHOD_NAMES`), every definition of both contracts
/// (under its emitted name) and every variant of the event union (by its tag) is in `ts`.
pub(super) fn check_complete(contracts: &Contracts, ts: &str) -> Vec<String> {
    let mut violations = Vec::new();
    let names_list = ts
        .split_once("export const RPC_METHOD_NAMES = [\n")
        .map_or("", |(_, rest)| rest);
    let methods_table = ts
        .split_once("export interface RpcMethods {\n")
        .map_or("", |(_, rest)| {
            rest.split_once("\n}\n").map_or(rest, |(t, _)| t)
        });
    for m in &contracts.methods {
        let quoted = string_literal(m.name);
        if !methods_table.contains(&format!("  {quoted}: {{ params: ")) {
            violations.push(format!("method {} is missing from RpcMethods", m.name));
        }
        if !names_list.contains(&format!("  {quoted},\n")) {
            violations.push(format!(
                "method {} is missing from RPC_METHOD_NAMES",
                m.name
            ));
        }
    }

    let naming = name_definitions(contracts);
    for (contract, names) in [
        (Contract::Input, &naming.input),
        (Contract::Output, &naming.output),
    ] {
        for (def, name) in names {
            if declaration(ts, name).is_none() {
                violations.push(format!(
                    "{contract:?} definition {def} is not declared as {name}"
                ));
            }
        }
    }

    let event = contracts
        .event
        .get("$ref")
        .and_then(Value::as_str)
        .map(ref_name);
    let Some(event) = event else {
        violations.push(format!(
            "the event union is not a definition: {}",
            contracts.event
        ));
        return violations;
    };
    let Some(text) = declaration(ts, event) else {
        violations.push(format!("the event union {event} is not declared"));
        return violations;
    };
    let schema = &contracts.output_defs[event];
    let variants = ["oneOf", "anyOf"]
        .iter()
        .find_map(|k| schema.get(*k).and_then(Value::as_array));
    for variant in variants.into_iter().flatten() {
        let tags: Vec<String> = variant
            .get("properties")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(key, prop)| {
                let value = prop.get("const")?.as_str()?;
                Some(format!("{}: {};", property_key(key), string_literal(value)))
            })
            .collect();
        if tags.is_empty() {
            violations.push(format!("a variant of {event} has no tag: {variant}"));
        }
        for tag in tags {
            if !text.contains(&tag) {
                violations.push(format!("{event} variant `{tag}` is missing from its union"));
            }
        }
    }
    violations.sort();
    violations
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use brulion_app_shell::{RpcMethod, RpcMethodVisitor};
    use schemars::JsonSchema;
    use schemars::generate::SchemaSettings;
    use serde::{Deserialize, Serialize};

    use super::super::{Method, collect, render_contracts};
    use super::*;

    /// The Rust sources of the serialized types: the files of `brulion-app-shell` that derive
    /// `JsonSchema`.
    fn app_shell_sources() -> Vec<(String, String)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../brulion-app-shell/src");
        let mut files = Vec::new();
        let mut stack = vec![dir.clone()];
        while let Some(at) = stack.pop() {
            for entry in std::fs::read_dir(&at).expect("brulion-app-shell's sources") {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).expect("a Rust source");
                    if text.contains("JsonSchema") {
                        let name = path.strip_prefix(&dir).unwrap_or(&path).display();
                        files.push((format!("brulion-app-shell/src/{name}"), text));
                    }
                }
            }
        }
        files.sort();
        assert!(!files.is_empty(), "no serialized types found");
        files
    }

    fn real_scan() -> SkipScan {
        let mut all = SkipScan::default();
        for (file, text) in app_shell_sources() {
            let scan = scan_skip_serializing_if(&file, &text);
            all.is_none_keys.extend(scan.is_none_keys);
            all.violations.extend(scan.violations);
        }
        all
    }

    // ---- The real contracts. ----

    #[test]
    fn real_skip_serializing_if_on_options_is_option_is_none() {
        let scan = real_scan();
        assert_eq!(scan.violations, Vec::<String>::new());
        // The scan sees the fields at all (a scan that matched nothing would pass vacuously).
        assert!(scan.is_none_keys.len() > 100, "{:?}", scan.is_none_keys);
    }

    #[test]
    fn real_optional_output_keys_never_carry_null() {
        let contracts = collect();
        let violations = check_optional_output_nulls(&contracts, &real_scan().is_none_keys);
        assert_eq!(violations, Vec::<String>::new());
    }

    #[test]
    fn real_wide_integers_are_reviewed() {
        assert_eq!(check_wide_integers(&collect()), Vec::<String>::new());
    }

    #[test]
    fn real_wide_integers_are_found() {
        // The walk does see the 64-bit integers it vets (e.g. `ShellEvent`'s `revision`), so
        // the check above cannot pass by walking nothing.
        let contracts = collect();
        let mut seen = BTreeSet::new();
        for contract in [Contract::Input, Contract::Output] {
            for root in roots(&contracts, contract) {
                walk_nodes(root.schema, &root.path, None, &mut |path, _, node| {
                    if wide_integer(node) {
                        seen.insert(path.to_string());
                    }
                });
            }
        }
        for path in [
            "ShellEvent.revision",
            "ExtensionAnswerQuestionParams.serial",
            "HistoryEntryDto.timestampMs",
            "TrashItemDto.sizeBytes",
        ] {
            assert!(seen.contains(path), "{path} not seen in {seen:?}");
        }
    }

    #[test]
    fn real_output_has_every_method_definition_and_event() {
        let contracts = collect();
        let ts = render_contracts(&contracts);
        assert_eq!(check_complete(&contracts, &ts), Vec::<String>::new());
        assert!(contracts.methods.len() > 200, "{}", contracts.methods.len());
    }

    // ---- Deliberately broken fixtures: each check catches what it is for. ----

    /// Fixture contracts: `R` written as a result, `P` read as params, `E` the event union.
    fn fixture<P: JsonSchema, R: JsonSchema, E: JsonSchema>(name: &'static str) -> Contracts {
        let mut input = SchemaSettings::draft2020_12()
            .for_deserialize()
            .into_generator();
        let mut output = SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator();
        let params = input.subschema_for::<P>().to_value();
        let result = output.subschema_for::<R>().to_value();
        let event = output.subschema_for::<E>().to_value();
        Contracts {
            input_defs: input.take_definitions(true),
            output_defs: output.take_definitions(true),
            methods: vec![Method {
                name,
                params,
                result,
            }],
            event,
        }
    }

    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase")]
    struct GoodParams {
        page_id: String,
        #[serde(default)]
        limit: u32,
    }

    /// A result as it should be: an always-written `Option` and one left out when `None`.
    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase")]
    struct GoodResult {
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        size_bytes: u64,
        updated_at_ms: i64,
        line: usize,
    }

    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(tag = "type")]
    enum ShellEvent {
        #[serde(rename = "zażółć.gęślą", rename_all = "camelCase")]
        Changed { page_id: String },
        #[serde(rename = "jaźń")]
        Toast,
    }

    const GOOD_SOURCE: &str = r#"
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoodResult {
    pub title: Option<String>,
    /// Zażółć gęślą jaźń: left out when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(rename = "ąćęłńóśźż", skip_serializing_if = "Option::is_none")]
    pub polish: Option<String>,
}
"#;

    #[test]
    fn good_fixture_passes_every_check() {
        let contracts = fixture::<GoodParams, GoodResult, ShellEvent>("fixture.good");
        let scan = scan_skip_serializing_if("good.rs", GOOD_SOURCE);
        assert_eq!(scan.violations, Vec::<String>::new());
        assert_eq!(
            scan.is_none_keys,
            ["reason", "ąćęłńóśźż"].map(String::from).into()
        );
        assert_eq!(
            check_optional_output_nulls(&contracts, &scan.is_none_keys),
            Vec::<String>::new()
        );
        assert_eq!(check_wide_integers(&contracts), Vec::<String>::new());
        let ts = render_contracts(&contracts);
        assert_eq!(check_complete(&contracts, &ts), Vec::<String>::new());
    }

    /// (a) A result whose optional key is skipped by something other than `Option::is_none`: Rust
    /// writes `"flag": null` for `None`, the TypeScript says `flag?: boolean`.
    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase")]
    struct BrokenSkipResult {
        #[serde(default, skip_serializing_if = "is_false")]
        pinned_flag: Option<bool>,
    }

    fn is_false(value: &Option<bool>) -> bool {
        *value == Some(false)
    }

    const BROKEN_SKIP_SOURCE: &str = r#"
#[serde(rename_all = "camelCase")]
pub struct BrokenSkipResult {
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned_flag: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twice: Option<Option<String>>,
}
"#;

    #[test]
    fn a_catches_an_option_skipped_by_another_predicate() {
        let scan = scan_skip_serializing_if("broken.rs", BROKEN_SKIP_SOURCE);
        assert_eq!(
            scan.violations,
            vec![
                "broken.rs:5: `pinned_flag: Option<bool>` is skipped with `is_false`, not \
                 `Option::is_none`, so Rust may write it as `null`"
                    .to_string(),
                "broken.rs:7: `twice: Option<Option<String>>` is skipped when `None` but \
                 written as `null` when `Some(None)`"
                    .to_string(),
            ]
        );
        // And the schema walk ties the key back to the missing `Option::is_none` field.
        let contracts = fixture::<GoodParams, BrokenSkipResult, ShellEvent>("fixture.broken");
        assert!(
            serde_json::to_string(&BrokenSkipResult { pinned_flag: None })
                .unwrap()
                .contains("null"),
            "the fixture really writes null"
        );
        assert_eq!(
            check_optional_output_nulls(&contracts, &scan.is_none_keys),
            vec![
                "BrokenSkipResult.pinnedFlag: optional output key lets `null` through, but no \
                 `Option` field serialized as `pinnedFlag` is skipped with `Option::is_none`"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_catches_null_inside_the_option_layer_and_null_without_one() {
        let mut contracts = fixture::<GoodParams, GoodResult, ShellEvent>("fixture.nulls");
        contracts.output_defs.insert(
            "BrokenNulls".to_string(),
            serde_json::json!({
                "type": "object",
                "properties": {
                    // `Option<Option<String>>` written inline: `null` survives one layer.
                    "twice": { "anyOf": [{ "type": ["string", "null"] }, { "type": "null" }] },
                    // `null` that is no `Option` layer at all.
                    "onlyNull": { "const": null },
                    // Fine: one layer around a reference (its own name carries any `null`).
                    "ref": { "anyOf": [{ "$ref": "#/$defs/GoodResult" }, { "type": "null" }] }
                }
            }),
        );
        let keys: BTreeSet<String> = ["twice", "onlyNull", "ref", "reason"]
            .map(String::from)
            .into();
        assert_eq!(
            check_optional_output_nulls(&contracts, &keys),
            vec![
                "BrokenNulls.onlyNull: optional output key lets `null` through other than as \
                 one `Option` layer: {\"const\":null}"
                    .to_string(),
                "BrokenNulls.twice: optional output key is nullable inside its `Option` (Rust \
                 can write `null`, the TypeScript says the key is left out): \
                 {\"anyOf\":[{\"type\":[\"string\",\"null\"]},{\"type\":\"null\"}]}"
                    .to_string(),
            ]
        );
    }

    /// (b) A 64-bit id: past 2^53 the frontend reads a different number.
    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase")]
    struct BrokenIdResult {
        note_id: u64,
        counts: std::collections::BTreeMap<String, i64>,
        size_bytes: u64,
    }

    #[derive(Serialize, Deserialize, JsonSchema)]
    struct BrokenIdParams {
        offset: i128,
    }

    #[test]
    fn b_catches_unreviewed_64_bit_integers() {
        let contracts = fixture::<BrokenIdParams, BrokenIdResult, ShellEvent>("fixture.ids");
        assert_eq!(
            check_wide_integers(&contracts),
            vec![
                "Input BrokenIdParams.offset: `offset` is a int128 integer, emitted as `number` \
                 (exact only below 2^53), and its key is not on the reviewed list"
                    .to_string(),
                "Output BrokenIdResult.counts: `counts` is a int64 integer, emitted as `number` \
                 (exact only below 2^53), and its key is not on the reviewed list"
                    .to_string(),
                "Output BrokenIdResult.noteId: `noteId` is a uint64 integer, emitted as \
                 `number` (exact only below 2^53), and its key is not on the reviewed list"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn b_catches_a_bare_64_bit_result() {
        let contracts = fixture::<GoodParams, u64, ShellEvent>("fixture.count");
        assert_eq!(
            check_wide_integers(&contracts),
            vec![
                "Output fixture.count.result: a uint64 integer outside any key, emitted as \
                 `number` (exact only below 2^53)"
                    .to_string()
            ]
        );
    }

    #[test]
    fn b_reviewed_keys() {
        for key in [
            "durationMs",
            "updatedAtMs",
            "sizeBytes",
            "totalBytes",
            "clockedSeconds",
            "seconds",
            "mtime",
            "revision",
            "serial",
        ] {
            assert!(reviewed_wide_integer(key), "{key}");
        }
        for key in ["noteId", "id", "hash", "Ms", "bytes", "count", "revisionId"] {
            assert!(!reviewed_wide_integer(key), "{key}");
        }
    }

    /// (c) Output with a method, a definition and an event variant left out.
    #[test]
    fn c_catches_what_the_output_leaves_out() {
        let contracts = fixture::<GoodParams, GoodResult, ShellEvent>("fixture.good");
        let ts = render_contracts(&contracts);
        let broken = ts
            .replace(
                "  'fixture.good': { params: GoodParams; result: GoodResult };\n",
                "",
            )
            .replace("  'fixture.good',\n", "")
            .replace(
                "export interface GoodParams {",
                "export interface GoodParamsRenamed {",
            )
            .replace("type: 'jaźń';", "type: 'jazn';");
        assert_ne!(broken, ts);
        assert_eq!(
            check_complete(&contracts, &broken),
            vec![
                "Input definition GoodParams is not declared as GoodParams".to_string(),
                "ShellEvent variant `type: 'jaźń';` is missing from its union".to_string(),
                "method fixture.good is missing from RPC_METHOD_NAMES".to_string(),
                "method fixture.good is missing from RpcMethods".to_string(),
            ]
        );
    }

    /// (c) The method table the dispatcher is typed by and the emitted one agree: the visitor
    /// sees exactly the methods the output names.
    #[test]
    fn c_every_dispatched_method_is_emitted() {
        struct Names(Vec<&'static str>);
        impl RpcMethodVisitor for Names {
            fn visit<M: RpcMethod>(&mut self) {
                self.0.push(M::NAME);
            }
        }
        let mut names = Names(Vec::new());
        brulion_app_shell::visit_rpc_methods(&mut names);
        let ts = render_contracts(&collect());
        let listed: Vec<&str> = ts
            .split_once("export const RPC_METHOD_NAMES = [\n")
            .expect("the names list")
            .1
            .lines()
            .take_while(|l| l.starts_with("  '"))
            .map(|l| l.trim().trim_end_matches(',').trim_matches('\''))
            .collect();
        names.0.sort_unstable();
        assert_eq!(listed, names.0);
    }

    // ---- The scanner's own edges. ----

    #[test]
    fn scanner_reads_renames_raw_names_and_ignores_non_fields() {
        let source = r#"
    #[serde(skip_serializing_if = "Option::is_none", rename = "type")]
    pub kind: Option<String>,
    #[serde(rename_all = "camelCase", skip_serializing_if = "Option::is_none")]
    pub(crate) r#match: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    // a comment between
    last_seen_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fn not_a_field(x: u8) {}
"#;
        let scan = scan_skip_serializing_if("edges.rs", source);
        assert_eq!(scan.violations, Vec::<String>::new());
        assert_eq!(
            scan.is_none_keys,
            ["type", "match", "last_seen_at", "lastSeenAt"]
                .map(String::from)
                .into()
        );
    }
}
