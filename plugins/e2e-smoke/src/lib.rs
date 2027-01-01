//! ABI v2 end-to-end test plugin replacing the legacy Luau smoke/app/slot/input-rule fixtures.
//!
//! Exercises:
//! - ABI v2 manifest declarations (`settings`, `theme`, `contributions`, `inputRules`, `tagStyles`,
//!   `replaceViews`, `commands`, `views`, `docs`)
//! - Every read/write/block/line/date/text/recurrence/attachments/links/settings host call
//! - All 10 `brulion.app.*` operations (`state`, `commands`, `settings`, `get`, `set`, `navigate`,
//!   `open`, `back`, `run`, `toast` with button) including restricted-setting refusal
//! - Suspending dialogs (`ask`, `choose`, `form`)
//! - All 30 `brulion.ui.*` view components and button actions with Polish UTF-8 (`ąćęłńóśźż`).

#![deny(unsafe_code)]

use brulion_plugin_sdk::ffi::call_host;
use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
struct E2eSmokePlugin {
    clicks: i64,
}

impl Plugin for E2eSmokePlugin {
    fn manifest(&mut self) -> Value {
        json!({
            "abiVersion": 2,
            "id": "e2e-smoke",
            "name": "Dymny WASM",
            "version": "1.0.0",
            "description": "Test dymny wtyczki WebAssembly ABI v2 (ąćęłńóśźż).",
            "sourceLang": "rust",
            "declaredCaps": ["write"],
            "permissions": ["write", "app", "ai"],
            "hooks": ["route"],
            "settings": [
                { "key": "znak", "label": "Znak", "value": "żółw" },
                { "key": "krok", "label": "Krok", "value": 2, "step": 1 },
                { "key": "ai_mode", "label": "AI Mode", "value": "" }
            ],
            "theme": {
                "tokens": {
                    "accent": "#ff3366"
                }
            },
            "contributions": [
                {
                    "slot": "statusbar",
                    "item": { "id": "smoke-status", "label": "Dymny OK", "tone": "success", "command": "smoke" }
                },
                {
                    "slot": "sidebar",
                    "item": { "id": "smoke-side", "label": "Dymny", "view": "dymny" }
                },
                {
                    "slot": "pageMenu",
                    "item": { "id": "smoke-page", "label": "Dymny strona", "command": "slot-write" }
                },
                {
                    "slot": "blockMenu",
                    "item": { "id": "smoke-block", "label": "Dymny blok", "command": "slot-write" }
                },
                {
                    "slot": "keyboardToolbar",
                    "item": { "id": "smoke-kbd", "label": "Dymny kbd", "icon": "flame", "command": "slot-write" }
                },
                {
                    "slot": "toolbar",
                    "item": { "id": "smoke-toolbar", "label": "Pasek żółwia", "icon": "calendar-check", "command": "slot-pasek" }
                },
                {
                    "slot": "tabMenu",
                    "item": { "id": "smoke-tab", "label": "Karta żółwia", "icon": "calendar-range", "command": "slot-karta" }
                },
                {
                    "slot": "folderMenu",
                    "item": { "id": "smoke-folder", "label": "Drzewo żółwia", "icon": "folder", "command": "slot-drzewo" }
                },
                {
                    "slot": "slash",
                    "item": { "id": "smoke-slash", "label": "Wstawka żółwia", "insert": "Wstawione przez żółwia" }
                },
                {
                    "slot": "page.header",
                    "item": { "id": "smoke-page-header", "label": "Nagłówek żółwia", "icon": "sparkles", "command": "slot-decorators-inspect" }
                },
                {
                    "slot": "page.footer",
                    "item": { "id": "smoke-page-footer-item", "label": "Stopka żółwia", "icon": "flag", "command": "slot-trap-on" }
                },
                {
                    "slot": "agents.composer.controls",
                    "item": { "id": "smoke-composer-ctrl", "label": "Akcja żółwia", "icon": "sparkles", "command": "slot-write" }
                },
                {
                    "slot": "agents.composer.below",
                    "item": { "id": "smoke-composer-below", "label": "Podpowiedź żółwia", "icon": "info", "command": "slot-write" }
                }
            ],
            "decorators": [
                {
                    "id": "smoke-footer-wrap",
                    "slot": "page.footer",
                    "cardinality": "wrap",
                    "priority": 10,
                    "view": "footer-wrap"
                },
                {
                    "id": "smoke-tool-card",
                    "slot": "agents.toolCard",
                    "cardinality": "keyed",
                    "priority": 10,
                    "entryKey": "read",
                    "view": "tool-card"
                },
                {
                    "id": "smoke-block-renderer",
                    "slot": "note.blockRenderer",
                    "cardinality": "keyed",
                    "priority": 10,
                    "entryKey": "smoke-card",
                    "view": "block-renderer"
                },
                {
                    "id": "smoke-mention-provider",
                    "slot": "agents.mentionProvider",
                    "cardinality": "keyed",
                    "priority": 10,
                    "entryKey": "smoke",
                    "view": "mention-provider",
                    "params": {
                        "items": [
                            {
                                "label": "Żółw dymny (ąćęłńóśźż)",
                                "insert": "@smoke:żółw",
                                "detail": "Wtyczka e2e-smoke"
                            }
                        ]
                    }
                }
            ],
            "inputRules": [
                { "match": "zolw", "replace": "żółw", "word": true }
            ],
            "tagStyles": [
                { "tag": "pilne", "tint": "danger" }
            ],
            "replaceViews": [
                { "builtin": "journals", "view": "dymny", "params": { "x": 2 } },
                { "builtin": "graph", "view": "dymny", "params": { "x": 7 } },
                { "builtin": "tasks", "view": "dymny" },
                { "builtin": "calendar", "view": "dymny" },
                { "builtin": "habits", "view": "dymny" },
                { "builtin": "allPages", "view": "dymny" },
                { "builtin": "tags", "view": "dymny" },
                { "builtin": "search", "view": "dymny" }
            ],
            "commands": [
                { "name": "smoke", "label": "Uruchom dymny test API", "palette": true },
                { "name": "ask-flow", "label": "Test pytań API", "palette": true },
                { "name": "choose-qa", "label": "Wybierz ćwiczenie QA", "palette": true },
                { "name": "app-ops", "label": "Operacje brulion.app", "palette": true },
                { "name": "app-inspect", "label": "Sprawdź stan i ustawienia aplikacji", "palette": true },
                { "name": "app-set-theme-week", "label": "Zmień motyw i początek tygodnia", "palette": true },
                { "name": "app-open-turtle", "label": "Otwórz stronę Żółw", "palette": true },
                { "name": "app-go-calendar", "label": "Przejdź do kalendarza", "palette": true },
                { "name": "app-run-tasks", "label": "Uruchom polecenie zadań", "palette": true },
                { "name": "app-go-back", "label": "Wróć do poprzedniego widoku", "palette": true },
                { "name": "app-show-toast", "label": "Pokaż toast z przyciskiem", "palette": true },
                { "name": "app-toast-clicked", "label": "Akcja przycisku toasta", "palette": false },
                { "name": "app-try-set", "label": "Próba bez uprawnień app", "palette": true },
                { "name": "app-set-notebook", "label": "Ustawienia notatnika", "palette": false },
                { "name": "app-headless-op", "label": "Operacja bez okna", "palette": false },
                { "name": "app-try-get", "label": "Próba odczytu ustawienia", "palette": false },
                { "name": "app-try-set-key", "label": "Próba zapisu ustawienia", "palette": false },
                { "name": "slot-write", "label": "Zapisz kontekst slotu", "palette": true },
                { "name": "slot-pasek", "label": "Pasek żółwia", "palette": true },
                { "name": "slot-karta", "label": "Karta żółwia", "palette": true },
                { "name": "slot-drzewo", "label": "Drzewo żółwia", "palette": true },
                { "name": "slot-skrot", "label": "Skrót żółwia", "palette": true, "key": "Ctrl+Alt+Shift+K" },
                { "name": "slot-trap-on", "label": "Włącz pułapkę stopki", "palette": false },
                { "name": "slot-trap-off", "label": "Wyłącz pułapkę stopki", "palette": false },
                { "name": "slot-decorators-inspect", "label": "Sprawdź dekoratory", "palette": false },
                { "name": "ukryte", "label": "Ukryte polecenie", "palette": false }
            ],
            "views": [
                {
                    "name": "dymny",
                    "label": "Widok dymny",
                    "icon": "sparkles",
                    "actions": ["zapisz", "write-action", "increment"]
                },
                { "name": "footer-wrap" },
                { "name": "footer-trap" },
                { "name": "tool-card" },
                { "name": "block-renderer" },
                { "name": "mention-provider" }
            ],
            "docs": {
                "readme": "# Dymny WASM\n\nWtyczka testowa ABI v2 z polskimi znakami (ąćęłńóśźż).\n\n## Komendy\n\n- `smoke`\n- `ask-flow`\n- `app-ops`\n- `app-inspect`\n- `slot-write`\n",
                "topics": ["api"],
                "topicMarkdown": {
                    "api": "# API\n\nDokumentacja pomocnicza wtyczki `e2e-smoke`.\n"
                }
            }
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        match (req.kind.as_str(), req.name.as_str(), req.action.as_str()) {
            ("command", "smoke", _) => run_smoke(&req.params),
            ("command", "ask-flow", _) => run_ask_flow(),
            ("command", "choose-qa", _) => {
                let picked = brulion::choose(
                    "Wybierz ćwiczenie na dziś",
                    &[
                        "Zażółć gęślą jaźń".to_owned(),
                        "Ćwiczenie siłowe".to_owned(),
                        "Powtórka fiszek".to_owned(),
                    ],
                )?;
                match picked {
                    Some(p) => Ok(json!(format!("Wybrano: {p}"))),
                    None => Ok(json!("Anulowano")),
                }
            }
            ("command", "app-ops", _) => run_app_ops(),
            ("command", "app-inspect", _) => run_app_inspect(),
            ("command", "app-set-theme-week", _) => run_app_set_theme_week(),
            ("command", "app-open-turtle", _) => {
                brulion::app::open("Żółw", Some(2))?;
                Ok(json!({ "ok": true }))
            }
            ("command", "app-go-calendar", _) => {
                brulion::app::navigate(json!("calendar"))?;
                Ok(json!({ "ok": true }))
            }
            ("command", "app-run-tasks", _) => {
                brulion::app::run("go.tasks")?;
                Ok(json!({ "ok": true }))
            }
            ("command", "app-go-back", _) => {
                brulion::app::back()?;
                Ok(json!({ "ok": true }))
            }
            ("command", "app-toast-clicked", _) => {
                brulion::write("PrzyciskToast", "kliknięto żółw\n")?;
                brulion::app::toast("Przycisk zadziałał", Some("success"))?;
                Ok(json!({ "ok": true }))
            }
            ("command", "app-show-toast", _) => {
                call_host(
                    "app.toast",
                    &json!({
                        "text": "Wiadomość żółw",
                        "tone": "success",
                        "button": { "label": "Zapisz żółw", "command": "app-toast-clicked" }
                    }),
                )?;
                Ok(json!({ "ok": true }))
            }
            ("command", "app-try-set", _) => {
                brulion::app::set("theme", json!("light"))?;
                Ok(json!({ "ok": true }))
            }
            ("command", "app-set-notebook", _) => {
                brulion::app::set("weekStartsOn", json!("sunday"))?;
                brulion::app::set("journalsFolder", json!("Żółw/Dziennik"))?;
                let ws = brulion::app::get("weekStartsOn")?
                    .as_str()
                    .unwrap_or("")
                    .to_owned();
                let wnum = brulion::week_start()?;
                let jf = brulion::app::get("journalsFolder")?
                    .as_str()
                    .unwrap_or("")
                    .to_owned();
                Ok(json!(format!("{ws}|{wnum}|{jf}")))
            }
            ("command", "app-headless-op", _) => {
                let op = cmd_args(&req.params)
                    .get("op")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                match op {
                    "set" => {
                        brulion::app::set("weekStartsOn", json!("sunday"))?;
                    }
                    "navigate" => {
                        brulion::app::navigate(json!("calendar"))?;
                    }
                    "open" => {
                        brulion::app::open("Żółw", None)?;
                    }
                    "back" => {
                        brulion::app::back()?;
                    }
                    "run" => {
                        brulion::app::run("go.tasks")?;
                    }
                    "toast" => {
                        brulion::app::toast("Cześć", None)?;
                    }
                    "set-device" => {
                        brulion::app::set("theme", json!("light"))?;
                    }
                    other => return Err(format!("unknown op: {other}")),
                }
                Ok(json!("ok"))
            }
            ("command", "app-try-get", _) => {
                let key = cmd_args(&req.params)
                    .get("key")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                brulion::app::get(key)
            }
            ("command", "app-try-set-key", _) => {
                let args = cmd_args(&req.params);
                let key = args.get("key").and_then(Value::as_str).unwrap_or("");
                let value = args.get("value").cloned().unwrap_or(Value::Null);
                brulion::app::set(key, value)?;
                Ok(json!("ok"))
            }
            ("command", "slot-write", _) => run_slot_write("slot", &req.params),
            ("command", "slot-pasek", _) => run_slot_record("pasek", &req.params),
            ("command", "slot-karta", _) => run_slot_record("karta", &req.params),
            ("command", "slot-drzewo", _) => run_slot_record("drzewo", &req.params),
            ("command", "slot-skrot", _) => run_slot_record("skrot", &req.params),
            ("command", "slot-trap-on", _) => {
                let existing = brulion::app::decorators(Some("page.footer"))?;
                let has_trap = existing
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|d| d.get("id").and_then(Value::as_str) == Some("smoke-footer-trap"));
                if has_trap {
                    let removed = brulion::app::remove("decorate", "smoke-footer-trap")?;
                    brulion::app::toast("Pułapka stopki wyłączona", Some("info"))?;
                    return Ok(json!({ "removed": removed }));
                }
                brulion::app::decorate(
                    "smoke-footer-trap",
                    "page.footer",
                    "footer-trap",
                    "wrap",
                    50,
                )?;
                let decs = brulion::app::decorators(Some("page.footer"))?;
                let count = decs.as_array().map_or(0, Vec::len);
                brulion::write("DekoratoryTrap", &format!("footer_decorators={count}\n"))?;
                brulion::app::toast("Pułapka stopki włączona", Some("warning"))?;
                Ok(decs)
            }
            ("command", "slot-trap-off", _) => {
                let removed = brulion::app::remove("decorate", "smoke-footer-trap")?;
                brulion::app::toast("Pułapka stopki wyłączona", Some("info"))?;
                Ok(json!({ "removed": removed }))
            }
            ("command", "slot-decorators-inspect", _) => {
                let decs = brulion::app::decorators(None)?;
                let ids: Vec<&str> = decs
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|d| d.get("id").and_then(Value::as_str))
                    .collect();
                brulion::write("Dekoratory", &format!("ids={}\n", ids.join(",")))?;
                brulion::app::toast("Dekoratory zapisane", Some("success"))?;
                Ok(decs)
            }
            ("command", "ukryte", _) => Ok(json!({ "hidden": true })),
            ("view", "dymny", _) => Ok(render_dymny(self.clicks, &req.params)),
            ("view", "footer-wrap", _) => Ok(render_footer_wrap(&req.params)),
            ("view", "footer-trap", _) => {
                if req.params.get("hardTrap") == Some(&json!(true)) {
                    panic!("zamierzony trap WASM dekoratora stopki ąćęłńóśźż");
                }
                Err("zamierzony błąd dekoratora stopki ąćęłńóśźż".into())
            }
            ("view", "tool-card", _) => Ok(render_tool_card(&req.params)),
            ("view", "block-renderer", _) => Ok(render_block_renderer(&req.params)),
            ("view", "mention-provider", _) => Ok(render_mention_provider(&req.params)),
            ("action", "dymny", "zapisz") => {
                let tag = req.params.get("tag").and_then(Value::as_str).unwrap_or("");
                brulion::write("Akcja", &format!("ok:{tag}\n"))?;
                brulion::app::toast("Akcja zapisana", Some("success"))?;
                Ok(json!("Akcja zapisana"))
            }
            ("action", "dymny", "write-action") => {
                brulion::write("Akcja.md", "# Akcja\n\nKliknięto przycisk WASM (żółć).\n")?;
                brulion::app::toast("Akcja zapisana", Some("success"))?;
                Ok(json!({ "ok": true }))
            }
            ("action", "dymny", "increment") => {
                let delta = req.params.get("delta").and_then(Value::as_i64).unwrap_or(1);
                self.clicks += delta;
                Ok(json!(self.clicks))
            }
            ("hook", "route", _) => {
                let ai_mode = brulion::setting("ai_mode")
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                if ai_mode == "route-copy-lista" {
                    let text = brulion::read("Lista")?.unwrap_or_default();
                    brulion::write("Kopia", &text)?;
                }
                Ok(Value::Null)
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

fn ensure(cond: bool, label: &str) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(format!("smoke failed: {label}"))
    }
}

fn run_smoke(params: &Value) -> Result<Value, String> {
    let mut out: Vec<String> = Vec::new();
    let mut rec = |k: &str, v: String| out.push(format!("{k}={v}"));

    brulion::log("smoke log żółw")?;

    // Settings
    let znak_init = brulion::setting("znak")?;
    let krok_init = brulion::setting("krok")?;
    rec(
        "setting_init",
        format!(
            "{}:{}",
            znak_init.as_str().unwrap_or(""),
            krok_init.as_i64().unwrap_or(0)
        ),
    );
    brulion::set_setting("znak", json!("lis"))?;
    let znak_after = brulion::setting("znak")?;
    rec("setting_after", znak_after.as_str().unwrap_or("").into());

    // Reading
    let all_pages = brulion::pages(None)?;
    ensure(all_pages.len() >= 2, "pages")?;
    rec("pages", all_pages.len().to_string());

    let dom_page = brulion::page("Dom")?.ok_or("page Dom missing")?;
    let dom_name = dom_page.get("name").and_then(Value::as_str).unwrap_or("");
    ensure(dom_name == "Dom", "page")?;
    rec("page", dom_name.into());

    let dom_raw = brulion::read("Dom")?.unwrap_or_default();
    ensure(dom_raw.contains("czynsz"), "read")?;

    let dom_lines = brulion::lines("Dom")?.unwrap_or_default();
    ensure(!dom_lines.is_empty(), "lines")?;
    rec("lines", dom_lines.len().to_string());

    let tagged = brulion::blocks(json!({ "tag": "smoke" }))?;
    ensure(!tagged.is_empty(), "blocks")?;
    rec("blocks", tagged.len().to_string());

    let hits = brulion::search("czynsz", Some(5))?;
    ensure(!hits.is_empty(), "search")?;
    rec("search", hits.len().to_string());

    let q = brulion::query("type:tasks status:todo", Some(10), Some(0))?;
    let q_total = q.get("total").and_then(Value::as_u64).unwrap_or(0);
    ensure(q_total >= 1, "query")?;
    rec("query", q_total.to_string());

    let atts = brulion::attachments()?;
    ensure(!atts.is_empty(), "attachments")?;
    rec("attachments", atts.len().to_string());

    let lnks = brulion::links()?;
    rec("links", lnks.len().to_string());

    let rev0 = brulion::revision()?;

    // Helpers
    let today = brulion::today()?;
    let now = brulion::now()?;
    ensure(today.len() == 10 && now.len() >= 16, "today/now")?;
    let utc = brulion::to_utc("2026-11-10 12:00")?;
    let local_back = brulion::from_utc(&utc)?;
    ensure(!utc.is_empty() && local_back.is_some(), "toUtc/fromUtc")?;
    rec(
        "daysBetween",
        brulion::days_between("2026-11-01", "2026-11-10")?.to_string(),
    );
    rec("addDays", brulion::add_days("2026-11-10", 5)?);
    rec("addMonths", brulion::add_months("2026-11-10", 1)?);
    rec("weekday", brulion::weekday("2026-11-10")?.to_string());
    rec("weekStart", brulion::week_start()?.to_string());
    ensure(!brulion::weekday_name(1, None)?.is_empty(), "weekdayName")?;
    ensure(!brulion::month_name(11, None)?.is_empty(), "monthName")?;
    let sorted = brulion::sorted(&["żółw".into(), "ala".into(), "ćma".into()])?;
    rec("sorted", sorted.join(","));
    rec("fold", brulion::fold("ŻÓŁW")?);
    rec("lower", brulion::lower("ŻÓŁW")?);
    rec(
        "plain",
        brulion::plain("- [ ] **Mleko** #dom 📅 2026-11-12")?,
    );
    let rule =
        brulion::parse_recurrence("co 2 tygodnie w poniedziałek i piątek")?.ok_or("recurrence")?;
    let wds = brulion::parse_weekdays("mon, fri")?.unwrap_or_default();
    ensure(wds.len() == 2, "parseWeekdays")?;
    ensure(
        !brulion::format_recurrence(&rule, Some("en"))?.is_empty(),
        "formatRecurrence",
    )?;
    ensure(
        !brulion::format_number(12.5, Some(1))?.is_empty(),
        "formatNumber",
    )?;
    ensure(brulion::lang()?.len() >= 2, "lang")?;
    ensure(brulion::ui_lang()?.len() >= 2, "uiLang")?;
    let data_nil = brulion::data("brak")?.is_null();
    rec("data_nil", data_nil.to_string());
    let _model = brulion::ai_model()?;
    rec("aiModel_checked", "true".into());

    // App registry helpers: register a temp statusbar item and remove it, then replace the
    // 7 routes asserted by `extensions-api-smoke.test.mjs` (removing `journals` so count is 7).
    brulion::app::contribute(
        "statusbar",
        json!({ "id": "smoke-tmp", "label": "Tmp", "command": "smoke" }),
    )?;
    let removed = brulion::app::remove("statusbar", "smoke-tmp")?;
    ensure(removed, "app.remove")?;

    let _ = call_host(
        "app.remove",
        &json!({ "slot": "replaceView", "id": "journals" }),
    );
    for builtin in [
        "graph", "tasks", "calendar", "habits", "allPages", "tags", "search",
    ] {
        call_host(
            "app.replaceView",
            &json!({ "builtin": builtin, "view": "dymny" }),
        )?;
    }

    let contribs = call_host("app.contributions", &json!({ "slot": "statusbar" }))?;
    let contrib_len = contribs.as_array().map_or(0, Vec::len);
    ensure(contrib_len >= 1, "app.contributions")?;
    rec("app_contributions", contrib_len.to_string());

    let input_rules = call_host("app.inputRules", &json!({}))?;
    rec(
        "app_inputRules",
        input_rules.as_array().map_or(0, Vec::len).to_string(),
    );
    let tag_styles = call_host("app.tagStyles", &json!({}))?;
    rec(
        "app_tagStyles",
        tag_styles.as_array().map_or(0, Vec::len).to_string(),
    );
    let replaced = call_host("app.replacedViews", &json!({}))?;
    rec(
        "app_replacedViews",
        replaced.as_array().map_or(0, Vec::len).to_string(),
    );

    // Writing: pages, journals, blocks, lines
    ensure(brulion::write("Dopisana", "- pierwszy\n")?, "write")?;
    brulion::append_to_page("Dopisana", "- drugi")?;
    brulion::append_to_journal("2026-11-10", "- wpis z testu dymnego żółw")?;
    ensure(brulion::revision()? > rev0, "revision")?;

    brulion::write("Bloki", "- [ ] zadanie bazowe #ed\n- drugi blok\n")?;
    let b_list = brulion::blocks(json!({ "page": "Bloki" }))?;
    let mut bref = b_list
        .first()
        .and_then(|b| b.get("ref"))
        .and_then(Value::as_str)
        .ok_or("Bloki ref missing")?
        .to_owned();
    bref = brulion::replace_block(&bref, "zadanie zmienione", Some(" "))?;
    bref = brulion::set_task(&bref, "x")?;
    bref = brulion::set_property(&bref, "stan", Some("ok"))?;
    bref = brulion::set_properties(&bref, &[("a", Some("1")), ("b", Some("2"))])?;
    let inserted = brulion::insert_block(&bref, "- wstawiony", Some("after"))?;
    brulion::remove_block(&inserted)?;

    brulion::write("Linie", "alfa\nbeta\ngamma\n")?;
    let lines = brulion::lines("Linie")?.unwrap_or_default();
    let mut lref = lines
        .get(1)
        .and_then(|l| l.get("ref"))
        .and_then(Value::as_str)
        .ok_or("Linie ref missing")?
        .to_owned();
    lref = brulion::replace_line(&lref, "BETA")?;
    let added = brulion::insert_line(&lref, "DELTA", Some("after"))?;
    brulion::remove_line(&added)?;

    let ctx_page = params.get("page").and_then(Value::as_str).unwrap_or("");
    rec("ctx_page", ctx_page.into());
    brulion::write("Raport", &format!("{}\n", out.join("\n")))?;
    brulion::app::toast("Raport zapisany", Some("success"))?;
    Ok(json!({ "ok": true, "lines": out.len() }))
}

fn run_ask_flow() -> Result<Value, String> {
    let answer = brulion::ask("Twoje słowo")?;
    let choice = brulion::choose("Wybierz zwierzę", &["żółw".to_owned(), "lis".to_owned()])?
        .unwrap_or_default();
    let form_val = brulion::form(
        "Dane",
        json!([
            { "key": "imie", "label": "Imię", "value": "Ala" }
        ]),
    )?;
    let form_name = form_val
        .as_ref()
        .and_then(|v| v.get("imie"))
        .and_then(Value::as_str)
        .unwrap_or("");
    brulion::write("Pytania", &format!("{answer}|{choice}|{form_name}\n"))?;
    brulion::app::toast("Pytania zapisane", Some("success"))?;
    Ok(json!({ "answer": answer, "choice": choice, "form": form_name }))
}

fn run_app_inspect() -> Result<Value, String> {
    let st = brulion::app::state()?;
    let view = st.get("view").and_then(Value::as_str).unwrap_or("");
    let path = st.get("path").and_then(Value::as_str).unwrap_or("");
    let page = st.get("page").and_then(Value::as_str).unwrap_or("");
    let width = st.get("width").and_then(Value::as_f64).unwrap_or(0.0);
    let height = st.get("height").and_then(Value::as_f64).unwrap_or(0.0);
    let dark = st.get("dark").and_then(Value::as_bool);
    let version = st.get("version").and_then(Value::as_str).unwrap_or("");
    ensure(view == "page", &format!("expected view=page, got {view}"))?;
    ensure(
        path == "Żółw.md",
        &format!("expected path=Żółw.md, got {path}"),
    )?;
    ensure(page == "Żółw", &format!("expected page=Żółw, got {page}"))?;
    ensure(width > 0.0 && height > 0.0, "positive window size")?;
    ensure(dark.is_some(), "dark bool")?;
    ensure(!version.is_empty(), "version non-empty")?;

    let cmds = brulion::app::commands()?;
    let cmds_arr = cmds.as_array().ok_or("commands array")?;
    ensure(!cmds_arr.is_empty(), "commands non-empty")?;
    ensure(
        cmds_arr
            .iter()
            .any(|c| c.get("id").and_then(Value::as_str) == Some("go-tasks")),
        "commands includes go-tasks",
    )?;

    let all_settings = brulion::app::settings()?;
    let settings_arr = all_settings.as_array().ok_or("settings array")?;
    let mut has_theme = false;
    let mut has_week = false;
    for s in settings_arr {
        let key = s.get("key").and_then(Value::as_str).unwrap_or("");
        let scope = s.get("scope").and_then(Value::as_str).unwrap_or("");
        if key == "theme" && scope == "device" {
            has_theme = true;
        }
        if key == "weekStartsOn" && scope == "notebook" {
            has_week = true;
        }
        ensure(
            !matches!(
                key,
                "biometricUnlock"
                    | "screenSecurity"
                    | "backgroundLockMinutes"
                    | "encryptionKeyTimeoutMinutes"
                    | "webPicturesShown"
                    | "followsOutsideLinks"
            ),
            &format!("forbidden setting leaked: {key}"),
        )?;
    }
    ensure(has_theme, "settings includes device theme")?;
    ensure(has_week, "settings includes notebook weekStartsOn")?;

    let theme_before = brulion::app::get("theme")?;
    let week_before = brulion::app::get("weekStartsOn")?;
    ensure(
        matches!(theme_before.as_str(), Some("system" | "dark" | "light")),
        "get theme",
    )?;
    ensure(
        week_before.as_str().is_some_and(|s| !s.is_empty()),
        "get weekStartsOn",
    )?;

    ensure(
        brulion::app::get("biometricUnlock").is_err(),
        "get(biometricUnlock) must fail",
    )?;
    ensure(
        brulion::app::set("encryptionKeyTimeoutMinutes", json!(99)).is_err(),
        "set(encryptionKeyTimeoutMinutes) must fail",
    )?;
    ensure(
        brulion::app::run("go.task").is_err(),
        "run(go.task) unknown command must fail",
    )?;

    brulion::write(
        "RaportApp",
        &format!(
            "view={view}\npath={path}\npage={page}\nwidth={width}\nheight={height}\ndark={}\ncommands={}\nthemeBefore={}\nweekBefore={}\n",
            dark.unwrap_or(false),
            cmds_arr.len(),
            theme_before.as_str().unwrap_or(""),
            week_before.as_str().unwrap_or(""),
        ),
    )?;
    brulion::app::toast("Inspekcja gotowa", Some("success"))?;
    Ok(json!("Inspekcja gotowa"))
}

fn run_app_set_theme_week() -> Result<Value, String> {
    brulion::app::set("theme", json!("light"))?;
    brulion::app::set("weekStartsOn", json!("sunday"))?;
    ensure(
        brulion::app::get("theme")?.as_str() == Some("light"),
        "theme updated immediately",
    )?;
    ensure(
        brulion::app::state()?.get("dark").and_then(Value::as_bool) == Some(false),
        "state.dark false after light",
    )?;
    ensure(
        brulion::app::get("weekStartsOn")?.as_str() == Some("sunday"),
        "weekStartsOn updated",
    )?;
    brulion::app::toast("Ustawienia zmienione", Some("success"))?;
    Ok(json!("Ustawienia zmienione"))
}

fn run_app_ops() -> Result<Value, String> {
    let st = brulion::app::state()?;
    let cmds = brulion::app::commands()?;
    let settings = brulion::app::settings()?;
    let theme_before = brulion::app::get("theme")?;
    let restricted_refused = brulion::app::get("appLockPin").is_err()
        || brulion::app::set("remoteControlEnabled", json!(true)).is_err();
    let _ = brulion::app::set("theme", json!("light"));
    let _ = brulion::app::navigate(json!("calendar"));
    let _ = brulion::app::open("Dom", Some(0));
    let _ = brulion::app::back();
    let _ = brulion::app::run("go-tasks");
    brulion::app::toast("Operacje app wykonane", Some("info"))?;
    brulion::write(
        "AppOps.md",
        &format!(
            "# AppOps\n\nhas_state={}\ncmds={}\nsettings={}\ntheme_before={}\nrestricted_refused={restricted_refused}\n",
            st.is_object(),
            cmds.as_array().map_or(0, Vec::len),
            settings.as_array().map_or(0, Vec::len),
            theme_before.as_str().unwrap_or(""),
        ),
    )?;
    Ok(json!({ "ok": true, "restrictedRefused": restricted_refused }))
}

fn run_slot_write(default_slot: &str, params: &Value) -> Result<Value, String> {
    let page = params
        .get("page")
        .and_then(Value::as_str)
        .unwrap_or("(brak)");
    let slot = params
        .get("slot")
        .and_then(Value::as_str)
        .unwrap_or(default_slot);
    brulion::append_to_page("Sloty.md", &format!("- slot={slot} page={page}\n"))?;
    brulion::app::toast(&format!("Slot zapisany: {page}"), Some("success"))?;
    Ok(json!({ "slot": slot, "page": page }))
}

fn run_slot_record(where_label: &str, params: &Value) -> Result<Value, String> {
    let page = params.get("page").and_then(Value::as_str).unwrap_or("");
    brulion::write(
        &format!("Miejsce {where_label}"),
        &format!("strona:{page}\n"),
    )?;
    brulion::app::toast(&format!("zapisano {where_label}"), Some("success"))?;
    Ok(json!(format!("zapisano {where_label}")))
}

fn render_dymny(clicks: i64, params: &Value) -> Value {
    let x_val = params
        .get("x")
        .and_then(Value::as_i64)
        .map_or_else(|| "none".to_owned(), |v| v.to_string());
    let replaces = params
        .get("replaces")
        .and_then(Value::as_str)
        .unwrap_or("direct");
    let date_val = params
        .get("date")
        .and_then(Value::as_str)
        .unwrap_or("2026-11-10");

    ui::column(vec![
        ui::header(
            "Widok dymny",
            Some("Sprawdzenie komponentów brulion.ui"),
            Some(ui::run("Uruchom dymny", "smoke", None)),
        ),
        ui::tabs(
            vec![json!({ "label": "Główna karta", "view": "dymny", "icon": "sparkles" })],
            Some("dymny"),
            Some("Karty dymne"),
        ),
        ui::pager(
            "Listopad 2026",
            Some(json!({ "label": "Poprzedni", "params": { "month": "2026-10" } })),
            Some(json!({ "label": "Następny", "params": { "month": "2026-12" } })),
            None,
        ),
        ui::card(vec![
            ui::heading("Wszystkie elementy"),
            ui::muted_text("Tekst testowy żółw"),
            ui::text(format!("x={x_val};replaces={replaces}")),
            ui::markdown("Tekst **pogrubiony dymny**", None),
            ui::link("Dom", Some("Otwórz Dom"), Some(1)),
            ui::stats(vec![
                json!({ "label": "Wynik dymny", "value": "42" }),
                json!({ "label": "Kliknięcia", "value": clicks, "tone": "accent" }),
            ]),
            ui::progress(json!({ "value": 3, "max": 10, "label": "3 z 10" })),
            ui::divider(),
            ui::row(vec![
                ui::button(
                    "Zapisz akcję",
                    "zapisz",
                    json!({ "tag": "ok" }),
                    Some(json!({ "primary": true })),
                ),
                ui::button("Zwiększ", "increment", json!({ "delta": 1 }), None),
                ui::open("Otwórz widok", "dymny", json!({}), None),
                ui::check(
                    "done",
                    "zapisz",
                    json!({ "tag": "chk" }),
                    Some("Gotowe czek"),
                    None,
                ),
                ui::toggle(json!({
                    "checked": false,
                    "action": "zapisz",
                    "args": { "tag": "tgl" },
                    "label": "Przełącznik dymny"
                })),
                ui::stepper(json!({ "value": 2, "step": 1, "unit": "kg", "action": "zapisz" })),
                ui::menu(
                    vec![json!({ "label": "Akcja z menu", "action": "zapisz" })],
                    Some("Więcej opcji"),
                ),
            ]),
            ui::input(json!({ "value": "tekst", "label": "Pole tekstowe", "action": "zapisz" })),
            ui::select(
                json!({ "options": ["kg", "lb"], "value": "kg", "label": "Jednostka wyboru", "action": "zapisz" }),
            ),
            ui::slider(
                json!({ "value": 3, "min": 0, "max": 5, "step": 1, "label": "Poziom suwaka", "action": "zapisz" }),
            ),
            ui::date(json!({ "value": date_val, "label": "Data dymna", "action": "zapisz" })),
        ]),
        ui::table(
            vec!["Klucz".into(), "Wartość".into()],
            vec![vec![json!("żółw"), json!("komórka żółw")]],
        ),
        ui::chart(
            "bar",
            "Wykres dymny",
            vec!["Pn".into(), "Wt".into()],
            vec![json!({ "name": "Wartość", "values": [1, 2] })],
        ),
        ui::month(
            "2026-11",
            json!({ "2026-11-10": { "state": "done" } }),
            Some("Miesiąc dymny"),
        ),
        ui::heatmap(json!({
            "columns": ["T1", "T2"],
            "rows": [{ "label": "Ćw", "values": [1, 2] }],
            "label": "Mapa ciepła"
        })),
        ui::pictures(vec![
            json!({ "src": "assets/kropla.png", "alt": "Kropla dymna" }),
        ]),
        ui::empty("Pusty stan", "Przykład komponentu empty.", None),
    ])
}

fn render_footer_wrap(params: &Value) -> Value {
    let page = params
        .get("title")
        .or_else(|| params.get("page"))
        .or_else(|| params.get("pageId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Strona");
    ui::column(vec![
        ui::card(vec![ui::text(format!(
            "Podsumowanie stopki ąćęłńóśźż · {page}"
        ))]),
        ui::builtin_slot("page.footer", Some("Domyślna stopka ąćęłńóśźż")),
    ])
}

fn render_tool_card(params: &Value) -> Value {
    let title = params
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Narzędzie");
    let kind = params
        .get("kind")
        .or_else(|| params.get("entryKey"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("read");
    let status = params
        .get("status")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("done");
    ui::column(vec![
        ui::card(vec![
            ui::heading(format!("Karta narzędzia ąćęłńóśźż: {title}")),
            ui::text(format!("kind={kind};status={status}")),
        ]),
        ui::builtin_slot("agents.toolCard", Some("Domyślna karta narzędzia")),
    ])
}

fn render_block_renderer(params: &Value) -> Value {
    let lang = params
        .get("lang")
        .or_else(|| params.get("entryKey"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("smoke-card");
    let body = params
        .get("body")
        .or_else(|| params.get("code"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    ui::card(vec![
        ui::heading(format!("Karta bloku ąćęłńóśźż ({lang})")),
        ui::text(format!("Treść: {body}")),
    ])
}

fn render_mention_provider(params: &Value) -> Value {
    let query = params
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let label = if query.is_empty() {
        "Żółw dymny (ąćęłńóśźż)".to_owned()
    } else {
        format!("Żółw dymny (ąćęłńóśźż) · {query}")
    };
    ui::column(vec![ui::button(
        label,
        "zapisz",
        json!({ "insert": "@smoke:żółw" }),
        None,
    )])
}

brulion_plugin_sdk::export_plugin_v2!(E2eSmokePlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_abi_v2_with_all_declarative_sections() {
        let mut p = E2eSmokePlugin::default();
        let m = p.manifest();
        assert_eq!(m["abiVersion"], 2);
        assert_eq!(m["id"], "e2e-smoke");
        assert_eq!(m["sourceLang"], "rust");
        assert_eq!(m["theme"]["tokens"]["accent"], "#ff3366");
        assert_eq!(m["inputRules"][0]["replace"], "żółw");
        assert_eq!(m["tagStyles"][0]["tag"], "pilne");
        assert_eq!(m["replaceViews"].as_array().unwrap().len(), 8);
        assert!(m["contributions"].as_array().unwrap().len() >= 13);
        assert_eq!(m["decorators"].as_array().unwrap().len(), 4);
        assert!(m["docs"]["readme"].as_str().unwrap().contains("ąćęłńóśźż"));
        assert!(
            m["commands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["name"] == "ukryte" && c["palette"] == false)
        );
        // Stage 3 helper commands must stay `palette: false` so palette match budgets stay intact.
        for hidden_cmd in ["slot-trap-on", "slot-trap-off", "slot-decorators-inspect"] {
            assert!(
                m["commands"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c["name"] == hidden_cmd && c["palette"] == false),
                "expected palette:false command {hidden_cmd}"
            );
        }
        // Stage 3 decorator views must omit palette labels.
        for dec_view in [
            "footer-wrap",
            "footer-trap",
            "tool-card",
            "block-renderer",
            "mention-provider",
        ] {
            let entry = m["views"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["name"] == dec_view)
                .expect("decorator view declared");
            assert!(entry.get("label").is_none());
        }
    }

    #[test]
    fn increment_action_updates_counter() {
        let mut p = E2eSmokePlugin::default();
        let r = p
            .call(CallRequest {
                kind: "action".into(),
                name: "dymny".into(),
                action: "increment".into(),
                params: json!({ "delta": 3 }),
            })
            .expect("increment ok");
        assert_eq!(r, json!(3));
    }

    #[test]
    fn render_dymny_emits_params_and_all_ui_node_types() {
        let tree = render_dymny(5, &json!({ "x": 7, "replaces": "graph" }));
        let serialized = tree.to_string();
        assert!(serialized.contains("x=7;replaces=graph"));
        for node_type in [
            "\"column\"",
            "\"header\"",
            "\"run\"",
            "\"tabs\"",
            "\"pager\"",
            "\"card\"",
            "\"heading\"",
            "\"text\"",
            "\"markdown\"",
            "\"link\"",
            "\"stats\"",
            "\"progress\"",
            "\"divider\"",
            "\"row\"",
            "\"button\"",
            "\"open\"",
            "\"check\"",
            "\"toggle\"",
            "\"stepper\"",
            "\"menu\"",
            "\"input\"",
            "\"select\"",
            "\"slider\"",
            "\"date\"",
            "\"table\"",
            "\"chart\"",
            "\"month\"",
            "\"heatmap\"",
            "\"pictures\"",
            "\"empty\"",
        ] {
            assert!(
                serialized.contains(node_type),
                "missing node type {node_type} in render_dymny"
            );
        }
    }

    #[test]
    fn stage3_decorator_views_render_builtin_slot_and_polish_utf8() {
        let mut p = E2eSmokePlugin::default();

        let footer = p
            .call(CallRequest {
                kind: "view".into(),
                name: "footer-wrap".into(),
                action: String::new(),
                params: json!({ "title": "Żółw", "slot": "page.footer" }),
            })
            .expect("footer-wrap renders");
        assert_eq!(footer["children"][1]["type"], "builtinSlot");
        assert_eq!(footer["children"][1]["slot"], "page.footer");
        assert!(
            footer
                .to_string()
                .contains("Podsumowanie stopki ąćęłńóśźż · Żółw")
        );

        let trap_err = p
            .call(CallRequest {
                kind: "view".into(),
                name: "footer-trap".into(),
                action: String::new(),
                params: json!({}),
            })
            .expect_err("footer-trap must fail");
        assert!(trap_err.contains("ąćęłńóśźż"));

        let tool_card = p
            .call(CallRequest {
                kind: "view".into(),
                name: "tool-card".into(),
                action: String::new(),
                params: json!({ "title": "Read Dom.md", "kind": "read", "status": "completed" }),
            })
            .expect("tool-card renders");
        assert_eq!(tool_card["children"][1]["type"], "builtinSlot");
        assert!(
            tool_card
                .to_string()
                .contains("Karta narzędzia ąćęłńóśźż: Read Dom.md")
        );
        assert!(tool_card.to_string().contains("kind=read;status=completed"));

        let block = p
            .call(CallRequest {
                kind: "view".into(),
                name: "block-renderer".into(),
                action: String::new(),
                params: json!({ "lang": "smoke-card", "body": "Zażółć gęślą jaźń" }),
            })
            .expect("block-renderer renders");
        assert!(
            block
                .to_string()
                .contains("Karta bloku ąćęłńóśźż (smoke-card)")
        );
        assert!(block.to_string().contains("Treść: Zażółć gęślą jaźń"));

        let mention = p
            .call(CallRequest {
                kind: "view".into(),
                name: "mention-provider".into(),
                action: String::new(),
                params: json!({ "query": "smoke" }),
            })
            .expect("mention-provider renders");
        assert!(mention.to_string().contains("@smoke:żółw"));
    }
}
