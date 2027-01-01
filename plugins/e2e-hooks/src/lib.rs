//! ABI v2 end-to-end test plugin for hooks/reactions, persistent timers, notifications, and AI.
//!
//! Deliberately declares NO `replaceViews` and NO `theme` so built-in Journal/Graph views remain
//! untouched during reaction/timer/AI/notebook-extension tests.

#![deny(unsafe_code)]

use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
struct E2eHooksPlugin {
    seen: i64,
    last: String,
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
            "declaredCaps": ["write"],
            "permissions": ["write", "app", "ai"],
            "hooks": ["save", "change", "task", "journal", "open", "day", "timer", "route"],
            "settings": [
                { "key": "powitanie", "label": "Powitanie", "value": "Dzień dobry" },
                { "key": "ai_mode", "label": "AI Mode", "value": "" }
            ],
            "commands": [
                { "name": "ping", "label": "Ping WASM", "palette": true },
                { "name": "pozdrow", "label": "Pozdrów\nżółwia", "palette": true },
                { "name": "ukryte", "label": "Ukryte", "palette": false },
                { "name": "zapytaj", "label": "Zapytaj model", "palette": true },
                { "name": "ai-ask", "label": "Zapytaj AI (WASM)", "palette": true },
                { "name": "pytaj", "label": "Pytaj AI", "palette": false },
                { "name": "pytaj-simple", "label": "Pytaj AI (proste)", "palette": false },
                { "name": "pytaj-caught", "label": "Pytaj AI (złapane)", "palette": false },
                { "name": "licz", "label": "Licz", "palette": false },
                { "name": "spytaj", "label": "Spytaj użytkownika", "palette": false },
                { "name": "dwa", "label": "Dwa pytania AI", "palette": false },
                { "name": "w kółko", "label": "W kółko AI", "palette": false },
                { "name": "bez pytania", "label": "Bez pytania AI", "palette": false },
                { "name": "z przerwami", "label": "Z przerwami AI", "palette": false },
                { "name": "model", "label": "Model AI", "palette": false },
                { "name": "za długie", "label": "Za długie AI", "palette": false },
                { "name": "start-timer", "label": "Uruchom timer (WASM)", "palette": false },
                { "name": "start-long", "label": "Uruchom długi minutnik", "palette": true },
                { "name": "start-short", "label": "Uruchom krótki minutnik", "palette": true },
                { "name": "start-1s", "label": "Minutnik 1s", "palette": true },
                { "name": "start-3s", "label": "Minutnik 3s", "palette": false },
                { "name": "stop-timer", "label": "Zatrzymaj minutnik", "palette": true },
                { "name": "send-notify", "label": "Wyślij powiadomienie", "palette": true },
                { "name": "notify-burst", "label": "Seria powiadomień", "palette": false },
                { "name": "asks-twice", "label": "Pytaj dwa razy", "palette": false },
                { "name": "write-now", "label": "Zapisz od razu", "palette": false },
                { "name": "read-ask-write", "label": "Czytaj, pytaj, zapisz", "palette": false },
                { "name": "app-try-set", "label": "Próba bez uprawnień app", "palette": true }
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
                },
                {
                    "name": "main",
                    "label": "Widok AI",
                    "icon": "sparkles",
                    "actions": ["zwierz", "nic"]
                }
            ],
            "macros": [
                {
                    "name": "m",
                    "description": "Test macro",
                    "args": [],
                    "example": ""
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
            ("command", "app-try-set", _) => {
                brulion::app::set("theme", json!("light"))?;
                Ok(json!({ "ok": true }))
            }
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
            ("command", "pytaj", _) => {
                let page = req.params.get("page").and_then(Value::as_str).unwrap_or("");
                let (text, reply) = brulion::ai(json!({
                    "system": "Odpowiadaj po polsku",
                    "prompt": format!("Streść: {page}")
                }))?;
                brulion::write("Odpowiedź", &format!("{text}\n"))?;
                let model = reply.get("model").and_then(Value::as_str).unwrap_or("");
                let out_tokens = reply
                    .get("outputTokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                Ok(json!(format!("{text}|{model}|{out_tokens}")))
            }
            ("command", "pytaj-simple", _) => {
                let (text, _reply) = brulion::ai(json!({ "prompt": "Żółw?" }))?;
                Ok(json!(text))
            }
            ("command", "pytaj-caught", _) => match brulion::ai(json!({ "prompt": "Cześć" })) {
                Ok((t, _)) => Ok(json!(format!("true: {t}"))),
                Err(why) => Ok(json!(format!("false: {why}"))),
            },
            ("command", "licz", _) => Ok(json!("policzone")),
            ("command", "spytaj", _) => Ok(json!(brulion::ask("Imię żółwia?")?)),
            ("command", "dwa", _) => {
                let kto = brulion::ask("Kto?")?;
                let (a1, _) = brulion::ai(json!({ "prompt": format!("Co lubi {kto}?") }))?;
                let (a2, _) = brulion::ai(json!({ "prompt": "Na pewno?" }))?;
                Ok(json!(format!("{kto}: {a1} {a2}")))
            }
            ("command", "w kółko", _) => {
                for _ in 0..80 {
                    let _ = brulion::ai(json!({ "prompt": "jeszcze raz" }));
                }
                Ok(json!("done"))
            }
            ("command", "bez pytania", _) => {
                for _ in 0..80 {
                    let _ = brulion::ai(json!({}));
                }
                Ok(json!("done"))
            }
            ("command", "z przerwami", _) => {
                for _ in 0..4 {
                    for _ in 0..40 {
                        let _ = brulion::ai(json!({}));
                    }
                    let _ = brulion::ask("Dalej?")?;
                }
                Ok(json!("done"))
            }
            ("command", "model", _) => {
                let m = brulion::ai_model()?.unwrap_or(Value::Null);
                let provider = m.get("provider").and_then(Value::as_str).unwrap_or("");
                let model = m.get("model").and_then(Value::as_str).unwrap_or("");
                Ok(json!(format!("{provider} {model}")))
            }
            ("command", "za długie", _) => {
                let (text, _) = brulion::ai(json!({ "prompt": "ż".repeat(200_001) }))?;
                Ok(json!(text))
            }
            ("command", "start-timer", _) => {
                let seconds = req
                    .params
                    .get("seconds")
                    .and_then(Value::as_i64)
                    .unwrap_or(2);
                brulion::timer(seconds, "Przerwa żółć", "Czas minął (ąćęłńóśźż)")?;
                let _ = brulion::app::toast("Timer uruchomiony", Some("info"));
                Ok(json!({ "started": true, "seconds": seconds }))
            }
            ("command", "start-long", _) => {
                brulion::timer(30, "Herbata żółwia", "Gotowa ąćęłńóśźż")?;
                let _ = brulion::app::toast("Start 30s", Some("info"));
                Ok(json!("Start 30s"))
            }
            ("command", "start-short", _) => {
                brulion::timer(2, "Sesja ąćęłńóśźż", "Czas na przerwę żółć")?;
                let _ = brulion::app::toast("Start 2s", Some("info"));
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
                let _ = brulion::app::toast("Zatrzymano", Some("info"));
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
                let ai_mode = brulion::setting("ai_mode")
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                if !ai_mode.is_empty() {
                    handle_ai_mode_hook(&ai_mode, event, &req.params)?;
                    return Ok(Value::Null);
                }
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
                            let open = brulion::blocks(json!({ "page": name }))
                                .map(|blocks| count_open_tasks(&blocks))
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
            ("view", "main", _) => {
                let ai_mode = brulion::setting("ai_mode")
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                let title = if ai_mode == "locked" {
                    "Tajne".to_owned()
                } else {
                    let last = if self.last.is_empty() {
                        "nic"
                    } else {
                        self.last.as_str()
                    };
                    format!("Jest: {last}")
                };
                Ok(ui::column(vec![ui::heading(&title)]))
            }
            ("action", "status", "reset") => {
                self.seen = 0;
                Ok(json!(0))
            }
            ("action", "main", "zwierz") => {
                let (animal, _) = brulion::ai(json!({ "prompt": "Jakie zwierzę?" }))?;
                self.last = animal.clone();
                Ok(json!({ "message": format!("Gotowe: {animal}"), "tone": "success" }))
            }
            ("action", "main", "nic") => Ok(json!({})),
            ("macro", "m", _) => Ok(json!("tajne")),
            _ => Err(format!(
                "unknown call: {}/{}/{}",
                req.kind, req.name, req.action
            )),
        }
    }
}

fn busy_wait(iters: u64) {
    let mut acc = 1u64;
    for i in 0..iters {
        acc = std::hint::black_box(acc.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(i));
    }
    std::hint::black_box(acc);
}

fn handle_ai_mode_hook(ai_mode: &str, event: &str, params: &Value) -> Result<(), String> {
    let page = params.get("page").and_then(Value::as_str).unwrap_or("");
    let path = params.get("path").and_then(Value::as_str).unwrap_or("");
    let view = params.get("view").and_then(Value::as_str).unwrap_or("");
    let plain = params.get("plain").and_then(Value::as_str).unwrap_or("");
    let source = params.get("source").and_then(Value::as_str).unwrap_or("");
    let by = params.get("by").and_then(Value::as_str).unwrap_or("");
    match (ai_mode, event) {
        ("save-zapisane", "save") => {
            brulion::append_to_page("Zapisane", &format!("- {page}"))?;
        }
        ("change-zmienione", "change") => {
            let pages: Vec<&str> = params
                .get("pages")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            brulion::append_to_page("Zmienione", &format!("- {}", pages.join(", ")))?;
        }
        ("change-znane", "change") => {
            if let Some(paths) = params.get("paths").and_then(Value::as_array) {
                for p in paths.iter().filter_map(Value::as_str) {
                    brulion::append_to_page("Znane", &format!("- {p}"))?;
                }
            }
        }
        ("save-slow", "save") => {
            brulion::append_to_page("Początek", &format!("- {page}"))?;
            busy_wait(4_000_000);
            brulion::append_to_page("Koniec", &format!("- {page}"))?;
        }
        ("save-streszcza", "save") => {
            let (text, _) = brulion::ai(json!({ "prompt": format!("Streść: {page}") }))?;
            brulion::append_to_page("Streszczenia", &format!("- {page}: {text}"))?;
        }
        ("save-streszcza-short", "save") => {
            let (text, _) = brulion::ai(json!({ "prompt": format!("Streść: {page}") }))?;
            brulion::append_to_page("Streszczenia", &format!("- {text}"))?;
        }
        ("tick-pisarz", "task") => {
            brulion::append_to_page("Słyszy pisarz", &format!("- {plain}: {source}{by}"))?;
        }
        ("tick-pisarz", "route") => {
            if view == "calendar" {
                brulion::append_to_page("Lista", "- kalendarz")?;
            } else if view == "tasks" {
                brulion::append_to_page("Lista", "- raz")?;
                busy_wait(4_000_000);
                brulion::append_to_page("Lista", "- dwa")?;
            }
        }
        ("tick-inny", "task") => {
            brulion::append_to_page("Słyszy inny", &format!("- {plain}: {source}{by}"))?;
        }
        ("tick-inny", "change") => {
            let has_lista = params
                .get("paths")
                .and_then(Value::as_array)
                .is_some_and(|a| a.iter().filter_map(Value::as_str).any(|p| p == "Lista.md"));
            if has_lista && brulion::read("Znane")?.is_none() {
                brulion::write("Znane", "- Lista")?;
            }
        }
        ("save-append-lista", "save") => {
            let text = brulion::read("Lista")?.unwrap_or_default();
            let (a, _) = brulion::ai(json!({ "prompt": "Co dalej?" }))?;
            brulion::write("Lista", &format!("{text}- {a}\n"))?;
        }
        (mode, "route") if mode.starts_with("route-take:") => {
            let name = &mode["route-take:".len()..];
            let text = brulion::read(name)?.unwrap_or_default();
            let (a, _) = brulion::ai(json!({ "prompt": "Co dalej?" }))?;
            brulion::write(name, &format!("{text}- {a}\n"))?;
        }
        (mode, "save") if mode.starts_with("sejf:") => {
            if path != "Dom/Sejf.md" {
                return Ok(());
            }
            let parts: Vec<&str> = mode.split(':').collect();
            if parts.len() != 4 {
                return Err(format!("invalid sejf ai_mode: {mode}"));
            }
            let (read_kind, write_kind, target_spec) = (parts[1], parts[2], parts[3]);
            let text = match read_kind {
                "path" => brulion::read(path)?.unwrap_or_default(),
                "page" => brulion::read(page)?.unwrap_or_default(),
                "dom" => brulion::read("Dom/Sejf")?.unwrap_or_default(),
                "skrytka" => brulion::read("Skrytka")?.unwrap_or_default(),
                "blocks" => brulion::blocks(json!({ "page": "Skrytka" }))?
                    .first()
                    .and_then(|b| b.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                other => return Err(format!("unknown read_kind: {other}")),
            };
            let (a, _) = brulion::ai(json!({ "prompt": "?" }))?;
            let target = if target_spec == "e.page" {
                page
            } else {
                target_spec
            };
            match write_kind {
                "write" => {
                    brulion::write(target, &format!("{text}- {a}\n"))?;
                }
                "append" => {
                    brulion::append_to_page(target, &format!("- {a}"))?;
                }
                other => return Err(format!("unknown write_kind: {other}")),
            }
        }
        _ => {}
    }
    Ok(())
}

fn count_open_tasks(blocks: &[Value]) -> usize {
    blocks
        .iter()
        .map(|block| {
            let self_open = usize::from(block.get("task").and_then(Value::as_str) == Some(" "));
            let children_open = block
                .get("children")
                .and_then(Value::as_array)
                .map_or(0, |children| count_open_tasks(children));
            self_open + children_open
        })
        .sum()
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
        let commands = m["commands"].as_array().unwrap();
        let palette_of = |name: &str| {
            commands
                .iter()
                .find(|c| c["name"] == name)
                .and_then(|c| c["palette"].as_bool())
        };
        assert_eq!(palette_of("start-1s"), Some(true));
        assert_eq!(palette_of("ukryte"), Some(false));
    }

    #[test]
    fn count_open_tasks_counts_only_unchecked_tasks_recursively() {
        let blocks = vec![
            json!({ "text": "tags: [project]", "children": [] }),
            json!({
                "text": "Zażółcić żagiel",
                "task": " ",
                "children": [
                    { "text": "Done child", "task": "x", "children": [] },
                    { "text": "Open child", "task": " ", "children": [] }
                ]
            }),
            json!({ "text": "Done root", "task": "x", "children": [] }),
            json!({ "text": "Kupić wiosło", "task": " " }),
        ];
        assert_eq!(count_open_tasks(&blocks), 3);
    }
}
