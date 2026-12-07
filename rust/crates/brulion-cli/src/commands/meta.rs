//! About the command line itself: version, help, schema, completion, mcp, init
//! (`commands_meta.cpp`).

use brulion_qt::clean_path;
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;

use crate::context::Call;
use crate::mcp::{mcp_protocol_version, mcp_protocol_versions};
use crate::registry::{
    ArgType, commands, completion_script, find_command, help_text, input_schema, option_name,
    schema_document, tool_name,
};
use crate::types::{CommandResult, EXIT_UNAVAILABLE, EXIT_USAGE};

fn arg_type_name(ty: ArgType) -> &'static str {
    match ty {
        ArgType::String => "string",
        ArgType::Text => "text",
        ArgType::Int => "integer",
        ArgType::Bool => "boolean",
        ArgType::Enum => "enum",
        ArgType::Ref => "ref",
        ArgType::Date => "date",
        ArgType::Path => "path",
    }
}

fn strings(values: &[&str]) -> Value {
    Value::Array(values.iter().map(|v| Value::from(*v)).collect())
}

/// `version`. The version of this program, the MCP protocols; no Qt (`qt` stays as an empty text
/// so a parser of the C++ output finds its key) and no plugins over llama.cpp yet (`found:
/// false`, which is what a build without them says).
pub fn version(call: &mut Call<'_>) -> CommandResult {
    let load = call.flag("plugins");
    let mut text = format!("brulion-cli {}", env!("CARGO_PKG_VERSION"));
    let mut plugins = Object::new();
    for (key, name) in [
        ("model", tr!("brulion::cli", "the model on the device")),
        ("semantic", tr!("brulion::cli", "search by meaning")),
        ("speech", tr!("brulion::cli", "speech recognition")),
    ] {
        let mut o = Object::new();
        o.insert("found", false);
        if load {
            text.push('\n');
            text.push_str(&tr!("brulion::cli", "%1: not in this build", name));
        }
        plugins.insert(key, o);
    }
    let mut result = Object::new();
    result.insert("version", env!("CARGO_PKG_VERSION"));
    result.insert("qt", "");
    result.insert("mcpProtocol", mcp_protocol_version());
    result.insert(
        "mcpProtocols",
        Value::Array(
            mcp_protocol_versions()
                .iter()
                .map(|v| Value::from(*v))
                .collect(),
        ),
    );
    result.insert("plugins", plugins);
    call.ok(result, &text)
}

/// `help [<command>] [--json]`.
pub fn help(call: &mut Call<'_>) -> CommandResult {
    let topic = call.str("topic").trim().to_owned();
    let mut command = None;
    if !topic.is_empty() {
        command = find_command(&topic.replace(' ', "."));
        if command.is_none() {
            return call.fail(
                EXIT_USAGE,
                "unknown_command",
                &tr!("brulion::cli", "Unknown command: %1", topic),
                Object::new(),
            );
        }
    }
    if !call.flag("json") {
        let mut r = call.ok(Value::Null, "");
        r.text = help_text(&call.ctx.program, command);
        r.raw = true;
        return r;
    }
    let mut list: Vec<Value> = Vec::new();
    for c in commands() {
        if let Some(only) = command
            && !std::ptr::eq(only, c)
        {
            continue;
        }
        let mut args: Vec<Value> = Vec::new();
        for a in c.def.args {
            let mut ao = Object::new();
            ao.insert("name", a.name);
            ao.insert("type", arg_type_name(a.ty));
            ao.insert("help", a.help);
            ao.insert("required", a.required);
            ao.insert("positional", a.positional);
            ao.insert(
                "option",
                if a.positional {
                    String::new()
                } else {
                    option_name(a.name)
                },
            );
            if !a.values.is_empty() {
                ao.insert("values", strings(a.values));
            }
            if a.from_stdin {
                ao.insert("stdin", true);
            }
            args.push(Value::Object(ao));
        }
        let mut co = Object::new();
        co.insert("id", c.def.id);
        co.insert("command", c.name());
        co.insert("summary", c.def.summary);
        co.insert("usage", c.usage(&call.ctx.program));
        co.insert("args", args);
        co.insert("writes", c.def.writes);
        co.insert("destructive", c.def.destructive);
        co.insert("needsVault", c.def.needs_vault);
        co.insert("appControl", c.def.app_control);
        co.insert("appChat", c.def.app_chat);
        co.insert(
            "mcpTool",
            if c.def.mcp {
                tool_name(c)
            } else {
                String::new()
            },
        );
        if !c.def.help.is_empty() {
            co.insert("help", c.def.help);
        }
        if !c.def.alias_of.is_empty() {
            co.insert("aliasOf", c.def.alias_of);
        }
        list.push(Value::Object(co));
    }
    let mut result = Object::new();
    result.insert("program", call.ctx.program.as_str());
    result.insert("commands", list);
    call.ok(result, "")
}

/// `schema [<command>]`.
pub fn schema(call: &mut Call<'_>) -> CommandResult {
    let topic = call.str("command").trim().to_owned();
    if topic.is_empty() {
        return call.ok(schema_document(), "");
    }
    let Some(command) = find_command(&topic.replace(' ', ".")) else {
        return call.fail(
            EXIT_USAGE,
            "unknown_command",
            &tr!("brulion::cli", "Unknown command: %1", topic),
            Object::new(),
        );
    };
    let mut s = input_schema(command, false);
    s.insert("$schema", "https://json-schema.org/draft/2020-12/schema");
    s.insert("title", command.name());
    s.insert("description", command.def.summary);
    call.ok(s, "")
}

/// `completion bash|fish|zsh`.
pub fn completion(call: &mut Call<'_>) -> CommandResult {
    let shell = call.str("shell");
    let program = if call.ctx.program == "brulion cli" {
        "brulion-cli".to_owned()
    } else {
        call.ctx.program.clone()
    };
    let mut r = call.ok(Value::Null, "");
    r.text = completion_script(&shell, &program);
    r.raw = true;
    r
}

/// `mcp`: `run()` starts the server itself, so as a command it is no tool.
pub fn mcp(call: &mut Call<'_>) -> CommandResult {
    call.fail(
        EXIT_USAGE,
        "not_a_tool",
        &tr!(
            "brulion::cli",
            "mcp starts the MCP server; it is no tool of its own"
        ),
        Object::new(),
    )
}

/// `init <path>`: creates a notebook folder.
pub fn init(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("path").trim().to_owned();
    let expanded = if raw.starts_with("~/") {
        format!("{}{}", call.ctx.env("HOME").unwrap_or_default(), &raw[1..])
    } else {
        raw
    };
    let path = clean_path(&call.ctx.absolute_file_path(&expanded));
    let info = std::fs::metadata(&path);
    let existed = info.is_ok();
    let mut details = Object::new();
    details.insert("path", path.as_str());
    if let Ok(info) = &info
        && !info.is_dir()
    {
        return call.fail(
            EXIT_USAGE,
            "not_a_folder",
            &tr!("brulion::cli", "%1 is a file", path),
            details,
        );
    }
    if call.dry_run() {
        let mut o = Object::new();
        o.insert("path", path.as_str());
        o.insert("created", false);
        o.insert("dryRun", true);
        return call.ok(o, "");
    }
    if !existed && std::fs::create_dir_all(&path).is_err() {
        return call.fail(
            EXIT_UNAVAILABLE,
            "cannot_create",
            &tr!("brulion::cli", "Cannot create the folder %1", path),
            details,
        );
    }
    let mut o = Object::new();
    o.insert("path", path.as_str());
    o.insert("created", !existed);
    call.ok(o, &path)
}
