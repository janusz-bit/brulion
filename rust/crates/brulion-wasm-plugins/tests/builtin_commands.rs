//! `builtin/commands.json` — the commands the app lists of its built-in plugins — says exactly
//! what the plugins' own manifests register, in every interface language.
//!
//! After a change of a plugin's commands or labels, and `scripts/build-wasm-plugins.sh`:
//! `BRULION_WRITE_BUILTIN_COMMANDS=1 cargo test -p brulion-wasm-plugins --test builtin_commands`

use brulion_wasm_plugins::{
    builtin_plugin_commands, builtin_wasm_plugins, compile_module, inspect_wasm_compiled,
    new_wasmi_engine,
};
use serde_json::{Map, Value, json};

const LANGUAGES: [&str; 3] = ["en", "pl", "de"];
const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/builtin/commands.json");

/// The file's text as the manifests have it.
fn from_manifests() -> String {
    let engine = new_wasmi_engine();
    let mut plugins: Vec<_> = builtin_wasm_plugins()
        .into_iter()
        .map(|b| b.plugin)
        .collect();
    assert_eq!(plugins.len(), 4, "every built-in plugin is in this build");
    plugins.sort_by(|a, b| a.id.cmp(&b.id));
    let mut out = Map::new();
    for plugin in plugins {
        let module = compile_module(&engine, &plugin.id, &plugin.bytes).expect("compiles");
        let mut commands: Vec<Value> = Vec::new();
        for language in LANGUAGES {
            let summary = inspect_wasm_compiled(
                &engine,
                &plugin.id,
                &plugin.id,
                &plugin.permissions,
                module.clone(),
                language,
            )
            .expect("its manifest");
            for (i, c) in summary
                .commands
                .iter()
                .filter(|c| c.is_offered())
                .enumerate()
            {
                if language == LANGUAGES[0] {
                    commands.push(json!({ "name": c.name, "labels": {} }));
                }
                assert_eq!(commands[i]["name"], json!(c.name), "{language}");
                commands[i]["labels"][language] = json!(c.label);
            }
        }
        out.insert(plugin.id.clone(), Value::Array(commands));
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(out)).expect("JSON");
    text.push('\n');
    text
}

#[test]
fn the_listed_commands_are_those_the_plugins_register() {
    let expected = from_manifests();
    if std::env::var_os("BRULION_WRITE_BUILTIN_COMMANDS").is_some_and(|v| !v.is_empty()) {
        std::fs::write(FILE, &expected).expect("write commands.json");
    }
    let committed = std::fs::read_to_string(FILE).expect("read commands.json");
    assert!(
        committed == expected,
        "builtin/commands.json is stale: run \
         `BRULION_WRITE_BUILTIN_COMMANDS=1 cargo test -p brulion-wasm-plugins --test builtin_commands`\n\
         the plugins register:\n{expected}"
    );
}

#[test]
fn commands_are_named_in_the_language_asked_for() {
    let labels = |lang: &str| -> Vec<(String, String)> {
        builtin_plugin_commands("nawyki", lang)
            .into_iter()
            .map(|c| (c.name, c.label))
            .collect()
    };
    let polish = labels("pl");
    assert_eq!(
        polish.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        ["add", "tick"]
    );
    assert_ne!(polish, labels("de"));
    assert_eq!(
        labels("fr"),
        labels("en"),
        "English for a language it has not"
    );
    assert!(builtin_plugin_commands("asystent", "pl").is_empty());
    assert!(builtin_plugin_commands("nie-ma", "pl").is_empty());
}
