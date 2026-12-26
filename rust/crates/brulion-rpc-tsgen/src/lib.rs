#![forbid(unsafe_code)]
//! The frontend's TypeScript types of the JSON-RPC contract (`web/src/rpc/protocol.generated.ts`),
//! generated from `brulion-app-shell`'s Rust types so the two cannot drift (docs/TAURI.md, "The
//! RPC contract").
//!
//! The Rust types describe themselves as JSON Schema (`schemars`, `brulion-app-shell`'s `schema`
//! feature) in two contracts, and a small emitter here turns the schemas into TypeScript:
//!
//! * **Input** — what Rust *reads*: every method's params. A field with `#[serde(default)]` (or an
//!   `Option`) may be left out, so it is an optional key.
//! * **Output** — what Rust *writes*: every method's result and every `ShellEvent`. A field is
//!   optional only when `skip_serializing_if` may leave it out; a plain `Option<T>` is always
//!   written, as `T | null`.
//!
//! A type reachable from both contracts whose two renderings differ is emitted twice: `Foo` (what
//! Rust writes) and `FooInput` (what Rust reads). Integers are `number`, maps
//! `Record<string, T>`, `serde_json::Value` is `unknown`. An optional key never carries `null`:
//! every `skip_serializing_if` on an `Option` is `Option::is_none` (so Rust never writes it as
//! `null`), and for params a missing key and `null` both read as `None`.
//!
//! Tests in `src/invariants.rs` hold these assumptions to the real contracts and to
//! `brulion-app-shell`'s sources: optional output keys never carry `null`, every 64-bit integer
//! sits under a reviewed key (below 2^53), and every method, definition and `ShellEvent` variant
//! is emitted.
//!
//! The method table comes from `brulion_app_shell::visit_rpc_methods`, the table the dispatcher
//! itself is typed by. Output is deterministic: definitions and methods sorted by name, properties
//! by name, no timestamps or paths.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use brulion_app_shell::{RpcMethod, RpcMethodVisitor, ShellEvent, visit_rpc_methods};
use schemars::generate::{SchemaGenerator, SchemaSettings};
use serde_json::{Map, Value};

/// Where the generated TypeScript file lives, relative to the repository root.
pub const OUTPUT_PATH: &str = "web/src/rpc/protocol.generated.ts";

/// Where the language-neutral JSON Schema RPC contract lives, relative to the repository root.
pub const RPC_CONTRACT_JSON_PATH: &str = "contracts/rpc-contract.v1.json";

/// Where the platform-neutral Nocny 2 / Papier 2 design tokens JSON lives.
pub const DESIGN_TOKENS_JSON_PATH: &str = "contracts/design-tokens.v1.json";

/// Where the deterministic C11 ABI header lives.
pub const C_HEADER_PATH: &str = brulion_platform_ffi::C_HEADER_PATH;

/// Contract schema version written to [`RPC_CONTRACT_JSON_PATH`].
pub const RPC_CONTRACT_VERSION: u32 = 1;

/// The command that regenerates [`OUTPUT_PATH`], run from the repository root.
pub const REGENERATE_COMMAND: &str = "(cd rust && cargo run -q -p brulion-rpc-tsgen)";

/// The command that regenerates TypeScript and all `contracts/` artifacts from Rust sources.
pub const REGENERATE_ALL_COMMAND: &str = "(cd rust && cargo run -q -p brulion-rpc-tsgen -- --all)";

/// Which side of the wire a type is rendered for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Contract {
    /// What Rust deserializes (params).
    Input,
    /// What Rust serializes (results, events).
    Output,
}

struct Method {
    name: &'static str,
    params: Value,
    result: Value,
}

struct Collector {
    input: SchemaGenerator,
    output: SchemaGenerator,
    methods: Vec<Method>,
}

impl RpcMethodVisitor for Collector {
    fn visit<M: RpcMethod>(&mut self) {
        let params = self.input.subschema_for::<M::Params>().to_value();
        let result = self.output.subschema_for::<M::Result>().to_value();
        self.methods.push(Method {
            name: M::NAME,
            params,
            result,
        });
    }
}

/// The schemas of the whole contract: each contract's definitions, the method table and the
/// event union.
struct Contracts {
    input_defs: Map<String, Value>,
    output_defs: Map<String, Value>,
    methods: Vec<Method>,
    event: Value,
}

fn collect() -> Contracts {
    let mut collector = Collector {
        input: SchemaSettings::draft2020_12()
            .for_deserialize()
            .into_generator(),
        output: SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator(),
        methods: Vec::new(),
    };
    visit_rpc_methods(&mut collector);
    let event = collector.output.subschema_for::<ShellEvent>().to_value();
    let mut methods = collector.methods;
    methods.sort_by_key(|m| m.name);
    Contracts {
        input_defs: collector.input.take_definitions(true),
        output_defs: collector.output.take_definitions(true),
        methods,
        event,
    }
}

/// The definition name a `$ref` points at (`#/$defs/Name`).
fn ref_name(reference: &str) -> &str {
    reference.rsplit('/').next().unwrap_or(reference)
}

/// Every definition name a schema refers to, directly.
fn refs_of(schema: &Value, out: &mut BTreeSet<String>) {
    match schema {
        Value::Object(map) => {
            for (key, value) in map {
                if key == "$ref" {
                    if let Some(r) = value.as_str() {
                        out.insert(ref_name(r).to_string());
                    }
                } else {
                    refs_of(value, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| refs_of(v, out)),
        _ => {}
    }
}

/// Names of the definitions to emit, per contract.
struct Naming {
    input: BTreeMap<String, String>,
    output: BTreeMap<String, String>,
}

impl Naming {
    fn name(&self, contract: Contract, def: &str) -> String {
        let map = match contract {
            Contract::Input => &self.input,
            Contract::Output => &self.output,
        };
        map.get(def)
            .cloned()
            .unwrap_or_else(|| panic!("no definition named {def} in the {contract:?} contract"))
    }
}

/// Decides each definition's TypeScript name: its Rust name, or `<Name>Input` for the reading
/// side of a type whose two renderings differ (itself or through a type it refers to).
fn name_definitions(contracts: &Contracts) -> Naming {
    let identity = Naming {
        input: contracts
            .input_defs
            .keys()
            .map(|k| (k.clone(), k.clone()))
            .collect(),
        output: contracts
            .output_defs
            .keys()
            .map(|k| (k.clone(), k.clone()))
            .collect(),
    };
    let mut differs: BTreeSet<String> = BTreeSet::new();
    for (name, input) in &contracts.input_defs {
        if let Some(output) = contracts.output_defs.get(name) {
            let a = render_definition(name, input, Contract::Input, &identity);
            let b = render_definition(name, output, Contract::Output, &identity);
            if a != b {
                differs.insert(name.clone());
            }
        }
    }
    // A shared type that refers to a type rendered differently differs too.
    loop {
        let mut changed = false;
        for (name, input) in &contracts.input_defs {
            if differs.contains(name) || !contracts.output_defs.contains_key(name) {
                continue;
            }
            let mut refs = BTreeSet::new();
            refs_of(input, &mut refs);
            if refs.iter().any(|r| differs.contains(r)) {
                differs.insert(name.clone());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let all: BTreeSet<&String> = contracts
        .input_defs
        .keys()
        .chain(contracts.output_defs.keys())
        .collect();
    let input = contracts
        .input_defs
        .keys()
        .map(|k| {
            let name = if differs.contains(k) {
                let renamed = format!("{k}Input");
                assert!(
                    !all.contains(&renamed),
                    "{renamed} is both a Rust type and the reading side of {k}"
                );
                renamed
            } else {
                k.clone()
            };
            (k.clone(), name)
        })
        .collect();
    Naming {
        input,
        output: identity.output,
    }
}

fn is_identifier(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn string_literal(value: &str) -> String {
    let mut out = String::from("'");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn literal(value: &Value) -> String {
    match value {
        Value::String(s) => string_literal(s),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

fn property_key(key: &str) -> String {
    if is_identifier(key) {
        key.to_string()
    } else {
        string_literal(key)
    }
}

/// A JSDoc comment from a schema's `title` and `description`, indented by `indent`.
fn doc_comment(schema: &Value, indent: &str) -> String {
    doc_comment_with(schema, indent, None)
}

/// [`doc_comment`] with an `@default` line: the value Rust reads a left-out key as.
fn doc_comment_with(schema: &Value, indent: &str, default: Option<&Value>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for key in ["title", "description"] {
        if let Some(text) = schema.get(key).and_then(Value::as_str) {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.extend(
                text.replace("*/", "*\\/")
                    .lines()
                    .map(|l| l.trim_end().to_string()),
            );
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if let Some(value) = default {
        lines.push(format!(
            "@default {}",
            value.to_string().replace("*/", "*\\/")
        ));
    }
    match lines.as_slice() {
        [] => String::new(),
        [one] => format!("{indent}/** {one} */\n"),
        many => {
            let mut out = format!("{indent}/**\n");
            for line in many {
                if line.is_empty() {
                    let _ = writeln!(out, "{indent} *");
                } else {
                    let _ = writeln!(out, "{indent} * {line}");
                }
            }
            let _ = writeln!(out, "{indent} */");
            out
        }
    }
}

/// Renders schemas as TypeScript for one contract.
struct Renderer<'a> {
    contract: Contract,
    naming: &'a Naming,
}

impl Renderer<'_> {
    /// The union members of a schema's type (deduplicated, in order).
    fn members(&self, schema: &Value, indent: usize) -> Vec<String> {
        let mut members: Vec<String> = Vec::new();
        let push = |m: String, members: &mut Vec<String>| {
            if !members.contains(&m) {
                members.push(m);
            }
        };
        let map = match schema {
            Value::Bool(true) => return vec!["unknown".to_string()],
            Value::Bool(false) => return vec!["never".to_string()],
            Value::Object(map) => map,
            _ => panic!("not a schema: {schema}"),
        };
        if let Some(value) = map.get("const") {
            return vec![literal(value)];
        }
        // `{"not": {}}`: nothing matches (what schemars writes for an enum with no variants).
        if map
            .get("not")
            .is_some_and(|n| n.as_object().is_some_and(Map::is_empty) || *n == Value::Bool(true))
        {
            return vec!["never".to_string()];
        }
        if let Some(Value::Array(values)) = map.get("enum") {
            return values.iter().map(literal).collect();
        }
        for key in ["oneOf", "anyOf"] {
            if let Some(Value::Array(variants)) = map.get(key) {
                let base = self.object_part(map, indent);
                for variant in variants {
                    for m in self.members(variant, indent) {
                        let m = match &base {
                            Some(b) => format!("{b} & {}", paren(&m)),
                            None => m,
                        };
                        push(m, &mut members);
                    }
                }
                return members;
            }
        }
        let mut parts: Vec<String> = Vec::new();
        if let Some(r) = map.get("$ref").and_then(Value::as_str) {
            parts.push(self.naming.name(self.contract, ref_name(r)));
        }
        if let Some(Value::Array(all)) = map.get("allOf") {
            for s in all {
                parts.push(paren(&self.render(s, indent)));
            }
        }
        let types: Vec<&str> = match map.get("type") {
            Some(Value::String(t)) => vec![t.as_str()],
            Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if types.is_empty() {
            if parts.is_empty() {
                if map.contains_key("properties") {
                    parts.push(self.object(map, indent));
                } else {
                    return vec!["unknown".to_string()];
                }
            }
            return vec![parts.join(" & ")];
        }
        for t in types {
            let m = match t {
                "string" => "string".to_string(),
                "integer" | "number" => "number".to_string(),
                "boolean" => "boolean".to_string(),
                "null" => "null".to_string(),
                "array" => self.array(map, indent),
                "object" => self.object(map, indent),
                other => panic!("unsupported JSON Schema type {other}"),
            };
            if parts.is_empty() || m == "null" {
                push(m, &mut members);
            } else if t == "object" && !map.contains_key("properties") {
                // `{"$ref": …, "type": "object"}`: the reference says it all.
                push(parts.join(" & "), &mut members);
            } else {
                push(
                    format!("{} & {}", parts.join(" & "), paren(&m)),
                    &mut members,
                );
            }
        }
        members
    }

    /// Properties beside a `oneOf` (fields common to every variant), as an object type.
    fn object_part(&self, map: &Map<String, Value>, indent: usize) -> Option<String> {
        map.contains_key("properties")
            .then(|| self.object(map, indent))
    }

    fn render(&self, schema: &Value, indent: usize) -> String {
        join_union(&self.members(schema, indent))
    }

    fn array(&self, map: &Map<String, Value>, indent: usize) -> String {
        if let Some(Value::Array(prefix)) = map.get("prefixItems") {
            let items: Vec<String> = prefix.iter().map(|s| self.render(s, indent)).collect();
            return format!("[{}]", items.join(", "));
        }
        match map.get("items") {
            Some(items) => {
                let inner = self.render(items, indent);
                if inner.contains(' ') || inner.contains('\n') {
                    format!("Array<{inner}>")
                } else {
                    format!("{inner}[]")
                }
            }
            None => "unknown[]".to_string(),
        }
    }

    fn object(&self, map: &Map<String, Value>, indent: usize) -> String {
        let properties = map.get("properties").and_then(Value::as_object);
        let additional = map
            .get("additionalProperties")
            .filter(|v| !matches!(v, Value::Bool(false)));
        match (properties.filter(|p| !p.is_empty()), additional) {
            (None, None) => "Record<string, never>".to_string(),
            (None, Some(values)) => format!("Record<string, {}>", self.render(values, indent)),
            (Some(props), additional) => {
                let body = self.object_body(props, map, indent + 2);
                let pad = " ".repeat(indent);
                let object = format!("{{\n{body}{pad}}}");
                match additional {
                    Some(values) => {
                        format!("{object} & Record<string, {}>", self.render(values, indent))
                    }
                    None => object,
                }
            }
        }
    }

    fn object_body(
        &self,
        props: &Map<String, Value>,
        map: &Map<String, Value>,
        indent: usize,
    ) -> String {
        let required: BTreeSet<&str> = map
            .get("required")
            .and_then(Value::as_array)
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let pad = " ".repeat(indent);
        let mut out = String::new();
        // A tagged union's tag first, then the fields by name.
        let mut ordered: Vec<(&String, &Value)> = props.iter().collect();
        ordered.sort_by_key(|(key, schema)| (schema.get("const").is_none(), *key));
        for (key, schema) in ordered {
            let optional = !required.contains(key.as_str());
            // What a left-out key reads as, when that is more than "nothing".
            let default = schema
                .get("default")
                .filter(|d| optional && self.contract == Contract::Input && !is_empty_default(d));
            out.push_str(&doc_comment_with(schema, &pad, default));
            let mut members = self.members(schema, indent);
            if optional && members.len() > 1 {
                members.retain(|m| m != "null");
            }
            let _ = writeln!(
                out,
                "{pad}{}{}: {};",
                property_key(key),
                if optional { "?" } else { "" },
                join_union(&members)
            );
        }
        out
    }
}

/// A default that says nothing a reader would not assume of a left-out key.
fn is_empty_default(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::Bool(true) => false,
    }
}

fn paren(ts: &str) -> String {
    if ts.contains(" | ") && !ts.starts_with('{') {
        format!("({ts})")
    } else {
        ts.to_string()
    }
}

fn join_union(members: &[String]) -> String {
    if members.is_empty() {
        // An empty union (an enum with no variants) has no value.
        return "never".to_string();
    }
    if members.len() == 1 {
        return members[0].clone();
    }
    members
        .iter()
        .map(|m| {
            if m.contains(" & ") {
                format!("({m})")
            } else {
                m.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// One definition as a TypeScript declaration (without its doc comment).
fn render_definition(name: &str, schema: &Value, contract: Contract, naming: &Naming) -> String {
    let renderer = Renderer { contract, naming };
    let map = schema.as_object();
    let plain_object = map.is_some_and(|m| {
        m.get("type").and_then(Value::as_str) == Some("object")
            && m.get("properties")
                .and_then(Value::as_object)
                .is_some_and(|p| !p.is_empty())
            && !m.contains_key("additionalProperties")
            && !m.contains_key("$ref")
            && !m.contains_key("oneOf")
            && !m.contains_key("anyOf")
            && !m.contains_key("allOf")
    });
    if let (true, Some(map)) = (plain_object, map) {
        let props = map
            .get("properties")
            .and_then(Value::as_object)
            .expect("checked above");
        return format!(
            "export interface {name} {{\n{}}}\n",
            renderer.object_body(props, map, 2)
        );
    }
    let members = renderer.members(schema, 4);
    let one_line = format!("export type {name} = {};", join_union(&members));
    if members.len() == 1 || (one_line.len() <= 100 && !one_line.contains('\n')) {
        let members: Vec<String> = members.iter().map(|m| dedent(m, 2)).collect();
        return format!("export type {name} = {};\n", join_union(&members));
    }
    let mut out = format!("export type {name} =\n");
    for m in &members {
        let m = if m.contains(" & ") {
            format!("({m})")
        } else {
            m.clone()
        };
        let _ = writeln!(out, "  | {m}");
    }
    out.pop();
    out.push_str(";\n");
    out
}

/// Moves the continuation lines of a rendered type `by` columns left (an object rendered for a
/// union member's indentation, used outside a union).
fn dedent(ts: &str, by: usize) -> String {
    let pad = " ".repeat(by);
    ts.lines()
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                l.to_string()
            } else {
                l.strip_prefix(&pad).unwrap_or(l).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every definition of both contracts as a TypeScript declaration with its doc comment, by name.
fn declarations(contracts: &Contracts, naming: &Naming) -> BTreeMap<String, String> {
    let mut declarations: BTreeMap<String, String> = BTreeMap::new();
    for (contract, defs) in [
        (Contract::Output, &contracts.output_defs),
        (Contract::Input, &contracts.input_defs),
    ] {
        for (def, schema) in defs {
            let name = naming.name(contract, def);
            if declarations.contains_key(&name) {
                continue; // shared, rendered the same in both contracts
            }
            let mut documented = schema.clone();
            if contract == Contract::Input && name != *def {
                let note =
                    format!("What Rust reads as `{def}` (keys with a default may be left out).");
                let description = match schema.get("description").and_then(Value::as_str) {
                    Some(text) => format!("{text}\n\n{note}"),
                    None => note,
                };
                if let Value::Object(map) = &mut documented {
                    map.insert("description".to_string(), Value::String(description));
                }
            }
            let mut text = doc_comment(&documented, "");
            text.push_str(&render_definition(&name, schema, contract, naming));
            declarations.insert(name, text);
        }
    }
    declarations
}

/// The whole of `web/src/rpc/protocol.generated.ts`.
#[must_use]
pub fn generate() -> String {
    render_contracts(&collect())
}

/// The whole of `contracts/rpc-contract.v1.json`: a deterministic, language-neutral Draft 2020-12
/// JSON Schema bundle describing every `brulion-app-shell` RPC method and `ShellEvent`.
#[must_use]
pub fn generate_rpc_contract_json() -> String {
    let contracts = collect();
    let mut methods = Map::new();
    for method in &contracts.methods {
        let mut entry = Map::new();
        entry.insert("params".to_owned(), method.params.clone());
        entry.insert("result".to_owned(), method.result.clone());
        methods.insert(method.name.to_owned(), Value::Object(entry));
    }
    let mut root = Map::new();
    root.insert(
        "abiVersion".to_owned(),
        Value::from(brulion_platform_ffi::BRULION_FFI_ABI_VERSION),
    );
    root.insert(
        "contractVersion".to_owned(),
        Value::from(RPC_CONTRACT_VERSION),
    );
    root.insert(
        "inputDefinitions".to_owned(),
        Value::Object(contracts.input_defs),
    );
    root.insert(
        "methodCount".to_owned(),
        Value::from(contracts.methods.len()),
    );
    root.insert("methods".to_owned(), Value::Object(methods));
    root.insert(
        "outputDefinitions".to_owned(),
        Value::Object(contracts.output_defs),
    );
    root.insert(
        "schemaDraft".to_owned(),
        Value::from("https://json-schema.org/draft/2020-12/schema"),
    );
    root.insert("shellEvent".to_owned(), contracts.event);

    let mut json = serde_json::to_string_pretty(&Value::Object(root))
        .expect("RPC contract JSON serialization cannot fail");
    json.push('\n');
    json
}

/// The whole of `contracts/design-tokens.v1.json`, derived from `brulion-app-ui::palette`.
#[must_use]
pub fn generate_design_tokens_json() -> String {
    brulion_app_host::export_design_tokens_json()
}

/// The whole of `contracts/brulion_ffi.h`, derived from `brulion-platform-ffi`.
#[must_use]
pub fn generate_c_header() -> String {
    brulion_platform_ffi::render_c_header()
}

/// The generated file for the given contracts.
fn render_contracts(contracts: &Contracts) -> String {
    let naming = name_definitions(contracts);

    let declarations = declarations(contracts, &naming);

    let mut out = String::new();
    out.push_str(
        "// Generated by brulion-rpc-tsgen from brulion-app-shell's Rust types (docs/TAURI.md,\n\
         // \"The RPC contract\"). Do not edit: change the Rust types and regenerate with\n",
    );
    let _ = writeln!(out, "//   {REGENERATE_COMMAND}");
    out.push_str("// (CI fails when this file differs from what the Rust types produce.)\n\n");

    for text in declarations.values() {
        out.push_str(text);
        out.push('\n');
    }

    let input = Renderer {
        contract: Contract::Input,
        naming: &naming,
    };
    let output = Renderer {
        contract: Contract::Output,
        naming: &naming,
    };
    assert_eq!(
        output.render(&contracts.event, 0),
        "ShellEvent",
        "ShellEvent is emitted as a definition"
    );

    out.push_str(
        "/** Every JSON-RPC method: what its params are read into and its result written from. */\n",
    );
    out.push_str("export interface RpcMethods {\n");
    for m in &contracts.methods {
        let params = input.render(&m.params, 4);
        let result = output.render(&m.result, 4);
        let _ = writeln!(
            out,
            "  {}: {{ params: {params}; result: {result} }};",
            string_literal(m.name)
        );
    }
    out.push_str("}\n\n");

    out.push_str("/** Every JSON-RPC method's name, sorted. */\n");
    out.push_str("export const RPC_METHOD_NAMES = [\n");
    for m in &contracts.methods {
        let _ = writeln!(out, "  {},", string_literal(m.name));
    }
    out.push_str("] as const satisfies ReadonlyArray<keyof RpcMethods>;\n");
    out
}

#[cfg(test)]
mod invariants;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};

    use super::*;

    /// Read only (params).
    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase")]
    struct DeleteParams {
        path: String,
        #[serde(default)]
        delete_files: bool,
        #[serde(default)]
        note: Option<String>,
        shared: Shared,
    }

    /// Both read and written; the reading side may leave `kind` out.
    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase")]
    struct Shared {
        id: String,
        #[serde(default)]
        kind: String,
    }

    /// Both read and written, the same either way.
    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "lowercase")]
    enum Tone {
        Neutral,
        Danger,
    }

    /// Written only (a result).
    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase")]
    struct DeleteResult {
        deleted: bool,
        backup: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        warnings: Vec<String>,
        counts: BTreeMap<String, u64>,
        extra: serde_json::Value,
        tone: Tone,
        shared: Shared,
        event: Event,
    }

    #[derive(Serialize, Deserialize, JsonSchema)]
    #[serde(tag = "type", rename_all = "camelCase")]
    enum Event {
        Changed { path: String },
        Toast { tone: Tone },
    }

    #[derive(Serialize, Deserialize, JsonSchema)]
    struct ToneParams {
        tone: Tone,
    }

    fn render() -> BTreeMap<String, String> {
        let mut input = SchemaSettings::draft2020_12()
            .for_deserialize()
            .into_generator();
        let mut output = SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator();
        input.subschema_for::<DeleteParams>();
        input.subschema_for::<ToneParams>();
        let event = output.subschema_for::<DeleteResult>().to_value();
        let contracts = Contracts {
            input_defs: input.take_definitions(true),
            output_defs: output.take_definitions(true),
            methods: Vec::new(),
            event,
        };
        let naming = name_definitions(&contracts);
        declarations(&contracts, &naming)
    }

    #[test]
    fn params_render_what_rust_reads() {
        let d = render();
        assert_eq!(
            d["DeleteParams"],
            "/** Read only (params). */\n\
             export interface DeleteParams {\n  \
               deleteFiles?: boolean;\n  \
               note?: string;\n  \
               path: string;\n  \
               shared: SharedInput;\n\
             }\n"
        );
    }

    #[test]
    fn results_render_what_rust_writes() {
        let d = render();
        assert_eq!(
            d["DeleteResult"],
            "/** Written only (a result). */\n\
             export interface DeleteResult {\n  \
               backup: string | null;\n  \
               counts: Record<string, number>;\n  \
               deleted: boolean;\n  \
               event: Event;\n  \
               extra: unknown;\n  \
               reason?: string;\n  \
               shared: Shared;\n  \
               tone: Tone;\n  \
               warnings?: string[];\n\
             }\n"
        );
        assert_eq!(
            d["Event"],
            "export type Event =\n  \
               | {\n      \
                   type: 'changed';\n      \
                   path: string;\n    \
                 }\n  \
               | {\n      \
                   type: 'toast';\n      \
                   tone: Tone;\n    \
                 };\n"
        );
    }

    #[test]
    fn a_type_used_both_ways_splits_only_when_its_renderings_differ() {
        let d = render();
        assert!(d["Shared"].contains("  kind: string;\n"), "{}", d["Shared"]);
        assert!(
            d["SharedInput"].contains("  kind?: string;\n"),
            "{}",
            d["SharedInput"]
        );
        assert!(d["SharedInput"].starts_with(
            "/**\n * Both read and written; the reading side may leave `kind` out.\n *\n \
             * What Rust reads as `Shared` (keys with a default may be left out).\n */\n"
        ));
        assert!(d["Tone"].ends_with("export type Tone = 'neutral' | 'danger';\n"));
        assert!(!d.contains_key("ToneInput"));
    }

    fn render_one(schema: &Value) -> Vec<String> {
        let naming = Naming {
            input: BTreeMap::new(),
            output: [("Tone".to_string(), "Tone".to_string())].into(),
        };
        Renderer {
            contract: Contract::Output,
            naming: &naming,
        }
        .members(schema, 0)
    }

    #[test]
    #[should_panic(expected = "unsupported JSON Schema type")]
    fn members_refuse_an_unknown_type() {
        render_one(&serde_json::json!({ "type": "decimal" }));
    }

    #[test]
    #[should_panic(expected = "not a schema")]
    fn members_refuse_what_is_not_a_schema() {
        render_one(&serde_json::json!("Zażółć gęślą jaźń"));
    }

    #[test]
    #[should_panic(expected = "no definition named Missing in the Output contract")]
    fn members_refuse_a_dangling_reference() {
        render_one(&serde_json::json!({ "$ref": "#/$defs/Missing" }));
    }

    #[test]
    fn members_of_edge_schemas() {
        let cases = [
            (serde_json::json!(true), "unknown"),
            (serde_json::json!(false), "never"),
            (serde_json::json!({}), "unknown"),
            (serde_json::json!({ "description": "ąćęłńóśźż" }), "unknown"),
            (
                serde_json::json!({ "type": "object" }),
                "Record<string, never>",
            ),
            (
                serde_json::json!({ "type": "object", "properties": {} }),
                "Record<string, never>",
            ),
            (serde_json::json!({ "type": "array" }), "unknown[]"),
            (
                serde_json::json!({ "type": ["integer", "null"], "format": "uint64" }),
                "number | null",
            ),
            (
                serde_json::json!({ "anyOf": [{ "type": ["string", "null"] }, { "type": "null" }] }),
                "string | null",
            ),
            (
                serde_json::json!({ "anyOf": [{ "$ref": "#/$defs/Tone" }, { "type": "null" }] }),
                "Tone | null",
            ),
            (
                serde_json::json!({ "const": "zażółć 'gęślą'" }),
                "'zażółć \\'gęślą\\''",
            ),
            (
                serde_json::json!({ "enum": ["jaźń", null, 3] }),
                "'jaźń' | null | 3",
            ),
            (
                serde_json::json!({ "type": "array", "prefixItems": [{ "type": "string" }, { "type": "boolean" }] }),
                "[string, boolean]",
            ),
        ];
        for (schema, expected) in cases {
            assert_eq!(join_union(&render_one(&schema)), expected, "{schema}");
        }
    }

    /// An enum with no variants.
    #[derive(Serialize, Deserialize, JsonSchema)]
    enum Uninhabited {}

    /// An empty union (an enum with no variants) is `never`, not an empty type
    /// (`export type Uninhabited = ;`).
    #[test]
    fn an_empty_union_is_never() {
        for schema in [
            serde_json::json!({ "oneOf": [] }),
            serde_json::json!({ "anyOf": [] }),
            serde_json::json!({ "enum": [] }),
        ] {
            let members = render_one(&schema);
            assert_eq!(join_union(&members), "never", "{schema}");
        }
        let mut output = SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator();
        let schema = output.subschema_for::<Uninhabited>().to_value();
        let defs = output.take_definitions(true);
        let naming = Naming {
            input: BTreeMap::new(),
            output: [("Uninhabited".to_string(), "Uninhabited".to_string())].into(),
        };
        let def = defs.get("Uninhabited").unwrap_or(&schema);
        assert_eq!(
            render_definition("Uninhabited", def, Contract::Output, &naming),
            "export type Uninhabited = never;\n",
            "{def}"
        );
    }

    #[test]
    fn polish_doc_comments_and_keys() {
        assert_eq!(
            doc_comment(
                &serde_json::json!({ "title": "Zażółć", "description": "gęślą jaźń */ ąćęłńóśźż\n" }),
                "  "
            ),
            "  /**\n   * Zażółć\n   *\n   * gęślą jaźń *\\/ ąćęłńóśźż\n   */\n"
        );
        assert_eq!(property_key("zażółć"), "'zażółć'");
        assert_eq!(property_key("pageId"), "pageId");
        assert_eq!(string_literal("a'b\\c\n"), "'a\\'b\\\\c\\n'");
    }

    /// An `Option<Option<T>>` written always is `T | null`; Rust's `Some(None)` and `None` are
    /// both `null`.
    #[derive(Serialize, Deserialize, JsonSchema)]
    struct Nested {
        twice: Option<Option<String>>,
    }

    #[test]
    fn nested_options_render_as_one_nullable() {
        let mut output = SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator();
        output.subschema_for::<Nested>();
        let defs = output.take_definitions(true);
        let naming = Naming {
            input: BTreeMap::new(),
            output: [("Nested".to_string(), "Nested".to_string())].into(),
        };
        assert_eq!(
            render_definition("Nested", &defs["Nested"], Contract::Output, &naming),
            "export interface Nested {\n  twice: string | null;\n}\n"
        );
    }

    #[test]
    fn neutral_rpc_contract_covers_all_methods_and_is_deterministic() {
        let first = generate_rpc_contract_json();
        let second = generate_rpc_contract_json();
        assert_eq!(first, second);
        let parsed: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(parsed["contractVersion"], Value::from(RPC_CONTRACT_VERSION));
        assert_eq!(
            parsed["abiVersion"],
            Value::from(brulion_platform_ffi::BRULION_FFI_ABI_VERSION)
        );
        let methods = parsed["methods"].as_object().expect("methods object");
        assert_eq!(methods.len(), brulion_app_shell::RPC_METHODS.len());
        for &name in brulion_app_shell::RPC_METHODS {
            let entry = methods
                .get(name)
                .unwrap_or_else(|| panic!("missing method `{name}` in rpc-contract.v1.json"));
            assert!(entry.get("params").is_some(), "missing params for `{name}`");
            assert!(entry.get("result").is_some(), "missing result for `{name}`");
        }
        assert!(parsed.get("shellEvent").is_some());
        assert!(parsed["inputDefinitions"].is_object());
        assert!(parsed["outputDefinitions"].is_object());
    }

    #[test]
    fn design_tokens_and_c_header_generators_are_deterministic() {
        assert_eq!(generate_design_tokens_json(), generate_design_tokens_json());
        assert_eq!(generate_c_header(), generate_c_header());
    }
}
