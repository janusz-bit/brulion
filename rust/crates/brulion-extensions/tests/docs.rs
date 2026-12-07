//! The documentation of extensions keeps its word (`tst_extensions_docs.cpp`): every ```luau
//! example of docs/EXTENSIONS.md, docs/SYNTAX.md and the documentation notebook's pages
//! (src/app/shell/guide, every language) runs on a real notebook — a vault, its index and the
//! `NotebookHost`, the user and the model played by the test: it loads, its commands run (a chat
//! partner's in a turn of a conversation), its views draw and their actions work, its hooks fire —
//! and the references name every function of `brulion` and every hook event, in every language.
//!
//! An example is code as an extension page has it (statements that register commands, views and
//! hooks) or as the Luau console takes it (an expression, statements with a question): both run.
//! Errors name the documentation's own lines ("EXTENSIONS.md:412: …").

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use brulion_extensions::macros::{macro_view_from, variable_text_from};
use brulion_extensions::notebookhost::{AppFn, Options};
use brulion_extensions::{
    CallResult, Engine, Extension, Status, Variant, VariantExt, VariantMap, vmap, vtext,
};
use brulion_markdown::{MacroViewState, macro_arguments};
use common::nb::{Nb, options_at};
use jiff::civil::date;

const EXTENSION: &str = "docs";

/// A page of shared code (docs/EXTENSIONS.md "Shared code"): `tag` is its tag.
fn shared_helpers(tag: &str) -> String {
    format!(
        "---\ntags: [{tag}]\n---\n```luau\nlocal M = {{}}\n-- \"3 open tasks\", \"1 open task\"\nfunction M.count(n, one, many) return `{{n}} {{if n == 1 then one else many}}` end\n-- Names as a Markdown list of links.\nfunction M.bullets(names)\n    local lines = {{}}\n    for _, name in names do table.insert(lines, `- [[{{name}}]]`) end\n    return table.concat(lines, \"\\n\")\nend\nreturn M\n```\n"
    )
}

/// A notebook the examples find something in: projects (Polish and English tags), tasks with
/// dates, a reminder, tagged blocks with children and properties, counters, the pages the
/// examples name ("Tasks", "Zadania": pages of the documentation notebook), a week of daily notes.
fn sample_notes() -> Vec<(String, String)> {
    let notes: Vec<(&str, String)> = vec![
        (
            "Dom.md",
            "---\ntags: [projekt, project]\nstatus: aktywny\n---\n# Dom\n\n- [ ] Zapłacić czynsz 📅 2026-11-13 #dom\n- [/] Pomalować pokój ⏳ 2026-11-15\n- Żółw je sałatę w ogrodzie #pomysł #idea\n  - szczegół pierwszy\n".into(),
        ),
        (
            "Praca.md",
            "tags:: projekt, project\n\n- [ ] Raport kwartalny 📅 2026-11-20 ⏫\n- [ ] Zadzwonić do klienta ⏰ 2026-11-12 09:00\n- [x] Wysłać ofertę ✅ 2026-11-10\n".into(),
        ),
        (
            "Zakupy.md",
            "- [ ] mleko 📅 2026-11-12\n- [ ] chleb żytni\n- [x] masło ✅ 2026-11-10\n".into(),
        ),
        (
            "Książki.md",
            "- [[Lalka]] #książka #book\n  autor:: Bolesław Prus\n- [[Solaris]] #książka #book\n".into(),
        ),
        (
            "Liczniki.md",
            "- Szklanki wody 3 #licznik\n- Glasses of water 3 #counter\n".into(),
        ),
        (
            "Tasks.md",
            "# Tasks\n\nA task is a list item with a checkbox.\n\n- [ ] An example task\n  - a detail under it\n".into(),
        ),
        (
            "Zadania.md",
            "# Zadania\n\nZadanie to punkt listy z polem wyboru.\n\n- [ ] Przykładowe zadanie\n  - szczegół pod nim\n".into(),
        ),
        (
            "journals/2026-11-05.md",
            "- Deszcz od rana, czytanie w domu\n".into(),
        ),
        (
            "journals/2026-11-08.md",
            "- Wycieczka do lasu, grzyby i żółte liście\n- [x] Naprawić rower ✅ 2026-11-08\n".into(),
        ),
        (
            "journals/2026-11-10.md",
            "- Spotkanie z Anią ⏰ 2026-11-12 18:00\n- Pomysł na prezent #pomysł #idea\n".into(),
        ),
        (
            "journals/2026-11-11.md",
            "- Poranny spacer nad rzeką\n- [ ] Kupić bilety 📅 2026-11-14\n".into(),
        ),
        // The shared code the examples require (brulion.require), in both languages.
        ("Extensions/Shared helpers.md", shared_helpers("extension")),
        (
            "Rozszerzenia/Wspólne funkcje.md",
            shared_helpers("rozszerzenie"),
        ),
    ];
    notes.into_iter().map(|(p, c)| (p.to_string(), c)).collect()
}

struct Example {
    /// Relative to the source directory.
    file: String,
    /// The first code line, 1-based.
    line: usize,
    /// Padded with empty lines: its line numbers are the file's.
    code: String,
}

fn source_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn read_source(relative: &str) -> String {
    std::fs::read_to_string(source_dir().join(relative)).unwrap_or_default()
}

/// Every ```luau (or ```lua) block of the file, also one inside a ````markdown example.
fn examples_in(relative: &str) -> Vec<Example> {
    let opening = regex::Regex::new(r"(?i)^\s*(`{3,}|~{3,})\s*(?:luau|lua)\s*$")
        .expect("the opening pattern is valid");
    let text = read_source(relative);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some(m) = opening.captures(lines[i]) else {
            i += 1;
            continue;
        };
        let fence = m[1].to_string();
        let fence_char = fence.chars().next().unwrap_or('`');
        let mut body: Vec<&str> = Vec::new();
        let mut j = i + 1;
        while j < lines.len() {
            let t = lines[j].trim();
            if t.chars().count() >= fence.chars().count() && t.chars().all(|c| c == fence_char) {
                break;
            }
            body.push(lines[j]);
            j += 1;
        }
        out.push(Example {
            file: relative.to_string(),
            line: i + 2,
            code: format!("{}{}", "\n".repeat(i + 1), body.join("\n")),
        });
        i = j + 1;
    }
    out
}

/// The languages the documentation notebook is written in (src/app/shell/guide/<language>/).
const GUIDE_LANGUAGES: [&str; 3] = ["en", "pl", "de"];

/// The documentation's files with Luau in them: the developer documents and the documentation
/// notebook's pages of `language` ("" = every language).
fn documents(language: &str) -> Vec<String> {
    let mut out = Vec::new();
    if language.is_empty() {
        out.push("docs/EXTENSIONS.md".to_string());
        out.push("docs/SYNTAX.md".to_string());
    }
    for lang in GUIDE_LANGUAGES {
        if !language.is_empty() && lang != language {
            continue;
        }
        let folder = format!("src/app/shell/guide/{lang}");
        let mut pages: Vec<String> = std::fs::read_dir(source_dir().join(&folder))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|name| name.ends_with(".md"))
                    .map(|name| format!("{folder}/{name}"))
                    .collect()
            })
            .unwrap_or_default();
        pages.sort();
        out.extend(pages);
    }
    out
}

/// What a model would answer: a turn that calls every tool the request offers (its arguments made
/// from the tool's schema) until the conversation has their results, then a text.
fn model_reply(request: &VariantMap) -> Variant {
    let tools = request
        .get("tools")
        .map(Variant::to_list)
        .unwrap_or_default();
    let messages = request
        .get("messages")
        .map(Variant::to_list)
        .unwrap_or_default();
    let answered = messages.iter().any(|m| m.to_map().contains_key("results"));
    let mut reply = VariantMap::new();
    reply.insert("model".into(), vtext("test-model"));
    reply.insert("inputTokens".into(), Variant::Int(12));
    reply.insert("outputTokens".into(), Variant::Int(7));
    reply.insert("raw".into(), vtext("[]"));
    if tools.is_empty() || answered {
        reply.insert(
            "text".into(),
            vtext("Odpowiedź modelu.\n- punkt pierwszy\n- punkt drugi"),
        );
        reply.insert("stopReason".into(), vtext("end_turn"));
        return Variant::Map(reply);
    }
    let mut calls: Vec<Variant> = Vec::new();
    for t in &tools {
        let properties = t.get("input").get("properties").to_map();
        let mut input = VariantMap::new();
        for (key, property) in &properties {
            let kind = property.get("type").to_qstring();
            let choices = property.get("enum").to_list();
            let value = if let Some(first) = choices.first() {
                first.clone()
            } else if kind == "integer" || kind == "number" {
                Variant::Int(3)
            } else if kind == "boolean" {
                Variant::Bool(true)
            } else {
                vtext("mleko")
            };
            input.insert(key.clone(), value);
        }
        calls.push(vmap([
            ("id", vtext(format!("call-{}", calls.len() + 1))),
            ("name", t.get("name")),
            ("input", Variant::Map(input)),
        ]));
    }
    reply.insert("text".into(), vtext(""));
    reply.insert("stopReason".into(), vtext("tool_use"));
    reply.insert("toolCalls".into(), Variant::List(calls));
    Variant::Map(reply)
}

/// The nodes of a view's tree that call an action (button, check, stepper), one per action name.
fn collect_actions(node: &Variant, actions: &mut BTreeMap<String, VariantMap>) {
    let map = node.to_map();
    let action = map
        .get("action")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    if !action.is_empty() && !actions.contains_key(&action) {
        actions.insert(action, map);
    }
    for child in node.get("children").to_list() {
        collect_actions(&child, actions);
    }
}

fn map_of<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// What the examples made this test do, all of them together.
#[derive(Default)]
struct Totals {
    pages: usize,
    console: usize,
    commands: usize,
    views: usize,
    actions: usize,
    hooks: usize,
    questions: usize,
    model_requests: usize,
    macros: usize,
    variables: usize,
}

impl Totals {
    fn add(&mut self, part: &Totals) {
        self.pages += part.pages;
        self.console += part.console;
        self.commands += part.commands;
        self.views += part.views;
        self.actions += part.actions;
        self.hooks += part.hooks;
        self.questions += part.questions;
        self.model_requests += part.model_requests;
        self.macros += part.macros;
        self.variables += part.variables;
    }
}

struct Docs {
    nb: Nb,
    totals: Totals,
}

fn app_settings() -> VariantMap {
    let mut s = VariantMap::new();
    for (key, value) in [
        ("theme", vtext("system")),
        ("density", vtext("comfortable")),
        ("focusMode", Variant::Bool(false)),
        ("vim", Variant::Bool(false)),
        ("editorWidth", Variant::Int(680)),
        ("accent", vtext("coral")),
        ("readingMode", Variant::Bool(false)),
        ("editorFont", vtext("sans")),
        ("sourceMode", Variant::Bool(false)),
        ("lineSpacing", vtext("normal")),
        ("wordCount", Variant::Bool(true)),
        // the notebook's own (scope "notebook")
        ("journalsFolder", vtext("journals")),
        ("journalFileFormat", vtext("yyyy-MM-dd")),
        ("weekStartsOn", vtext("monday")),
        ("themePage", vtext("")),
    ] {
        s.insert(key.to_string(), value);
    }
    s
}

/// brulion.app: an app that shows the journal, knows a few commands and settings and takes every
/// change (docs/EXTENSIONS.md "The app (`brulion.app`)").
fn the_app() -> AppFn {
    let settings = Rc::new(RefCell::new(app_settings()));
    let notebook = [
        "journalsFolder",
        "journalFileFormat",
        "weekStartsOn",
        "themePage",
    ];
    Box::new(
        move |_extension, operation, args| -> Result<Variant, String> {
            match operation {
                "state" => Ok(vmap([
                    ("view", vtext("page")),
                    ("route", vmap([("view", vtext("page"))])),
                    ("page", vtext("Zakupy")),
                    ("path", vtext("Zakupy.md")),
                    ("sidePanel", Variant::Bool(false)),
                    ("platform", vtext("linux")),
                    ("touch", Variant::Bool(false)),
                    ("narrow", Variant::Bool(false)),
                    ("dark", Variant::Bool(true)),
                    ("width", Variant::Int(1280)),
                    ("height", Variant::Int(800)),
                    ("language", vtext("en")),
                    ("version", vtext("0.27.0")),
                ])),
                "commands" => Ok(Variant::List(vec![
                    vmap([("id", vtext("go.calendar")), ("title", vtext("Calendar"))]),
                    vmap([
                        ("id", vtext("theme.toggle")),
                        ("title", vtext("Toggle theme")),
                    ]),
                ])),
                "settings" => Ok(Variant::List(
                    settings
                        .borrow()
                        .iter()
                        .map(|(key, value)| {
                            let scope = if notebook.contains(&key.as_str()) {
                                "notebook"
                            } else {
                                "device"
                            };
                            vmap([
                                ("key", vtext(key)),
                                ("value", value.clone()),
                                ("scope", vtext(scope)),
                            ])
                        })
                        .collect(),
                )),
                "get" | "set" => {
                    let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                    if !settings.borrow().contains_key(&key) {
                        return Err(format!("no setting “{key}”"));
                    }
                    if operation == "set" {
                        let value = args.get("value").cloned().unwrap_or(Variant::Null);
                        settings.borrow_mut().insert(key, value);
                        return Ok(Variant::Null);
                    }
                    let value = settings.borrow()[&key].clone();
                    Ok(value)
                }
                _ => Ok(Variant::Null),
            }
        },
    )
}

fn failed(error: impl Into<String>) -> CallResult {
    CallResult {
        status: Status::Error,
        value: Variant::Null,
        error: error.into(),
        call: 0,
    }
}

impl Docs {
    /// A fresh notebook and engine, `source` loaded as the extension "docs" (every permission).
    fn open(source: &str, name: &str, language: &str) -> (Docs, CallResult) {
        let files = sample_notes();
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let nb = Nb::open(
            &files,
            Options {
                language: language.to_string(),
                ui_language: language.to_string(),
                update_index: true,
                ..options_at(date(2026, 11, 11).at(18, 30, 0, 0), false)
            },
        );
        nb.host.borrow_mut().on_app = Some(the_app());
        let mut extension = Extension::new(EXTENSION, source);
        extension.permissions = vec!["ai".into(), "app".into(), "write".into()];
        extension.name = name.to_string();
        let loaded = nb.engine.load(&extension);
        (
            Docs {
                nb,
                totals: Totals::default(),
            },
            loaded,
        )
    }

    fn engine(&self) -> &Engine {
        &self.nb.engine
    }

    /// Answers what a call waits for until it ends: a question as a user would (after a dozen
    /// answers: cancelled, so a command that asks in a loop ends), an AI request as a model.
    /// `may_ask`: a view and a hook never ask a question (a hook may ask the model).
    fn drive(&mut self, mut r: CallResult, may_ask: bool, may_ask_ai: bool) -> CallResult {
        let mut answers = 0;
        while r.status == Status::Suspended {
            let question = r.value.clone();
            let kind = question.get("kind").to_qstring();
            let allowed = if kind == "ai" { may_ask_ai } else { may_ask };
            if answers > 60 || !allowed {
                self.engine().cancel_call(r.call);
                return failed(format!("it waits for b.{kind} where nothing can answer"));
            }
            let cancel = answers >= 12;
            if kind == "ai" {
                self.totals.model_requests += 1;
            } else {
                self.totals.questions += 1;
            }
            let answer = if kind == "ai" {
                model_reply(&question.get("request").to_map())
            } else if kind == "ask" {
                vtext(if cancel { "" } else { "Mleko i chleb" })
            } else if kind == "choose" {
                let options = question.get("options").to_string_list();
                match options.first() {
                    Some(first) if !cancel => vtext(first),
                    _ => Variant::Null,
                }
            } else if kind == "form" && !cancel {
                let mut values = VariantMap::new();
                for f in question.get("fields").to_list() {
                    values.insert(f.get("key").to_qstring(), f.get("value"));
                }
                Variant::Map(values)
            } else {
                Variant::Null
            };
            r = self.engine().resume_call(r.call, &answer);
            answers += 1;
        }
        r
    }

    /// Runs everything the loaded example registered; "" when all of it worked.
    fn exercise(&mut self) -> String {
        let page = "Zakupy";
        let path = "Zakupy.md";
        for c in self.engine().commands() {
            let mut ctx = VariantMap::new();
            ctx.insert("page".into(), vtext(page));
            ctx.insert("selection".into(), vtext(""));
            if c.needs_block {
                let block = self.nb.host.borrow().block_at(path, 0);
                ctx.insert("block".into(), Variant::Map(block));
            }
            if c.chat {
                // A chat partner: a turn of a conversation, as the AI chat runs it.
                ctx.insert(
                    "messages".into(),
                    Variant::List(vec![vmap([
                        ("role", vtext("user")),
                        ("content", vtext("Ahoj, co słychać?")),
                    ])]),
                );
                ctx.insert("conversation".into(), vtext("AI/2026-11-11 Ahoj"));
                ctx.insert("omitted".into(), Variant::Int(0));
            }
            let started = self.engine().run_command(EXTENSION, &c.name, &ctx);
            let r = self.drive(started, true, true);
            if !r.ok() {
                return format!("command {}: {}", c.name, r.error);
            }
            self.totals.commands += 1;
        }
        for v in self.engine().views() {
            let started = self.engine().render(EXTENSION, &v.name, &VariantMap::new());
            let mut r = self.drive(started, false, false);
            if !r.ok() {
                return format!("view {}: {}", v.name, r.error);
            }
            if r.value.get("type").to_qstring().is_empty() {
                return format!("view {} returns no brulion.ui node", v.name);
            }
            let mut actions: BTreeMap<String, VariantMap> = BTreeMap::new();
            collect_actions(&r.value, &mut actions);
            for action in &v.actions {
                let Some(node) = actions.get(action) else {
                    continue; // nothing on screen calls it with this notebook
                };
                let mut args = node.get("args").map(Variant::to_map).unwrap_or_default();
                // What the control gives its action, as a user's change would (docs/EXTENSIONS.md
                // "Views").
                let kind = node
                    .get("type")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                let number =
                    |key: &str, fallback: f64| node.get(key).map_or(fallback, |n| n.to_f64());
                match kind.as_str() {
                    "stepper" => {
                        let value = number("value", 0.0) + number("step", 1.0);
                        args.insert("value".into(), Variant::Double(value));
                    }
                    "input" => {
                        args.insert("value".into(), vtext("Mleko i chleb"));
                    }
                    "select" => {
                        let first = node
                            .get("options")
                            .map(Variant::to_list)
                            .and_then(|o| o.first().cloned())
                            .unwrap_or(Variant::Null);
                        args.insert("value".into(), first);
                    }
                    "slider" => {
                        args.insert("value".into(), Variant::Double(number("max", 10.0)));
                    }
                    "date" => {
                        args.insert("value".into(), vtext("2026-11-20"));
                    }
                    "toggle" => {
                        let on = node.get("on").is_some_and(Variant::to_bool);
                        args.insert("value".into(), Variant::Bool(!on));
                    }
                    _ => {}
                }
                let started = self.engine().act(EXTENSION, &v.name, action, &args);
                r = self.drive(started, true, true);
                if !r.ok() {
                    return format!("view {}, action {action}: {}", v.name, r.error);
                }
                self.totals.actions += 1;
            }
            for key in actions.keys() {
                if !v.actions.contains(key) {
                    return format!(
                        "view {}: a node calls the action {key}, which the view does not have",
                        v.name
                    );
                }
            }
            let started = self.engine().render(EXTENSION, &v.name, &VariantMap::new());
            r = self.drive(started, false, false);
            if !r.ok() {
                return format!("view {} after its actions: {}", v.name, r.error);
            }
            self.totals.views += 1;
        }
        for h in self.engine().hooks("") {
            // Each event as the app gives it (docs/EXTENSIONS.md "Hooks").
            let event: VariantMap = match h.event.as_str() {
                "save" => map_of([("page", vtext(page)), ("path", vtext(path))]),
                "change" => map_of([
                    (
                        "pages",
                        Variant::StringList(vec![page.into(), "Dom".into()]),
                    ),
                    (
                        "paths",
                        Variant::StringList(vec![path.into(), "Dom.md".into()]),
                    ),
                    ("by", Variant::StringList(vec!["inne".into()])),
                    (
                        "sources",
                        Variant::StringList(vec!["app".into(), "extension".into()]),
                    ),
                ]),
                "task" => {
                    let mut event = self.nb.host.borrow().block_at(path, 0);
                    event.insert("task".into(), vtext("x"));
                    event.insert("previous".into(), vtext(" "));
                    event.insert("source".into(), vtext("app"));
                    event.insert("by".into(), vtext(""));
                    event
                }
                "journal" => map_of([
                    ("date", vtext("2026-11-11")),
                    ("page", vtext("2026-11-11")),
                    ("path", vtext("journals/2026-11-11.md")),
                    ("source", vtext("app")),
                    ("by", vtext("")),
                ]),
                "open" => map_of([("date", vtext("2026-11-11"))]),
                "day" => map_of([
                    ("date", vtext("2026-11-11")),
                    ("previous", vtext("2026-11-10")),
                ]),
                "timer" => map_of([("label", vtext("Focus")), ("seconds", Variant::Int(1500))]),
                "route" => map_of([
                    ("view", vtext("page")),
                    ("page", vtext(page)),
                    ("path", vtext(path)),
                    ("previous", vtext("journals")),
                ]),
                _ => VariantMap::new(),
            };
            let started = self.engine().run_hook(h.id, &event);
            let r = self.drive(started, false, true);
            if !r.ok() {
                return format!("hook {}: {}", h.event, r.error);
            }
            self.totals.hooks += 1;
        }
        // Macros and template variables, with the arguments their meta suggests, in a note.
        let ctx_of = |arguments: &str| -> VariantMap {
            map_of([
                (
                    "args",
                    Variant::List(macro_arguments(arguments).into_iter().map(vtext).collect()),
                ),
                ("text", vtext(arguments)),
                ("page", vtext(page)),
                ("path", vtext(path)),
                ("date", vtext("2026-11-20")),
                ("template", vtext("templates/Dzień.md")),
            ])
        };
        for m in self.engine().macros() {
            let r = self
                .engine()
                .run_macro(EXTENSION, &m.name, &ctx_of(&m.example), 2000);
            if !r.ok() {
                return format!("macro {}: {}", m.name, r.error);
            }
            let view = macro_view_from(&r.value, true);
            if view.state != MacroViewState::Ok {
                return format!("macro {}: {}", m.name, view.message);
            }
            self.totals.macros += 1;
        }
        for v in self.engine().variables() {
            let r = self
                .engine()
                .run_variable(EXTENSION, &v.name, &ctx_of(""), 2000);
            if !r.ok() {
                return format!("template variable {}: {}", v.name, r.error);
            }
            if variable_text_from(&r.value, true).is_none() {
                return format!("template variable {} returns no text", v.name);
            }
            self.totals.variables += 1;
        }
        String::new()
    }
}

#[test]
fn finds_the_examples() {
    // The documents are where the test looks for them, and each kind has examples.
    assert!(
        !read_source("docs/EXTENSIONS.md").is_empty(),
        "{}",
        source_dir().display()
    );
    assert!(examples_in("docs/EXTENSIONS.md").len() >= 10);
    assert!(!examples_in("docs/SYNTAX.md").is_empty());
    // A fence inside a ````markdown example counts; its line numbers are the file's.
    let syntax = examples_in("docs/SYNTAX.md");
    let text = read_source("docs/SYNTAX.md");
    let lines: Vec<&str> = text.split('\n').collect();
    for e in &syntax {
        let code: Vec<&str> = e.code.split('\n').collect();
        assert_eq!(
            code.get(e.line - 1).copied().unwrap_or(""),
            lines.get(e.line - 1).copied().unwrap_or(""),
            "{}:{}",
            e.file,
            e.line
        );
        let fence = lines.get(e.line - 2).copied().unwrap_or("").trim();
        assert!(fence.ends_with("lua") || fence.ends_with("luau"), "{fence}");
    }
}

#[test]
fn every_language_has_the_same_examples() {
    // The documentation notebook is written in each language (docs: "change the languages
    // together").
    let count = |language: &str| -> usize {
        documents(language)
            .iter()
            .map(|file| examples_in(file).len())
            .sum()
    };
    let english = count("en");
    assert!(english >= 10);
    for language in GUIDE_LANGUAGES {
        if language != "en" {
            assert_eq!(count(language), english, "{language}");
        }
    }
}

#[test]
fn every_example_runs() {
    let mut totals = Totals::default();
    let mut failures: Vec<String> = Vec::new();
    for file in documents("") {
        let name = file.rsplit('/').next().unwrap_or(&file).to_string();
        // A language's pages write notes in that language, as in a notebook of that language.
        let mut language = "en";
        for lang in GUIDE_LANGUAGES {
            if file.contains(&format!("/guide/{lang}/")) {
                language = lang;
            }
        }
        for e in examples_in(&file) {
            let label = format!("{}:{}", e.file, e.line);
            // As an extension page's code: it loads, and what it registered works.
            let (mut docs, loaded) = Docs::open(&e.code, &name, language);
            if loaded.ok() {
                let failure = docs.exercise();
                if failure.is_empty() {
                    docs.totals.pages += 1;
                } else {
                    failures.push(format!("{label}: {failure}"));
                }
                totals.add(&docs.totals);
                continue;
            }
            // Else as the console takes it: an expression, or statements that ask at once.
            let (mut docs, empty) = Docs::open("", &name, language);
            if !empty.ok() {
                failures.push(format!("{label}: {}", empty.error));
                continue;
            }
            let started = docs.engine().evaluate(EXTENSION, &e.code, &name);
            let r = docs.drive(started, true, true);
            if !r.ok() {
                failures.push(format!(
                    "{label}: as a page: {}\nin the console: {}",
                    loaded.error, r.error
                ));
                continue;
            }
            let failure = docs.exercise();
            if failure.is_empty() {
                docs.totals.console += 1;
            } else {
                failures.push(format!("{label}: {failure}"));
            }
            totals.add(&docs.totals);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Together the examples show every kind of thing at work, and the test above really did it: a
    // change that makes it find no code, or run none of it, fails here.
    let summary = format!(
        "{} examples as pages, {} in the console, {} commands, {} views, {} actions, {} hooks, {} questions, {} requests to a model, {} macros, {} template variables",
        totals.pages,
        totals.console,
        totals.commands,
        totals.views,
        totals.actions,
        totals.hooks,
        totals.questions,
        totals.model_requests,
        totals.macros,
        totals.variables
    );
    assert!(
        totals.commands >= 15
            && totals.views >= 5
            && totals.actions >= 3
            && totals.hooks >= 2
            && totals.questions >= 6
            && totals.model_requests >= 4
            && totals.macros >= 3
            && totals.variables >= 1,
        "{summary}"
    );
}

/// A function added to `brulion` (or to brulion.ui), or a new hook event, fails here until each
/// reference names it: `brulion.search`, `brulion.ui.chart`, "change".
#[test]
fn references_name_everything() {
    let files = [
        ("developer", "docs/EXTENSIONS.md"),
        ("en", "src/app/shell/guide/en/Extension API.md"),
        ("pl", "src/app/shell/guide/pl/API rozszerzeń.md"),
        ("de", "src/app/shell/guide/de/Erweiterungs-API.md"),
    ];
    let (docs, empty) = Docs::open("", "docs", "en");
    assert!(empty.ok(), "{}", empty.error);
    let names = docs.engine().evaluate(
        EXTENSION,
        r#"
            local names = { "print" }
            for name, value in brulion do
                if type(value) == "table" then
                    for inner in value do
                        table.insert(names, "brulion." .. name .. "." .. inner)
                    end
                else
                    table.insert(names, "brulion." .. name)
                end
            end
            table.sort(names)
            return names
        "#,
        "names",
    );
    assert!(names.ok(), "{}", names.error);
    let all = names.value.to_string_list();
    assert!(
        all.contains(&"brulion.replaceBlock".to_string())
            && all.contains(&"brulion.ui.stepper".to_string())
            && all.len() >= 40,
        "{}",
        all.join(" ")
    );
    for (which, file) in files {
        let content = read_source(file);
        assert!(!content.is_empty(), "{file}");
        let mut missing: Vec<String> = Vec::new();
        for name in &all {
            let mention = fancy_regex::Regex::new(&format!(
                "(?<![A-Za-z0-9_.]){}(?![A-Za-z0-9_])",
                fancy_regex::escape(name)
            ))
            .expect("the mention pattern is valid");
            if !mention.is_match(&content).unwrap_or(false) {
                missing.push(name.clone());
            }
        }
        for event in Engine::hook_events() {
            if !content.contains(&format!("\"{event}\"")) {
                missing.push(format!("the event \"{event}\""));
            }
        }
        assert!(
            missing.is_empty(),
            "{which}: {file} does not name: {}",
            missing.join(", ")
        );
    }
}
