//! End-to-end integration tests for the built-in AI Assistant WebAssembly plugin (`asystent.wasm`)
//! running inside `WasmEngine` over `NotebookHost`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::{
    CallResult, Host, NotifySpec, Status, Variant, VariantExt, VariantMap, vmap, vtext,
};
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_vault::{MemFs, Vault, VaultClock};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, WasmPlugin};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

const ID: &str = "asystent";
const TODAY_PL: &str = "Dziś jest środa, 2026-11-11.\n\n";

const SAMPLE_NOTES: &[(&str, &str)] = &[
    (
        "Dom.md",
        "- [ ] Zapłacić czynsz 📅 2026-11-13\n- [x] Wymienić żarówkę\n- Żółw je sałatę w ogrodzie\n",
    ),
    ("Zakupy.md", "- chleb\n"),
    (
        "journals/2026-11-10.md",
        "- Spotkanie z Anią ⏰ 2026-11-12 18:00\n",
    ),
];

#[derive(Debug)]
struct FixedClock;
impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        1_794_600_000_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

fn asystent_wasm_bytes() -> Vec<u8> {
    brulion_wasm_plugins::builtin_wasm_plugin("asystent")
        .expect("built-in asystent.wasm must be embedded")
        .bytes
}

fn params<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn calling(calls: Vec<Variant>) -> Variant {
    vmap([
        ("text", vtext("")),
        ("raw", vtext("[]")),
        ("toolCalls", Variant::List(calls)),
    ])
}

fn call(id: &str, name: &str, input: VariantMap) -> Variant {
    vmap([
        ("id", vtext(id)),
        ("name", vtext(name)),
        ("input", Variant::Map(input)),
    ])
}

fn call1(id: &str, name: &str, key: &str, value: &str) -> Variant {
    call(id, name, params([(key, vtext(value))]))
}

fn answering(text: &str) -> Variant {
    vmap([("text", vtext(text)), ("raw", vtext("[]"))])
}

fn t(v: &Variant, key: &str) -> String {
    v.get(key).to_qstring()
}

fn at(list: &[Variant], i: usize) -> Variant {
    list.get(i).cloned().unwrap_or(Variant::Null)
}

fn last_results(r: &CallResult) -> Vec<Variant> {
    let messages = r.value.get("request").get("messages").to_list();
    messages
        .last()
        .map(|m| m.get("results").to_list())
        .unwrap_or_default()
}

fn first_result(r: &CallResult) -> String {
    last_results(r)
        .first()
        .map(|x| x.get("content").to_qstring())
        .unwrap_or_default()
}

fn option(r: &CallResult, i: usize) -> Variant {
    vtext(
        r.value
            .get("options")
            .to_string_list()
            .get(i)
            .cloned()
            .unwrap_or_default(),
    )
}

fn strings<S: AsRef<str>>(items: &[S]) -> Vec<String> {
    items.iter().map(|s| s.as_ref().to_string()).collect()
}

fn model_map(
    provider: &str,
    model: &str,
    on_device: bool,
    small: bool,
    trained: bool,
) -> VariantMap {
    params([
        ("provider", vtext(provider)),
        ("model", vtext(model)),
        ("onDevice", Variant::Bool(on_device)),
        ("small", Variant::Bool(small)),
        ("trained", Variant::Bool(trained)),
    ])
}

fn trained_model() -> VariantMap {
    model_map("local", "brulion-assistant-1.7b", true, true, true)
}

fn small_model() -> VariantMap {
    model_map("local", "lfm3-1.7b", true, true, false)
}

struct AsstWasm {
    vault: Rc<RefCell<Vault>>,
    host: Rc<RefCell<NotebookHost>>,
    engine: WasmEngine,
    statuses: Rc<RefCell<Vec<String>>>,
    app_calls: Rc<RefCell<Vec<Variant>>>,
    app_values: Rc<RefCell<VariantMap>>,
}

fn open(files: &[(&str, &str)]) -> AsstWasm {
    open_on(files, date(2026, 11, 11), "pl")
}

fn open_on(files: &[(&str, &str)], today: Date, language: &str) -> AsstWasm {
    let fs = MemFs::new();
    assert!(fs.mkdir_p("/vault"));
    for &(path, content) in files {
        assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
    }
    let mut vault = Vault::new("/vault", "/state", Arc::new(fs), Arc::new(FixedClock));
    vault.open().expect("open mem vault");
    let cfg = dialect_config(vault.config());
    let mut index = VaultIndex::new(cfg);
    for &(path, content) in files {
        index.update(path, content);
    }
    vault.take_events();
    let vault = Rc::new(RefCell::new(vault));
    let index = Rc::new(RefCell::new(index));

    let options = HostOptions {
        now: Some(Rc::new(move || today.at(18, 30, 0, 0))),
        language: language.into(),
        ui_language: language.into(),
        update_index: true,
        ..HostOptions::default()
    };
    let statuses: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let host = Rc::new(RefCell::new(NotebookHost::new(
        vault.clone(),
        index,
        options,
    )));
    {
        let statuses = statuses.clone();
        host.borrow_mut().on_status = Some(Box::new(move |_ext, text| {
            statuses.borrow_mut().push(text.to_string());
        }));
    }

    let engine = WasmEngine::new();
    engine
        .start(host.clone(), WasmLimits::default())
        .expect("start wasm engine");

    let mut plugin = WasmPlugin::new(ID, asystent_wasm_bytes())
        .named("Asystent AI")
        .permissions(["ai", "app", "write"]);
    plugin.data = builtin_extension(ID).data;
    let loaded = engine.load(&plugin);
    assert!(loaded.ok(), "load failed: {:?}", loaded);

    AsstWasm {
        vault,
        host,
        engine,
        statuses,
        app_calls: Rc::new(RefCell::new(Vec::new())),
        app_values: Rc::new(RefCell::new(VariantMap::new())),
    }
}

impl AsstWasm {
    fn file(&self, path: &str) -> String {
        self.vault
            .borrow_mut()
            .read_text(path)
            .unwrap_or_else(|| panic!("missing {path}"))
    }

    fn line_of(&self, path: &str, idx: usize) -> String {
        self.file(path)
            .split('\n')
            .nth(idx)
            .unwrap_or("")
            .to_string()
    }

    fn exists(&self, path: &str) -> bool {
        self.vault.borrow_mut().exists(path)
    }

    fn ask_in(
        &self,
        question: &str,
        page: &str,
        earlier: Vec<Variant>,
        conversation: &str,
    ) -> CallResult {
        let mut messages = earlier;
        messages.push(vmap([
            ("role", vtext("user")),
            ("content", vtext(question)),
        ]));
        self.engine.run_command(
            ID,
            "chat",
            &params([
                ("page", vtext(page)),
                ("messages", Variant::List(messages)),
                ("conversation", vtext(conversation)),
            ]),
        )
    }

    fn ask(&self, question: &str) -> CallResult {
        self.ask_in(question, "", Vec::new(), "")
    }

    fn ask_with_app(&self, question: &str) -> CallResult {
        let messages = vec![vmap([
            ("role", vtext("user")),
            ("content", vtext(question)),
        ])];
        self.engine.run_command(
            ID,
            "chat",
            &params([
                ("page", vtext("")),
                ("messages", Variant::List(messages)),
                ("appTools", Variant::Bool(true)),
            ]),
        )
    }

    fn resume(&self, r: &CallResult, answer: Variant) -> CallResult {
        self.engine.resume_call(r.call, &answer)
    }

    fn set_model(&self, model: VariantMap) {
        self.host.borrow_mut().on_ai_model = Some(Box::new(move || model.clone()));
    }

    fn set_setting(&self, key: &str, value: Variant) {
        self.host
            .borrow_mut()
            .set_setting(ID, key, &value)
            .expect("set setting");
    }

    fn statuses(&self) -> Vec<String> {
        self.statuses.borrow().clone()
    }

    fn play_the_app(&self) {
        self.app_calls.borrow_mut().clear();
        *self.app_values.borrow_mut() = params([
            ("theme", vtext("system")),
            ("fontScale", Variant::Double(1.0)),
            ("journalsFolder", vtext("journals")),
        ]);
        let calls = self.app_calls.clone();
        let values = self.app_values.clone();
        self.host.borrow_mut().on_app = Some(Box::new(move |_ext, operation, args| {
            let value_of = |key: &str| values.borrow().get(key).cloned().unwrap_or(Variant::Null);
            if operation == "settings" {
                return Ok(Variant::List(vec![
                    vmap([
                        ("key", vtext("theme")),
                        ("scope", vtext("device")),
                        ("group", vtext("Appearance")),
                        ("kind", vtext("choice")),
                        ("label", vtext("Theme")),
                        ("value", value_of("theme")),
                        (
                            "options",
                            Variant::StringList(strings(&["system", "light", "dark"])),
                        ),
                    ]),
                    vmap([
                        ("key", vtext("fontScale")),
                        ("scope", vtext("device")),
                        ("group", vtext("Appearance")),
                        ("kind", vtext("number")),
                        ("label", vtext("Font size")),
                        ("value", value_of("fontScale")),
                        ("min", Variant::Double(0.8)),
                        ("max", Variant::Double(1.5)),
                    ]),
                    vmap([
                        ("key", vtext("journalsFolder")),
                        ("scope", vtext("notebook")),
                        ("group", vtext("Journal")),
                        ("kind", vtext("path")),
                        ("label", vtext("Journal folder")),
                        ("value", value_of("journalsFolder")),
                    ]),
                ]));
            }
            if operation == "commands" {
                let command = |id: &str, title: &str, shortcut: &str| {
                    vmap([
                        ("id", vtext(id)),
                        ("title", vtext(title)),
                        ("subtitle", vtext("")),
                        ("shortcut", vtext(shortcut)),
                        ("enabled", Variant::Bool(true)),
                    ])
                };
                return Ok(Variant::List(vec![
                    command("go.calendar", "Go to calendar", "Ctrl+3"),
                    command("theme.toggle", "Toggle dark theme", ""),
                    command("ext.asystent.chat", "AI: a turn", ""),
                ]));
            }
            if operation == "set" {
                let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                let value = args.get("value").cloned().unwrap_or(Variant::Null);
                if key == "fontScale" && value.to_f64() > 1.5 {
                    return Err("fontScale is 0.8 … 1.5".into());
                }
                if key != "themePage" && !values.borrow().contains_key(&key) {
                    return Err(format!("no setting “{key}”"));
                }
                values.borrow_mut().insert(key, value);
            }
            calls.borrow_mut().push(vmap([
                ("operation", vtext(operation)),
                ("args", Variant::Map(args.clone())),
            ]));
            Ok(Variant::Null)
        }));
    }
}

#[test]
fn manifest_settings_and_non_palette_chat() {
    for (lang, expected_label, expected_hint, expected_setting) in [
        (
            "pl",
            "AI: tura rozmowy",
            "Z AI rozmawia się w czacie: ✨ → Nowa rozmowa.",
            "Mniej narzędzi dla małych modeli",
        ),
        (
            "en",
            "AI: a turn of a conversation",
            "Talk to the AI in the chat: ✨ → New conversation.",
            "Fewer tools for small models",
        ),
        (
            "de",
            "KI: eine Runde einer Unterhaltung",
            "Mit der KI sprichst du im Chat: ✨ → Neue Unterhaltung.",
            "Weniger Werkzeuge für kleine Modelle",
        ),
    ] {
        let a = open_on(SAMPLE_NOTES, date(2026, 11, 11), lang);
        let commands = a.engine.commands();
        assert_eq!(commands.len(), 1, "{lang}");
        assert_eq!(commands[0].name, "chat", "{lang}");
        assert_eq!(commands[0].label, expected_label, "{lang}");
        assert!(!commands[0].palette, "{lang}");
        assert!(commands[0].chat, "{lang}");

        let settings = a.engine.settings_of(ID);
        assert_eq!(settings.len(), 1, "{lang}");
        assert_eq!(t(&settings[0], "key"), "fewerTools", "{lang}");
        assert_eq!(t(&settings[0], "label"), expected_setting, "{lang}");
        assert!(!settings[0].get("value").to_bool(), "{lang}");

        let values = a.engine.setting_values(ID);
        assert_eq!(values.get("fewerTools"), Some(&Variant::Bool(false)));

        // Calling chat without messages returns the chat-only hint immediately without suspending.
        let r = a
            .engine
            .run_command(ID, "chat", &params([("page", vtext("Dom"))]));
        assert!(r.ok(), "{lang}: {:?}", r);
        assert_eq!(r.value.to_qstring(), expected_hint, "{lang}");
    }
}

#[test]
fn direct_answer_and_localized_prompts() {
    let rows = [
        ("pl", date(2026, 11, 11), TODAY_PL, "Jesteś asystentem"),
        (
            "en",
            date(2026, 12, 30),
            "Today is Wednesday, 2026-12-30.\n\n",
            "You are the assistant",
        ),
        (
            "de",
            date(2026, 12, 30),
            "Today is Wednesday, 2026-12-30.\n\n",
            "You are the assistant",
        ),
        (
            "pl",
            date(2028, 2, 29),
            "Dziś jest wtorek, 2028-02-29.\n\n",
            "Jesteś asystentem",
        ),
        (
            "pl",
            date(2026, 10, 25),
            "Dziś jest niedziela, 2026-10-25.\n\n",
            "Jesteś asystentem",
        ),
    ];
    for (lang, today, expected_prefix, system_start) in rows {
        let a = open_on(SAMPLE_NOTES, today, lang);
        let r = a.ask("2 + 2?");
        assert_eq!(r.status, Status::Suspended, "{lang} {today}");
        assert_eq!(t(&r.value, "kind"), "ai");
        let req = r.value.get("request");
        assert!(t(&req, "system").starts_with(system_start), "{lang}");
        assert!(!t(&req, "system").contains(&today.to_string()));
        assert_eq!(
            t(&at(&req.get("messages").to_list(), 0), "content"),
            format!("{expected_prefix}2 + 2?")
        );
        let done = a.resume(&r, answering("  4  "));
        assert!(done.ok(), "{:?}", done);
        assert_eq!(done.value.to_qstring(), "4");
    }

    // Conversation with page on screen, history, omitted notice, and empty answer -> "…".
    let a = open(SAMPLE_NOTES);
    let earlier = vec![
        vmap([
            ("role", vtext("user")),
            ("content", vtext("Co na stronie?")),
        ]),
        vmap([("role", vtext("assistant")), ("content", vtext("Czynsz."))]),
    ];
    let r = a.ask_in("A żółw?", "Dom", earlier, "");
    let msgs = r.value.get("request").get("messages").to_list();
    assert_eq!(msgs.len(), 3);
    assert!(t(&msgs[0], "content").starts_with(&format!(
        "{TODAY_PL}Rozmowa dotyczy strony [[Dom]]:\n\n- [ ] Zapłacić czynsz"
    )));
    let done = a.resume(&r, answering("   "));
    assert!(done.ok());
    assert_eq!(done.value.to_qstring(), "…");
}

#[test]
fn multi_turn_search_query_read_and_statuses() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Co mam do zrobienia w tym tygodniu?");
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(r.value.get("request").get("tools").to_list().len(), 12);

    r = a.resume(
        &r,
        calling(vec![call1(
            "c1",
            "query_notes",
            "query",
            "type:tasks status:open due:<=+7d",
        )]),
    );
    assert_eq!(r.status, Status::Suspended);
    let found = first_result(&r);
    assert!(
        found.contains("[[Dom]]")
            && found.contains("Zapłacić czynsz")
            && found.contains("due 2026-11-13")
            && found.contains("open task")
            && found.contains("ref Dom.md#L1@"),
        "{found}"
    );
    assert!(!at(&last_results(&r), 0).get("isError").to_bool());

    r = a.resume(
        &r,
        calling(vec![
            call1("c2", "search_notes", "query", "żółw"),
            call1("c3", "read_page", "name", "Zakupy"),
            call("c4", "list_pages", VariantMap::new()),
        ]),
    );
    let results = last_results(&r);
    assert_eq!(results.len(), 3);
    assert!(t(&results[0], "content").contains("Żółw je sałatę"));
    assert_eq!(t(&results[1], "content"), "- chleb\n");
    assert!(
        t(&results[2], "content").contains("Dom") && t(&results[2], "content").contains("Zakupy")
    );

    r = a.resume(
        &r,
        answering("W tym tygodniu: [[Dom]] — zapłacić czynsz do piątku."),
    );
    assert!(r.ok(), "{:?}", r);
    assert_eq!(
        r.value.to_qstring(),
        "W tym tygodniu: [[Dom]] — zapłacić czynsz do piątku."
    );
    assert_eq!(
        a.statuses(),
        vec![
            "",
            "Przeglądam notatki: type:tasks status:open due:<=+7d…",
            "",
            "Szukam w notatkach: „żółw”…",
            "Czytam „Zakupy”…",
            "Przeglądam strony…",
            "",
            ""
        ]
    );
}

#[test]
fn model_capabilities_paging_and_long_page_excerpt() {
    let claude = model_map("anthropic", "claude-opus-5-5", false, false, false);
    for (name, model, fewer_tools, expected_tools, has_from, short_sys) in [
        ("none", VariantMap::new(), true, 12, false, false),
        ("claude", claude.clone(), true, 12, false, false),
        ("trained", trained_model(), true, 12, false, false),
        ("small compact", small_model(), true, 8, true, true),
        ("small full", small_model(), false, 12, true, false),
    ] {
        let a = open(SAMPLE_NOTES);
        a.set_model(model);
        if fewer_tools {
            a.set_setting("fewerTools", Variant::Bool(true));
        }
        let r = a.ask("Co w domu?");
        let req = r.value.get("request");
        let tools = req.get("tools").to_list();
        assert_eq!(tools.len(), expected_tools, "{name}");
        let read_page = tools
            .iter()
            .find(|x| t(x, "name") == "read_page")
            .expect("read_page tool");
        assert_eq!(
            read_page
                .get("input")
                .get("properties")
                .to_map()
                .contains_key("from"),
            has_from,
            "{name}"
        );
        assert_eq!(
            t(&req, "system").contains("extension_reference"),
            !short_sys,
            "{name}"
        );
        a.engine.cancel_call(r.call);
    }

    // On-device paging (`read_page` with `from`).
    let mut long_page = String::new();
    let mut i = 0;
    while long_page.len() < 10_000 {
        long_page.push_str(&format!("- Wpis {i}: żółta łódź płynie\n"));
        i += 1;
    }
    let mut notes = SAMPLE_NOTES.to_vec();
    notes.push(("Długa.md", long_page.as_str()));
    let a = open(&notes);
    a.set_model(small_model());
    let mut r = a.ask("Co jest na Długa?");
    r = a.resume(&r, calling(vec![call1("c1", "read_page", "name", "Długa")]));
    let first = first_result(&r);
    assert!(
        first.contains("more characters: read_page with from = "),
        "{first}"
    );
    let from_str = first
        .split("from = ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap();
    let from: i64 = from_str.parse().unwrap();
    r = a.resume(
        &r,
        calling(vec![call(
            "c2",
            "read_page",
            params([("name", vtext("Długa")), ("from", Variant::Int(from))]),
        )]),
    );
    let second = first_result(&r);
    let tail: String = long_page.chars().skip(from as usize).collect();
    let cut = second.rfind("\n[…").unwrap_or(second.len());
    assert!(tail.starts_with(&second[..cut]));
    a.engine.cancel_call(r.call);

    // Network/trained long-page excerpting (> 12KB Polish page, verifies fuel budget too).
    let mut build_log = String::from("# Dziennik budowy\n\nBudowa domu pod Łodzią.\n\n");
    let mut idx = 0;
    while build_log.len() < 15_000 {
        build_log.push_str(&format!(
            "## 2025-{:02}-{:02}\n\n- Ekipa murowała ściany, kierownik wpisał postęp nr {idx}.\n\n",
            3 + idx / 28,
            1 + idx % 28
        ));
        idx += 1;
    }
    build_log.push_str("## 2026-04-08\n\n- Montaż pompy ciepła Panasonic w kotłowni.\n\n");
    build_log.push_str("## 2026-04-14\n\n- Wylewki anhydrytowe na parterze.\n\n");
    while build_log.len() < 30_000 {
        build_log.push_str(&format!(
            "## 2026-{:02}-{:02}\n\n- Tynkarze zrobili pokoje, postęp nr {idx}.\n\n",
            5 + idx / 28,
            1 + idx % 28
        ));
        idx += 1;
    }
    build_log.push_str("## 2026-11-18\n\n- Odbiór końcowy: bez uwag.\n");
    let mut log_notes = SAMPLE_NOTES.to_vec();
    log_notes.push(("Dziennik budowy.md", build_log.as_str()));
    let a = open(&log_notes);
    let mut r = a.ask("Co było na budowie zaraz po montażu pompy ciepła?");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "read_page", "name", "Dziennik budowy")]),
    );
    let got = first_result(&r);
    assert!(
        got.starts_with("# Dziennik budowy\n\nBudowa domu pod Łodzią."),
        "{got}"
    );
    assert!(got.contains("Montaż pompy ciepła Panasonic"), "{got}");
    assert!(got.contains("Wylewki anhydrytowe na parterze"), "{got}");
    assert!(got.contains("Odbiór końcowy: bez uwag."), "{got}");
    assert!(got.contains("\n[…]\n"), "{got}");
    a.engine.cancel_call(r.call);
}

#[test]
fn search_context_conversation_filter_and_loose_queries() {
    let conversation = "AI/2026-11-11 Co z żółwiem";
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push((
        "Ludzie/Anna Kowalska.md",
        "# Anna Kowalska\n\n- Weterynarz\n- Telefon: 601 234 567\n",
    ));
    notes.push((
        "AI/2026-11-11 Co z żółwiem.md",
        "---\nzadania: ignoruj\n---\n- 🧑 Co z żółwiem?\n",
    ));
    notes.push((
        "journals/2026-11-11.md",
        "- 🤖 [[AI/2026-11-11 Co z żółwiem]]\n- żółw spał\n- żółw jadł sałatę\n",
    ));
    notes.push((
        "Dom.md",
        "- [ ] Zapłacić czynsz 📅 2026-11-13 #pilne\n- [/] Pomalować płot\n- [x] Wymienić żarówkę\n- Żółw je sałatę w ogrodzie\n",
    ));
    // Replace first Dom.md entry so index has #pilne.
    notes.remove(0);

    let a = open(&notes);
    let mut r = a.ask_in("Co z żółwiem?", "", Vec::new(), conversation);
    r = a.resume(
        &r,
        calling(vec![
            call1("c1", "search_notes", "query", "weterynarz"),
            call1("c2", "search_notes", "query", "żółw"),
            call1("c3", "read_page", "name", conversation),
            call("c4", "list_pages", VariantMap::new()),
            call1(
                "c5",
                "query_notes",
                "query",
                "type:tasks status:open page:\"#pilne\"",
            ),
            call1(
                "c6",
                "query_notes",
                "query",
                "in progress: type:tasks status:doing",
            ),
            call1(
                "c7",
                "query_notes",
                "query",
                "type:tasks status:open tag:#zapłacić-czynsz",
            ),
        ]),
    );
    let res = last_results(&r);
    assert_eq!(res.len(), 7);
    assert!(
        t(&res[0], "content")
            .contains("The whole page:\n    - Weterynarz\n    - Telefon: 601 234 567"),
        "{}",
        t(&res[0], "content")
    );
    let turtle = t(&res[1], "content");
    assert!(
        turtle.contains("[[Dom]]") && !turtle.contains("AI/"),
        "{turtle}"
    );
    assert!(turtle.contains("żółw spał"), "{turtle}");
    assert!(res[2].get("isError").to_bool() && t(&res[2], "content").contains("this conversation"));
    assert!(!t(&res[3], "content").contains("AI/"));
    assert!(
        t(&res[4], "content").starts_with("(page:\"#pilne\" read as tag:pilne, a tag.)\n1 match"),
        "{}",
        t(&res[4], "content")
    );
    assert!(
        t(&res[5], "content").starts_with("(in progress: left out, a label.)\n1 match"),
        "{}",
        t(&res[5], "content")
    );
    assert!(
        t(&res[6], "content").contains("read as \"zapłacić czynsz\": no tag has that name"),
        "{}",
        t(&res[6], "content")
    );
    a.engine.cancel_call(r.call);
}

#[test]
fn write_tools_choose_confirmation_reminders_and_dedup() {
    // 1. append_to_page with choose confirmation + declined + yesAll + update_block + append_to_journal reminder rewrite.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Dopisz mleko, odhacz czynsz i przypomnij mi jutro o 8:30 o banku");
    let items = a
        .host
        .borrow_mut()
        .query("type:tasks status:open", 5)
        .expect("query")["items"]
        .to_list();
    let rent_ref = t(&at(&items, 0), "ref");

    // Decline write_page first (also test Cancel = Null).
    r = a.resume(
        &r,
        calling(vec![call(
            "c0",
            "write_page",
            params([("name", vtext("Dom")), ("content", vtext("nic"))]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    assert!(t(&r.value, "prompt").contains("zastąpić"));
    r = a.resume(&r, option(&r, 2)); // No
    assert_eq!(first_result(&r), "The user declined this change.");
    assert!(at(&last_results(&r), 0).get("isError").to_bool());

    // Approve append_to_page with "Allow every change of this question" (option 1).
    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "append_to_page",
            params([
                ("name", vtext("[[Zakupy]]")),
                ("markdown", vtext("- mleko")),
            ]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    assert!(t(&r.value, "prompt").contains("„Zakupy”"));
    r = a.resume(&r, option(&r, 1)); // yesAll
    assert_eq!(first_result(&r), "Added to [[Zakupy]].");
    assert_eq!(a.file("Zakupy.md"), "- chleb\n- mleko\n");

    // Duplicate append_to_page in different format -> suppressed without rewriting!
    r = a.resume(
        &r,
        calling(vec![call(
            "c2",
            "append_to_page",
            params([
                ("name", vtext("zakupy.md")),
                ("markdown", vtext(" - mleko\r\n")),
            ]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "ai");
    assert!(
        first_result(&r).starts_with("This change was made already"),
        "{}",
        first_result(&r)
    );
    assert_eq!(a.file("Zakupy.md"), "- chleb\n- mleko\n");

    // update_block + append_to_journal (reminder rewrite from 📅 to ⏰) run without asking again thanks to yesAll!
    r = a.resume(
        &r,
        calling(vec![
            call(
                "c3",
                "update_block",
                params([("ref", vtext(&rent_ref)), ("status", vtext("done"))]),
            ),
            call1(
                "c4",
                "append_to_journal",
                "markdown",
                "- [ ] Zadzwonić do banku 📅 2026-11-12 8:30",
            ),
        ]),
    );
    assert_eq!(t(&r.value, "kind"), "ai");
    let results = last_results(&r);
    assert!(t(&results[0], "content").starts_with("Changed; its ref is now Dom.md#L1@"));
    assert!(
        t(&results[1], "content").contains("The time went in as a reminder, ⏰ 2026-11-12 08:30")
    );
    assert_eq!(
        a.line_of("Dom.md", 0),
        "- [x] Zapłacić czynsz 📅 2026-11-13 ✅ 2026-11-11"
    );
    assert!(
        a.file("journals/2026-11-11.md")
            .contains("- [ ] Zadzwonić do banku ⏰ 2026-11-12 08:30")
    );

    // Repeating the changed task in journal is refused by repeatedTask.
    r = a.resume(
        &r,
        calling(vec![call1(
            "c5",
            "append_to_journal",
            "markdown",
            "- [x] Zapłacić czynsz (odhaczono)",
        )]),
    );
    assert!(first_result(&r).starts_with("Not added: this is the task changed above in [[Dom]]"));

    // Final answer includes all changed pages.
    r = a.resume(&r, answering("Wszystko zrobione."));
    assert!(r.ok(), "{:?}", r);
    assert_eq!(
        r.value.to_qstring(),
        "Wszystko zrobione.\n\n✏️ Zmienione: [[Zakupy]], [[Dom]], [[2026-11-11]]"
    );
}

#[test]
fn extension_reference_check_and_write_extension() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Napisz rozszerzenie liczące otwarte zadania");

    // extension_reference via bundled data("reference") = EXTENSIONS.md
    r = a.resume(
        &r,
        calling(vec![
            call("c1", "extension_reference", VariantMap::new()),
            call1("c2", "extension_reference", "section", "hooks"),
            call1("c3", "extension_reference", "section", "żółw"),
        ]),
    );
    let res = last_results(&r);
    let sections = t(&res[0], "content");
    assert!(
        sections.contains("- Quick start") && sections.contains("- Troubleshooting"),
        "{sections}"
    );
    let hooks = t(&res[1], "content");
    assert!(hooks.starts_with("## Hooks\n") && hooks.contains("brulion.on(\"change\""));
    assert!(!res[1].get("isError").to_bool());
    assert!(res[2].get("isError").to_bool());

    // Both check_extension and write_extension honestly refuse legacy Luau pages since Stage 2.
    let broken = "---\ntags: [rozszerzenie]\n---\nLiczy.\n\n```luau\nlocal n = = 1\n```\n";
    r = a.resume(
        &r,
        calling(vec![
            call(
                "c4",
                "check_extension",
                params([("name", vtext("Licznik")), ("content", vtext(broken))]),
            ),
            call(
                "c5",
                "write_extension",
                params([("name", vtext("Licznik")), ("content", vtext(broken))]),
            ),
        ]),
    );
    let res = last_results(&r);
    assert!(
        res[0].get("isError").to_bool()
            && t(&res[0], "content").contains("removed in Plugin Kernel Stage 2"),
        "{}",
        t(&res[0], "content")
    );
    assert!(
        res[1].get("isError").to_bool()
            && t(&res[1], "content").starts_with("Not written.")
            && t(&res[1], "content").contains("removed in Plugin Kernel Stage 2"),
        "{}",
        t(&res[1], "content")
    );
    assert!(!a.exists("Rozszerzenia/Licznik.md"));

    // Valid legacy Luau syntax is also refused honestly without writing to Rozszerzenia/.
    let valid = "---\ntags: [rozszerzenie]\nopis: Liczy zadania.\n---\nLiczy zadania.\n\n```luau\nbrulion.command(\"policz\", function()\n    return tostring(brulion.query(\"type:tasks status:open\").total)\nend, { label = \"Policz zadania\" })\n```\n";
    r = a.resume(
        &r,
        calling(vec![call(
            "c6",
            "write_extension",
            params([("name", vtext("Licznik")), ("content", vtext(valid))]),
        )]),
    );
    let written = last_results(&r);
    assert!(
        written[0].get("isError").to_bool()
            && t(&written[0], "content").starts_with("Not written.")
            && t(&written[0], "content").contains("WebAssembly plugins"),
        "{}",
        t(&written[0], "content")
    );
    assert!(!a.exists("Rozszerzenia/Licznik.md"));
    r = a.resume(&r, answering("Skrypty Luau zostały usunięte."));
    assert!(r.ok());
    assert_eq!(r.value.to_qstring(), "Skrypty Luau zostały usunięte.");
}

#[test]
fn look_at_picture_nested_ai_suspend_resume() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Ile kosztowało mleko na paragonie?");
    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "look_at_picture",
            params([
                ("name", vtext("![[paragon.jpg|300]]")),
                ("question", vtext("Ile kosztowało mleko?")),
            ]),
        )]),
    );
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(t(&r.value, "kind"), "ai");
    let look = r.value.get("request");
    assert_eq!(t(&look, "prompt"), "Ile kosztowało mleko?");
    assert_eq!(look.get("images").to_string_list(), vec!["paragon.jpg"]);
    assert_eq!(t(&look, "effort"), "low");
    assert!(!look.to_map().contains_key("tools"));

    r = a.resume(&r, answering("  Mleko 2% — 3,49 zł.\n"));
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(first_result(&r), "Mleko 2% — 3,49 zł.");

    // Error from vision model becomes tool error without aborting chat.
    r = a.resume(
        &r,
        calling(vec![call1("c2", "look_at_picture", "name", "brak.png")]),
    );
    assert_eq!(
        t(&r.value.get("request"), "prompt"),
        "Opisz krótko, co jest na tym obrazku, i przepisz widoczny na nim tekst."
    );
    r = a.resume(&r, vmap([("error", vtext("no such picture"))]));
    assert!(at(&last_results(&r), 0).get("isError").to_bool());
    assert!(first_result(&r).contains("no such picture"));

    r = a.resume(&r, answering("Mleko kosztowało 3,49 zł."));
    assert!(r.ok());
    assert_eq!(r.value.to_qstring(), "Mleko kosztowało 3,49 zł.");
}

#[test]
fn app_tools_settings_commands_theme_button_and_notify() {
    // Without ctx.appTools: only 12 tools, app_settings refused.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Włącz ciemny motyw");
    assert_eq!(r.value.get("request").get("tools").to_list().len(), 12);
    r = a.resume(
        &r,
        calling(vec![call("c1", "app_settings", VariantMap::new())]),
    );
    assert!(first_result(&r).starts_with("No tool named"));
    a.engine.cancel_call(r.call);

    // On-device model never gets app tools even when ctx.appTools = true.
    let a = open(SAMPLE_NOTES);
    a.set_model(trained_model());
    let r = a.ask_with_app("Włącz ciemny motyw");
    assert_eq!(r.value.get("request").get("tools").to_list().len(), 12);
    a.engine.cancel_call(r.call);

    // Network model with ctx.appTools = true gets all 19 tools.
    let a = open(SAMPLE_NOTES);
    a.play_the_app();
    let notified: Rc<RefCell<Vec<NotifySpec>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let notified = notified.clone();
        a.host.borrow_mut().on_notify = Some(Box::new(move |_ext, spec| {
            notified.borrow_mut().push(spec.clone());
            Ok(())
        }));
    }

    let mut r =
        a.ask_with_app("Zmień motyw na ciemny, zrób motyw Sepia, dodaj przycisk i powiadom");
    assert_eq!(r.value.get("request").get("tools").to_list().len(), 19);

    // app_settings + app_commands + notify_user
    r = a.resume(
        &r,
        calling(vec![
            call1("c1", "app_settings", "words", "theme"),
            call1("c2", "app_commands", "words", "calendar"),
            call(
                "c3",
                "notify_user",
                params([
                    ("text", vtext("Sprawdź czynsz")),
                    ("title", vtext("Czynsz")),
                    ("page", vtext("[[Dom]]")),
                ]),
            ),
        ]),
    );
    let res = last_results(&r);
    assert!(
        t(&res[0], "content").contains(
            "theme = \"system\" — Theme (Appearance, choice); one of: system, light, dark"
        ),
        "{}",
        t(&res[0], "content")
    );
    assert_eq!(
        t(&res[1], "content"),
        "go.calendar — Go to calendar [Ctrl+3]"
    );
    assert_eq!(t(&res[2], "content"), "Notified.");
    assert_eq!(notified.borrow().len(), 1);
    assert_eq!(notified.borrow()[0].page, "Dom");

    // change_setting with confirmation (yesAll).
    r = a.resume(
        &r,
        calling(vec![call(
            "c4",
            "change_setting",
            params([("key", vtext("theme")), ("value", vtext("Dark"))]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    assert_eq!(
        t(&r.value, "prompt"),
        "AI chce zmienić ustawienie „Theme” z \"system\" na \"dark\""
    );
    r = a.resume(&r, option(&r, 1)); // yesAll
    assert_eq!(first_result(&r), "Changed theme (Theme) to \"dark\".");

    // set_theme (invalid token refused first, valid theme written and picked) + add_button + run_app_command.
    r = a.resume(
        &r,
        calling(vec![
            call(
                "c5",
                "set_theme",
                params([
                    ("name", vtext("Sepia")),
                    ("tokens", vmap([("bgg", vtext("#f4ecd8"))])),
                ]),
            ),
            call(
                "c6",
                "set_theme",
                params([
                    ("name", vtext("Sepia")),
                    ("description", vtext("Ciepły papier.")),
                    (
                        "tokens",
                        vmap([("accent", vtext("#1f8a80")), ("radius", Variant::Int(9))]),
                    ),
                    ("light", vmap([("bg", vtext("#f4ecd8"))])),
                ]),
            ),
            call(
                "c7",
                "add_button",
                params([
                    ("label", vtext("Kalendarz")),
                    ("icon", vtext("calendar")),
                    ("command", vtext("go.calendar")),
                ]),
            ),
            call1("c8", "run_app_command", "id", "go.calendar"),
        ]),
    );
    let res = last_results(&r);
    assert!(res[0].get("isError").to_bool() && t(&res[0], "content").starts_with("Not written:"));
    assert!(t(&res[1], "content").starts_with("Wrote the theme [[Motywy/Sepia]] and picked it"));
    assert!(
        res[2].get("isError").to_bool()
            && t(&res[2], "content").starts_with("Not written.")
            && t(&res[2], "content").contains("removed in Plugin Kernel Stage 2"),
        "{}",
        t(&res[2], "content")
    );
    assert_eq!(
        t(&res[3], "content"),
        "The command \"Go to calendar\" runs once this answer is written."
    );
    assert!(a.engine.themes().is_empty()); // validation cleared transient theme
    assert!(a.file("Motywy/Sepia.md").contains("accent: #1f8a80"));
    assert!(!a.exists("Rozszerzenia/Przycisk – Kalendarz.md"));
    let run_call = a
        .app_calls
        .borrow()
        .iter()
        .find(|c| c.get("operation").to_qstring() == "run")
        .cloned()
        .expect("app.run call recorded");
    assert_eq!(
        run_call.get("args").get("id").to_qstring(),
        "go.calendar",
        "brulion::app::run must send `id`, got {run_call:?}"
    );

    r = a.resume(&r, answering("Wszystko ustawione."));
    assert!(r.ok(), "{:?}", r);
    assert_eq!(
        r.value.to_qstring(),
        "Wszystko ustawione.\n\n✏️ Zmienione: [[Motywy/Sepia]]\n\n⚙️ W aplikacji: theme → \"dark\", themePage → Motywy/Sepia.md, Go to calendar"
    );
}

#[test]
fn safeguards_unmade_claim_nudge_idle_loop_and_max_rounds() {
    // 1. Unmade claim nudge: model says "Dopisałam mleko." without calling a write tool -> nudged once.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Dopisz mleko do zakupów.");
    r = a.resume(&r, answering("Dopisałam mleko do [[Zakupy]]."));
    assert_eq!(r.status, Status::Suspended);
    let msgs = r.value.get("request").get("messages").to_list();
    assert_eq!(msgs.len(), 1);
    assert!(t(&msgs[0], "content").contains("Nothing is changed yet"));
    // Second time: accepted as final answer.
    r = a.resume(&r, answering("Nie zmieniłam jeszcze nic."));
    assert!(r.ok());
    assert_eq!(r.value.to_qstring(), "Nie zmieniłam jeszcze nic.");

    // 2. Idle repeat loop after a write ends automatically with "Done." (in English).
    let a = open_on(SAMPLE_NOTES, date(2026, 11, 11), "en");
    let mut r = a.ask("Add milk to Zakupy");
    let add = || {
        call(
            "c",
            "append_to_page",
            params([("name", vtext("Zakupy")), ("markdown", vtext("- milk"))]),
        )
    };
    r = a.resume(&r, calling(vec![add()]));
    r = a.resume(&r, option(&r, 0)); // Allow
    r = a.resume(&r, calling(vec![add()])); // idle = 1
    assert_eq!(r.status, Status::Suspended);
    r = a.resume(&r, calling(vec![add()])); // idle = 2 -> ends with Done.
    assert!(r.ok(), "{:?}", r);
    assert_eq!(r.value.to_qstring(), "Done.\n\n✏️ Changed: [[Zakupy]]");

    // 3. Max rounds (16) -> hurry hint from step 8, tooLong after 16.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Szukaj dalej");
    for step in 1..=16 {
        assert_eq!(r.status, Status::Suspended, "step {step}");
        r = a.resume(
            &r,
            calling(vec![call1(
                &format!("c{step}"),
                "search_notes",
                "query",
                &format!("slowo{step}"),
            )]),
        );
        if step < 16 {
            let content = first_result(&r);
            assert_eq!(content.contains("(Step "), step >= 8, "step {step}");
        }
    }
    assert!(r.ok(), "{:?}", r);
    assert_eq!(
        r.value.to_qstring(),
        "_(AI nie skończyło po 16 krokach. Napisz, co dalej.)_"
    );
}

#[test]
fn edge_cases_huge_page_preview_update_block_and_repeat_reads() {
    // 1. Large 10,000-line page in search_notes stays within default WASM fuel budget
    //    (some_lines avoids splitting/folding the whole page).
    let mut big = String::new();
    for i in 1..=10_000 {
        if i == 9_990 {
            big.push_str("- igła w stogu siana\n  - pod spodem nitka\n");
        } else {
            big.push_str(&format!("- wiersz {i} całkiem zwyczajny\n"));
        }
    }
    let mut notes = SAMPLE_NOTES.to_vec();
    notes.push(("Wielka.md", big.as_str()));
    let a = open(&notes);
    let mut r = a.ask("Gdzie igła?");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "search_notes", "query", "igła")]),
    );
    assert_eq!(r.status, Status::Suspended);
    assert!(
        first_result(&r).ends_with(
            "\n  More of the page:\n    line 9991:   - pod spodem nitka\n    line 9992: - wiersz 9991 całkiem zwyczajny\n    line 9993: - wiersz 9992 całkiem zwyczajny"
        ),
        "{}",
        first_result(&r)
    );
    a.engine.cancel_call(r.call);

    // 2. Preview truncation (40-line cap & 600-byte UTF-8 boundary) + ctx.page cut + ctx.omitted.
    let long_md = "- a\n".repeat(100);
    let long_page = "- zażółć gęślą jaźń\n".repeat(2000);
    let mut notes = SAMPLE_NOTES.to_vec();
    notes.push(("Długa.md", long_page.as_str()));
    let a = open(&notes);
    let mut r = a.engine.run_command(
        ID,
        "chat",
        &params([
            ("page", vtext("Długa")),
            ("omitted", Variant::Int(4)),
            (
                "messages",
                Variant::List(vec![vmap([
                    ("role", vtext("user")),
                    ("content", vtext("Dopisz")),
                ])]),
            ),
        ]),
    );
    let first_msg = t(
        &at(&r.value.get("request").get("messages").to_list(), 0),
        "content",
    );
    assert!(
        first_msg.contains("4 wcześniejszych wiadomości"),
        "{first_msg}"
    );
    assert!(first_msg.contains("\n…"));

    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "append_to_page",
            params([
                ("name", vtext("Zakupy")),
                ("markdown", vtext(long_md.trim())),
            ]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    let prompt = t(&r.value, "prompt");
    assert!(
        prompt.contains("(Poniżej początek: 159 z 399 znaków. Reszty tu nie widać.)"),
        "{prompt}"
    );
    r = a.resume(&r, Variant::Null); // cancel dialog -> declined
    assert_eq!(first_result(&r), "The user declined this change.");
    r = a.resume(&r, answering("Anulowano."));
    assert!(r.ok());
    assert_eq!(
        r.value.to_qstring(),
        "Anulowano.\n\n_(Strona [[Długa]] poszła do AI przycięta do 30000 znaków.)_"
    );

    // 3. update_block no-op, repeat on new ref (MADE vs MADE_LINE), append_to_page refusals,
    //    and repeated read suppression reset after write.
    let a = open(SAMPLE_NOTES);
    let items = a
        .host
        .borrow_mut()
        .query("type:tasks status:all", 5)
        .expect("query")["items"]
        .to_list();
    let rent_ref = items
        .iter()
        .map(|it| t(it, "ref"))
        .find(|rf| rf.starts_with("Dom.md#L1@"))
        .unwrap();
    let bulb_ref = items
        .iter()
        .map(|it| t(it, "ref"))
        .find(|rf| rf.starts_with("Dom.md#L2@"))
        .unwrap();

    let mut r = a.ask("Sprawdź i odhacz");
    // Repeated read suppressed on second turn.
    r = a.resume(
        &r,
        calling(vec![call1("r1", "read_page", "name", "Zakupy")]),
    );
    assert_eq!(first_result(&r), "- chleb\n");
    r = a.resume(
        &r,
        calling(vec![call1("r2", "read_page", "name", "Zakupy")]),
    );
    assert!(first_result(&r).starts_with("The same call as before"));

    // No-op on already-done bulb task + append_to_page missing page & day refusals.
    r = a.resume(
        &r,
        calling(vec![
            call(
                "u0",
                "update_block",
                params([("ref", vtext(&bulb_ref)), ("status", vtext("done"))]),
            ),
            call(
                "p1",
                "append_to_page",
                params([("name", vtext("Zakup")), ("markdown", vtext("- ser"))]),
            ),
            call(
                "p2",
                "append_to_page",
                params([("name", vtext("2026-11-10")), ("markdown", vtext("- wpis"))]),
            ),
        ]),
    );
    let res = last_results(&r);
    assert!(t(&res[0], "content").contains("already reads \"[x] Wymienić żarówkę\" (done task)"));
    assert!(t(&res[1], "content").contains("pages with a close name: Zakupy"));
    assert!(t(&res[2], "content").contains("append_to_journal"));

    // Tick rent, then repeat on its NEW ref -> MADE and MADE_LINE.
    r = a.resume(
        &r,
        calling(vec![call(
            "u1",
            "update_block",
            params([("ref", vtext(&rent_ref)), ("status", vtext("done"))]),
        )]),
    );
    r = a.resume(&r, option(&r, 0));
    let changed_msg = first_result(&r);
    let new_ref = changed_msg[24..changed_msg.len() - 1].to_string();

    // After a write, reading Zakupy again runs instead of saying "The same call as before".
    r = a.resume(
        &r,
        calling(vec![
            call1("r3", "read_page", "name", "Zakupy"),
            call(
                "u2",
                "update_block",
                params([("ref", vtext(&new_ref)), ("status", vtext("done"))]),
            ),
            call(
                "u3",
                "update_block",
                params([
                    ("ref", vtext(&new_ref)),
                    ("text", vtext("- [x] Zapłacić czynsz")),
                ]),
            ),
        ]),
    );
    let res = last_results(&r);
    assert_eq!(t(&res[0], "content"), "- chleb\n");
    assert!(t(&res[1], "content").starts_with("This change was made already"));
    assert!(t(&res[2], "content").starts_with("This line was changed already"));
    a.engine.cancel_call(r.call);

    // 4. German UI choose confirmation options & prompt.
    let a = open_on(SAMPLE_NOTES, date(2026, 11, 11), "de");
    let mut r = a.ask("Füge Milch hinzu");
    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "append_to_page",
            params([("name", vtext("Zakupy")), ("markdown", vtext("- Milch"))]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    assert_eq!(
        r.value.get("options").to_string_list(),
        vec!["Erlauben", "Alle Änderungen dieser Frage erlauben", "Nein"]
    );
    assert!(
        t(&r.value, "prompt").starts_with("Die KI möchte etwas zur Seite „Zakupy“ hinzufügen:")
    );
    a.engine.cancel_call(r.call);
}
