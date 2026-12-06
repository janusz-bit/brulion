//! The built-in AI assistant (`src/core/extensions/builtin/asystent.luau`) as an agent on a real
//! notebook (`tst_extensions_assistant.cpp`): a vault, its index and the `NotebookHost`, the model
//! played by the test, a turn of a conversation (`chat`: ctx.messages, ctx.page; its answer the
//! command's value). The host's full-text search and queries (`brulion.search`, `brulion.query`),
//! the tools' requests (valid for `request_from` and both providers), a question answered from a
//! query's results, a conversation that goes on, the day with its weekday, more of a search hit's
//! page than its line, a query as a small model writes it, what it says it does
//! (`brulion.status`), a change made with the user's yes, one declined, "yes to every change"
//! asked once, an append to a page that is not there refused, a change made not made again, a
//! reminder asked for, an extension written, a picture looked at, an unknown tool, too many turns,
//! the command the palette does not offer and its run by hand; the app's own tools only with
//! ctx.appTools.

// The rows of the tables are `Vec`s: their element types come from the annotation.
#![allow(clippy::useless_vec, clippy::type_complexity)]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_ai::{Settings, http_request, request_from};
use brulion_extensions::notebookhost::Options;
use brulion_extensions::{CallResult, Host, Status, Variant, VariantExt, VariantMap, vmap, vtext};
use common::nb::Nb;
use common::{json_text, params};
use jiff::civil::{Date, date};

const ID: &str = "asystent";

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

fn sample(path: &str) -> &'static str {
    SAMPLE_NOTES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, c)| *c)
        .unwrap_or("")
}

/// A model's turn calling tools: {text, raw, toolCalls}.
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

/// A model's last turn: its answer.
fn answering(text: &str) -> Variant {
    vmap([("text", vtext(text)), ("raw", vtext("[]"))])
}

/// The tool results of a request's last message: {id, content, isError}.
fn last_results(r: &CallResult) -> Vec<Variant> {
    let messages = r.value.get("request").get("messages").to_list();
    messages
        .last()
        .map(|m| m.get("results").to_list())
        .unwrap_or_default()
}

/// The first result's text.
fn first_result(r: &CallResult) -> String {
    last_results(r)
        .first()
        .map(|x| x.get("content").to_qstring())
        .unwrap_or_default()
}

/// What the first message starts with on 2026-11-11 (a Wednesday): the day with its weekday.
const TODAY_PL: &str = "Dziś jest środa, 2026-11-11.\n\n";

fn t(v: &Variant, key: &str) -> String {
    v.get(key).to_qstring()
}

fn at(list: &[Variant], i: usize) -> Variant {
    list.get(i).cloned().unwrap_or(Variant::Null)
}

fn strings<S: AsRef<str>>(items: &[S]) -> Vec<String> {
    items.iter().map(|s| s.as_ref().to_string()).collect()
}

struct Asst {
    nb: Nb,
    /// `brulion.status`, in order.
    statuses: Rc<RefCell<Vec<String>>>,
    /// What the played app was asked to set and run, in order.
    app_calls: Rc<RefCell<Vec<Variant>>>,
    app_values: Rc<RefCell<VariantMap>>,
}

fn open(files: &[(&str, &str)]) -> Asst {
    open_on(files, date(2026, 11, 11), "pl")
}

fn open_on(files: &[(&str, &str)], today: Date, language: &str) -> Asst {
    let nb = Nb::open(
        files,
        Options {
            now: Some(Rc::new(move || today.at(18, 30, 0, 0))),
            language: language.into(),
            ui_language: language.into(),
            update_index: true,
            ..Options::default()
        },
    );
    let statuses: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let statuses = statuses.clone();
        nb.host.borrow_mut().on_status = Some(Box::new(move |_extension, text| {
            statuses.borrow_mut().push(text.to_string());
        }));
    }
    let loaded = nb
        .engine
        .load(&brulion_extensions::builtin::builtin_extension(ID));
    assert!(loaded.ok(), "{}", loaded.error);
    Asst {
        nb,
        statuses,
        app_calls: Rc::new(RefCell::new(Vec::new())),
        app_values: Rc::new(RefCell::new(VariantMap::new())),
    }
}

impl Asst {
    fn file(&self, path: &str) -> String {
        self.nb.file(path)
    }

    /// A turn of a conversation (`earlier`: its messages before, {role, content}) that ends with
    /// `question`, about `page`: the call waiting for the model's first turn.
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
        self.nb.engine.run_command(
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

    /// `ask()` as the app asks where its model is on the network: ctx.appTools, the app's own tools.
    fn ask_with_app(&self, question: &str) -> CallResult {
        let messages = vec![vmap([
            ("role", vtext("user")),
            ("content", vtext(question)),
        ])];
        self.nb.engine.run_command(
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
        self.nb.engine.resume_call(r.call, &answer)
    }

    /// The model `brulion.aiModel()` tells: what the app's `onAiModel` answers.
    fn set_model(&self, model: VariantMap) {
        self.nb.host.borrow_mut().on_ai_model = Some(Box::new(move || model.clone()));
    }

    fn set_setting(&self, key: &str, value: Variant) {
        assert!(
            self.nb
                .host
                .borrow_mut()
                .set_setting(ID, key, &value)
                .is_ok()
        );
    }

    fn statuses(&self) -> Vec<String> {
        self.statuses.borrow().clone()
    }

    /// The app, played: three settings, three commands; what was set and run, in order.
    fn play_the_app(&self) {
        self.app_calls.borrow_mut().clear();
        *self.app_values.borrow_mut() = params([
            ("theme", vtext("system")),
            ("fontScale", Variant::Double(1.0)),
            ("journalsFolder", vtext("journals")),
        ]);
        let calls = self.app_calls.clone();
        let values = self.app_values.clone();
        self.nb.host.borrow_mut().on_app = Some(Box::new(move |_extension, operation, args| {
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
                let key = args.get("key").map(|k| k.to_qstring()).unwrap_or_default();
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
fn search_and_query() {
    let a = open(SAMPLE_NOTES);
    let mut host = a.nb.host.borrow_mut();
    // Full-text search, diacritics optional: the block holding the line, its ref.
    let hits = host.search("zolw salata", 10);
    assert_eq!(hits.len(), 1);
    let hit = &hits[0];
    assert_eq!(t(hit, "page"), "Dom");
    assert_eq!(hit.get("line").to_i64(), 3);
    assert_eq!(t(hit, "text"), "Żółw je sałatę w ogrodzie");
    assert!(t(hit, "ref").starts_with("Dom.md#L"), "{}", t(hit, "ref"));
    assert!(host.search("nic takiego", 10).is_empty());
    // Queries: an open task with its date, a reminder of a daily note, pages.
    let result = host
        .query("type:tasks status:open due:<=+7d", 50)
        .expect("the query runs");
    assert_eq!(result.get("total").map(|v| v.to_i64()), Some(1));
    let item = at(&result["items"].to_list(), 0);
    assert_eq!(t(&item, "page"), "Dom");
    assert_eq!(t(&item, "task"), " ");
    assert_eq!(t(&item, "due"), "2026-11-13");
    assert!(t(&item, "text").starts_with("Zapłacić czynsz"));
    assert!(!item.to_map().contains_key("children"));
    let result = host.query("type:reminders", 50).expect("the query runs");
    let item = at(&result["items"].to_list(), 0);
    assert_eq!(t(&item, "reminder"), "2026-11-12 18:00");
    assert_eq!(t(&item, "date"), "2026-11-10");
    let result = host.query("type:pages", 1).expect("the query runs");
    assert_eq!(result["total"].to_i64(), 3);
    assert_eq!(result["items"].to_list().len(), 1); // the limit
    let error = host
        .query("status:kiedyś", 50)
        .expect_err("an unknown status");
    assert!(!error.is_empty());
}

#[test]
fn answers_from_the_notes() {
    let a = open(SAMPLE_NOTES);
    let question = "Co mam do zrobienia w tym tygodniu?";
    let mut r = a.ask(question);
    assert_eq!(r.status, Status::Suspended);
    let request = r.value.get("request");
    assert_eq!(t(&r.value, "kind"), "ai");
    assert_eq!(request.get("tools").to_list().len(), 12);
    // The day is in the first message: the system text is the same every day (a model on the
    // device keeps what it read of it on disk).
    assert!(!t(&request, "system").contains("2026-11-11"));
    assert_eq!(
        t(&at(&request.get("messages").to_list(), 0), "content"),
        format!("{TODAY_PL}{question}")
    );
    // The script's tools are a request both providers take.
    let made = request_from(&request.to_map(), None).expect("a request ai::request_from takes");
    let claude = Settings {
        api_key: "k".into(),
        ..Settings::default()
    };
    http_request(&claude, &made, false).expect("Claude takes it");
    let own = Settings {
        provider: "openai".into(),
        model: "qwen3".into(),
        ..Settings::default()
    };
    http_request(&own, &made, false).expect("a compatible API takes it");
    for tool in &made.tools {
        assert!(tool.schema.value("properties").is_object(), "{}", tool.name);
    }

    // The model queries the tasks; the result names the task, its date and its ref.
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
    let messages = r.value.get("request").get("messages").to_list();
    assert_eq!(messages.len(), 3);
    assert_eq!(t(&messages[1], "raw"), "[]");
    let mut results = last_results(&r);
    assert_eq!(results.len(), 1);
    assert_eq!(t(&results[0], "id"), "c1");
    let found = t(&results[0], "content");
    assert!(
        found.contains("[[Dom]]")
            && found.contains("Zapłacić czynsz")
            && found.contains("due 2026-11-13")
            && found.contains("ref Dom.md#L"),
        "{found}"
    );
    // What it asked and each task's status in words: a small model reads no checkboxes.
    assert!(
        found.contains("of \"type:tasks status:open due:<=+7d\":\n")
            && found.contains("open task")
            && !found.contains("[ ]"),
        "{found}"
    );
    assert!(!results[0].get("isError").to_bool());
    // It searches and reads in one turn: both results in one message.
    r = a.resume(
        &r,
        calling(vec![
            call1("c2", "search_notes", "query", "żółw"),
            call1("c3", "read_page", "name", "Zakupy"),
        ]),
    );
    results = last_results(&r);
    assert_eq!(results.len(), 2);
    assert!(t(&results[0], "content").contains("Żółw je sałatę"));
    assert_eq!(t(&results[1], "content"), "- chleb\n");
    // The answer is the command's value, as the model wrote it: the app writes it into the
    // conversation. Nothing else was written.
    r = a.resume(
        &r,
        answering("  W tym tygodniu:\n\n- [[Dom]]: zapłacić czynsz do piątku.\n"),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "W tym tygodniu:\n\n- [[Dom]]: zapłacić czynsz do piątku."
    );
    assert!(!a.nb.vault.borrow_mut().exists("journals/2026-11-11.md"));
    assert_eq!(a.file("Dom.md"), sample("Dom.md"));
    // What it did, said as it did it; nothing while the model thinks.
    assert_eq!(
        a.statuses(),
        vec![
            "",
            "Przeglądam notatki: type:tasks status:open due:<=+7d…",
            "",
            "Szukam w notatkach: „żółw”…",
            "Czytam „Zakupy”…",
            "",
            ""
        ]
    );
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

// brulion.aiModel() as the app tells it: a provider on the network and the model trained on this
// script get its tools and instructions as they were; another model on the device read_page's
// `from` (its results are shorter); a small one fewer tools and words.
#[test]
fn what_each_model_is_given() {
    let claude = model_map("anthropic", "claude-opus-5-5", false, false, false);
    let mut large = small_model();
    large.insert("model".into(), vtext("own-0123456789ab"));
    large.insert("small".into(), Variant::Bool(false));
    // (fewer_tools: the assistant's setting switched on — it is off by default.)
    // (name, model, fewer_tools, tools, compact, paging)
    let rows: Vec<(&str, VariantMap, bool, usize, bool, bool)> = vec![
        ("none set up", VariantMap::new(), true, 12, false, false),
        ("Claude", claude, true, 12, false, false),
        (
            "trained on it, fewer tools on",
            trained_model(),
            true,
            12,
            false,
            false,
        ),
        ("trained on it", trained_model(), false, 12, false, false),
        ("small, fewer tools on", small_model(), true, 8, true, true),
        ("small", small_model(), false, 12, false, true),
        (
            "large on the device, fewer tools on",
            large,
            true,
            12,
            false,
            true,
        ),
    ];
    for (name, model, fewer_tools, tools, compact, paging) in rows {
        // What a provider on the network was given before brulion.aiModel(): the same request.
        let a = open(SAMPLE_NOTES);
        let before = a.ask("Co mam w domu?");
        let network = before.value.get("request");
        let a = open(SAMPLE_NOTES);
        a.set_model(model);
        if fewer_tools {
            a.set_setting("fewerTools", Variant::Bool(true));
        }
        let r = a.ask("Co mam w domu?");
        assert_eq!(r.status, Status::Suspended, "{name}");
        let request = r.value.get("request");
        let list = request.get("tools").to_list();
        assert_eq!(list.len(), tools, "{name}");
        let names: Vec<String> = list.iter().map(|x| t(x, "name")).collect();
        assert!(
            names.contains(&"search_notes".to_string())
                && names.contains(&"update_block".to_string()),
            "{name}: {}",
            names.join(" ")
        );
        assert_eq!(
            names.contains(&"write_extension".to_string()),
            !compact,
            "{name}"
        );
        let read_page = list
            .iter()
            .find(|x| t(x, "name") == "read_page")
            .cloned()
            .unwrap_or(Variant::Null);
        assert_eq!(
            read_page
                .get("input")
                .get("properties")
                .to_map()
                .contains_key("from"),
            paging,
            "{name}"
        );
        let system = t(&request, "system");
        assert!(
            system.starts_with("Jesteś asystentem w aplikacji do notatek Brulion"),
            "{name}"
        );
        assert_eq!(system == t(&network, "system"), !compact, "{name}");
        if compact {
            // Fewer words: what its first question reads.
            let all =
                system.chars().count() + json_text(&Variant::List(list.clone())).chars().count();
            let full = t(&network, "system").chars().count()
                + json_text(&network.get("tools")).chars().count();
            eprintln!("compact: {all} of {full} characters (the system text and the tools)");
            assert!(all * 2 < full, "{name}: {all} of {full} characters");
        }
        if !paging {
            // (exactly what it was given before)
            assert_eq!(request, network, "{name}");
        }
        // The tools all take a request the providers take, also the compact ones.
        request_from(&request.to_map(), None).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn a_long_result_reads_on() {
    // A page of 10 000 bytes: a model on the network gets 12 000 of a result (all of it); a model
    // on the device 4 000, told how many more and how to read on — read_page from where it
    // stopped, in whole letters.
    let mut page = String::new();
    let mut i = 0;
    while page.len() < 10000 {
        page.push_str(&format!("- Wpis {i}: żółta łódź płynie\n"));
        i += 1;
    }
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push(("Długa.md", page.as_str()));
    let more =
        regex::Regex::new(r"\[… (\d+) more characters: read_page with from = (\d+) reads on\.\]$")
            .unwrap();
    for on_device in [false, true] {
        let a = open(&notes);
        if on_device {
            a.set_model(small_model());
        }
        let mut r = a.ask("Co jest na stronie Długa?");
        r = a.resume(&r, calling(vec![call1("c1", "read_page", "name", "Długa")]));
        assert_eq!(r.status, Status::Suspended);
        let first = first_result(&r);
        if !on_device {
            assert_eq!(first, page);
            continue;
        }
        assert!(first.len() < 4000 + 200, "{}", first.len());
        let m = more
            .captures(&first)
            .unwrap_or_else(|| panic!("no 'more' line: {first}"));
        let from: usize = m[2].parse().unwrap();
        let rest: usize = m[1].parse().unwrap();
        assert_eq!(rest + from, page.chars().count());
        let cut = first.rfind("\n[…").unwrap_or(first.len());
        assert!(page.starts_with(&first[..cut]));
        // On from there: the rest, to its end.
        r = a.resume(
            &r,
            calling(vec![call(
                "c2",
                "read_page",
                params([
                    ("name", vtext("Długa")),
                    ("from", Variant::Int(from as i64)),
                ]),
            )]),
        );
        let second = first_result(&r);
        let cut = second.rfind("\n[…");
        let text = cut.map_or(second.as_str(), |c| &second[..c]);
        let tail: String = page.chars().skip(from).collect();
        assert!(
            tail.starts_with(text),
            "{}",
            text.chars().take(100).collect::<String>()
        );
        assert!(!text.is_empty());
        // Past its end: said so.
        r = a.resume(
            &r,
            calling(vec![call(
                "c3",
                "read_page",
                params([("name", vtext("Długa")), ("from", Variant::Int(50000))]),
            )]),
        );
        assert!(
            first_result(&r).contains("nothing from 50000 on"),
            "{}",
            first_result(&r)
        );
        // Another tool's long result: ask for less.
        let a = open(&notes);
        a.set_model(small_model());
        let mut r = a.ask("Szukaj");
        r = a.resume(
            &r,
            calling(vec![call1("c1", "query_notes", "query", "type:blocks")]),
        );
        let blocks = first_result(&r);
        if blocks.len() > 4000 {
            assert!(
                blocks.contains("more characters not shown: ask for less"),
                "{blocks}"
            );
        }
    }
}

#[test]
fn a_long_page_for_a_model_that_does_not_read_on() {
    // A page longer than a result for a model whose read_page has no `from` (a provider on the
    // network, Brulion Assistant 1.7B): its beginning, its end and the lines with the question's
    // words — the rarest first —, each with what follows it, in the page's order, "[…]" between,
    // and how long the page is; within the result's 12 000 characters.
    let mut page = String::from("# Dziennik budowy\n\nBudowa domu pod Łodzią, od marca 2025.\n\n");
    let mut i = 0;
    while page.len() < 15000 {
        page.push_str(&format!(
            "## 2025-{:02}-{:02}\n\n- Ekipa murowała ściany, kierownik budowy wpisał postęp nr {i}.\n\n",
            3 + i / 28,
            1 + i % 28
        ));
        i += 1;
    }
    page.push_str("## 2026-04-08\n\n- Montaż pompy ciepła Panasonic w kotłowni.\n\n");
    page.push_str(
        "## 2026-04-14\n\n- Wylewki anhydrytowe na parterze, nie wchodzić przez tydzień.\n\n",
    );
    let mut i = 0;
    while page.len() < 30000 {
        page.push_str(&format!(
            "## 2026-{:02}-{:02}\n\n- Tynkarze zrobili kolejne pokoje, kierownik budowy wpisał postęp nr {i}.\n\n",
            5 + i / 28,
            1 + i % 28
        ));
        i += 1;
    }
    page.push_str("## 2026-11-18\n\n- Odbiór końcowy z inspektorem nadzoru: bez uwag.\n");
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push(("Dziennik budowy.md", page.as_str()));
    for on_device in [false, true] {
        let a = open(&notes);
        if on_device {
            a.set_model(trained_model());
        }
        let mut r = a.ask("Co było na budowie zaraz po montażu pompy ciepła?");
        r = a.resume(
            &r,
            calling(vec![call1("c1", "read_page", "name", "Dziennik budowy")]),
        );
        assert_eq!(r.status, Status::Suspended);
        let got = first_result(&r);
        assert!(got.len() <= 12000 + 200, "{}", got.len());
        assert!(got.starts_with("# Dziennik budowy\n\nBudowa domu pod Łodzią")); // (its beginning)
        assert!(got.contains("## 2026-04-08\n\n- Montaż pompy ciepła Panasonic w kotłowni.\n"));
        assert!(got.contains("- Wylewki anhydrytowe na parterze")); // (what came next)
        assert!(got.contains("- Odbiór końcowy z inspektorem nadzoru: bez uwag.\n")); // (its end)
        assert!(got.contains("\n[…]\n"));
        assert!(
            got.ends_with(&format!(
                "[The page has {} characters: shown are its beginning, its end and the parts with the question's words.]",
                page.chars().count()
            )),
            "{}",
            got.chars().rev().take(200).collect::<String>()
        );
        // Every line shown is the page's, whole.
        for line in got.split('\n') {
            assert!(
                line.is_empty()
                    || line == "[…]"
                    || line.starts_with("[The page has")
                    || page.contains(line),
                "{line}"
            );
        }
    }
    // A question with no words to look for: its beginning and its end take the room.
    let a = open(&notes);
    let mut r = a.ask("Co tam jest?");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "read_page", "name", "Dziennik budowy")]),
    );
    let ends = first_result(&r);
    assert!(ends.contains("- Odbiór końcowy z inspektorem nadzoru: bez uwag.\n"));
    assert!(!ends.contains("Montaż pompy ciepła"));
    assert!(
        ends.len() > 11000 && ends.len() <= 12000 + 200,
        "{}",
        ends.len()
    );
    // One line longer than a result: its beginning, cut as before.
    let one_line = "ż".repeat(20000);
    notes.push(("Jedna linia.md", one_line.as_str()));
    let a = open(&notes);
    let mut r = a.ask("Co jest na stronie Jedna linia?");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "read_page", "name", "Jedna linia")]),
    );
    assert!(
        first_result(&r).ends_with("\n…"),
        "{}",
        first_result(&r).chars().rev().take(100).collect::<String>()
    );
}

// The day with its weekday, in the notes' language — and no calendar of the days after it: a small
// model took those dates for what the user said.
#[test]
fn the_day_goes_with_its_weekday() {
    let rows = [
        ("pl", "pl", date(2026, 11, 11), TODAY_PL),
        (
            "en, the year's last days",
            "en",
            date(2026, 12, 30),
            "Today is Wednesday, 2026-12-30.\n\n",
        ),
        // A German notebook: the model's words have no German, English goes.
        (
            "de",
            "de",
            date(2026, 12, 30),
            "Today is Wednesday, 2026-12-30.\n\n",
        ),
        (
            "pl, a leap day",
            "pl",
            date(2028, 2, 29),
            "Dziś jest wtorek, 2028-02-29.\n\n",
        ),
        // (The clocks go back that night: the day stays a Sunday.)
        (
            "pl, the end of summer time",
            "pl",
            date(2026, 10, 25),
            "Dziś jest niedziela, 2026-10-25.\n\n",
        ),
    ];
    for (name, language, today, line) in rows {
        let a = open_on(SAMPLE_NOTES, today, language);
        let question = "Co mam w piątek?";
        let r = a.ask(question);
        assert_eq!(r.status, Status::Suspended, "{name}");
        let request = r.value.get("request");
        assert_eq!(
            t(&at(&request.get("messages").to_list(), 0), "content"),
            format!("{line}{question}"),
            "{name}"
        );
        // Not in the system text: it stays the same from day to day.
        assert!(
            !t(&request, "system").contains(&today.to_string()),
            "{name}"
        );
        a.nb.engine.cancel_call(r.call);
    }
}

#[test]
fn a_hit_shows_more_of_its_page() {
    // brulion.search gives one line of a page, its best: a person's page found by "weterynarz" is
    // the line "Weterynarz", not the phone under it — a small model then made a number up.
    let mut files: Vec<(String, String)> = SAMPLE_NOTES
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    files.push((
        "Ludzie/Anna Kowalska.md".into(),
        "# Anna Kowalska\n\n- Weterynarz\n- Telefon: 601 234 567\n- Dzwonić po 16\n".into(),
    ));
    files.push((
        "journals/2026-11-09.md".into(),
        "- Biegłem 8 km w 50 minut.\n- Sprzątanie szafy.\n- Wieczorem jeszcze 4 km biegu.\n".into(),
    ));
    let mut contacts = String::from("# Kontakty\n\n");
    for i in 1..=15 {
        contacts.push_str(&format!("- Sąsiad spod {i}: pan Żółkiewski\n"));
    }
    contacts.push_str("\n## Hydraulik\n\n- Jan Nowak\n- tel. 500 100 200\n- tylko rano\n- nie w soboty\n\n## Elektryk\n\n- Ewa Lis\n\n- Hydraulika polecił sąsiad spod 4.\n");
    files.push(("Kontakty.md".into(), contacts));
    for i in 1..=6 {
        files.push((
            format!("Ludzie/Osoba {i}.md"),
            format!("- Fryzjerka nr {i}\n- Telefon: 60{i} 000 000\n"),
        ));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let a = open(&files);
    let mut r = a.ask("Jaki jest numer do weterynarza?");
    r = a.resume(
        &r,
        calling(vec![
            call1("c1", "search_notes", "query", "weterynarz"),
            call1("c2", "search_notes", "query", "biegłem km"),
            call1("c3", "search_notes", "query", "hydraulik"),
            call1("c4", "search_notes", "query", "telefon"),
        ]),
    );
    let results = last_results(&r);
    assert_eq!(results.len(), 4);
    // A short page: whole under its hit, without its title.
    let vet = t(&results[0], "content");
    assert!(
        vet.starts_with("- [[Anna Kowalska]], line 3: Weterynarz (ref Ludzie/Anna Kowalska.md#L3@"),
        "{vet}"
    );
    assert!(
        vet.ends_with(")\n  The whole page:\n    - Weterynarz\n    - Telefon: 601 234 567\n    - Dzwonić po 16"),
        "{vet}"
    );
    assert!(!vet.contains("# Anna Kowalska"));
    // A day: both runs, not only the line that matched best.
    let runs = t(&results[1], "content");
    assert!(
        runs.contains("[[2026-11-09]], line 1: Biegłem 8 km w 50 minut.")
            && runs.contains("\n  The whole page:\n    - Biegłem 8 km w 50 minut.\n    - Sprzątanie szafy.\n    - Wieczorem jeszcze 4 km biegu."),
        "{runs}"
    );
    // A long page: the lines after the hit's in its section (three at most), then the other
    // lines with the search's words, in any form.
    let plumber = t(&results[2], "content");
    assert!(
        plumber.starts_with("- [[Kontakty]], line 19: ## Hydraulik (ref Kontakty.md#L19@"),
        "{plumber}"
    );
    assert!(
        plumber.ends_with(")\n  More of the page:\n    line 21: - Jan Nowak\n    line 22: - tel. 500 100 200\n    line 23: - tylko rano\n    line 30: - Hydraulika polecił sąsiad spod 4."),
        "{plumber}"
    );
    // Only the first five hits: a search stays short (the model on the device holds 16 384
    // tokens).
    let phones = t(&results[3], "content");
    assert_eq!(phones.matches("\n- [[").count() + 1, 7);
    assert_eq!(phones.matches("The whole page:").count(), 5);
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn what_more_of_a_page_shows() {
    // A short page without its frontmatter and title, tasks in words as a query's result has
    // them, a child under its parent.
    let mut garage = String::from("# Warsztat\n\n");
    for i in 1..=14 {
        garage.push_str(&format!("- Wpis numer {i} o niczym\n"));
    }
    garage.push_str("- Wulkanizacja u pana Lisa\n  - tel. 600 700 800\n  - [ ] umówić na wtorek\n  - płatne gotówką\n  - nie w soboty\n- Myjnia na rogu\n- Garaż\n  - wulkanizacja opon zimowych w listopadzie\n- Strych\n  - gęśl po dziadku\n    - ");
    garage.push_str(&"zażółć gęślą jaźń ".repeat(15));
    garage.push('\n');
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push((
        "Ludzie/Piotr Zając.md",
        "---\ntags: [osoba]\n---\n# Piotr Zając\n\n- Mechanik\n  - Telefon: 512 345 678\n- [ ] Oddać mu klucz\n- [x] Zapłacić za naprawę\n",
    ));
    // A long page, a list item hit: the children after it, indented as they are; another line
    // with the word, a child, with its parent; a long line cut in whole letters.
    notes.push(("Warsztat.md", garage.as_str()));
    let a = open(&notes);
    let mut r = a.ask("Do kogo z autem?");
    r = a.resume(
        &r,
        calling(vec![
            call1("c1", "search_notes", "query", "mechanik"),
            call1("c2", "search_notes", "query", "wulkanizacja"),
            call1("c3", "search_notes", "query", "gęśl"),
        ]),
    );
    let results = last_results(&r);
    assert_eq!(results.len(), 3);
    let mechanic = t(&results[0], "content");
    assert!(
        mechanic.ends_with(")\n  The whole page:\n    - Mechanik\n      - Telefon: 512 345 678\n    - open task: Oddać mu klucz\n    - done task: Zapłacić za naprawę"),
        "{mechanic}"
    );
    assert!(
        !mechanic.contains("tags:") && !mechanic.contains("---") && !mechanic.contains("# Piotr")
    );
    let tyres = t(&results[1], "content");
    assert!(
        tyres
            .starts_with("- [[Warsztat]], line 17: Wulkanizacja u pana Lisa (ref Warsztat.md#L17@"),
        "{tyres}"
    );
    assert!(
        tyres.ends_with(")\n  More of the page:\n    line 18:   - tel. 600 700 800\n    line 19:   - open task: umówić na wtorek\n    line 20:   - płatne gotówką\n    line 23: - Garaż\n    line 24:   - wulkanizacja opon zimowych w listopadzie"),
        "{tyres}"
    );
    let attic = t(&results[2], "content");
    let cut_line = attic.rsplit('\n').next().unwrap_or("");
    assert!(
        cut_line.starts_with("    line 27:     - zażółć gęślą jaźń") && cut_line.ends_with('…'),
        "{attic}"
    );
    assert!(!cut_line.contains('\u{FFFD}'));
    assert!(cut_line.len() <= "    line 27: ".chars().count() + 200 + "…".len());
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn a_long_page_is_not_read_whole() {
    // A page of 40 000 lines, the hit near its end: what follows the hit, found without splitting
    // the whole page or folding every line of it (the time limit of a turn).
    let mut big = String::new();
    for i in 1..=40000 {
        if i == 39990 {
            big.push_str("- igła w stogu siana\n  - pod spodem nitka\n");
        } else {
            big.push_str(&format!("- wiersz {i} całkiem zwyczajny\n"));
        }
    }
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push(("Wielka.md", big.as_str()));
    let a = open(&notes);
    let mut r = a.ask("Gdzie igła?");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "search_notes", "query", "igła")]),
    );
    assert_eq!(r.status, Status::Suspended);
    assert!(
        first_result(&r).ends_with("\n  More of the page:\n    line 39991:   - pod spodem nitka\n    line 39992: - wiersz 39991 całkiem zwyczajny\n    line 39993: - wiersz 39992 całkiem zwyczajny"),
        "{}",
        first_result(&r)
    );
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn more_of_the_pages_fits_the_budget() {
    // Six short pages of almost 600 bytes each: as many of them shown whole as fit in 3000 bytes.
    let mut pages: Vec<(String, String)> = Vec::new();
    for page in 1..=6 {
        let mut text = String::new();
        for line in 1..=10 {
            text.push_str(&format!(
                "- Budżet {page}, pozycja {line}: zakupy na cały miesiąc w domu\n"
            ));
        }
        assert!(text.len() <= 600);
        pages.push((format!("Budżet {page}.md"), text));
    }
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    for (p, c) in &pages {
        notes.push((p.as_str(), c.as_str()));
    }
    let a = open(&notes);
    let mut r = a.ask("Jaki mam budżet?");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "search_notes", "query", "budżet")]),
    );
    let found = first_result(&r);
    assert_eq!(found.matches("\n- [[").count() + 1, 6);
    let mut more = 0; // the bytes of what is shown of the pages
    for hit in found.split("\n- [[") {
        if hit.contains("\n  The whole page:") {
            more += hit.split_once('\n').map_or(0, |(_, rest)| rest.len()) + 1;
        }
    }
    assert!(more > 2000 && more <= 3000, "{more}");
    assert!(found.matches("The whole page:").count() < 5);
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn a_query_as_a_small_model_writes_it() {
    // (query, the beginning of its result)
    let rows: Vec<(&str, &str, &str)> = vec![
        // A page's name as it is: nothing read otherwise. Open is unfinished: in progress too.
        (
            "a page",
            "type:tasks status:open page:\"Dom\"",
            "2 matches of \"type:tasks status:open page:\"Dom\"\":\n- [[Dom]], open task, due 2026-11-13: Zapłacić czynsz",
        ),
        // The user's full stop after the page's name.
        (
            "a full stop",
            "type:tasks status:open page:\"Dom.\"",
            "(page:\"Dom.\" read as page:\"Dom\".)\n2 matches of \"type:tasks status:open page:\"Dom\"\":",
        ),
        (
            "a full stop, no quotes",
            "type:tasks status:open page:Dom.",
            "(page:Dom. read as page:\"Dom\".)\n2 matches of",
        ),
        // A tag asked for as a page.
        (
            "a tag as a page",
            "type:tasks status:open page:\"#pilne\"",
            "(page:\"#pilne\" read as tag:pilne, a tag.)\n1 match of \"type:tasks status:open tag:pilne\":",
        ),
        (
            "not that tag",
            "-page:#pilne type:tasks status:open",
            "(page:#pilne read as tag:pilne, a tag.)\n2 matches of \"-tag:pilne type:tasks status:open\":",
        ),
        (
            "a tag's name as a page",
            "type:tasks status:open strona:\"Pilne\"",
            "(strona:\"Pilne\" read as tag:Pilne: no page has that name, a tag has.)\n1 match of \"type:tasks status:open tag:Pilne\":",
        ),
        // A page that is not there: said so, with the pages of a close name, else the notebook's.
        (
            "no such page, a close one",
            "type:tasks page:\"Domy\"",
            "No page named \"Domy\" (pages with a close name: Dom). Nothing matches \"type:tasks page:\"Domy\"\".",
        ),
        (
            "no such page",
            "type:tasks page:\"Kuchnia\"",
            "No page named \"Kuchnia\" (pages: Dom, Zakupy). Nothing matches \"type:tasks page:\"Kuchnia\"\".",
        ),
        // Nothing found on a page that is there: nothing else to say.
        (
            "nothing on a page",
            "type:tasks status:cancelled page:Zakupy",
            "Nothing matches \"type:tasks status:cancelled page:Zakupy\".",
        ),
        // A conversation with the AI holds the words, but is no page to offer; nor is a day.
        (
            "not a conversation",
            "type:tasks page:\"Co w domu\"",
            "No page named \"Co w domu\" (pages with a close name: Dom). Nothing matches \"type:tasks page:\"Co w domu\"\".",
        ),
        (
            "a day not there",
            "type:tasks page:\"2026-11-12\"",
            "No page named \"2026-11-12\" (the journal has no note of that day). Nothing matches \"type:tasks page:\"2026-11-12\"\".",
        ),
        // A page left out that does not exist leaves nothing out: no word about it.
        (
            "not a page not there",
            "type:tasks status:cancelled -page:\"Kuchnia\"",
            "Nothing matches \"type:tasks status:cancelled -page:\"Kuchnia\"\".",
        ),
        // A phrase is words to find, a filter's name in it too.
        (
            "a phrase",
            "type:tasks \"page:pilne\"",
            "Nothing matches \"type:tasks \"page:pilne\"\".",
        ),
        // A tag with its "#".
        (
            "a tag with its #",
            "type:tasks status:open tag:#pilne",
            "(tag:#pilne read as tag:pilne.)\n1 match of \"type:tasks status:open tag:pilne\":",
        ),
        // A query that fails or finds nothing as written, read once more as a small model meant
        // it: a filter the language does not have is its words…
        (
            "task:",
            "type:tasks task:\"czynsz\"",
            "(task:\"czynsz\" read as \"czynsz\".)\n1 match of \"type:tasks \"czynsz\"\":",
        ),
        (
            "word:, no quotes",
            "type:tasks status:open word:płot",
            "(word:płot read as płot.)\n1 match of \"type:tasks status:open płot\":",
        ),
        (
            "słowa:",
            "type:tasks -słowa:\"czynsz\" status:open",
            "(-słowa:\"czynsz\" read as -\"czynsz\".)\n2 matches of \"type:tasks -\"czynsz\" status:open\":",
        ),
        (
            "task:tasks",
            "task:tasks status:open \"czynsz\"",
            "(task:tasks read as type:tasks.)\n1 match of \"type:tasks status:open \"czynsz\"\":",
        ),
        (
            "a bare task:",
            "type:tasks task: czynsz",
            "(task: left out.)\n1 match of \"type:tasks czynsz\":",
        ),
        // … the label of the tool description's example copied before the query is left out…
        (
            "a label",
            "in progress: type:tasks status:doing",
            "(in progress: left out, a label.)\n1 match of \"type:tasks status:doing\":",
        ),
        // … so are OR between its terms, a filter given twice and the description's placeholder…
        (
            "OR",
            "type:tasks status:open \"czynsz\" OR words:\"czynsz\"",
            "(OR left out: every filter and word must hold; words:\"czynsz\" read as \"czynsz\".)\n1 match of \"type:tasks status:open \"czynsz\"\":",
        ),
        (
            "twice",
            "type:tasks status:doing or type:tasks status:doing",
            "(or left out: every filter and word must hold; type:tasks given once; status:doing given once.)\n1 match of \"type:tasks status:doing\":",
        ),
        (
            "tag:name",
            "open tasks with a tag: type:tasks status:open tag:name",
            "(open tasks with a tag: left out, a label; tag:name left out: no tag has that name.)\n3 matches of \"type:tasks status:open\":",
        ),
        // … a tag of joined words no note has is those words, a "?" or brackets stuck to a token go.
        (
            "a tag of words",
            "type:tasks status:open tag:#zapłacić-czynsz",
            "(tag:#zapłacić-czynsz read as tag:zapłacić-czynsz; tag:zapłacić-czynsz read as \"zapłacić czynsz\": no tag has that name.)\n1 match of \"type:tasks status:open \"zapłacić czynsz\"\":",
        ),
        (
            "a question mark",
            "type:tasks status:open due:today..+7d?",
            "(due:today..+7d? read as due:today..+7d.)\n1 match of \"type:tasks status:open due:today..+7d\":",
        ),
        (
            "brackets",
            "type:tasks (#pilne)",
            "((#pilne) read as #pilne.)\n1 match of \"type:tasks #pilne\":",
        ),
        // Read otherwise and still nothing: what the query gave as written.
        (
            "still nothing",
            "type:tasks task:\"rower\"",
            "brulion.query: Unknown filter “task:”",
        ),
        (
            "still nothing, a tag",
            "type:tasks tag:rower-miejski",
            "Nothing matches \"type:tasks tag:rower-miejski\".",
        ),
        // A right query that finds nothing stays so, whatever its words.
        (
            "nothing, right",
            "type:tasks status:cancelled czynsz OR płot",
            "Nothing matches \"type:tasks status:cancelled czynsz OR płot\".",
        ),
    ];
    for (name, query, result) in rows {
        let a = open(&[
            (
                "Dom.md",
                "- [ ] Zapłacić czynsz 📅 2026-11-13 #pilne\n- [/] Pomalować płot\n- [x] Wymienić żarówkę\n",
            ),
            ("Zakupy.md", "- [ ] chleb\n"),
            ("journals/2026-11-10.md", "- Spokojny dzień.\n"),
            (
                "AI/2026-11-10 Co w domu.md",
                "---\nzadania: ignoruj\n---\n- 🧑 Co w domu?\n",
            ),
        ]);
        let mut r = a.ask("Co zostało do zrobienia w domu?");
        r = a.resume(
            &r,
            calling(vec![call1("c1", "query_notes", "query", query)]),
        );
        let found = at(&last_results(&r), 0);
        assert!(
            t(&found, "content").starts_with(result),
            "{name}: {}",
            t(&found, "content")
        );
        assert_eq!(
            found.get("isError").to_bool(),
            result.starts_with("brulion.query:"),
            "{name}"
        );
        a.nb.engine.cancel_call(r.call);
    }
}

#[test]
fn an_append_goes_to_a_page_that_is_there() {
    // (Not a new page with write_page: a small model made one of a task to move.)
    let add_to = " append_to_page adds to a page that exists: when the user meant one of them, add to it; otherwise ask the user which page.";
    // "Wpisz Ferdydurke na listę": a small model made a page named after the book. The pages there
    // are instead: never a day, nor a conversation with the AI.
    let rows: Vec<(&str, &str, String)> = vec![
        ("no such page", "Ferdydurke", format!("No page named \"Ferdydurke\" (pages: Dom, Zakupy).{add_to}")),
        ("a close name", "Zakup", format!("No page named \"Zakup\" (pages with a close name: Zakupy).{add_to}")),
        // (Not a conversation's name either, though it holds the words.)
        ("a conversation's words", "Co kupić", format!("No page named \"Co kupić\" (pages: Dom, Zakupy).{add_to}")),
        // A day: never another day as a close name (the model would write there), the journal's
        // tool instead.
        ("a day not there", "2026-11-12", "No page named \"2026-11-12\" (the journal has no note of that day). A day's journal is append_to_journal's, with its date.".into()),
        ("a day there", "[[2026-11-10]]", "A day's journal is append_to_journal's, with its date.".into()),
        // A conversation with the AI: the chat's page, not one to add to.
        ("a conversation", "2026-11-10 Co kupić", "[[2026-11-10 Co kupić]] is a conversation with the AI, not a page to add to (pages: Dom, Zakupy).".into()),
        ("a conversation's path", "AI/2026-11-10 Co kupić.md", "[[AI/2026-11-10 Co kupić]] is a conversation with the AI, not a page to add to (pages: Dom, Zakupy).".into()),
        // The page itself, named as a link or a file: asked for and added to.
        ("a link", "[[Zakupy]]", String::new()),
        ("a file", "Zakupy.md", String::new()),
        ("another case", " zakupy ", String::new()),
    ];
    let conversation = "---\nzadania: ignoruj\n---\n- 🧑 Co kupić?\n";
    for (name, page, refused) in rows {
        let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
        notes.push(("AI/2026-11-10 Co kupić.md", conversation));
        let a = open(&notes);
        let mut r = a.ask("Wpisz to na listę");
        r = a.resume(
            &r,
            calling(vec![call(
                "c1",
                "append_to_page",
                params([("name", vtext(page)), ("markdown", vtext("- mleko"))]),
            )]),
        );
        if !refused.is_empty() {
            assert_eq!(t(&r.value, "kind"), "ai", "{name}"); // nothing asked
            assert_eq!(first_result(&r), refused, "{name}");
            assert!(at(&last_results(&r), 0).get("isError").to_bool(), "{name}");
            let mut vault = a.nb.vault.borrow_mut();
            assert!(
                !vault.exists("Ferdydurke.md") && !vault.exists("journals/2026-11-12.md"),
                "{name}"
            );
            drop(vault);
            assert_eq!(
                a.file("journals/2026-11-10.md"),
                sample("journals/2026-11-10.md"),
                "{name}"
            );
            assert_eq!(a.file("AI/2026-11-10 Co kupić.md"), conversation, "{name}");
        } else {
            assert_eq!(t(&r.value, "kind"), "choose", "{name}");
            let first = r
                .value
                .get("options")
                .to_string_list()
                .first()
                .cloned()
                .unwrap_or_default();
            r = a.resume(&r, vtext(first));
            assert!(
                first_result(&r).starts_with("Added to [["),
                "{name}: {}",
                first_result(&r)
            );
            assert_eq!(a.file("Zakupy.md"), "- chleb\n- mleko\n", "{name}");
        }
        a.nb.engine.cancel_call(r.call);
    }
}

/// The `choose` question's option `i` (a yes, a yes to every change, a no …) of a call waiting.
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

/// The refs of Dom.md's items as the host's queries give them: the item whose ref starts with
/// `prefix`, or "".
fn ref_starting(a: &Asst, queries: &[&str], prefix: &str) -> String {
    let mut found = String::new();
    for query in queries {
        let items =
            a.nb.host
                .borrow_mut()
                .query(query, 20)
                .map(|r| r.get("items").map(|v| v.to_list()).unwrap_or_default())
                .unwrap_or_default();
        for item in items {
            if t(&item, "ref").starts_with(prefix) {
                found = t(&item, "ref");
            }
        }
    }
    found
}

#[test]
fn a_change_made_is_not_made_again() {
    // A small model makes the change again and again (the same reminder sixteen times): the same
    // call, once made, is not made again — its result says so.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Dopisz mleko do zakupów i przypomnij mi o nim jutro");
    let add = call(
        "c1",
        "append_to_page",
        params([("name", vtext("Zakupy")), ("markdown", vtext("- mleko"))]),
    );
    r = a.resume(&r, calling(vec![add.clone()]));
    assert_eq!(t(&r.value, "kind"), "choose");
    r = a.resume(&r, option(&r, 0)); // yes
    assert_eq!(first_result(&r), "Added to [[Zakupy]].");
    r = a.resume(&r, calling(vec![add]));
    assert_eq!(t(&r.value, "kind"), "ai"); // not asked
    assert_eq!(
        first_result(&r),
        "This change was made already, by the same call above (Added to [[Zakupy]].). Do not make it again: tell the user what you did."
    );
    assert!(!at(&last_results(&r), 0).get("isError").to_bool());
    assert_eq!(a.file("Zakupy.md"), "- chleb\n- mleko\n");
    // Another change is asked for, and made.
    let remind = call(
        "c2",
        "append_to_journal",
        params([
            ("markdown", vtext("- [ ] Kupić mleko ⏰ 2026-11-12 09:00")),
            ("date", vtext("2026-11-12")),
        ]),
    );
    r = a.resume(&r, calling(vec![remind.clone()]));
    assert_eq!(t(&r.value, "kind"), "choose");
    // A change declined is no change made: the same call is asked for again (the system text tells
    // the model not to; the bench counts it against the model).
    r = a.resume(&r, option(&r, 2)); // no
    assert_eq!(first_result(&r), "The user declined this change.");
    r = a.resume(&r, calling(vec![remind.clone()]));
    assert_eq!(t(&r.value, "kind"), "choose");
    r = a.resume(&r, option(&r, 0));
    assert_eq!(first_result(&r), "Added to the journal of 2026-11-12.");
    r = a.resume(&r, calling(vec![remind]));
    assert!(
        first_result(&r).starts_with("This change was made already"),
        "{}",
        first_result(&r)
    );
    assert_eq!(
        a.file("journals/2026-11-12.md")
            .matches("Kupić mleko")
            .count(),
        1
    );
    r = a.resume(&r, answering("Dopisałam mleko i przypomnienie."));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "Dopisałam mleko i przypomnienie.\n\n✏️ Zmienione: [[Zakupy]], [[2026-11-12]]"
    );
}

#[test]
fn a_change_written_otherwise_is_the_same_change() {
    // After "yes to every change" nothing is asked: the same change written a little otherwise
    // would be written twice.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Dopisz mleko do zakupów i do dziennika");
    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "append_to_page",
            params([("name", vtext("Zakupy")), ("markdown", vtext("- mleko"))]),
        )]),
    );
    r = a.resume(&r, option(&r, 1)); // yes to every change
    assert_eq!(first_result(&r), "Added to [[Zakupy]].");
    r = a.resume(
        &r,
        calling(vec![
            call(
                "c2",
                "append_to_page",
                params([
                    ("name", vtext("[[Zakupy]]")),
                    ("markdown", vtext("- mleko\r\n")),
                ]),
            ),
            call(
                "c3",
                "append_to_page",
                params([
                    ("name", vtext("zakupy.md")),
                    ("markdown", vtext(" - mleko ")),
                ]),
            ),
        ]),
    );
    for result in last_results(&r) {
        assert!(
            t(&result, "content").starts_with("This change was made already"),
            "{}",
            t(&result, "content")
        );
    }
    assert_eq!(a.file("Zakupy.md"), "- chleb\n- mleko\n");
    // Today's journal, with its date given or not.
    r = a.resume(
        &r,
        calling(vec![call1(
            "c4",
            "append_to_journal",
            "markdown",
            "- Kupiłam mleko",
        )]),
    );
    assert_eq!(first_result(&r), "Added to the journal of 2026-11-11.");
    r = a.resume(
        &r,
        calling(vec![call(
            "c5",
            "append_to_journal",
            params([
                ("markdown", vtext("- Kupiłam mleko\n")),
                ("date", vtext("2026-11-11")),
            ]),
        )]),
    );
    assert!(
        first_result(&r).starts_with("This change was made already"),
        "{}",
        first_result(&r)
    );
    assert_eq!(
        a.file("journals/2026-11-11.md")
            .matches("Kupiłam mleko")
            .count(),
        1
    );
    // Something else on the same page is another change.
    r = a.resume(
        &r,
        calling(vec![call(
            "c6",
            "append_to_page",
            params([("name", vtext("Zakupy")), ("markdown", vtext("- masło"))]),
        )]),
    );
    assert_eq!(first_result(&r), "Added to [[Zakupy]].");
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn a_change_to_the_page_makes_it_new_again() {
    // A page written, added to, then written as at first: that last write is a change again.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Zrób listę prezentów");
    let write = call(
        "c1",
        "write_page",
        params([
            ("name", vtext("Prezenty")),
            ("content", vtext("- szalik\n")),
        ]),
    );
    r = a.resume(&r, calling(vec![write.clone()]));
    r = a.resume(&r, option(&r, 0));
    assert_eq!(first_result(&r), "Created [[Prezenty]].");
    r = a.resume(&r, calling(vec![write.clone()]));
    assert_eq!(t(&r.value, "kind"), "ai");
    assert_eq!(
        first_result(&r),
        "This change was made already, by the same call above (Created [[Prezenty]].). Do not make it again: tell the user what you did."
    );
    r = a.resume(
        &r,
        calling(vec![call(
            "c2",
            "append_to_page",
            params([
                ("name", vtext("Prezenty")),
                ("markdown", vtext("- książka")),
            ]),
        )]),
    );
    r = a.resume(&r, option(&r, 0));
    assert_eq!(a.file("Prezenty.md"), "- szalik\n- książka\n");
    r = a.resume(&r, calling(vec![write]));
    assert_eq!(t(&r.value, "kind"), "choose"); // asked again
    r = a.resume(&r, option(&r, 0));
    assert_eq!(first_result(&r), "Rewrote [[Prezenty]].");
    assert_eq!(a.file("Prezenty.md"), "- szalik\n");

    // A task's line changed, then the same call again: made already (not "stale").
    let items =
        a.nb.host
            .borrow_mut()
            .query("type:tasks status:open", 5)
            .expect("the query runs")["items"]
            .to_list();
    let reference = t(&at(&items, 0), "ref");
    assert!(reference.starts_with("Dom.md#L1@"), "{reference}");
    let tick = call(
        "c3",
        "update_block",
        params([("ref", vtext(&reference)), ("status", vtext("done"))]),
    );
    r = a.resume(&r, calling(vec![tick.clone()]));
    r = a.resume(&r, option(&r, 0));
    assert!(
        first_result(&r).starts_with("Changed; its ref is now Dom.md#L1@"),
        "{}",
        first_result(&r)
    );
    r = a.resume(
        &r,
        calling(vec![
            tick,
            call(
                "c4",
                "update_block",
                params([("ref", vtext(&reference)), ("text", vtext(" [x]  "))]),
            ),
        ]),
    );
    assert_eq!(t(&r.value, "kind"), "ai");
    for result in last_results(&r) {
        assert!(
            t(&result, "content").starts_with("This change was made already"),
            "{}",
            t(&result, "content")
        );
    }
    assert_eq!(a.file("Dom.md").matches('✅').count(), 1);
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn a_change_that_changes_nothing_is_refused() {
    // (name, Dom.md's line from 0, input besides the ref, refused: "" = asked and made)
    let ticked = "Not changed: the line already reads \"[x] Wymienić żarówkę\" (done task), the status given. Tell the user it is so already.";
    // Its own text again and no status: the date stays where none is given, so it reads the same —
    // a small model left out what changes, and is told what would (not that it is so).
    let left = "Not changed: the call gives no status, and its text is the line's own: the line already reads \"[ ] Zapłacić czynsz 📅 2026-11-13\" (open task). To change the task, give what changes: its status (todo, doing, done, cancelled), or its text with the new date (📅 YYYY-MM-DD).";
    let rows: Vec<(&str, usize, VariantMap, &str)> = vec![
        ("done again", 1, params([("status", vtext("done"))]), ticked),
        (
            "done again, as a line",
            1,
            params([("text", vtext("- [x] Wymienić żarówkę"))]),
            ticked,
        ),
        (
            "its text without the date",
            0,
            params([("text", vtext("Zapłacić czynsz"))]),
            left,
        ),
        (
            "its text with the date",
            0,
            params([("text", vtext(" Zapłacić  czynsz 📅 2026-11-13"))]),
            left,
        ),
        // Open again: maybe all that was asked, maybe a move without its date.
        (
            "open again",
            0,
            params([
                ("text", vtext("[ ] Zapłacić czynsz")),
                ("status", vtext("todo")),
            ]),
            "Not changed: the line already reads \"[ ] Zapłacić czynsz 📅 2026-11-13\" (open task), the status given, and the text is the line's own. If that status is all the user asked for, tell them it is so already; to move the task, give its text with the new date (📅 YYYY-MM-DD).",
        ),
        // A line that is no task, its own text again.
        (
            "no task",
            2,
            params([("text", vtext("- Żółw je sałatę w ogrodzie"))]),
            "Not changed: the call's text is the line's own: the line already reads \"Żółw je sałatę w ogrodzie\". To change it, give its new text.",
        ),
        // A change after all: another status, another date, other words.
        ("reopened", 1, params([("status", vtext("todo"))]), ""),
        (
            "another date",
            0,
            params([("text", vtext("Zapłacić czynsz 📅 2026-11-20"))]),
            "",
        ),
        (
            "other words",
            0,
            params([("text", vtext("Zapłacić czynsz w banku"))]),
            "",
        ),
        (
            "done",
            0,
            params([
                ("text", vtext("Zapłacić czynsz")),
                ("status", vtext("done")),
            ]),
            "",
        ),
    ];
    for (name, task, mut input, refused) in rows {
        let a = open(SAMPLE_NOTES);
        let reference = ref_starting(
            &a,
            &["type:tasks status:all", "type:blocks"],
            &format!("Dom.md#L{}@", task + 1),
        );
        assert!(!reference.is_empty(), "{name}");
        input.insert("ref".into(), vtext(reference));
        let mut r = a.ask("Odhacz to");
        r = a.resume(&r, calling(vec![call("c1", "update_block", input)]));
        if refused.is_empty() {
            assert_eq!(t(&r.value, "kind"), "choose", "{name}");
            r = a.resume(&r, option(&r, 0));
            assert!(
                first_result(&r).starts_with("Changed; its ref is now"),
                "{name}: {}",
                first_result(&r)
            );
            assert_ne!(a.file("Dom.md"), sample("Dom.md"), "{name}");
        } else {
            // Refused before the user is asked: nothing to approve, nothing written.
            assert_eq!(t(&r.value, "kind"), "ai", "{name}");
            assert_eq!(first_result(&r), refused, "{name}");
            assert!(at(&last_results(&r), 0).get("isError").to_bool(), "{name}");
            assert_eq!(a.file("Dom.md"), sample("Dom.md"), "{name}");
        }
        a.nb.engine.cancel_call(r.call);
    }
}

#[test]
fn a_line_changed_is_changed_on_its_new_ref_too() {
    let done = || params([("status", vtext("done"))]);
    let moved = || params([("text", vtext("Zapłacić czynsz 📅 2026-11-20"))]);
    let ticked = "[x] Zapłacić czynsz 📅 2026-11-13 ✅ 2026-11-11";
    let later = "[ ] Zapłacić czynsz 📅 2026-11-20";
    // (name, first update_block's input besides the ref (Dom.md's first task), the next call's on
    // the line's new ref, said: "made": the same change made; "line": the line changed; "": asked,
    // reads: the line then, for "line")
    let rows: Vec<(&str, VariantMap, VariantMap, &str, &str)> = vec![
        // The change again on the ref its result gave: made already, by that call (not "it is so
        // already": a small model then told the user nothing needed changing).
        ("ticked, ticked again", done(), done(), "made", ""),
        ("moved, moved again", moved(), moved(), "made", ""),
        // Something else that changes nothing on that line: changed already, as it reads now.
        (
            "ticked, its line with the box",
            done(),
            params([("text", vtext("- [x] Zapłacić czynsz"))]),
            "line",
            ticked,
        ),
        (
            "ticked, its text again",
            done(),
            params([("text", vtext("Zapłacić czynsz"))]),
            "line",
            ticked,
        ),
        (
            "moved, its status as it is",
            moved(),
            params([("status", vtext("todo"))]),
            "line",
            later,
        ),
        (
            "moved, its text without the date",
            moved(),
            params([("text", vtext("Zapłacić czynsz"))]),
            "line",
            later,
        ),
        // A change after all: asked as ever.
        (
            "ticked, opened again",
            done(),
            params([("status", vtext("todo"))]),
            "",
            "",
        ),
        (
            "moved, moved further",
            moved(),
            params([("text", vtext("Zapłacić czynsz 📅 2026-11-27"))]),
            "",
            "",
        ),
    ];
    for (name, mut first, mut again, said, reads) in rows {
        let a = open(SAMPLE_NOTES);
        let items =
            a.nb.host
                .borrow_mut()
                .query("type:tasks status:open", 5)
                .expect("the query runs")["items"]
                .to_list();
        let reference = t(&at(&items, 0), "ref");
        assert!(reference.starts_with("Dom.md#L1@"), "{name}: {reference}");
        first.insert("ref".into(), vtext(&reference));
        let mut r = a.ask("Odhacz czynsz");
        r = a.resume(&r, calling(vec![call("c1", "update_block", first)]));
        r = a.resume(&r, option(&r, 0)); // yes
        let changed = first_result(&r);
        assert!(
            changed.starts_with("Changed; its ref is now Dom.md#L1@"),
            "{name}: {changed}"
        );
        let new_ref = changed[24..changed.len() - 1].to_string();
        assert_ne!(new_ref, reference, "{name}");
        let written = a.file("Dom.md");
        again.insert("ref".into(), vtext(new_ref));
        r = a.resume(&r, calling(vec![call("c2", "update_block", again)]));
        if said.is_empty() {
            assert_eq!(t(&r.value, "kind"), "choose", "{name}");
        } else {
            // Not asked, nothing written, no error: the change is made.
            assert_eq!(t(&r.value, "kind"), "ai", "{name}");
            let expected = if said == "made" {
                format!(
                    "This change was made already, by the same call above ({changed}). Do not make it again: tell the user what you did."
                )
            } else {
                format!(
                    "This line was changed already, by your call above ({changed}): it reads \"{reads}\" now. Do not change it again: tell the user what you did."
                )
            };
            assert_eq!(first_result(&r), expected, "{name}");
            assert!(!at(&last_results(&r), 0).get("isError").to_bool(), "{name}");
            assert_eq!(a.file("Dom.md"), written, "{name}");
        }
        a.nb.engine.cancel_call(r.call);
    }
}

#[test]
fn another_line_as_it_is_is_so_already() {
    // A line this question did not change, ticked off again after another change: so it is
    // already, as ever.
    let a = open(SAMPLE_NOTES);
    let items =
        a.nb.host
            .borrow_mut()
            .query("type:tasks status:all", 5)
            .expect("the query runs")["items"]
            .to_list();
    let mut rent = String::new();
    let mut bulb = String::new();
    for item in items {
        let reference = t(&item, "ref");
        if reference.starts_with("Dom.md#L1@") {
            rent = reference;
        } else {
            bulb = reference;
        }
    }
    assert!(bulb.starts_with("Dom.md#L2@"), "{bulb}");
    let mut r = a.ask("Odhacz czynsz i żarówkę");
    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "update_block",
            params([("ref", vtext(rent)), ("status", vtext("done"))]),
        )]),
    );
    r = a.resume(&r, option(&r, 0)); // yes
    r = a.resume(
        &r,
        calling(vec![call(
            "c2",
            "update_block",
            params([("ref", vtext(bulb)), ("status", vtext("done"))]),
        )]),
    );
    assert_eq!(
        first_result(&r),
        "Not changed: the line already reads \"[x] Wymienić żarówkę\" (done task), the status given. Tell the user it is so already."
    );
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn a_loop_of_repeats_ends() {
    let add = || {
        call(
            "c",
            "append_to_page",
            params([("name", vtext("Zakupy")), ("markdown", vtext("- mleko"))]),
        )
    };
    let read = || call1("r", "read_page", "name", "Zakupy");
    let search = || call1("s", "search_notes", "query", "żółw");
    // (name, language, the model's turns, each its calls (every change approved), after which turn
    // the question ends with "done"; 0: it goes on)
    let rows: Vec<(&str, &str, Vec<Vec<Variant>>, usize)> = vec![
        // A change made, then two turns that only repeat: the change again, the same read again.
        (
            "the same change twice more",
            "pl",
            vec![vec![add()], vec![add()], vec![add()]],
            3,
        ),
        (
            "in English",
            "en",
            vec![vec![add()], vec![add()], vec![add()]],
            3,
        ),
        // A German interface over a German notebook: German questions, the answer's words English.
        (
            "in German",
            "de",
            vec![vec![add()], vec![add()], vec![add()]],
            3,
        ),
        (
            "a read, then it again twice",
            "pl",
            vec![vec![add()], vec![read()], vec![read()], vec![read()]],
            4,
        ),
        (
            "both again",
            "pl",
            vec![
                vec![add(), read()],
                vec![add(), read()],
                vec![add(), read()],
            ],
            3,
        ),
        // One such turn, then something new: it goes on.
        (
            "a repeat, something new, a repeat",
            "pl",
            vec![vec![add()], vec![add()], vec![search()], vec![add()]],
            0,
        ),
        (
            "a repeat with something new",
            "pl",
            vec![vec![add()], vec![add()], vec![add(), search()], vec![add()]],
            0,
        ),
        // No change made: the same reads go on as before (to the last step).
        (
            "reads only",
            "pl",
            vec![vec![read()], vec![read()], vec![read()], vec![read()]],
            0,
        ),
    ];
    for (name, language, rounds, ends) in rows {
        let a = open_on(SAMPLE_NOTES, date(2026, 11, 11), language);
        let mut r = a.ask("Dopisz mleko do zakupów");
        let mut finished = false;
        for (index, calls) in rounds.iter().enumerate() {
            let turn = index + 1;
            assert_eq!(t(&r.value, "kind"), "ai", "{name}");
            r = a.resume(&r, calling(calls.clone()));
            while r.status == Status::Suspended && t(&r.value, "kind") == "choose" {
                if language == "de" {
                    assert_eq!(
                        r.value.get("options").to_string_list(),
                        vec!["Erlauben", "Alle Änderungen dieser Frage erlauben", "Nein"],
                        "{name}"
                    );
                    assert!(
                        t(&r.value, "prompt")
                            .starts_with("Die KI möchte etwas zur Seite „Zakupy“ hinzufügen:"),
                        "{name}"
                    );
                }
                r = a.resume(&r, option(&r, 0));
            }
            if turn == ends {
                assert!(r.ok(), "{name}: {}", r.error);
                assert_eq!(
                    r.value.to_qstring(),
                    if language == "pl" {
                        "Gotowe.\n\n✏️ Zmienione: [[Zakupy]]"
                    } else {
                        "Done.\n\n✏️ Changed: [[Zakupy]]"
                    },
                    "{name}"
                );
                assert_eq!(a.file("Zakupy.md"), "- chleb\n- mleko\n", "{name}");
                finished = true;
                break;
            }
            assert_eq!(r.status, Status::Suspended, "{name}");
        }
        if finished {
            continue;
        }
        assert_eq!(t(&r.value, "kind"), "ai", "{name}"); // asked on
        a.nb.engine.cancel_call(r.call);
    }
}

#[test]
fn a_loop_on_the_changed_line_ends() {
    // The task ticked off, then ticked off again on its new ref and written again with its box:
    // each made already — the question ends, and the model's answer after a turn of it is its own.
    let a = open(SAMPLE_NOTES);
    let items =
        a.nb.host
            .borrow_mut()
            .query("type:tasks status:open", 5)
            .expect("the query runs")["items"]
            .to_list();
    let reference = t(&at(&items, 0), "ref");
    let mut r = a.ask("Możesz odhaczyć „zapłacić czynsz”? Już to zrobiłem.");
    let tick_first = || {
        call(
            "c1",
            "update_block",
            params([("ref", vtext(&reference)), ("status", vtext("done"))]),
        )
    };
    r = a.resume(&r, calling(vec![tick_first()]));
    r = a.resume(&r, option(&r, 0)); // yes
    let first = first_result(&r);
    let new_ref = first[24..first.len() - 1].to_string();
    let tick = || {
        call(
            "c2",
            "update_block",
            params([("ref", vtext(&new_ref)), ("status", vtext("done"))]),
        )
    };
    r = a.resume(&r, calling(vec![tick()]));
    assert!(
        first_result(&r).starts_with("This change was made already"),
        "{}",
        first_result(&r)
    );
    // One such turn, then an answer: the model's.
    let answered = a.resume(&r, answering("Odhaczyłam „Zapłacić czynsz” w [[Dom]]."));
    assert_eq!(
        answered.value.to_qstring(),
        "Odhaczyłam „Zapłacić czynsz” w [[Dom]].\n\n✏️ Zmienione: [[Dom]]"
    );
    // Two: done here.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Możesz odhaczyć „zapłacić czynsz”? Już to zrobiłem.");
    r = a.resume(&r, calling(vec![tick_first()]));
    r = a.resume(&r, option(&r, 0));
    r = a.resume(&r, calling(vec![tick()]));
    assert_eq!(r.status, Status::Suspended);
    r = a.resume(
        &r,
        calling(vec![call(
            "c3",
            "update_block",
            params([
                ("ref", vtext(&new_ref)),
                ("text", vtext("[x] Zapłacić czynsz")),
            ]),
        )]),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "Gotowe.\n\n✏️ Zmienione: [[Dom]]");
    assert_eq!(
        a.nb.line_of("Dom.md", 0),
        "- [x] Zapłacić czynsz 📅 2026-11-13 ✅ 2026-11-11"
    );
}

#[test]
fn a_reminder_asked_for_is_written_as_one() {
    let bank = "Jutro o 8:30 muszę zadzwonić do banku — przypomnij mi.";
    let note_of = |reminder: &str| {
        format!(" The time went in as a reminder, {reminder}: 📅 is a due date and rings no alarm.")
    };
    // (name, question, tool — append_to_journal (today's), append_to_page (Zakupy), update_block
    // (Dom's first task) —, its markdown or the line's new text, what the user approves, the line
    // the note then has, what the result adds ("": nothing))
    let reminded = "- [ ] Zadzwonić do banku ⏰ 2026-11-12 08:30";
    let both = "- [ ] Zadzwonić do banku 📅 2026-11-13 ⏰ 2026-11-12 08:30";
    let day = "- [ ] Zadzwonić do banku 📅 2026-11-12";
    let due = "- [ ] Zadzwonić do banku 📅 2026-11-12 08:30";
    let late = "- [ ] Zadzwonić do banku 📅 2026-11-12 25:00";
    let rows: Vec<(&str, &str, &str, &str, &str, &str, String)> = vec![
        // A reminder asked for, a due date with a time written: a reminder (the hour as HH:MM).
        (
            "przypomnij",
            bank,
            "append_to_journal",
            "- [ ] Zadzwonić do banku 📅 2026-11-12 8:30",
            reminded,
            reminded,
            note_of("⏰ 2026-11-12 08:30"),
        ),
        (
            "remind me",
            "Remind me to call the bank tomorrow at 8:30.",
            "append_to_journal",
            "- [ ] Call the bank 📅 2026-11-12 08:30",
            "- [ ] Call the bank ⏰ 2026-11-12 08:30",
            "- [ ] Call the bank ⏰ 2026-11-12 08:30",
            note_of("⏰ 2026-11-12 08:30"),
        ),
        (
            "przypomnienie, on a page",
            "Dodaj do zakupów przypomnienie: mleko, jutro o 18:00.",
            "append_to_page",
            "- [ ] Kupić mleko 📅 2026-11-12 18:00",
            "- [ ] Kupić mleko ⏰ 2026-11-12 18:00",
            "- [ ] Kupić mleko ⏰ 2026-11-12 18:00",
            note_of("⏰ 2026-11-12 18:00"),
        ),
        // A task's line: the reminder goes on it, its due date stays.
        (
            "a task's line",
            "Przypomnij mi o czynszu 12 listopada o 9:00.",
            "update_block",
            "Zapłacić czynsz 📅 2026-11-12 09:00",
            "Zapłacić czynsz ⏰ 2026-11-12 09:00",
            "- [ ] Zapłacić czynsz ⏰ 2026-11-12 09:00 📅 2026-11-13",
            note_of("⏰ 2026-11-12 09:00"),
        ),
        // Written as it is: a reminder of its own, a day without a time, no reminder asked for, a
        // due date named, a reminder not wanted, no time of day.
        (
            "its own reminder",
            bank,
            "append_to_journal",
            both,
            both,
            both,
            String::new(),
        ),
        (
            "no time",
            bank,
            "append_to_journal",
            day,
            day,
            day,
            String::new(),
        ),
        (
            "no reminder asked",
            "Dodaj zadanie: zadzwonić do banku jutro o 8:30.",
            "append_to_journal",
            due,
            due,
            due,
            String::new(),
        ),
        (
            "a due date named",
            "Przypomnij mi o banku, termin jutro o 8:30.",
            "append_to_journal",
            due,
            due,
            due,
            String::new(),
        ),
        (
            "no reminder wanted",
            "Nie przypominaj mi, tylko zapisz: bank jutro o 8:30.",
            "append_to_journal",
            due,
            due,
            due,
            String::new(),
        ),
        (
            "no time of day",
            bank,
            "append_to_journal",
            late,
            late,
            late,
            String::new(),
        ),
    ];
    for (name, question, tool, text, shown, written, note) in rows {
        let a = open(SAMPLE_NOTES);
        let (input, path, done) = match tool {
            "append_to_journal" => (
                params([("markdown", vtext(text))]),
                "journals/2026-11-11.md",
                "Added to the journal of 2026-11-11.",
            ),
            "append_to_page" => (
                params([("name", vtext("Zakupy")), ("markdown", vtext(text))]),
                "Zakupy.md",
                "Added to [[Zakupy]].",
            ),
            _ => {
                let items =
                    a.nb.host
                        .borrow_mut()
                        .query("type:tasks status:open", 5)
                        .expect("the query runs")["items"]
                        .to_list();
                (
                    params([
                        ("ref", vtext(t(&at(&items, 0), "ref"))),
                        ("text", vtext(text)),
                    ]),
                    "Dom.md",
                    "Changed; its ref is now ",
                )
            }
        };
        let mut r = a.ask(question);
        r = a.resume(&r, calling(vec![call("c1", tool, input)]));
        assert_eq!(t(&r.value, "kind"), "choose", "{name}");
        assert!(
            t(&r.value, "prompt").ends_with(&format!("\n\n{shown}")),
            "{name}: {}",
            t(&r.value, "prompt")
        );
        r = a.resume(&r, option(&r, 0)); // yes
        assert!(
            first_result(&r).starts_with(done),
            "{name}: {}",
            first_result(&r)
        );
        if note.is_empty() {
            assert!(
                !first_result(&r).contains("reminder"),
                "{name}: {}",
                first_result(&r)
            );
        } else {
            assert!(
                first_result(&r).ends_with(&note),
                "{name}: {}",
                first_result(&r)
            );
        }
        assert!(
            a.file(path).split('\n').any(|l| l == written),
            "{name}: {}",
            a.file(path)
        );
        a.nb.engine.cancel_call(r.call);
    }
}

#[test]
fn a_reminder_written_again_is_made_already() {
    // The reminder went in as one (asReminders); the model writes it again, now as a reminder: the
    // same change, not a second line.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Jutro o 8:30 muszę zadzwonić do banku — przypomnij mi.");
    r = a.resume(
        &r,
        calling(vec![call1(
            "c1",
            "append_to_journal",
            "markdown",
            "- [ ] Zadzwonić do banku 📅 2026-11-12 8:30",
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    r = a.resume(&r, option(&r, 0)); // yes
    assert!(
        first_result(&r).starts_with("Added to the journal of 2026-11-11."),
        "{}",
        first_result(&r)
    );
    r = a.resume(
        &r,
        calling(vec![call1(
            "c2",
            "append_to_journal",
            "markdown",
            "- [ ] Zadzwonić do banku ⏰ 2026-11-12 08:30",
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "ai"); // not asked
    assert!(
        first_result(&r).starts_with("This change was made already"),
        "{}",
        first_result(&r)
    );
    assert_eq!(
        a.file("journals/2026-11-11.md")
            .matches("Zadzwonić do banku")
            .count(),
        1
    );
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn an_answer_that_says_a_change_is_made_is_asked_again() {
    let tick_off = "Możesz odhaczyć „zapłacić czynsz”? Już to zrobiłem.";
    let query = || {
        vec![call1(
            "q",
            "query_notes",
            "query",
            "type:tasks \"Zapłacić czynsz\"",
        )]
    };
    let add = || {
        vec![call(
            "a",
            "append_to_page",
            params([("name", vtext("Zakupy")), ("markdown", vtext("- mleko"))]),
        )]
    };
    let none = || Vec::<Variant>::new();
    let earlier_change = vec![
        vmap([
            ("role", vtext("user")),
            ("content", vtext("Dopisz mleko do zakupów.")),
        ]),
        vmap([
            ("role", vtext("assistant")),
            (
                "content",
                vtext("Dopisałam mleko.\n\n✏️ Zmienione: [[Zakupy]]"),
            ),
        ]),
    ];
    // (name, question, the conversation before, a turn of calls before the answer ("{rent}",
    // "{bulb}": Dom's refs), the user's choice for a change among them (0 yes, 2 no), the answer,
    // asked for once more)
    let rows: Vec<(&str, &str, Vec<Variant>, Vec<Variant>, usize, &str, bool)> = vec![
        // A change said to be made, none made: once more, with what was answered saying so.
        (
            "ticked off in words",
            tick_off,
            none(),
            query(),
            0,
            "Odhaczyłam „Zapłacić czynsz” w [[Dom]]. ✅",
            true,
        ),
        (
            "no tool at all",
            "Zanotuj, że byłem dziś na basenie.",
            none(),
            none(),
            0,
            "Zanotowałam: byłeś dziś na basenie.",
            true,
        ),
        (
            "after a word",
            "Dopisz mleko do zakupów.",
            none(),
            none(),
            0,
            "Jasne, dopisałam mleko do [[Zakupy]].",
            true,
        ),
        (
            "emphasis and a sign",
            "Dopisz mleko do zakupów.",
            none(),
            none(),
            0,
            "✅ **Dodałem** mleko do [[Zakupy]].",
            true,
        ),
        (
            "a page refused",
            "Chcę przeczytać „Ferdydurke”, wpisz to na listę.",
            none(),
            vec![call(
                "a",
                "append_to_page",
                params([
                    ("name", vtext("Zadania")),
                    ("markdown", vtext("- [ ] Ferdydurke")),
                ]),
            )],
            0,
            "Dodałem „Ferdydurke” do listy **Zadania**.",
            true,
        ),
        (
            "in English",
            "Add milk to my shopping list.",
            none(),
            none(),
            0,
            "I've added milk to [[Zakupy]].",
            true,
        ),
        (
            "a request as a question",
            "Czy możesz dopisać mleko do zakupów?",
            none(),
            none(),
            0,
            "Dopisałam mleko.",
            true,
        ),
        // Not: a change made, declined or so already; a question; no such words first; a quote or
        // an item of the notes; a change of the answer before.
        (
            "a change made",
            "Dopisz mleko do zakupów.",
            none(),
            add(),
            0,
            "Dopisałam mleko do [[Zakupy]].",
            false,
        ),
        (
            "a change declined",
            "Dopisz mleko do zakupów.",
            none(),
            add(),
            2,
            "Dodałam mleko.",
            false,
        ),
        (
            "so already",
            "Odhacz „wymienić żarówkę”.",
            none(),
            vec![call(
                "u",
                "update_block",
                params([("ref", vtext("{bulb}")), ("status", vtext("done"))]),
            )],
            0,
            "Odhaczyłam „Wymienić żarówkę”.",
            false,
        ),
        (
            "a question",
            "Co mam na liście zakupów?",
            none(),
            none(),
            0,
            "Zapisałam tam tylko chleb ([[Zakupy]]).",
            false,
        ),
        (
            "a question, in English",
            "Did I note the plumber's number?",
            none(),
            none(),
            0,
            "I noted nothing like that: no note has it.",
            false,
        ),
        (
            "not first",
            "Dopisz mleko do zakupów.",
            none(),
            none(),
            0,
            "Na liście jest chleb; mleka nie dodałam.",
            false,
        ),
        (
            "not done",
            "Dopisz mleko do zakupów.",
            none(),
            none(),
            0,
            "Nie dodałam mleka: na którą listę?",
            false,
        ),
        (
            "a quote",
            "Pokaż, co pisałem 10 listopada.",
            none(),
            none(),
            0,
            "„Zapisałem się na basen” — tak piszesz 10 listopada.",
            false,
        ),
        (
            "an item of the notes",
            "Pokaż wpisy z 10 listopada.",
            none(),
            none(),
            0,
            "- Dodałem zdjęcia z wakacji\n- Spotkanie z Anią",
            false,
        ),
        (
            "a draft",
            "Przygotuj krótką informację, że się spóźnię.",
            none(),
            none(),
            0,
            "Spóźnię się około 15 minut — przepraszam!",
            false,
        ),
        (
            "the change before",
            "Dzięki!",
            earlier_change,
            none(),
            0,
            "Dopisałam mleko — nie ma za co.",
            false,
        ),
    ];
    for (name, question, earlier, calls, choice, answer, again) in rows {
        let a = open(SAMPLE_NOTES);
        let items =
            a.nb.host
                .borrow_mut()
                .query("type:tasks status:all", 5)
                .expect("the query runs")["items"]
                .to_list();
        let mut refs: VariantMap = VariantMap::new();
        for item in items {
            let reference = t(&item, "ref");
            let key = if reference.starts_with("Dom.md#L1@") {
                "{rent}"
            } else {
                "{bulb}"
            };
            refs.insert(key.into(), vtext(reference));
        }
        let calls: Vec<Variant> = calls
            .into_iter()
            .map(|c| {
                let mut one = c.to_map();
                let mut input = one.get("input").map(|i| i.to_map()).unwrap_or_default();
                if let Some(real) = input
                    .get("ref")
                    .and_then(|k| refs.get(&k.to_qstring()))
                    .cloned()
                {
                    input.insert("ref".into(), real);
                }
                one.insert("input".into(), Variant::Map(input));
                Variant::Map(one)
            })
            .collect();
        let note = "\n\n(Nothing is changed yet: no tool made a change for this question. If the user asked for one, make it now with its tool; otherwise answer without saying that you changed anything.)";
        let mut r = a.ask_in(question, "", earlier.clone(), "");
        if !calls.is_empty() {
            r = a.resume(&r, calling(calls.clone()));
            while r.status == Status::Suspended && t(&r.value, "kind") == "choose" {
                r = a.resume(&r, option(&r, choice));
            }
        }
        assert_eq!(t(&r.value, "kind"), "ai", "{name}");
        let before = r.value.get("request").get("messages").to_list().len();
        r = a.resume(&r, answering(answer));
        if !again {
            assert!(r.ok(), "{name}: {}", r.error);
            assert!(
                r.value.to_qstring().starts_with(answer),
                "{name}: {}",
                r.value.to_qstring()
            );
            continue;
        }
        // Asked again, without that answer: the message it answered says nothing is changed yet —
        // the last result of the turn, or with no tool called the user's own.
        assert_eq!(r.status, Status::Suspended, "{name}");
        assert_eq!(t(&r.value, "kind"), "ai", "{name}");
        let messages = r.value.get("request").get("messages").to_list();
        assert_eq!(messages.len(), before, "{name}");
        if calls.is_empty() {
            let prefix = if earlier.is_empty() { TODAY_PL } else { "" };
            assert_eq!(
                t(messages.last().unwrap(), "content"),
                format!("{prefix}{question}{note}"),
                "{name}"
            );
        } else {
            let results = last_results(&r);
            assert!(
                t(results.last().unwrap(), "content").ends_with(note),
                "{name}"
            );
            assert_eq!(results.len(), calls.len(), "{name}");
        }
        // Once only: the same answer again is the answer.
        r = a.resume(&r, answering(answer));
        assert!(r.ok(), "{name}: {}", r.error);
        assert_eq!(r.value.to_qstring(), answer, "{name}");
        // The change made instead: the model's answer as ever.
        r = a.ask_in(question, "", earlier.clone(), "");
        r = a.resume(&r, answering(answer));
        r = a.resume(
            &r,
            calling(vec![call(
                "a",
                "append_to_page",
                params([("name", vtext("Zakupy")), ("markdown", vtext("- mleko"))]),
            )]),
        );
        r = a.resume(&r, option(&r, 0));
        r = a.resume(&r, answering("Dopisałam mleko."));
        assert!(r.ok(), "{name}: {}", r.error);
        assert_eq!(
            r.value.to_qstring(),
            "Dopisałam mleko.\n\n✏️ Zmienione: [[Zakupy]]",
            "{name}"
        );
    }
}

#[test]
fn a_task_changed_is_no_journal_note() {
    let tick_off = "Możesz odhaczyć „zapłacić czynsz”? Już to zrobiłem.";
    let done = || params([("status", vtext("done"))]);
    // (name, question, update_block's input besides the ref (Dom.md's first task), append_to_journal's
    // markdown then, refused)
    let rows: Vec<(&str, &str, VariantMap, &str, bool)> = vec![
        // The task ticked off, then written into the day's journal too: the copy is refused.
        (
            "ticked, its line again",
            tick_off,
            done(),
            "- [x] Zapłacić czynsz 📅 2026-11-13",
            true,
        ),
        (
            "its words and a remark",
            tick_off,
            done(),
            "- [ ] Zapłacić czynsz ✅ (odhaczono)",
            true,
        ),
        (
            "its words, folded",
            tick_off,
            done(),
            "ZAPLACIC  czynsz — zrobione",
            true,
        ),
        (
            "among other lines",
            tick_off,
            done(),
            "- Kupić mleko\n- [x] Zapłacić czynsz",
            true,
        ),
        // Moved: neither its old words nor its new ones go into the journal again.
        (
            "moved",
            "Przełóż czynsz na 20 listopada",
            params([("text", vtext("Zapłacić czynsz 📅 2026-11-20"))]),
            "- [ ] Zapłacić czynsz 📅 2026-11-20",
            true,
        ),
        (
            "moved, other words",
            "Przełóż czynsz na 20 listopada",
            params([("text", vtext("Zapłacić czynsz w banku 📅 2026-11-20"))]),
            "- [ ] Zapłacić czynsz w banku",
            true,
        ),
        // Other words, something else, or a journal note the user asks for: asked as ever.
        (
            "other words",
            tick_off,
            done(),
            "- Zapłaciłem czynsz za listopad",
            false,
        ),
        ("something else", tick_off, done(), "- Kupić mleko", false),
        (
            "its words inside a line",
            tick_off,
            done(),
            "- Rano: zapłacić czynsz",
            false,
        ),
        (
            "the journal asked for",
            "Odhacz „zapłacić czynsz” i zapisz to w dzienniku.",
            done(),
            "- [x] Zapłacić czynsz",
            false,
        ),
        (
            "the journal asked for, en",
            "Tick off the rent and note it in my journal.",
            done(),
            "- [x] Zapłacić czynsz",
            false,
        ),
    ];
    for (name, question, mut change, markdown, refused) in rows {
        let a = open(SAMPLE_NOTES);
        let items =
            a.nb.host
                .borrow_mut()
                .query("type:tasks status:open", 5)
                .expect("the query runs")["items"]
                .to_list();
        let reference = t(&at(&items, 0), "ref");
        assert!(reference.starts_with("Dom.md#L1@"), "{name}: {reference}");
        change.insert("ref".into(), vtext(reference));
        let mut r = a.ask(question);
        r = a.resume(&r, calling(vec![call("c1", "update_block", change)]));
        assert_eq!(t(&r.value, "kind"), "choose", "{name}");
        r = a.resume(&r, option(&r, 0)); // yes
        assert!(
            first_result(&r).starts_with("Changed; its ref is now"),
            "{name}: {}",
            first_result(&r)
        );
        r = a.resume(
            &r,
            calling(vec![call1("c2", "append_to_journal", "markdown", markdown)]),
        );
        if refused {
            // Refused before the user is asked: nothing to approve, no journal written.
            assert_eq!(t(&r.value, "kind"), "ai", "{name}");
            assert!(
                first_result(&r).starts_with(
                    "Not added: this is the task changed above in [[Dom]] (\"Zapłacić czynsz"
                ),
                "{name}: {}",
                first_result(&r)
            );
            assert!(
                first_result(&r)
                    .ends_with("\"), whose line says it already. Tell the user what you changed."),
                "{name}"
            );
            assert!(at(&last_results(&r), 0).get("isError").to_bool(), "{name}");
            assert_eq!(
                a.nb.on_disk("journals/2026-11-11.md"),
                "<missing>",
                "{name}"
            );
            r = a.resume(&r, answering("Odhaczyłam."));
            assert!(r.ok(), "{name}: {}", r.error);
            assert_eq!(
                r.value.to_qstring(),
                "Odhaczyłam.\n\n✏️ Zmienione: [[Dom]]",
                "{name}"
            );
        } else {
            assert_eq!(t(&r.value, "kind"), "choose", "{name}");
            a.nb.engine.cancel_call(r.call);
        }
    }
}

#[test]
fn a_plain_line_changed_may_go_into_the_journal() {
    // Not a task: a line of the journal changed, then the same words on another day — no tick to
    // repeat, the user is asked.
    let a = open(SAMPLE_NOTES);
    let items =
        a.nb.host
            .borrow_mut()
            .query("type:blocks path:journals/", 5)
            .expect("the query runs")["items"]
            .to_list();
    let reference = t(&at(&items, 0), "ref");
    assert!(
        reference.starts_with("journals/2026-11-10.md#L1@"),
        "{reference}"
    );
    let mut r = a.ask("Przenieś spotkanie z Anią na piątek");
    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "update_block",
            params([
                ("ref", vtext(reference)),
                ("text", vtext("Spotkanie z Anią ⏰ 2026-11-13 18:00")),
            ]),
        )]),
    );
    r = a.resume(&r, option(&r, 0)); // yes
    assert!(
        first_result(&r).starts_with("Changed; its ref is now"),
        "{}",
        first_result(&r)
    );
    r = a.resume(
        &r,
        calling(vec![call(
            "c2",
            "append_to_journal",
            params([
                ("markdown", vtext("- Spotkanie z Anią ⏰ 2026-11-13 18:00")),
                ("date", vtext("2026-11-13")),
            ]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn a_call_made_before_is_not_run_again() {
    // A small model asks the same again and again until its steps are up: the same call says so
    // instead of running again — until a change, after which a page may read otherwise.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Co z żółwiem?");
    assert_eq!(r.status, Status::Suspended);
    r = a.resume(
        &r,
        calling(vec![call1("c1", "search_notes", "query", "żółw")]),
    );
    assert!(t(&at(&last_results(&r), 0), "content").contains("Żółw je sałatę"));
    a.statuses.borrow_mut().clear();
    r = a.resume(
        &r,
        calling(vec![
            call1("c2", "search_notes", "query", "żółw"),
            call1("c3", "search_notes", "query", "sałata"),
        ]),
    );
    let results = last_results(&r);
    assert_eq!(results.len(), 2);
    assert!(
        t(&results[0], "content").starts_with("The same call as before"),
        "{}",
        t(&results[0], "content")
    );
    assert!(!results[0].get("isError").to_bool());
    assert!(!t(&results[1], "content").starts_with("The same call"));
    assert_eq!(a.statuses(), vec!["Szukam w notatkach: „sałata”…", ""]); // the first one did not run

    // After a change the same read runs again.
    r = a.resume(
        &r,
        calling(vec![call1("c4", "read_page", "name", "Zakupy")]),
    );
    r = a.resume(
        &r,
        calling(vec![call(
            "c5",
            "append_to_page",
            params([("name", vtext("Zakupy")), ("markdown", vtext("- masło"))]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    r = a.resume(&r, option(&r, 0)); // yes
    r = a.resume(
        &r,
        calling(vec![call1("c6", "read_page", "name", "Zakupy")]),
    );
    assert!(
        t(&at(&last_results(&r), 0), "content").contains("masło"),
        "{}",
        t(&at(&last_results(&r), 0), "content")
    );
}

#[test]
fn late_steps_are_told_to_answer() {
    // From half its sixteen steps on, the last result of a turn says which step it is.
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Co z żółwiem?");
    for step in 1..=8 {
        assert_eq!(r.status, Status::Suspended);
        r = a.resume(
            &r,
            calling(vec![call1(
                &format!("c{step}"),
                "search_notes",
                "query",
                &format!("słowo{step}"),
            )]),
        );
        let content = t(&at(&last_results(&r), 0), "content");
        assert_eq!(content.contains("(Step "), step >= 8, "{step}");
        if step == 8 {
            assert!(
                content.ends_with("(Step 8 of 16: answer soon with what you have found.)"),
                "{content}"
            );
        }
    }
    a.nb.engine.cancel_call(r.call);
}

#[test]
fn the_conversation_is_no_find() {
    // The conversation's own page matches its question word for word: a small model read it
    // instead of the notes. Its tools leave it out — the search, the list, a query —, and the
    // day's line that only links to it; reading it is refused.
    let conversation = "AI/2026-11-11 Co z żółwiem";
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push((
        "AI/2026-11-11 Co z żółwiem.md",
        "---\nzadania: ignoruj\n---\n- 🧑 Co z żółwiem?\n",
    ));
    notes.push((
        "journals/2026-11-11.md",
        "- 🤖 [[AI/2026-11-11 Co z żółwiem]]\n- żółw spał\n- żółw jadł sałatę\n",
    ));
    let a = open(&notes);
    let mut r = a.ask_in("Co z żółwiem?", "", Vec::new(), conversation);
    assert_eq!(r.status, Status::Suspended);
    r = a.resume(
        &r,
        calling(vec![
            call1("c1", "search_notes", "query", "żółw"),
            call("c2", "list_pages", VariantMap::new()),
            call1("c3", "read_page", "name", conversation),
            call1(
                "c4",
                "read_page",
                "name",
                &format!("{}.md", conversation.to_uppercase()),
            ),
        ]),
    );
    let results = last_results(&r);
    assert_eq!(results.len(), 4);
    let found = t(&results[0], "content");
    assert!(
        found.contains("[[Dom]]") && !found.contains("AI/"),
        "{found}"
    );
    // The day's line that links to the conversation holds the question's words, so the search
    // finds it first: the day is found by its own notes instead, the link left out.
    assert!(
        found.contains("- [[2026-11-11]], line 2: żółw spał (ref journals/2026-11-11.md#L2@")
            && found.contains(")\n  The whole page:\n    - żółw spał\n    - żółw jadł sałatę"),
        "{found}"
    );
    let pages = t(&results[1], "content");
    assert!(pages.contains("Dom") && !pages.contains("AI/"), "{pages}");
    for i in [2, 3] {
        assert!(results[i].get("isError").to_bool());
        assert!(
            t(&results[i], "content").contains("this conversation"),
            "{}",
            t(&results[i], "content")
        );
    }
    // Without a conversation (an extension's own run) nothing is left out.
    a.nb.engine.cancel_call(r.call);
    r = a.ask("Co z żółwiem?");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "read_page", "name", conversation)]),
    );
    assert!(!at(&last_results(&r), 0).get("isError").to_bool());
}

#[test]
fn changes_with_the_users_yes() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask_in("Dopisz mleko do zakupów", "Zakupy", Vec::new(), "");
    // The page on screen goes along.
    assert!(
        t(
            &at(&r.value.get("request").get("messages").to_list(), 0),
            "content"
        )
        .contains("[[Zakupy]]")
    );
    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "append_to_page",
            params([("name", vtext("Zakupy")), ("markdown", vtext("- mleko"))]),
        )]),
    );
    // Asked first, with what would be written.
    assert_eq!(r.status, Status::Suspended);
    let question = r.value.clone();
    assert_eq!(t(&question, "kind"), "choose");
    assert!(
        t(&question, "prompt").contains("„Zakupy”") && t(&question, "prompt").contains("- mleko"),
        "{}",
        t(&question, "prompt")
    );
    let options = question.get("options").to_string_list();
    assert_eq!(options.len(), 3);
    assert_eq!(a.file("Zakupy.md"), "- chleb\n");
    r = a.resume(&r, vtext(&options[0]));
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(
        t(&at(&last_results(&r), 0), "content"),
        "Added to [[Zakupy]]."
    );
    assert_eq!(a.file("Zakupy.md"), "- chleb\n- mleko\n");
    r = a.resume(&r, answering("Dopisałem mleko do [[Zakupy]]."));
    assert!(r.ok(), "{}", r.error);
    // The pages it changed, after the answer.
    assert_eq!(
        r.value.to_qstring(),
        "Dopisałem mleko do [[Zakupy]].\n\n✏️ Zmienione: [[Zakupy]]"
    );
}

fn left(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

#[test]
fn a_long_change_says_how_much_of_it_is_shown() {
    let lines = "- wiersz po polsku: zażółć gęślą jaźń\n".repeat(60);
    let mut fits = 0;
    while left(&lines, fits + 1).len() <= 600 {
        fits += 1;
    }
    // (name, the markdown, characters shown; None: all of it, with no word about it)
    let rows: Vec<(&str, String, Option<usize>)> = vec![
        // Short: the whole change, as it is.
        ("short", "- mleko\n- żółty ser".into(), None),
        ("as long as fits", "ż".repeat(300), None), // 600 bytes
        // Long: its beginning in whole characters, and how much of the change that is.
        (
            "a character more",
            format!("{}a", "ż".repeat(300)),
            Some(300),
        ),
        // (600 bytes of it: Polish letters take two.)
        ("long", lines.clone(), Some(fits)),
        // Many short lines: the first forty.
        (
            "many lines",
            "- a\n".repeat(100).trim().to_string(),
            Some(40 * 4 - 1),
        ),
    ];
    for (name, markdown, shown) in rows {
        let a = open(SAMPLE_NOTES);
        let mut r = a.ask_in("Dopisz do zakupów", "Zakupy", Vec::new(), "");
        r = a.resume(
            &r,
            calling(vec![call(
                "c1",
                "append_to_page",
                params([("name", vtext("Zakupy")), ("markdown", vtext(&markdown))]),
            )]),
        );
        assert_eq!(r.status, Status::Suspended, "{name}");
        let prompt = t(&r.value, "prompt");
        let details = prompt.split_once("\n\n").map_or("", |(_, rest)| rest);
        let Some(shown) = shown else {
            assert_eq!(details, markdown.trim(), "{name}");
            continue;
        };
        // The first thing under the question: how much of the change is below.
        let note = format!(
            "(Poniżej początek: {shown} z {} znaków. Reszty tu nie widać.)\n\n",
            markdown.trim().chars().count()
        );
        assert!(details.starts_with(&note), "{name}: {}", left(details, 200));
        let after: String = details.chars().skip(note.chars().count()).collect();
        assert_eq!(
            after,
            format!("{}\n…", left(markdown.trim(), shown)),
            "{name}"
        );
        assert!(details.matches('\n').count() <= 45, "{name}");
    }
}

#[test]
fn a_declined_change_is_not_made() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Wyczyść stronę Dom");
    let clear = |id: &str| {
        call(
            id,
            "write_page",
            params([("name", vtext("Dom")), ("content", vtext("nic"))]),
        )
    };
    r = a.resume(&r, calling(vec![clear("c1")]));
    let question = r.value.clone();
    assert_eq!(t(&question, "kind"), "choose");
    assert!(
        t(&question, "prompt").contains("zastąpić"),
        "{}",
        t(&question, "prompt")
    );
    r = a.resume(&r, option(&r, 2));
    let result = at(&last_results(&r), 0);
    assert_eq!(t(&result, "content"), "The user declined this change.");
    assert!(result.get("isError").to_bool());
    // Cancelled (the dialog closed) is a no too.
    r = a.resume(&r, calling(vec![clear("c2")]));
    r = a.resume(&r, Variant::Null);
    assert!(at(&last_results(&r), 0).get("isError").to_bool());
    r = a.resume(&r, answering("Nie zmieniłem strony."));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(a.file("Dom.md"), sample("Dom.md"));
    assert_eq!(r.value.to_qstring(), "Nie zmieniłem strony.");
}

#[test]
fn yes_to_every_change_is_asked_once() {
    let a = open(SAMPLE_NOTES);
    let items =
        a.nb.host
            .borrow_mut()
            .query("type:tasks status:open", 5)
            .expect("the query runs")["items"]
            .to_list();
    let reference = t(&at(&items, 0), "ref");
    assert!(!reference.is_empty());
    let mut r = a.ask("Odhacz czynsz i zapisz w dzienniku, że zapłacony");
    r = a.resume(
        &r,
        calling(vec![call(
            "c1",
            "update_block",
            params([
                ("ref", vtext(&reference)),
                ("text", vtext("Zapłacić czynsz")),
                ("status", vtext("done")),
            ]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    assert!(
        t(&r.value, "prompt").contains("„Dom”"),
        "{}",
        t(&r.value, "prompt")
    );
    r = a.resume(&r, option(&r, 1)); // yes to every change
    assert_eq!(t(&r.value, "kind"), "ai");
    assert!(
        t(&at(&last_results(&r), 0), "content").starts_with("Changed; its ref is now"),
        "{}",
        t(&at(&last_results(&r), 0), "content")
    );
    assert_eq!(
        a.nb.line_of("Dom.md", 0),
        "- [x] Zapłacić czynsz 📅 2026-11-13 ✅ 2026-11-11"
    );
    // The next change is not asked again.
    r = a.resume(
        &r,
        calling(vec![call1(
            "c2",
            "append_to_journal",
            "markdown",
            "- Czynsz zapłacony",
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "ai");
    assert!(
        a.file("journals/2026-11-11.md")
            .contains("- Czynsz zapłacony")
    );
    // A stale ref is refused (its line changed): an error for the model, nothing written.
    r = a.resume(
        &r,
        calling(vec![call(
            "c3",
            "update_block",
            params([("ref", vtext(&reference)), ("text", vtext("Inaczej"))]),
        )]),
    );
    assert!(at(&last_results(&r), 0).get("isError").to_bool());
    assert!(!a.file("Dom.md").contains("Inaczej"));
    r = a.resume(&r, answering("Gotowe."));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "Gotowe.\n\n✏️ Zmienione: [[Dom]], [[2026-11-11]]"
    );
}

#[test]
fn a_tasks_status_alone_keeps_its_text() {
    // (name, update_block's input besides the ref, Dom.md's first line afterwards)
    let rows: Vec<(&str, VariantMap, &str)> = vec![
        // The status alone: the words, the date and the tag stay.
        (
            "status",
            params([("status", vtext("done"))]),
            "- [x] Zapłacić czynsz 📅 2026-11-13 #rachunki ✅ 2026-11-11",
        ),
        (
            "empty text",
            params([("text", vtext("  ")), ("status", vtext("doing"))]),
            "- [/] Zapłacić czynsz 📅 2026-11-13 #rachunki",
        ),
        // The line as a small model writes it: its checkbox is the status.
        (
            "checkbox in the text",
            params([("text", vtext("- [x] Zapłacić czynsz #rachunki"))]),
            "- [x] Zapłacić czynsz #rachunki 📅 2026-11-13 ✅ 2026-11-11",
        ),
        (
            "a status given wins",
            params([
                ("text", vtext("[x] Zapłacić czynsz #rachunki")),
                ("status", vtext("doing")),
            ]),
            "- [/] Zapłacić czynsz #rachunki 📅 2026-11-13",
        ),
        (
            "a marker in the text",
            params([("text", vtext("- Zapłacić czynsz w banku"))]),
            "- [ ] Zapłacić czynsz w banku 📅 2026-11-13",
        ),
    ];
    let dom = sample("Dom.md").replace("📅 2026-11-13", "📅 2026-11-13 #rachunki");
    for (name, mut input, line) in rows {
        let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
        notes.retain(|(p, _)| *p != "Dom.md");
        notes.push(("Dom.md", dom.as_str()));
        let a = open(&notes);
        let items =
            a.nb.host
                .borrow_mut()
                .query("type:tasks status:open", 5)
                .expect("the query runs")["items"]
                .to_list();
        let reference = t(&at(&items, 0), "ref");
        assert!(!reference.is_empty(), "{name}");
        input.insert("ref".into(), vtext(reference));
        let mut r = a.ask("Czynsz zapłacony");
        r = a.resume(&r, calling(vec![call("c1", "update_block", input)]));
        assert_eq!(t(&r.value, "kind"), "choose", "{name}");
        r = a.resume(&r, option(&r, 0));
        assert!(
            !at(&last_results(&r), 0).get("isError").to_bool(),
            "{name}: {}",
            t(&at(&last_results(&r), 0), "content")
        );
        assert_eq!(a.nb.line_of("Dom.md", 0), line, "{name}");
    }
}

#[test]
fn a_change_of_nothing_is_refused() {
    let a = open(SAMPLE_NOTES);
    let items =
        a.nb.host
            .borrow_mut()
            .query("type:tasks status:open", 5)
            .expect("the query runs")["items"]
            .to_list();
    let reference = t(&at(&items, 0), "ref");
    let mut r = a.ask("Zmień to");
    // Neither text nor status: an error for the model, no question to the user.
    r = a.resume(
        &r,
        calling(vec![call1("c1", "update_block", "ref", &reference)]),
    );
    assert_eq!(t(&r.value, "kind"), "ai");
    assert!(at(&last_results(&r), 0).get("isError").to_bool());
    assert!(
        t(&at(&last_results(&r), 0), "content").contains("Nothing to change"),
        "{}",
        t(&at(&last_results(&r), 0), "content")
    );
    // The status alone with a ref gone stale: refused before asking, nothing written.
    let stale = format!(
        "{}@00000000",
        reference.rsplit_once('@').map_or("", |(head, _)| head)
    );
    r = a.resume(
        &r,
        calling(vec![call(
            "c2",
            "update_block",
            params([("ref", vtext(stale)), ("status", vtext("done"))]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "ai");
    assert!(
        t(&at(&last_results(&r), 0), "content").starts_with("stale"),
        "{}",
        t(&at(&last_results(&r), 0), "content")
    );
    assert_eq!(a.file("Dom.md"), sample("Dom.md"));
    r = a.resume(&r, answering("Nic nie zmieniłam."));
    assert!(r.ok(), "{}", r.error);
}

#[test]
fn writes_an_extension() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Napisz polecenie, które policzy otwarte zadania");
    // The reference: its sections, one of them, a heading no section has.
    r = a.resume(
        &r,
        calling(vec![
            call("c1", "extension_reference", VariantMap::new()),
            call1("c2", "extension_reference", "section", "hooks"),
            call1("c3", "extension_reference", "section", "żółw"),
        ]),
    );
    let mut results = last_results(&r);
    assert_eq!(results.len(), 3);
    let sections = t(&results[0], "content");
    assert!(
        sections.contains("\n- Quick start\n") && sections.contains("\n  - Reading\n"),
        "{sections}"
    );
    // Also those after a line that starts with code in prose (```` ```luau ````): no fence.
    assert!(
        sections.contains("\n- Troubleshooting\n") && sections.contains("\n- Tests"),
        "{sections}"
    );
    let hooks = t(&results[1], "content");
    assert!(
        hooks.starts_with("## Hooks\n") && hooks.contains("brulion.on(\"change\""),
        "{}",
        left(&hooks, 200)
    );
    assert!(!hooks.contains("## Questions"));
    assert!(!results[1].get("isError").to_bool());
    assert!(results[2].get("isError").to_bool());
    // A check: the error names the page's line; nothing is asked, nothing written.
    let broken = "---\ntags: [rozszerzenie]\n---\nLiczy zadania.\n\n```luau\nlocal n = = 1\n```\n";
    r = a.resume(
        &r,
        calling(vec![call(
            "c4",
            "check_extension",
            params([("name", vtext("Licznik zadań")), ("content", vtext(broken))]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "ai");
    let mut result = at(&last_results(&r), 0);
    assert!(result.get("isError").to_bool());
    assert!(
        t(&result, "content").contains("line 7 of the page"),
        "{}",
        t(&result, "content")
    );
    // Code that does not load is never written; a page that is no extension is never replaced.
    r = a.resume(
        &r,
        calling(vec![
            call(
                "c5",
                "write_extension",
                params([("name", vtext("Licznik zadań")), ("content", vtext(broken))]),
            ),
            call(
                "c6",
                "write_extension",
                params([("name", vtext("Dom")), ("content", vtext(broken))]),
            ),
        ]),
    );
    assert_eq!(t(&r.value, "kind"), "ai");
    results = last_results(&r);
    assert!(t(&results[0], "content").starts_with("Not written."));
    assert!(t(&results[1], "content").contains("no extension"));
    assert_eq!(a.nb.on_disk("Rozszerzenia/Licznik zadań.md"), "<missing>");
    // Working code: checked, then written into Rozszerzenia/ with the user's yes.
    let page = "---\ntags: [rozszerzenie]\nopis: Liczy otwarte zadania.\n---\nLiczy zadania.\n\n```luau\nbrulion.command(\"policz\", function()\n    return `Otwarte: {brulion.query(\"type:tasks status:open\").total}`\nend, { label = \"Policz zadania\" })\n```\n";
    r = a.resume(
        &r,
        calling(vec![call(
            "c7",
            "write_extension",
            params([("name", vtext("Licznik zadań")), ("content", vtext(page))]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    let prompt = t(&r.value, "prompt");
    assert!(
        prompt.contains("rozszerzenie „Rozszerzenia/Licznik zadań”") && prompt.contains("Uruchom"),
        "{prompt}"
    );
    r = a.resume(&r, option(&r, 0));
    result = at(&last_results(&r), 0);
    assert!(!result.get("isError").to_bool());
    assert!(
        t(&result, "content").starts_with("Wrote the extension [[Rozszerzenia/Licznik zadań]].")
            && t(&result, "content").contains("command policz \"Policz zadania\""),
        "{}",
        t(&result, "content")
    );
    assert_eq!(a.file("Rozszerzenia/Licznik zadań.md"), page);
    r = a.resume(
        &r,
        answering("Napisałem [[Licznik zadań]]: naciśnij Uruchom na jego stronie."),
    );
    assert!(r.ok(), "{}", r.error);
    assert!(
        r.value
            .to_qstring()
            .ends_with("✏️ Zmienione: [[Rozszerzenia/Licznik zadań]]"),
        "{}",
        r.value.to_qstring()
    );
}

// The app's tools never reach a model on the device, whatever ctx.appTools says (the app sets it
// only for a provider on the network): the trained one gets its twelve, a small one its twelve too
// (eight only with its setting); a provider on the network that brulion.aiModel() names gets them
// with the notes' tools.
#[test]
fn the_apps_tools_never_on_the_device() {
    let rows = [
        (
            "Claude",
            model_map("anthropic", "claude-opus-5-5", false, false, false),
            19,
        ),
        ("trained", trained_model(), 12),
        ("small", small_model(), 12),
    ];
    for (name, model, tools) in rows {
        let a = open(SAMPLE_NOTES);
        a.set_model(model);
        let r = a.ask_with_app("Włącz ciemny motyw");
        let request = r.value.get("request");
        let names: Vec<String> = request
            .get("tools")
            .to_list()
            .iter()
            .map(|x| t(x, "name"))
            .collect();
        assert_eq!(names.len(), tools, "{name}");
        assert_eq!(
            names.contains(&"app_settings".to_string()),
            tools == 19,
            "{name}"
        );
        assert_eq!(
            names.contains(&"notify_user".to_string()),
            tools == 19,
            "{name}"
        );
        assert_eq!(
            t(&request, "system").contains("app_settings"),
            tools == 19,
            "{name}"
        );
    }
}

// The app's own tools: only with ctx.appTools (the app, its model on the network) — never for the
// model on the device, which gets the twelve tools and the system text it was trained on.
#[test]
fn the_apps_tools_only_where_the_app_asks() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Włącz ciemny motyw");
    let mut request = r.value.get("request");
    assert_eq!(request.get("tools").to_list().len(), 12);
    let system = t(&request, "system");
    assert!(!system.contains("app_settings"));
    // A model that calls one anyway: no such tool.
    r = a.resume(
        &r,
        calling(vec![call("c1", "app_settings", VariantMap::new())]),
    );
    assert!(at(&last_results(&r), 0).get("isError").to_bool());
    assert!(first_result(&r).starts_with("No tool named"));

    let a = open(SAMPLE_NOTES);
    r = a.ask_with_app("Włącz ciemny motyw");
    request = r.value.get("request");
    let tools = request.get("tools").to_list();
    assert_eq!(tools.len(), 19);
    let names: Vec<String> = tools.iter().map(|x| t(x, "name")).collect();
    assert_eq!(
        names[12..],
        [
            "app_settings",
            "change_setting",
            "app_commands",
            "run_app_command",
            "set_theme",
            "add_button",
            "notify_user"
        ]
    );
    // The rules say when; the notes' rules are the same text before them.
    assert!(t(&request, "system").starts_with(&system));
    assert!(t(&request, "system").contains("app_settings, potem change_setting"));
    // Both providers take them.
    let made = request_from(&request.to_map(), None).expect("a request ai::request_from takes");
    let claude = Settings {
        api_key: "k".into(),
        ..Settings::default()
    };
    http_request(&claude, &made, false).expect("Claude takes it");
    let own = Settings {
        provider: "openai".into(),
        model: "qwen3".into(),
        ..Settings::default()
    };
    http_request(&own, &made, false).expect("a compatible API takes it");
}

#[test]
fn changes_a_setting_with_the_users_yes() {
    let a = open(SAMPLE_NOTES);
    a.play_the_app();
    let mut r = a.ask_with_app("Włącz ciemny motyw i powiększ czcionkę");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "app_settings", "words", "theme")]),
    );
    let mut listed = first_result(&r);
    assert!(
        listed.contains(
            "theme = \"system\" — Theme (Appearance, choice); one of: system, light, dark"
        ),
        "{listed}"
    );
    assert!(!listed.contains("fontScale"));
    {
        let statuses = a.statuses();
        assert_eq!(
            statuses[statuses.len() - 2],
            "Przeglądam ustawienia aplikacji…"
        );
    }
    r = a.resume(
        &r,
        calling(vec![call("c2", "app_settings", VariantMap::new())]),
    );
    listed = first_result(&r);
    assert!(
        listed.contains("fontScale = 1 — Font size (Appearance, number); 0.8 … 1.5"),
        "{listed}"
    );
    assert!(
        listed.contains("journalsFolder = \"journals\" — Journal folder (Journal, path, the notebook's: every device of it)"),
        "{listed}"
    );
    // An option as the model wrote it (its letter case aside) — asked first, then set.
    r = a.resume(
        &r,
        calling(vec![call(
            "c3",
            "change_setting",
            params([("key", vtext("theme")), ("value", vtext("Dark"))]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    assert_eq!(
        t(&r.value, "prompt"),
        "AI chce zmienić ustawienie „Theme” z \"system\" na \"dark\""
    );
    assert!(a.app_calls.borrow().is_empty());
    r = a.resume(&r, option(&r, 0));
    assert_eq!(first_result(&r), "Changed theme (Theme) to \"dark\".");
    assert_eq!(a.app_calls.borrow().len(), 1);
    assert_eq!(t(&a.app_calls.borrow()[0].get("args"), "value"), "dark");
    // Not a value of it: refused before the user is asked; one it has already: nothing to do; one
    // the app refuses: its reason; a key that is none.
    let change = |id: &str, key: &str, value: &str| {
        call(
            id,
            "change_setting",
            params([("key", vtext(key)), ("value", vtext(value))]),
        )
    };
    r = a.resume(
        &r,
        calling(vec![
            change("c4", "theme", "sepia"),
            change("c5", "theme", "dark"),
            change("c6", "tema", "dark"),
        ]),
    );
    let results = last_results(&r);
    assert!(
        t(&results[0], "content").starts_with("Not changed: \"sepia\" is no value of theme"),
        "{}",
        t(&results[0], "content")
    );
    assert!(results[0].get("isError").to_bool());
    assert!(t(&results[1], "content").contains("already"));
    assert!(t(&results[2], "content").starts_with("No setting \"tema\""));
    assert_eq!(a.app_calls.borrow().len(), 1);
    // Out of its range: refused before the user is asked.
    r = a.resume(&r, calling(vec![change("c7", "fontScale", "2")]));
    assert_eq!(t(&r.value, "kind"), "ai");
    assert!(
        first_result(&r).starts_with("Not changed: 2 is outside fontScale"),
        "{}",
        first_result(&r)
    );
    // One the app refuses: its reason.
    a.app_values.borrow_mut().remove("journalsFolder");
    r = a.resume(
        &r,
        calling(vec![change("c9", "journalsFolder", "Dziennik")]),
    );
    r = a.resume(&r, option(&r, 0));
    assert!(
        first_result(&r).starts_with("Not changed: ")
            && first_result(&r).contains("no setting “journalsFolder”"),
        "{}",
        first_result(&r)
    );
    assert_eq!(a.app_calls.borrow().len(), 1);
    r = a.resume(&r, calling(vec![change("c8", "fontScale", "1.2")]));
    r = a.resume(&r, option(&r, 0));
    assert_eq!(first_result(&r), "Changed fontScale (Font size) to 1.2.");
    r = a.resume(&r, answering("Gotowe: ciemny motyw i większa czcionka."));
    assert!(r.ok(), "{}", r.error);
    // What it changed in the app, after the answer, in the notes' language.
    assert_eq!(
        r.value.to_qstring(),
        "Gotowe: ciemny motyw i większa czcionka.\n\n⚙️ W aplikacji: theme → \"dark\", fontScale → 1.2"
    );
    assert_eq!(a.file("Dom.md"), sample("Dom.md"));
}

#[test]
fn runs_a_command_of_the_app() {
    let a = open_on(SAMPLE_NOTES, date(2026, 11, 11), "en");
    a.play_the_app();
    let mut r = a.ask_with_app("Open the calendar");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "app_commands", "words", "calendar")]),
    );
    assert_eq!(first_result(&r), "go.calendar — Go to calendar [Ctrl+3]");
    // Its own commands are none of them.
    r = a.resume(
        &r,
        calling(vec![
            call1("c2", "app_commands", "words", "AI"),
            call1("c3", "run_app_command", "id", "ext.asystent.chat"),
        ]),
    );
    assert!(t(&at(&last_results(&r), 0), "content").starts_with("No command of the app matches"));
    assert!(at(&last_results(&r), 1).get("isError").to_bool());
    r = a.resume(
        &r,
        calling(vec![call1("c4", "run_app_command", "id", "go.calendar")]),
    );
    assert_eq!(
        t(&r.value, "prompt"),
        "The AI wants to run the app's command “Go to calendar”"
    );
    // Declined: not run.
    r = a.resume(&r, option(&r, 2));
    assert_eq!(first_result(&r), "The user declined this change.");
    assert!(a.app_calls.borrow().is_empty());
    r = a.resume(
        &r,
        calling(vec![call1("c5", "run_app_command", "id", "go.calendar")]),
    );
    r = a.resume(&r, option(&r, 0));
    assert_eq!(
        first_result(&r),
        "The command \"Go to calendar\" runs once this answer is written."
    );
    assert_eq!(a.app_calls.borrow().len(), 1);
    assert_eq!(t(&a.app_calls.borrow()[0], "operation"), "run");
    r = a.resume(&r, answering("The calendar opens."));
    assert_eq!(
        r.value.to_qstring(),
        "The calendar opens.\n\n⚙️ In the app: Go to calendar"
    );
}

#[test]
fn makes_a_theme_page() {
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push(("Motywy/Notatka.md", "- zwykła strona, nie motyw\n"));
    let a = open(&notes);
    a.play_the_app();
    let mut r = a.ask_with_app("Zrób mi motyw sepia z morskim akcentem");
    // A token that is none, a value out of range: refused with what is wrong, nothing written.
    r = a.resume(
        &r,
        calling(vec![
            call(
                "c1",
                "set_theme",
                params([
                    ("name", vtext("Sepia")),
                    ("tokens", vmap([("bgg", vtext("#f4ecd8"))])),
                ]),
            ),
            call(
                "c2",
                "set_theme",
                params([
                    ("name", vtext("Sepia")),
                    ("tokens", vmap([("radius", Variant::Int(99))])),
                ]),
            ),
            call1("c3", "set_theme", "name", "Sepia"),
        ]),
    );
    let results = last_results(&r);
    assert!(
        t(&results[0], "content").starts_with("Not written: ")
            && t(&results[0], "content").contains("bg"),
        "{}",
        t(&results[0], "content")
    );
    assert!(results[1].get("isError").to_bool());
    assert!(t(&results[2], "content").starts_with("No tokens given"));
    assert!(!a.nb.vault.borrow_mut().exists("Motywy/Sepia.md"));
    // The check took nothing of the app's theme with it.
    assert!(a.nb.engine.themes().is_empty());
    // A good one: asked, written as a theme page, picked for the notebook.
    r = a.resume(
        &r,
        calling(vec![call(
            "c4",
            "set_theme",
            params([
                ("name", vtext("Sepia")),
                ("description", vtext("Papier w jasnym, morski akcent.")),
                (
                    "tokens",
                    vmap([("accent", vtext("#1f8a80")), ("radius", Variant::Int(9))]),
                ),
                (
                    "light",
                    vmap([("bg", vtext("#f4ecd8")), ("fg", vtext("#3b2f20"))]),
                ),
                ("dark", vmap([("bg", vtext("#14110c"))])),
            ]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    assert!(t(&r.value, "prompt").starts_with("AI chce utworzyć motyw „Sepia”"));
    assert!(a.nb.engine.themes().is_empty());
    r = a.resume(&r, option(&r, 0));
    assert!(
        first_result(&r).starts_with("Wrote the theme [[Motywy/Sepia]] and picked it"),
        "{}",
        first_result(&r)
    );
    assert_eq!(
        a.file("Motywy/Sepia.md"),
        "---\ntags: [motyw]\n---\n\nPapier w jasnym, morski akcent.\n\n```theme\naccent: #1f8a80\nradius: 9\nlight:\n  bg: #f4ecd8\n  fg: #3b2f20\ndark:\n  bg: #14110c\n```\n"
    );
    assert_eq!(a.app_calls.borrow().len(), 1);
    assert_eq!(t(&a.app_calls.borrow()[0].get("args"), "key"), "themePage");
    assert_eq!(
        t(&a.app_calls.borrow()[0].get("args"), "value"),
        "Motywy/Sepia.md"
    );
    assert!(a.nb.engine.themes().is_empty());
    // A page of that name that is no theme is never replaced.
    r = a.resume(
        &r,
        calling(vec![call(
            "c5",
            "set_theme",
            params([
                ("name", vtext("Notatka")),
                ("tokens", vmap([("accent", vtext("#123456"))])),
            ]),
        )]),
    );
    assert!(first_result(&r).contains("no theme"));
    r = a.resume(&r, answering("Motyw Sepia gotowy."));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "Motyw Sepia gotowy.\n\n✏️ Zmienione: [[Motywy/Sepia]]\n\n⚙️ W aplikacji: themePage → Motywy/Sepia.md"
    );
}

#[test]
fn adds_a_button_as_an_extension() {
    let a = open(SAMPLE_NOTES);
    a.play_the_app();
    let mut r = a.ask_with_app("Dodaj przycisk do kalendarza w górnym pasku");
    r = a.resume(
        &r,
        calling(vec![
            call1("c1", "add_button", "label", "Kalendarz"),
            call(
                "c2",
                "add_button",
                params([
                    ("label", vtext("Kalendarz")),
                    ("command", vtext("go.kalendarz")),
                ]),
            ),
            call(
                "c3",
                "add_button",
                params([
                    ("label", vtext("Kalendarz")),
                    ("place", vtext("roof")),
                    ("command", vtext("go.calendar")),
                ]),
            ),
        ]),
    );
    let results = last_results(&r);
    assert!(t(&results[0], "content").starts_with("Give either the command"));
    assert!(t(&results[1], "content").starts_with("No command \"go.kalendarz\""));
    assert!(t(&results[2], "content").starts_with("No place \"roof\""));
    r = a.resume(
        &r,
        calling(vec![call(
            "c4",
            "add_button",
            params([
                ("label", vtext("Kalendarz „na teraz”")),
                ("icon", vtext("calendar")),
                ("command", vtext("go.calendar")),
            ]),
        )]),
    );
    assert_eq!(t(&r.value, "kind"), "choose");
    assert!(
        t(&r.value, "prompt").contains("Rozszerzenia/Przycisk – Kalendarz „na teraz”"),
        "{}",
        t(&r.value, "prompt")
    );
    r = a.resume(&r, option(&r, 0));
    assert!(
        first_result(&r).starts_with(
            "Wrote the extension [[Rozszerzenia/Przycisk – Kalendarz „na teraz”]] with the button."
        ),
        "{}",
        first_result(&r)
    );
    let path = "Rozszerzenia/Przycisk – Kalendarz „na teraz”";
    let page = a.file(&format!("{path}.md"));
    assert!(
        page.starts_with("---\ntags: [extension]\npermissions: [app]\n"),
        "{page}"
    );
    assert!(
        page.contains("```luau\nbrulion.app.contribute(\"toolbar\", { id = \"button\", label = \"Kalendarz „na teraz”\", icon = \"calendar\", run = \"go.calendar\" })\n```"),
        "{page}"
    );
    // The page it wrote is an extension that loads and contributes the button (once approved).
    let checked = brulion_extensions::sandbox::check_extension_page(
        a.nb.vault.clone(),
        a.nb.index.clone(),
        path,
        &page,
        &Options::default(),
        brulion_extensions::Limits::default(),
    );
    assert!(
        checked.get("ok").map(|v| v.to_bool()).unwrap_or(false),
        "{}",
        checked
            .get("error")
            .map(|v| v.to_qstring())
            .unwrap_or_default()
    );
    assert_eq!(
        checked
            .get("permissions")
            .map(|v| v.to_string_list())
            .unwrap_or_default(),
        vec!["app"]
    );
    assert!(a.app_calls.borrow().is_empty()); // (nothing of the app changed before Run)
    r = a.resume(
        &r,
        answering("Dodałem przycisk: naciśnij Uruchom na jego stronie."),
    );
    assert!(r.ok(), "{}", r.error);
}

// notify_user: brulion.notify, asked of nobody (it changes nothing) and no "In the app" line; the
// app's no is the result the model tells the user of, no failure; the same notification again is
// the same call. Without the app (on_notify unset) it is "not available here".
#[test]
fn notifies_the_user() {
    let a = open(SAMPLE_NOTES);
    a.play_the_app();
    let notified: Rc<RefCell<Vec<(String, brulion_extensions::NotifySpec)>>> =
        Rc::new(RefCell::new(Vec::new()));
    let answer: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    {
        let notified = notified.clone();
        let answer = answer.clone();
        a.nb.host.borrow_mut().on_notify = Some(Box::new(move |extension, spec| {
            notified
                .borrow_mut()
                .push((extension.to_string(), spec.clone()));
            let said = answer.borrow().clone();
            if said.is_empty() { Ok(()) } else { Err(said) }
        }));
    }
    let mut r = a.ask_with_app("Daj mi znać, gdy znajdziesz czynsz");
    let rent = |id: &str| {
        call(
            id,
            "notify_user",
            params([
                ("text", vtext("  Czynsz: zapłacić do piątku  ")),
                ("title", vtext("Czynsz")),
                ("page", vtext("[[Dom]]")),
            ]),
        )
    };
    r = a.resume(
        &r,
        calling(vec![rent("c1"), call1("c2", "notify_user", "text", " ")]),
    );
    assert_eq!(t(&r.value, "kind"), "ai"); // (no question asked)
    let mut results = last_results(&r);
    assert_eq!(t(&results[0], "content"), "Notified.");
    assert!(!results[0].get("isError").to_bool());
    assert!(results[1].get("isError").to_bool());
    assert_eq!(notified.borrow().len(), 1);
    assert_eq!(notified.borrow()[0].0, "asystent");
    assert_eq!(notified.borrow()[0].1.text, "Czynsz: zapłacić do piątku");
    assert_eq!(notified.borrow()[0].1.title, "Czynsz");
    assert_eq!(notified.borrow()[0].1.page, "Dom");
    {
        let statuses = a.statuses();
        assert_eq!(statuses[statuses.len() - 2], "Wysyłam powiadomienie…");
    }
    // The same again: not shown again. Refused by the app: its reason, for the user.
    *answer.borrow_mut() = "too many: at most 10 an hour".into();
    r = a.resume(
        &r,
        calling(vec![
            rent("c3"),
            call1("c4", "notify_user", "text", "Żółw je sałatę"),
        ]),
    );
    results = last_results(&r);
    assert!(
        t(&results[0], "content").starts_with("The same call as before"),
        "{}",
        t(&results[0], "content")
    );
    assert_eq!(
        t(&results[1], "content"),
        "Not notified: too many: at most 10 an hour."
    );
    assert!(!results[1].get("isError").to_bool());
    assert_eq!(notified.borrow().len(), 2);
    assert_eq!(notified.borrow()[1].1.title, "");
    r = a.resume(&r, answering("Czynsz jest do zapłacenia do piątku."));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "Czynsz jest do zapłacenia do piątku."); // (nothing changed in the app)
    assert!(a.app_calls.borrow().is_empty());

    // Without the app's handler: not available.
    let a = open_on(SAMPLE_NOTES, date(2026, 11, 11), "en");
    r = a.ask_with_app("Tell me when you find the rent");
    r = a.resume(
        &r,
        calling(vec![call1("c1", "notify_user", "text", "Rent")]),
    );
    assert_eq!(first_result(&r), "Not notified: not available here.");
    let statuses = a.statuses();
    assert_eq!(statuses[statuses.len() - 2], "Sending a notification…");
}

#[test]
fn looks_at_a_picture() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Ile zapłaciłem za mleko? Paragon jest w notatce Zakupy.");
    assert_eq!(r.status, Status::Suspended);
    assert!(t(&r.value.get("request"), "system").contains("look_at_picture"));
    // The model looks at the picture, named as the note embeds it: a request of its own — the
    // picture and the question, no tools, a short answer asked for.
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
    let mut look = r.value.get("request");
    assert_eq!(t(&look, "prompt"), "Ile kosztowało mleko?");
    assert_eq!(look.get("images").to_string_list(), vec!["paragon.jpg"]);
    assert!(!look.to_map().contains_key("tools"));
    assert!(!look.to_map().contains_key("messages"));
    assert_eq!(t(&look, "effort"), "low");
    // A request request_from takes, with the picture loaded by the app.
    let asked: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let loader = |name: &str| {
        asked.borrow_mut().push(name.to_string());
        Ok(brulion_ai::Image {
            data: b"JPEG".to_vec(),
            media_type: "image/jpeg".into(),
        })
    };
    let made = request_from(&look.to_map(), Some(&loader)).expect("a request request_from takes");
    assert_eq!(*asked.borrow(), vec!["paragon.jpg"]);
    assert_eq!(made.messages[0].images.len(), 1);

    // What the model saw is the tool's result, back in the conversation.
    r = a.resume(&r, answering("  Mleko 2% — 3,49 zł.\n"));
    assert_eq!(r.status, Status::Suspended);
    let mut results = last_results(&r);
    assert_eq!(results.len(), 1);
    assert_eq!(t(&results[0], "id"), "c1");
    assert_eq!(t(&results[0], "content"), "Mleko 2% — 3,49 zł.");
    assert!(!results[0].get("isError").to_bool());
    assert_eq!(r.value.get("request").get("tools").to_list().len(), 12);

    // No question: the default one, in the notes' language. A model that cannot see (the request
    // fails): the failure is the result, the conversation goes on.
    r = a.resume(
        &r,
        calling(vec![call1("c2", "look_at_picture", "name", "skan.png")]),
    );
    look = r.value.get("request");
    assert_eq!(
        t(&look, "prompt"),
        "Opisz krótko, co jest na tym obrazku, i przepisz widoczny na nim tekst."
    );
    assert_eq!(look.get("images").to_string_list(), vec!["skan.png"]);
    r = a.resume(
        &r,
        vmap([(
            "error",
            vtext("the picture \"skan.png\": no such picture in the notebook"),
        )]),
    );
    assert_eq!(r.status, Status::Suspended);
    results = last_results(&r);
    assert!(
        t(&results[0], "content").contains("no such picture in the notebook"),
        "{}",
        t(&results[0], "content")
    );
    assert!(results[0].get("isError").to_bool());
    // No name: no request at all. Nothing said about the picture: said so.
    r = a.resume(
        &r,
        calling(vec![call1("c3", "look_at_picture", "name", " ")]),
    );
    assert!(t(&last_results(&r)[0], "content").contains("name is needed"));
    r = a.resume(
        &r,
        calling(vec![call1("c4", "look_at_picture", "name", "paragon.jpg")]),
    );
    r = a.resume(&r, answering(" "));
    assert!(t(&last_results(&r)[0], "content").contains("said nothing"));

    r = a.resume(&r, answering("Mleko kosztowało 3,49 zł."));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "Mleko kosztowało 3,49 zł.");
    assert!(
        a.statuses()
            .contains(&"Oglądam obrazek „paragon.jpg”…".to_string())
    );
}

#[test]
fn unknown_tools_and_too_many_turns() {
    let a = open(SAMPLE_NOTES);
    let mut r = a.ask("Zrób coś");
    r = a.resume(
        &r,
        calling(vec![
            call("c1", "usun_wszystko", VariantMap::new()),
            call1("c2", "read_page", "name", "Brak"),
        ]),
    );
    let results = last_results(&r);
    assert_eq!(results.len(), 2);
    assert!(t(&results[0], "content").contains("No tool named"));
    assert!(results[0].get("isError").to_bool());
    assert!(results[1].get("isError").to_bool());
    // A model that never stops calling tools: sixteen turns, then the turn ends with a word about
    // it (in the notebook's language: it is written into the conversation).
    for turn in 2..=16 {
        if r.status != Status::Suspended {
            break;
        }
        r = a.resume(
            &r,
            calling(vec![call(
                &format!("c{turn}"),
                "list_pages",
                VariantMap::new(),
            )]),
        );
    }
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "_(AI nie skończyło po 16 krokach. Napisz, co dalej.)_"
    );
}

#[test]
fn a_conversation_goes_on() {
    let a = open(SAMPLE_NOTES);
    // The page it is about goes before the first message, read again each turn; the history as it
    // was, the new question last.
    let earlier = vec![
        vmap([
            ("role", vtext("user")),
            ("content", vtext("Co jest na tej stronie? ([[Dom]])")),
        ]),
        vmap([
            ("role", vtext("assistant")),
            ("content", vtext("Czynsz i żarówka.")),
        ]),
    ];
    let mut r = a.ask_in("A co z żółwiem?", "Dom", earlier, "");
    assert_eq!(r.status, Status::Suspended);
    let messages = r.value.get("request").get("messages").to_list();
    assert_eq!(messages.len(), 3);
    let first = t(&messages[0], "content");
    assert!(
        first.starts_with(&format!(
            "{TODAY_PL}Rozmowa dotyczy strony [[Dom]]:\n\n- [ ] Zapłacić czynsz"
        )),
        "{first}"
    );
    assert!(first.ends_with("---\n\nCo jest na tej stronie? ([[Dom]])"));
    assert_eq!(t(&messages[1], "role"), "assistant");
    assert_eq!(t(&messages[1], "content"), "Czynsz i żarówka.");
    assert_eq!(t(&messages[2], "content"), "A co z żółwiem?");
    r = a.resume(&r, answering("Je sałatę."));
    assert_eq!(r.value.to_qstring(), "Je sałatę.");

    // A page longer than what goes along: said once, after the first answer.
    let long = "- zażółć gęślą jaźń\n".repeat(2000);
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push(("Długa.md", long.as_str()));
    let a = open(&notes);
    r = a.ask_in("Streść", "Długa", Vec::new(), "");
    let sent = t(
        &at(&r.value.get("request").get("messages").to_list(), 0),
        "content",
    );
    assert!(sent.chars().count() < 31000);
    assert!(sent.contains("\n…"));
    r = a.resume(&r, answering("Powtarza się."));
    assert_eq!(
        r.value.to_qstring(),
        "Powtarza się.\n\n_(Strona [[Długa]] poszła do AI przycięta do 30000 znaków.)_"
    );
    r = a.ask_in(
        "Na pewno?",
        "Długa",
        vec![
            vmap([("role", vtext("user")), ("content", vtext("Streść"))]),
            vmap([
                ("role", vtext("assistant")),
                ("content", vtext("Powtarza się.")),
            ]),
        ],
        "",
    );
    r = a.resume(&r, answering("Tak."));
    assert_eq!(r.value.to_qstring(), "Tak.");
    // A model that says nothing.
    let asked = a.ask("Halo?");
    r = a.resume(&asked, answering("  "));
    assert_eq!(r.value.to_qstring(), "…");
}

#[test]
fn the_chat_is_no_palette_command() {
    let a = open(SAMPLE_NOTES);
    let commands = a.nb.engine.commands();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].name, "chat");
    assert!(!commands[0].palette);
    // Run by hand (a view's button, the command line): no conversation, said so, nothing asked.
    let r =
        a.nb.engine
            .run_command(ID, "chat", &params([("page", vtext("Dom"))]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "Z AI rozmawia się w czacie: ✨ → Nowa rozmowa."
    );
}
