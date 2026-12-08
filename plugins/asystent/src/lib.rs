//! Built-in AI Assistant plugin for Brulion compiled to WebAssembly (`wasm32-unknown-unknown`).
//!
//! Faithful Rust/WASM port of `rust/crates/brulion-extensions/builtin/asystent.luau`.

#![deny(unsafe_code)]

mod app_tools;
mod chat;
mod excerpt;
mod i18n;
mod tools;

use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
struct AsystentPlugin {
    reference_cache: Option<String>,
}

impl Plugin for AsystentPlugin {
    fn manifest(&mut self) -> Value {
        let ui_lang = brulion::ui_lang().unwrap_or_default();
        let t = i18n::interface_for(&ui_lang);
        json!({
            "id": "asystent",
            "name": t.plugin_name,
            "permissions": ["ai", "app", "write"],
            "commands": [
                {
                    "name": "chat",
                    "label": t.chat,
                    "palette": false,
                    "chat": true
                }
            ],
            "settings": [
                {
                    "key": "fewerTools",
                    "kind": "toggle",
                    "label": t.fewer_tools,
                    "value": false,
                    "description": t.fewer_tools_about
                }
            ]
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        match (req.kind.as_str(), req.name.as_str()) {
            ("command", "chat") => chat::run_chat(&mut self.reference_cache, &req.params),
            _ => Err(format!("unknown call: {}/{}", req.kind, req.name)),
        }
    }
}

brulion_plugin_sdk::export_plugin!(AsystentPlugin);
