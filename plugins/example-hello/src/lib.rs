//! Example Brulion WASM plugin exercising commands, views, actions, macros, suspend/resume
//! (`ask`/`choose`/`form`), notebook read/write, and hostile-test entry points.

#![deny(unsafe_code)]

use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
struct HelloPlugin {
    counter: i64,
}

impl Plugin for HelloPlugin {
    fn manifest(&mut self) -> Value {
        let is_pl = brulion::ui_lang().unwrap_or_default() == "pl";
        json!({
            "id": "example-hello",
            "name": if is_pl { "Przykład WASM" } else { "WASM Example" },
            "description": if is_pl {
                "Przykładowa wtyczka WebAssembly dla Bruliona."
            } else {
                "Minimal example WebAssembly plugin for Brulion."
            },
            "commands": [
                { "name": "hello", "label": if is_pl { "Przywitaj (WASM)" } else { "Hello (WASM)" } },
                { "name": "ask-note", "label": "Ask and append" },
                { "name": "spin", "label": "Infinite loop (hostile test)", "palette": false },
                { "name": "oom", "label": "OOM (hostile test)", "palette": false }
            ],
            "views": [
                {
                    "name": "summary",
                    "label": "WASM Summary",
                    "icon": "sparkles",
                    "actions": ["increment"]
                }
            ],
            "macros": [
                {
                    "name": "pages",
                    "description": "Count pages in the notebook",
                    "args": [],
                    "example": ""
                }
            ]
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        match (req.kind.as_str(), req.name.as_str(), req.action.as_str()) {
            ("command", "hello", _) => {
                self.counter += 1;
                let today = brulion::today()?;
                let count = brulion::pages(None)?.len();
                brulion::log(&format!("hello run #{}", self.counter))?;
                Ok(json!(format!(
                    "Hello from WASM! Today is {today} ({count} pages, run #{})",
                    self.counter
                )))
            }
            ("command", "ask-note", _) => {
                let text = brulion::ask("What to note?")?;
                if text.is_empty() {
                    return Ok(Value::Null);
                }
                let today = brulion::today()?;
                brulion::append_to_journal(&today, &format!("- {text}"))?;
                Ok(json!(format!("Noted: {text}")))
            }
            ("command", "spin", _) => {
                let mut x: u64 = 0;
                loop {
                    x = std::hint::black_box(x).wrapping_add(1);
                }
            }
            ("command", "oom", _) => {
                let mut chunks: Vec<Vec<u8>> = Vec::new();
                for _ in 0..512 {
                    chunks.push(vec![42u8; 1024 * 1024]);
                }
                Ok(json!(chunks.len()))
            }
            ("view", "summary", _) => {
                let pages = brulion::pages(None)?;
                Ok(ui::column(vec![
                    ui::heading("WASM Example"),
                    ui::stats(vec![
                        json!({ "label": "Pages", "value": pages.len(), "tone": "accent" }),
                        json!({ "label": "Clicks", "value": self.counter }),
                    ]),
                    ui::row(vec![ui::button(
                        "Increment",
                        "increment",
                        json!({ "delta": 1 }),
                        Some(json!({ "primary": true })),
                    )]),
                ]))
            }
            ("action", "summary", "increment") => {
                let delta = req.params.get("delta").and_then(Value::as_i64).unwrap_or(1);
                self.counter += delta;
                Ok(json!(self.counter))
            }
            ("macro", "pages", _) => {
                let count = brulion::pages(None)?.len();
                Ok(json!(format!("{count}")))
            }
            _ => Err(format!(
                "unknown call: {}/{}/{}",
                req.kind, req.name, req.action
            )),
        }
    }
}

brulion_plugin_sdk::export_plugin!(HelloPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_expected_commands_views_and_macros() {
        let mut plugin = HelloPlugin::default();
        let m = plugin.manifest();
        assert_eq!(m["id"], "example-hello");
        let cmds = m["commands"].as_array().expect("commands array");
        assert!(cmds.iter().any(|c| c["name"] == "hello"));
        assert!(cmds.iter().any(|c| c["name"] == "ask-note"));
        assert_eq!(m["views"][0]["name"], "summary");
        assert_eq!(m["macros"][0]["name"], "pages");
    }

    #[test]
    fn increment_action_updates_counter_and_unknown_call_returns_error() {
        let mut plugin = HelloPlugin::default();
        let v1 = plugin
            .call(CallRequest {
                kind: "action".into(),
                name: "summary".into(),
                action: "increment".into(),
                params: json!({}),
            })
            .expect("default increment");
        assert_eq!(v1, json!(1));

        let v2 = plugin
            .call(CallRequest {
                kind: "action".into(),
                name: "summary".into(),
                action: "increment".into(),
                params: json!({ "delta": 5 }),
            })
            .expect("custom delta");
        assert_eq!(v2, json!(6));

        let err = plugin
            .call(CallRequest {
                kind: "command".into(),
                name: "nieznane-żółć".into(),
                action: String::new(),
                params: Value::Null,
            })
            .expect_err("unknown command must fail");
        assert!(err.contains("unknown call: command/nieznane-żółć/"));
    }
}
