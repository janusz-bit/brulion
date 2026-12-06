//! JSON Schema (draft 2020-12) of the commands' arguments: `brulion-cli schema` and the MCP
//! tools' `inputSchema` (`registry.cpp`).

use brulion_qtjson::{Object, Value};

use super::{ArgDef, ArgType, Command, commands, tool_name};

fn strings(values: &[&str]) -> Value {
    Value::Array(values.iter().map(|v| Value::from(*v)).collect())
}

fn arg_schema(arg: &ArgDef) -> Object {
    let mut o = Object::new();
    o.insert("description", arg.help);
    match arg.ty {
        ArgType::Int => o.insert("type", "integer"),
        ArgType::Bool => o.insert("type", "boolean"),
        ArgType::Enum => {
            o.insert("type", "string");
            o.insert("enum", strings(arg.values));
        }
        _ => o.insert("type", "string"),
    }
    o
}

/// JSON Schema of a command's arguments; for MCP also `dryRun` on commands that write.
pub fn input_schema(command: &Command, for_mcp: bool) -> Object {
    let mut properties = Object::new();
    let mut required: Vec<Value> = Vec::new();
    for a in command.def.args {
        properties.insert(a.name, arg_schema(a));
        if a.required {
            required.push(Value::from(a.name));
        }
    }
    if for_mcp && command.def.writes {
        let mut dry = Object::new();
        dry.insert("type", "boolean");
        dry.insert(
            "description",
            "Compute the change and return a unified diff; write nothing.",
        );
        properties.insert("dryRun", dry);
    }
    let mut schema = Object::new();
    schema.insert("type", "object");
    schema.insert("properties", properties);
    schema.insert("additionalProperties", false);
    if !required.is_empty() {
        schema.insert("required", required);
    }
    schema
}

/// The schema document of `brulion-cli schema`: `{$schema, title, commands: {id: {…}}}`.
pub fn schema_document() -> Object {
    let mut all = Object::new();
    for c in commands() {
        let mut s = input_schema(c, false);
        s.insert("title", c.name());
        let description = if c.def.help.is_empty() {
            c.def.summary.to_owned()
        } else {
            format!("{}\n\n{}", c.def.summary, c.def.help)
        };
        s.insert("description", description);
        let mut x = Object::new();
        x.insert("writes", c.def.writes);
        x.insert("destructive", c.def.destructive);
        x.insert("needsVault", c.def.needs_vault);
        x.insert("appControl", c.def.app_control);
        x.insert(
            "mcpTool",
            if c.def.mcp {
                tool_name(c)
            } else {
                String::new()
            },
        );
        s.insert("x-brulion", x);
        all.insert(c.def.id, s);
    }
    let mut doc = Object::new();
    doc.insert("$schema", "https://json-schema.org/draft/2020-12/schema");
    doc.insert("title", "brulion-cli commands");
    doc.insert("commands", all);
    doc
}
