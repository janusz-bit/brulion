//! ABI v2 end-to-end test plugin for hooks/reactions, persistent timers, notifications, and AI.
//!
//! Deliberately declares NO `replaceViews` and NO `theme` so built-in Journal/Graph views remain
//! untouched during reaction/timer/AI/notebook-extension tests.

#![deny(unsafe_code)]

use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
struct E2eHooksPlugin {
    seen: i64,
}

impl Plugin for E2eHooksPlugin {
    fn manifest(&mut self) -> Value {
        json!({
            "abiVersion": 2,
            "id": "e2e-hooks",
            "name": "Reakcje WASM",
            "version": "1.0.0",
            "description": "Testy hooków, timerów, powiadomień i AI dla wtyczek ABI v2.",
            "sourceLang": "rust",
            "declaredCaps": ["write", "app", "ai"],
            "permissions": ["write", "app", "ai"],
            "hooks": ["save", "change", "task", "journal", "open", "day", "timer", "route"],
            "settings": [
                { "key": "powitanie", "label": "Powitanie", "value": "Dzień dobry" }
            ],
            "commands": [
                { "name": "ping", "label": "Ping WASM", "palette": true },
                { "name": "pozdrow", "label": "Pozdrów\nżółwia", "palette": true },
                { "name": "ukryte", "label": "Ukryte", "palette": false },
                { "name": "zapytaj", "label": "Zapytaj model", "palette": true },
                { "name": "ai-ask", "label": "Zapytaj AI (WASM)", "palette": true },
                { "name": "start-timer", "label": "Uruchom timer (WASM)", "palette": true },
                { "name": "start-long", "label": "Uruchom długi minutnik", "palette": true },
                { "name": "start-short", "label": "Uruchom krótki minutnik", "palette": true },
                { "name": "start-1s", "label": "Minutnik 1s", "palette": true },
                { "name": "start-3s", "label": "Minutnik 3s", "palette": false },
                { "name": "stop-timer", "label": "Zatrzymaj minutnik", "palette": true },
                { "name": "send-notify", "label": "Wyślij powiadomienie", "palette": true },
                { "name": "notify-burst", "label": "Seria powiadomień", "palette": false },
                { "name": "asks-twice", "label": "Pytaj dwa razy", "palette": false },
                { "name": "write-now", "label": "Zapisz od razu", "palette": false },
                { "name": "read-ask-write", "label": "Czytaj, pytaj, zapisz", "palette": false }
            ],
            "views": [
                {
                    "name": "status",
                    "label": "Status reakcji",
                    "icon": "activity",
                    "actions": ["reset"]
                },
                {
                    "name": "panel",
                    "label": "Panel żółwia",
                    "icon": "sparkles",
                    "actions": []
                }
            ],
            "docs": {
                "readme": "# Reakcje WASM\n\nWtyczka testowa dla hooków, timerów, powiadomień i AI.\n"
            }
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        match (req.kind.as_str(), req.name.as_str(), req.action.as_str()) {
            ("command", "ping", _) => {
                brulion::app::toast("Pong WASM (żółć)", Some("success"))?;
                Ok(json!("pong"))
            }
            ("command", "pozdrow", _) => {
                let page = req.params.get("page").and_then(Value::as_str).unwrap_or("");
                let greeting = brulion::setting("powitanie")
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Dzień dobry".to_owned());
                brulion::write("Powitanie", &format!("{greeting} z: {page}\n"))?;
                brulion::app::toast(&greeting, Some("success"))?;
                Ok(json!({ "message": greeting, "tone": "success" }))
            }
            ("command", "ukryte", _) => Ok(json!({ "hidden": true })),
            ("command", "zapytaj", _) => {
                let (answer, _reply) = brulion::ai(json!({
                    "prompt": "Powiedz coś po polsku"
                }))?;
                brulion::write("Odpowiedź modelu", &format!("{answer}\n"))?;
                let msg = format!("Model: {answer}");
                brulion::app::toast(&msg, Some("success"))?;
                Ok(json!(msg))
            }
            ("command", "ai-ask", _) => {
                let (text, _reply) = brulion::ai(json!({
                    "prompt": "Odpowiedz krótko: OK",
                    "maxTokens": 32
                }))?;
                brulion::write("AI.md", &format!("# AI\n\n{text}\n"))?;
                brulion::app::toast("Odpowiedź AI zapisana", Some("success"))?;
                Ok(json!({ "text": text }))
            }
            ("command", "start-timer", _) => {
                let seconds = req
                    .params
                    .get("seconds")
                    .and_then(Value::as_i64)
                    .unwrap_or(2);
                brulion::timer(seconds, "Przerwa żółć", "Czas minął (ąćęłńóśźż)")?;
                brulion::app::toast("Timer uruchomiony", Some("info"))?;
                Ok(json!({ "started": true, "seconds": seconds }))
            }
            ("command", "start-long", _) => {
                brulion::timer(30, "Herbata żółwia", "Gotowa ąćęłńóśźż")?;
                brulion::app::toast("Start 30s", Some("info"))?;
                Ok(json!("Start 30s"))
            }
            ("command", "start-short", _) => {
                brulion::timer(2, "Sesja ąćęłńóśźż", "Czas na przerwę żółć")?;
                brulion::app::toast("Start 2s", Some("info"))?;
                Ok(json!("Start 2s"))
            }
            ("command", "start-1s", _) => {
                brulion::timer(1, "Sesja żółwia", "Koniec")?;
                Ok(json!("Start 1s"))
            }
            ("command", "start-3s", _) => {
                brulion::timer(3, "Herbata ąćęłńóśźż", "Gotowa!")?;
                Ok(json!("Start 3s"))
            }
            ("command", "stop-timer", _) => {
                brulion::stop_timer()?;
                brulion::app::toast("Zatrzymano", Some("info"))?;
                Ok(json!("Zatrzymano"))
            }
            ("command", "send-notify", _) => {
                let (shown, reason) = brulion::notify(
                    "Treść powiadomienia ąćęłńóśźż",
                    Some("Temat żółć"),
                    Some("Łódź"),
                )?;
                let why = if reason.is_empty() {
                    "nil"
                } else {
                    reason.as_str()
                };
                brulion::append_to_page("Notify-log", &format!("- ok={shown} why={why}"))?;
                let msg = if shown {
                    "Wysłano".to_owned()
                } else {
                    format!("Odmowa: {why}")
                };
                Ok(json!(msg))
            }
            ("command", "notify-burst", _) => {
                let args = cmd_args(&req.params);
                let count = args
                    .get("count")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .min(20);
                let mut shown_count = 0u64;
                let mut last_reason = String::new();
                for i in 1..=count {
                    let (shown, reason) =
                        brulion::notify(&format!("Burst #{i}"), Some("Temat żółć"), Some("Łódź"))?;
                    if shown {
                        shown_count += 1;
                    } else {
                        last_reason = reason;
                    }
                }
                Ok(json!({ "shown": shown_count, "lastReason": last_reason }))
            }
            ("command", "asks-twice", _) => {
                let _ = brulion::read("Lista");
                let _ = brulion::ask("Raz?")?;
                let page = brulion::ask("Dwa?")?;
                brulion::write(&page, "- od nowa")?;
                Ok(json!("ok"))
            }
            ("command", "write-now", _) => {
                brulion::write("Lista", "- od razu")?;
                Ok(json!("ok"))
            }
            ("command", "read-ask-write", _) => {
                let name = cmd_args(&req.params)
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Lista");
                let text = brulion::read(name)?.unwrap_or_default();
                let extra = brulion::ask("Co?")?;
                brulion::write(name, &format!("{text}{extra}"))?;
                Ok(json!("ok"))
            }
            ("hook", event, _) => {
                self.seen += 1;
                if let Some(obj) = req.params.as_object() {
                    let mut fields: Vec<String> = obj
                        .iter()
                        .map(|(k, v)| {
                            let val = match v {
                                Value::Array(arr) => arr
                                    .iter()
                                    .map(|item| match item {
                                        Value::String(s) => s.clone(),
                                        other => other.to_string(),
                                    })
                                    .collect::<Vec<_>>()
                                    .join("+"),
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            };
                            format!("{k}={val}")
                        })
                        .collect();
                    fields.sort();
                    let summary = format!("{event}: {}", fields.join("; "));
                    let _ = brulion::log(&summary);
                    let _ = brulion::append_to_page("Zdarzenia", &format!("- {summary}"));
                }
                if event == "change"
                    && let Some(pages) = req.params.get("pages").and_then(Value::as_array)
                {
                    for page in pages.iter().filter_map(Value::as_str) {
                        if page == "Pamiętnik" {
                            let _ = brulion::write("Duża", &"x".repeat(4_000_001));
                        }
                        if matches!(page, "Cisza" | "Znów") {
                            let _ = brulion::append_to_page("Kopie zmian", &format!("- {page}"));
                        }
                    }
                }
                if event == "timer" {
                    let label = req
                        .params
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let seconds = req
                        .params
                        .get("seconds")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let late = req
                        .params
                        .get("late")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let _ = brulion::append_to_page(
                        "Minutnik-log",
                        &format!("- {label} ({seconds}s, late={late})"),
                    );
                }
                if event == "task" {
                    let task = req.params.get("task").and_then(Value::as_str).unwrap_or("");
                    let source = req
                        .params
                        .get("source")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if task == "x" && source == "app" {
                        let plain = req
                            .params
                            .get("plain")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let page = req.params.get("page").and_then(Value::as_str).unwrap_or("");
                        let _ = brulion::append_to_page("Zrobione", &format!("- {plain}"));
                        if let Ok(today) = brulion::today() {
                            let _ = brulion::append_to_journal(
                                &today,
                                &format!("- Done: {plain} ([[{page}]])"),
                            );
                        }
                    }
                }
                if matches!(event, "save" | "change" | "task") {
                    let projects =
                        brulion::pages(Some(json!({ "tag": "project" }))).unwrap_or_default();
                    if !projects.is_empty() {
                        let mut body = String::from(
                            "Written by the extension; changes here are replaced.\n\n",
                        );
                        for name in projects {
                            let open = brulion::blocks(json!({ "page": name, "task": " " }))
                                .map(|b| b.len())
                                .unwrap_or(0);
                            body.push_str(&format!("- [[{name}]] — open tasks: {open}\n"));
                        }
                        let _ = brulion::write("Project index.md", &body);
                    }
                }
                Ok(json!({ "event": event, "seen": self.seen }))
            }
            ("view", "status", _) => Ok(ui::column(vec![
                ui::heading("Status reakcji"),
                ui::stats(vec![
                    json!({ "label": "Zdarzenia", "value": self.seen, "tone": "info" }),
                ]),
                ui::button("Wyzeruj", "reset", json!({}), None),
            ])),
            ("view", "panel", _) => Ok(ui::column(vec![ui::heading("Panel żółwia działa")])),
            ("action", "status", "reset") => {
                self.seen = 0;
                Ok(json!(0))
            }
            _ => Err(format!(
                "unknown call: {}/{}/{}",
                req.kind, req.name, req.action
            )),
        }
    }
}

fn cmd_args(params: &Value) -> &Value {
    params
        .get("args")
        .filter(|v| v.is_object())
        .unwrap_or(params)
}

brulion_plugin_sdk::export_plugin_v2!(E2eHooksPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_abi_v2_without_theme_or_view_replacements() {
        let mut p = E2eHooksPlugin::default();
        let m = p.manifest();
        assert_eq!(m["abiVersion"], 2);
        assert_eq!(m["id"], "e2e-hooks");
        assert!(m.get("theme").is_none());
        assert!(m.get("replaceViews").is_none());
        let hooks: Vec<&str> = m["hooks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for ev in [
            "save", "change", "task", "journal", "open", "day", "timer", "route",
        ] {
            assert!(hooks.contains(&ev), "missing hook {ev}");
        }
    }
}
