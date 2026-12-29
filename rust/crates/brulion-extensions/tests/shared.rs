//! What the sample extensions met as walls of the API, and the extension's own corner of the
//! device (`tst_extensions_shared.cpp`; docs/EXTENSIONS.md "Shared code", "Settings", "Timers",
//! "Sandbox and limits"), on a real notebook: pages of one name in different folders as two paths,
//! code shared through `brulion.require` — each extension with its own copy running under its own
//! permissions, a cycle, a page that is no extension or not approved, a module that fails or
//! never ends —, settings declared, kept on the device and checked, timers with their own words,
//! what a question may show, and the diff an approval shows.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_extensions::notebookhost::{NotebookHost, Options, settings_store_key};
use brulion_extensions::pageextension::{DiffKind, code_diff, read_page_extension};
use brulion_extensions::share::required_names;
use brulion_extensions::{
    CallResult, Engine, Extension, Host, Limits, QuestionLimits, Status, TimerSpec, Variant,
    VariantExt, VariantMap, vmap, vtext,
};
use brulion_markdown::{VaultConfig, parse_note};
use brulion_util::strings::utf16_len;
use common::ctx;
use common::nb::{Nb, options_at};
use jiff::civil::date;
use jiff::tz::TimeZone;

const LIBRARY: &str = "---\ntags: [rozszerzenie]\n---\n# Wspólne funkcje\n\nPomocnicze funkcje dla innych rozszerzeń.\n\n```luau\nlocal M = {}\nlocal calls = 0\nfunction M.wielkie(s)\n    calls += 1\n    return string.rep(s, 2) .. \" (\" .. calls .. \")\"\nend\nfunction M.zapisz(strona, tekst)\n    return brulion.write(strona, tekst)\nend\nreturn M\n```\n";

const ROOMY: Limits = Limits {
    timeout_ms: 5000,
    memory_bytes: 64 << 20,
};

type Timers = Rc<RefCell<Vec<(String, TimerSpec)>>>;

/// A notebook with the options of these tests: its host refuses the pages in `refused`, and the
/// timers it was asked for are in `timers`.
struct Shared {
    nb: Nb,
    refused: Rc<RefCell<Vec<String>>>,
    timers: Timers,
}

fn options(dry_run: bool, refused: &Rc<RefCell<Vec<String>>>) -> Options {
    let refused = refused.clone();
    Options {
        update_index: true,
        module_allowed: Some(Rc::new(move |path: &str, _hash: &str, _content: &str| {
            if refused.borrow().iter().any(|p| p == path) {
                "waits for approval on this device".to_string()
            } else {
                String::new()
            }
        })),
        ..options_at(date(2026, 11, 14).at(10, 30, 0, 0), dry_run)
    }
}

fn open_refusing(notes: &[(&str, &str)], dry_run: bool, refused: &[&str]) -> Shared {
    let refused_list: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(
        refused.iter().map(|s| s.to_string()).collect(),
    ));
    let nb = Nb::open(notes, options(dry_run, &refused_list));
    let timers: Timers = Rc::new(RefCell::new(Vec::new()));
    let log = timers.clone();
    nb.host.borrow_mut().on_extension_timer = Some(Box::new(move |extension, spec| {
        log.borrow_mut().push((extension.to_string(), spec.clone()));
    }));
    Shared {
        nb,
        refused: refused_list,
        timers,
    }
}

fn open(notes: &[(&str, &str)]) -> Shared {
    open_refusing(notes, false, &[])
}

impl Shared {
    fn engine(&self) -> &Engine {
        &self.nb.engine
    }

    fn load_with(&self, id: &str, source: &str, permissions: &[&str]) -> CallResult {
        let mut e = Extension::new(id, source);
        e.permissions = permissions.iter().map(|s| s.to_string()).collect();
        self.engine().load(&e)
    }

    fn load(&self, id: &str, source: &str) -> CallResult {
        self.load_with(id, source, &["write"])
    }

    fn run(&self, id: &str, code: &str) -> CallResult {
        self.engine().evaluate(id, code, id)
    }

    /// A new host and engine over the same notebook (the app starting again).
    fn restart(&mut self) {
        let host = Rc::new(RefCell::new(NotebookHost::new(
            self.nb.vault.clone(),
            self.nb.index.clone(),
            options(false, &self.refused),
        )));
        let engine = Engine::new();
        engine
            .start(host.clone(), ROOMY)
            .expect("the engine starts");
        self.nb.host = host;
        self.nb.engine = engine;
    }
}

fn strings(v: &Variant) -> Vec<String> {
    v.to_string_list()
}

fn ms(r: &CallResult) -> String {
    format!("{:?} {}", r.status, r.error)
}

#[test]
fn pages_of_one_name_are_two_paths() {
    let s = open(&[
        (
            "Projekty/Dom.md",
            "tags:: projekt\n\n- [ ] Pomalować pokój\n",
        ),
        ("Archiwum/Dom.md", "tags:: projekt\n\n- [x] Stary dach\n"),
        ("Ogród.md", "- róże\n"),
    ]);
    assert!(s.load("t", "").ok());
    // Names: one "Dom". Paths: both, and each of them is a page for every function.
    assert_eq!(
        strings(&s.run("t", r#"brulion.pages({ tag = "projekt" })"#).value),
        vec!["Dom"]
    );
    let paths = s.run("t", r#"brulion.pages({ tag = "projekt", paths = true })"#);
    assert_eq!(
        strings(&paths.value),
        vec!["Archiwum/Dom.md", "Projekty/Dom.md"]
    );
    assert_eq!(
        s.run("t", "#brulion.pages({ paths = true })")
            .value
            .to_i64(),
        3
    );
    let read = s.run(
        "t",
        r#"local out = {}
for _, path in brulion.pages({ tag = "projekt", paths = true }) do
    for _, block in brulion.blocks({ page = path }) do
        if block.task then table.insert(out, brulion.page(path).path .. "=" .. block.plain) end
    end
end
return table.concat(out, "; ")"#,
    );
    assert!(read.ok(), "{}", read.error);
    assert_eq!(
        read.value.to_qstring(),
        "Archiwum/Dom.md=Stary dach; Projekty/Dom.md=Pomalować pokój"
    );
    assert!(
        s.run("t", r#"brulion.pages({ paths = "tak" })"#)
            .error
            .contains("brulion.pages: paths must be true or false")
    );
}

#[test]
fn code_shared() {
    let s = open(&[
        ("Rozszerzenia/Wspólne funkcje.md", LIBRARY),
        ("Dom.md", "- a\n"),
    ]);
    let user = "local w = brulion.require(\"Wspólne funkcje\")\nbrulion.command(\"krzycz\", function(ctx) return w.wielkie(\"żółw\") end)\n";
    assert!(s.load("pierwsze", user).ok());
    assert!(s.load_with("drugie", user, &[]).ok());
    // The library runs as an extension of its own too: what its top level returns is no result.
    let note = parse_note(
        "Rozszerzenia/Wspólne funkcje.md",
        LIBRARY,
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    let itself = s
        .engine()
        .load(&read_page_extension("Rozszerzenia/Wspólne funkcje.md", &note, LIBRARY).extension());
    assert!(itself.ok(), "{}", itself.error);
    // Each extension runs its own copy: the counter of one is not the other's.
    let shout = |id: &str| {
        s.engine()
            .run_command(id, "krzycz", &VariantMap::new())
            .value
            .to_qstring()
    };
    assert_eq!(shout("pierwsze"), "żółwżółw (1)");
    assert_eq!(shout("pierwsze"), "żółwżółw (2)");
    assert_eq!(shout("drugie"), "żółwżółw (1)");
    // Required again: the same table.
    assert_eq!(
        s.run(
            "pierwsze",
            r#"brulion.require("Wspólne funkcje") == brulion.require("Rozszerzenia/Wspólne funkcje")"#
        )
        .value,
        Variant::Bool(true)
    );
    assert_eq!(
        s.engine().modules_of("pierwsze"),
        vec!["Rozszerzenia/Wspólne funkcje.md"]
    );
    // The module writes with the requester's permissions, never its own page's.
    assert!(
        s.run(
            "pierwsze",
            r#"brulion.require("Wspólne funkcje").zapisz("Nowa", "- zapisane\n")"#
        )
        .ok()
    );
    assert!(s.nb.vault.borrow_mut().exists("Nowa.md"));
    let denied = s.run(
        "drugie",
        r#"brulion.require("Wspólne funkcje").zapisz("Inna", "x")"#,
    );
    assert!(
        denied
            .error
            .contains("brulion.write: permission denied: write"),
        "{}",
        denied.error
    );
    // The module's globals are its own, the requester's its own.
    assert!(
        s.load(
            "trzecie",
            "M = 5\nlocal w = brulion.require(\"Wspólne funkcje\")\nassert(M == 5)\n"
        )
        .ok()
    );
}

#[test]
fn require_refuses() {
    let rows: [(&str, &str, &str); 10] = [
        (
            "no page",
            r#"brulion.require("Nie ma")"#,
            "t:1: brulion.require: no page named “Nie ma”",
        ),
        (
            "no extension",
            r#"brulion.require("Dom")"#,
            "t:1: brulion.require: “Dom” is no extension page",
        ),
        (
            "no code",
            r#"brulion.require("Pusta")"#,
            "t:1: brulion.require: “Pusta” has no ```luau block",
        ),
        (
            "not approved",
            r#"brulion.require("Niezatwierdzona")"#,
            "t:1: brulion.require: “Niezatwierdzona” waits for approval on this device",
        ),
        (
            "a number",
            "brulion.require(5)",
            "t:1: brulion.require: argument 1 must be a page's name, not number",
        ),
        (
            "empty",
            r#"brulion.require("  ")"#,
            "t:1: brulion.require: the page's name is empty",
        ),
        (
            "a cycle",
            r#"brulion.require("Pierwsza")"#,
            "brulion.require: a cycle: Pierwsza → Druga → Pierwsza",
        ),
        (
            "its error",
            r#"brulion.require("Błędna")"#,
            "Błędna:6: attempt to index nil with 'pole'",
        ),
        (
            "its syntax",
            r#"brulion.require("Składnia")"#,
            "Składnia:7: Expected identifier",
        ),
        (
            "caught",
            "local ok, e = pcall(brulion.require, \"Nie ma\")\nerror(\"złapany: \" .. e, 0)",
            "złapany: brulion.require: no page named “Nie ma”",
        ),
    ];
    let page = |body: &str| format!("---\ntags: [extension]\n---\n```luau\n{body}\n```\n");
    for (name, code, error) in rows {
        let notes = [
            ("Dom.md", "- zwykła strona\n".to_string()),
            (
                "Pusta.md",
                "tags:: rozszerzenie\n\nTylko tekst.\n".to_string(),
            ),
            ("Niezatwierdzona.md", page("return {}")),
            ("Pierwsza.md", page(r#"return brulion.require("Druga")"#)),
            ("Druga.md", page(r#"return brulion.require("Pierwsza")"#)),
            ("Błędna.md", page("local t = nil\nreturn t.pole")),
            ("Składnia.md", page("return {")),
        ];
        let notes: Vec<(&str, &str)> = notes.iter().map(|(p, c)| (*p, c.as_str())).collect();
        let s = open_refusing(&notes, false, &["Niezatwierdzona.md"]);
        assert!(s.load("t", "").ok(), "{name}");
        let r = s.run("t", code);
        assert!(!r.ok(), "{name}");
        assert!(r.error.contains(error), "{name}: {}", r.error);
        // After any of them the engine and the module are usable: no half-required state stays.
        assert_eq!(s.run("t", "1 + 1").value.to_i64(), 2, "{name}");
        assert_eq!(
            s.run("t", code).error.contains("a cycle"),
            error.contains("a cycle"),
            "{name}"
        );
    }
}

#[test]
fn required_names_by_either_name() {
    // The pages a copy takes along: brulion.require and the old b.require, in either quotes.
    assert_eq!(
        required_names(
            "local a = brulion.require(\"Wspólne\")\nlocal c = b.require 'Ćwiczenia'\nlocal d = brulion . require('Wspólne')\nlocal e = nb.require(\"Nie\")"
        ),
        vec!["Wspólne", "Ćwiczenia"]
    );
}

#[test]
fn require_its_own_page() {
    let s = open(&[(
        "Rozszerzenia/Ja.md",
        "---\ntags: [extension]\n---\n```luau\nreturn {}\n```\n",
    )]);
    let r = s.load("ja", r#"brulion.require("Ja")"#);
    assert!(
        r.error
            .contains("brulion.require: “Ja” is the extension's own page"),
        "{}",
        r.error
    );
}

#[test]
fn a_module_never_ending_is_stopped() {
    // The time limit is no less for a module's code, and pcall around brulion.require catches none.
    let s = open(&[(
        "Pętla.md",
        "---\ntags: [extension]\n---\n```luau\nwhile true do end\n```\n",
    )]);
    s.engine().set_limits(Limits {
        timeout_ms: 200,
        memory_bytes: 64 << 20,
    }); // (the time limit is the subject here)
    let r = s.load(
        "t",
        "pcall(brulion.require, \"Pętla\")\nbrulion.command(\"x\", function() return 1 end)",
    );
    assert_eq!(r.status, Status::Timeout);
    s.engine().set_limits(ROOMY);
    assert!(
        s.load("t", "brulion.command(\"x\", function() return 1 end)")
            .ok()
    );
    assert_eq!(
        s.engine()
            .run_command("t", "x", &VariantMap::new())
            .value
            .to_i64(),
        1
    );
}

#[test]
fn require_nested_too_deep() {
    let depth = QuestionLimits::REQUIRE_DEPTH;
    let mut notes: Vec<(String, String)> = Vec::new();
    for i in 0..=depth + 1 {
        notes.push((
            format!("M{i}.md"),
            format!(
                "---\ntags: [extension]\n---\n```luau\nreturn brulion.require(\"M{}\")\n```\n",
                i + 1
            ),
        ));
    }
    notes.push((
        format!("M{}.md", depth + 2),
        "---\ntags: [extension]\n---\n```luau\nreturn 7\n```\n".to_string(),
    ));
    let files: Vec<(&str, &str)> = notes
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let s = open(&files);
    assert!(s.load("t", "").ok());
    let r = s.run("t", r#"brulion.require("M0")"#);
    assert!(
        r.error.contains("modules nested more than 16 deep"),
        "{}",
        r.error
    );
    assert_eq!(s.run("t", r#"brulion.require("M10")"#).value.to_i64(), 7);
}

const SETTINGS_DECLARED: &str = r#"local s = brulion.settings({
    { key = "przerwa", label = "Przerwa między seriami", value = 90, step = 15, unit = "s" },
    { key = "waluta", label = "Waluta", value = "zł", placeholder = "np. zł" },
    { key = "dzwiek", label = "Dźwięk na koniec", value = true },
    { key = "jednostka", label = "Jednostka", options = { "kg", "lb" } },
})
brulion.command("pokaz", function() return `{brulion.setting("przerwa")} {brulion.setting("waluta")} {tostring(brulion.setting("dzwiek"))} {brulion.setting("jednostka")}` end)
assert(type(s.przerwa) == "number" and type(s.jednostka) == "string")
"#;

fn set_setting(s: &Shared, extension: &str, key: &str, value: Variant) {
    s.nb.host
        .borrow_mut()
        .set_setting(extension, key, &value)
        .expect("the setting is stored");
}

#[test]
fn settings() {
    let mut s = open(&[("Dom.md", "- a\n")]);
    let loaded = s.load("silownia", SETTINGS_DECLARED);
    assert!(loaded.ok(), "{}", ms(&loaded));
    let fields = s.engine().settings_of("silownia");
    assert_eq!(fields.len(), 4);
    assert_eq!(fields[0].get("kind").to_qstring(), "number");
    assert_eq!(fields[1].get("kind").to_qstring(), "text");
    assert_eq!(fields[2].get("kind").to_qstring(), "toggle");
    assert_eq!(fields[3].get("kind").to_qstring(), "choice");
    assert_eq!(fields[3].get("value").to_qstring(), "kg");
    let show = |s: &Shared| {
        s.engine()
            .run_command("silownia", "pokaz", &VariantMap::new())
            .value
            .to_qstring()
    };
    assert_eq!(show(&s), "90 zł true kg");
    // Set by the extension itself, and by the app (the host, as Settings does).
    assert!(
        s.run("silownia", r#"brulion.setSetting("przerwa", 120)"#)
            .ok()
    );
    set_setting(&s, "silownia", "jednostka", vtext("lb"));
    assert_eq!(show(&s), "120 zł true lb");
    assert_eq!(
        s.engine().setting_values("silownia")["przerwa"].to_i64(),
        120
    );
    // Kept on the device: the notebook's device state, never a note.
    s.nb.vault.borrow_mut().store().flush();
    assert_eq!(
        s.nb.vault
            .borrow_mut()
            .store()
            .get(&settings_store_key("silownia"))
            .to_object()
            .value("przerwa")
            .to_int(),
        120
    );
    s.restart();
    let again = s.load("silownia", SETTINGS_DECLARED);
    assert!(again.ok(), "{}", again.error);
    assert_eq!(show(&s), "120 zł true lb");
    // A stored value that no longer fits its kind (a hand edit, another version): the default.
    set_setting(&s, "silownia", "przerwa", vtext("dużo"));
    set_setting(&s, "silownia", "jednostka", vtext("stone"));
    assert_eq!(show(&s), "90 zł true kg");
    // nil: back to the default; an undeclared key is kept as it is.
    assert!(
        s.run(
            "silownia",
            r#"brulion.setSetting("przerwa", nil); brulion.setSetting("ostatnie", "Przysiad")"#
        )
        .ok()
    );
    assert_eq!(
        s.run(
            "silownia",
            r#"brulion.setting("przerwa") .. brulion.setting("ostatnie")"#
        )
        .value
        .to_qstring(),
        "90Przysiad"
    );
    assert!(
        s.run("silownia", r#"brulion.setting("nie-ma") == nil"#)
            .value
            .to_bool()
    );
}

#[test]
fn settings_buttons_headings_and_bounds() {
    // A heading, a number within bounds, a text of several lines, a secret, and a button that
    // runs one of the extension's commands (declared further down: its top level may).
    let s = open(&[("Dom.md", "- a\n")]);
    let declare = r#"brulion.settings({
    { key = "o", kind = "heading", label = "Ogólne", description = "Co liczy lista" },
    { key = "cel", label = "Książki w roku", value = 12, min = 1, max = 50 },
    { key = "od", label = "Od", min = 3 },
    { key = "tagi", label = "Tagi", value = "książka\nlektura", multiline = true },
    { key = "token", label = "Token", value = "", secret = true },
    { key = "licz", kind = "button", label = "Policz", command = "licz", button = "Teraz",
      icon = "book-open", tone = "accent" },
})
brulion.command("licz", function() return `{brulion.setting("cel")} {brulion.setting("od")}` end)
"#;
    let loaded = s.load("lista", declare);
    assert!(loaded.ok(), "{}", loaded.error);
    let fields = s.engine().settings_of("lista");
    assert_eq!(fields.len(), 6);
    assert_eq!(fields[0].get("kind").to_qstring(), "heading");
    let goal = &fields[1];
    assert_eq!(goal.get("min").to_f64(), 1.0);
    assert_eq!(goal.get("max").to_f64(), 50.0);
    // Without a value, a number with a min starts at it.
    assert_eq!(fields[2].get("value").to_f64(), 3.0);
    assert!(fields[3].get("multiline").to_bool());
    assert!(fields[4].get("secret").to_bool());
    let button = &fields[5];
    assert_eq!(button.get("kind").to_qstring(), "button");
    assert_eq!(button.get("command").to_qstring(), "licz");
    assert_eq!(button.get("button").to_qstring(), "Teraz");
    assert_eq!(button.get("icon").to_qstring(), "book-open");
    assert_eq!(button.get("tone").to_qstring(), "accent");
    // A button and a heading have no value.
    let values = s.engine().setting_values("lista");
    assert!(!values.contains_key("licz") && !values.contains_key("o"));
    assert_eq!(values["cel"].to_i64(), 12);
    assert!(
        s.run("lista", r#"brulion.setting("licz") == nil"#)
            .value
            .to_bool()
    );
    assert_eq!(
        s.engine()
            .run_command("lista", "licz", &VariantMap::new())
            .value
            .to_qstring(),
        "12 3"
    );
    // Within its bounds: set from the code, and a stored value past one reads as the default.
    assert!(s.run("lista", r#"brulion.setSetting("cel", 50)"#).ok());
    assert_eq!(s.engine().setting_values("lista")["cel"].to_i64(), 50);
    let r = s.run("lista", r#"brulion.setSetting("cel", 51)"#);
    assert!(
        !r.ok() && r.error.contains("\"cel\" is a number from 1 to 50"),
        "{}",
        r.error
    );
    set_setting(&s, "lista", "cel", Variant::Int(0));
    assert_eq!(s.engine().setting_values("lista")["cel"].to_i64(), 12);
    let r = s.run("lista", r#"brulion.setSetting("licz", 1)"#);
    assert!(
        !r.ok() && r.error.contains("\"licz\" is a button: it has no value"),
        "{}",
        r.error
    );
    // The old, short name of the API is the same table.
    assert!(
        s.run("lista", r#"b == brulion and b.setting("cel") == 12"#)
            .value
            .to_bool()
    );
}

#[test]
fn settings_refused() {
    let rows: [(&str, &str, &str); 23] = [
        (
            "not a list",
            r#"brulion.settings("przerwa")"#,
            "brulion.settings: argument 1 must be a list of settings",
        ),
        (
            "a record",
            r#"brulion.settings({ key = "a" })"#,
            "brulion.settings: argument 1 must be a list of settings",
        ),
        (
            "no key",
            r#"brulion.settings({ { label = "A" } })"#,
            "setting 1 needs a key",
        ),
        (
            "bad key",
            r#"brulion.settings({ { key = "mój klucz" } })"#,
            "setting 1 needs a key",
        ),
        (
            "twice",
            r#"brulion.settings({ { key = "a" }, { key = "a" } })"#,
            "the key \"a\" is there twice",
        ),
        (
            "kind",
            r#"brulion.settings({ { key = "a", kind = "kolor" } })"#,
            "kind is \"number\"",
        ),
        (
            "number",
            r#"brulion.settings({ { key = "a", kind = "number", value = "5" } })"#,
            "its value must be a number",
        ),
        (
            "choice",
            r#"brulion.settings({ { key = "a", options = { "x" }, value = "y" } })"#,
            "must be one of its options",
        ),
        (
            "no options",
            r#"brulion.settings({ { key = "a", kind = "choice" } })"#,
            "needs 1 to 50 options",
        ),
        (
            "button: no command",
            r#"brulion.settings({ { key = "b", kind = "button" } })"#,
            "a button needs the name of one of the extension's commands",
        ),
        (
            "button: not a command",
            r#"brulion.settings({ { key = "b", kind = "button", command = "nie-ma" } })"#,
            "runs \"nie-ma\", which is no command of this extension",
        ),
        (
            "button: icon",
            "brulion.command(\"c\", function() end)\nbrulion.settings({ { key = \"b\", kind = \"button\", command = \"c\", icon = \"<b>\" } })",
            "icon names one of the app's icons",
        ),
        (
            "button: tone",
            "brulion.command(\"c\", function() end)\nbrulion.settings({ { key = \"b\", kind = \"button\", command = \"c\", tone = \"pink\" } })",
            "tone is \"accent\" or \"danger\"",
        ),
        (
            "min over max",
            r#"brulion.settings({ { key = "a", value = 5, min = 10, max = 1 } })"#,
            "min is more than max",
        ),
        (
            "value out of bounds",
            r#"brulion.settings({ { key = "a", value = 50, min = 1, max = 10 } })"#,
            "its value must be between min and max",
        ),
        (
            "min a text",
            r#"brulion.settings({ { key = "a", value = 5, min = "1" } })"#,
            "min must be a number",
        ),
        (
            "multiline a text",
            r#"brulion.settings({ { key = "a", value = "", multiline = "tak" } })"#,
            "multiline and secret are true or false",
        ),
        (
            "secret of lines",
            r#"brulion.settings({ { key = "a", value = "", multiline = true, secret = true } })"#,
            "a secret is one line",
        ),
        (
            "too many",
            "local f = {}\nfor i = 1, 33 do f[i] = { key = \"k\" .. i } end\nbrulion.settings(f)",
            "at most 32 settings",
        ),
        (
            "set: kind",
            "brulion.settings({ { key = \"a\", value = 1 } })\nbrulion.setSetting(\"a\", \"x\")",
            "brulion.setSetting: \"a\" is a number",
        ),
        ("set: table", r#"brulion.setSetting("a", {})"#, "not table"),
        (
            "set: long",
            r#"brulion.setSetting("a", string.rep("ż", 4001))"#,
            "at most 4000 characters",
        ),
        (
            "set: key",
            r#"brulion.setSetting("", 1)"#,
            "a key is letters",
        ),
    ];
    let more: [(&str, &str, &str); 2] = [
        (
            "set: nan",
            r#"brulion.setSetting("a", 0/0)"#,
            "the number is none",
        ),
        (
            "full",
            "for i = 1, 40 do brulion.setSetting(\"k\" .. i, string.rep(\"x\", 3000)) end",
            "the extension's settings are full (64 KB)",
        ),
    ];
    for (name, code, error) in rows.into_iter().chain(more) {
        let s = open(&[]);
        assert!(s.load("t", "").ok(), "{name}");
        let r = s.run("t", code);
        assert!(!r.ok() && r.error.contains(error), "{name}: {}", r.error);
    }
}

#[test]
fn settings_of_a_dry_run() {
    // `brulion-cli extension run` changes nothing on the device.
    let s = open_refusing(&[], true, &[]);
    assert!(s.load("t", "").ok());
    assert!(s.run("t", r#"brulion.setSetting("a", 5)"#).ok());
    assert_eq!(s.run("t", r#"brulion.setting("a")"#).value.to_i64(), 5);
    assert!(
        s.nb.vault
            .borrow_mut()
            .store()
            .get(&settings_store_key("t"))
            .is_undefined()
    );
}

#[test]
fn timers() {
    let s = open(&[]);
    assert!(s.load("herbata", "").ok());
    assert!(
        s.run(
            "herbata",
            r#"brulion.timer(180, { label = "Herbata", message = "Herbata gotowa — wyjmij torebkę." })"#
        )
        .ok()
    );
    assert!(s.run("herbata", r#"brulion.timer(60, "Jajko")"#).ok());
    assert!(
        s.run(
            "herbata",
            r#"brulion.timer(5, { label = string.rep("ą", 500), message = string.rep("\n wiersz", 200) })"#
        )
        .ok()
    );
    assert!(s.run("herbata", "brulion.stopTimer()").ok());
    let timers = s.timers.borrow();
    assert_eq!(timers.len(), 4);
    assert_eq!(timers[0].0, "herbata");
    assert_eq!(timers[0].1.seconds, 180);
    assert_eq!(timers[0].1.label, "Herbata");
    assert_eq!(timers[0].1.message, "Herbata gotowa — wyjmij torebkę.");
    assert_eq!(timers[1].1.label, "Jajko");
    assert!(timers[1].1.message.is_empty());
    assert_eq!(utf16_len(&timers[2].1.label), QuestionLimits::TIMER_LABEL);
    assert!(timers[2].1.label.ends_with('…'));
    assert!(utf16_len(&timers[2].1.message) <= QuestionLimits::TIMER_MESSAGE);
    assert!(!timers[2].1.message.contains('\n'));
    assert_eq!(timers[3].1.seconds, 0); // stopped
    drop(timers);
    assert!(
        s.run("herbata", "brulion.timer(10, { label = 5 })")
            .error
            .contains("brulion.timer: label must be a text")
    );
    assert!(
        s.run("herbata", "brulion.timer(0)")
            .error
            .contains("between 1 and 86400")
    );
}

#[test]
fn questions_have_limits() {
    let s = open(&[]);
    assert!(
        s.load(
            "t",
            r#"brulion.command("duze", function() return brulion.ask("Tytuł\n" .. string.rep("ż", 1000000)) end)
brulion.command("wiersze", function() return brulion.ask("Tytuł\n" .. string.rep("wiersz\n", 1000)) end)
brulion.command("tytul", function() return brulion.ask(string.rep("T", 5000)) end)
brulion.command("lista", function(ctx) local o = {}
    for i = 1, ctx.args.n do o[i] = "opcja " .. i end
    return brulion.choose("Która?", o) end)
brulion.command("dluga", function() return brulion.choose("Która?", { "a", string.rep("b", 501) }) end)
brulion.command("liczby", function() return brulion.choose("Ile?", { 1, 2.5 }) end)
brulion.command("tabela", function() return brulion.choose("Która?", { {} }) end)
brulion.command("pola", function(ctx) local f = {}
    for i = 1, ctx.args.n do f[i] = { key = "k" .. i, label = string.rep("ł", 300), value = 1 } end
    return brulion.form("Formularz", f) end)
"#
        )
        .ok()
    );
    let engine = s.engine();
    let n = |count: i64| ctx([("args", vmap([("n", Variant::Int(count))]))]);
    let mut r = engine.run_command("t", "duze", &VariantMap::new());
    assert_eq!(r.status, Status::Suspended);
    let mut prompt = r.value.get("prompt").to_qstring();
    assert!(
        utf16_len(&prompt) <= QuestionLimits::TITLE + QuestionLimits::TEXT + 3,
        "{}",
        utf16_len(&prompt)
    );
    assert!(prompt.starts_with("Tytuł\nżżż") && prompt.ends_with('…'));
    engine.cancel_call(r.call);
    r = engine.run_command("t", "wiersze", &VariantMap::new());
    prompt = r.value.get("prompt").to_qstring();
    assert_eq!(prompt.matches('\n').count(), QuestionLimits::LINES + 1);
    assert!(prompt.ends_with("\n…"));
    engine.cancel_call(r.call);
    r = engine.run_command("t", "tytul", &VariantMap::new());
    assert_eq!(
        utf16_len(&r.value.get("prompt").to_qstring()),
        QuestionLimits::TITLE
    );
    engine.cancel_call(r.call);
    // Up to 500 options; more, or one too long, is the script's error.
    r = engine.run_command("t", "lista", &n(500));
    assert_eq!(strings(&r.value.get("options")).len(), 500);
    assert_eq!(
        engine
            .resume_call(r.call, &vtext("opcja 500"))
            .value
            .to_qstring(),
        "opcja 500"
    );
    r = engine.run_command("t", "lista", &n(5000));
    assert!(
        r.error.contains("brulion.choose: at most 500 options"),
        "{}",
        r.error
    );
    r = engine.run_command("t", "dluga", &VariantMap::new());
    assert!(
        r.error
            .contains("brulion.choose: option 2 is longer than 500 characters"),
        "{}",
        r.error
    );
    r = engine.run_command("t", "liczby", &VariantMap::new());
    assert_eq!(strings(&r.value.get("options")), vec!["1", "2.5"]);
    engine.cancel_call(r.call);
    assert!(
        engine
            .run_command("t", "tabela", &VariantMap::new())
            .error
            .contains("brulion.choose: option 1 is not a string")
    );
    r = engine.run_command("t", "pola", &n(50));
    let fields = r.value.get("fields").to_list();
    assert_eq!(fields.len(), 50);
    assert_eq!(
        utf16_len(&fields[0].get("label").to_qstring()),
        QuestionLimits::LABEL
    );
    engine.cancel_call(r.call);
    r = engine.run_command("t", "pola", &n(51));
    assert!(r.error.contains("brulion.form: at most 50 fields"));
}

fn shown(before: &str, after: &str) -> String {
    code_diff(before, after, 3)
        .iter()
        .map(|l| match l.kind {
            DiffKind::Same => format!(" {} {}", l.line, l.text),
            DiffKind::Added => format!("+{} {}", l.line, l.text),
            DiffKind::Removed => format!("-{} {}", l.line, l.text),
            DiffKind::Skipped => format!("…{}", l.count),
        })
        .collect::<Vec<_>>()
        .join("|")
}

#[test]
fn code_diff_of_an_approval() {
    let rows = [
        ("new", "", "a\nb", "+1 a|+2 b"),
        (
            "one line changed",
            "a\nb\nc",
            "a\nB\nc",
            " 1 a|-2 b|+2 B| 3 c",
        ),
        (
            "context",
            "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12",
            "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\nzmiana",
            "…8| 9 9| 10 10| 11 11|-12 12|+12 zmiana",
        ),
        ("same", "a\nb", "a\nb\n", "…2"),
        ("CRLF", "a\r\nb\r\n", "a\nb\nc", " 1 a| 2 b|+3 c"),
        ("removed", "x\nżółw\ny", "x\ny", " 1 x|-2 żółw| 2 y"),
    ];
    for (name, before, after, expected) in rows {
        assert_eq!(shown(before, after), expected, "{name}");
    }
}

#[test]
fn code_diff_of_a_long_code() {
    // Two codes of 20 000 different lines: the budget ends the search, every line still shown.
    let mut a = String::new();
    let mut b = String::new();
    for i in 0..20000 {
        a.push_str(&format!("local a{i} = {i}\n"));
        b.push_str(&format!("local b{i} = {i}\n"));
    }
    let started = std::time::Instant::now();
    let lines = code_diff(&a, &b, 3);
    assert_eq!(lines.len(), 40000);
    assert!(started.elapsed().as_millis() < 30_000);
}

#[test]
fn module_uses_fresh_parsed_note_when_disk_changes_without_index_refresh() {
    let seen: Rc<RefCell<Vec<(String, String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_cb = seen.clone();
    let mut opts = options_at(date(2026, 11, 14).at(10, 30, 0, 0), false);
    opts.module_allowed = Some(Rc::new(move |path: &str, hash: &str, content: &str| {
        seen_cb
            .borrow_mut()
            .push((path.to_string(), hash.to_string(), content.to_string()));
        String::new()
    }));

    let mod_path = "Biblioteka żółć.md";
    let v1 = "---\ntags: [extension]\n---\n\n```luau\nreturn { v = \"v1\" }\n```\n";
    let v2_with_write = "---\ntags: [extension]\npermissions: [write]\n---\n\n```luau\nreturn { v = \"v1\" }\n```\n";
    let v3_not_ext = "---\ntags: [notatka]\n---\n\n```luau\nreturn { v = \"v3\" }\n```\n";

    let nb = Nb::open(&[(mod_path, v1)], opts);
    let mut ext = Extension::new("caller", "");
    ext.permissions = vec!["write".into()];
    assert!(nb.engine.load(&ext).ok());

    // Overwrite on disk (MemFs) adding `permissions: [write]` without refreshing `index`.
    assert!(nb.fs.write_file(
        &format!("{}/{mod_path}", common::nb::ROOT),
        v2_with_write.as_bytes(),
        None,
    ));
    let r = nb.engine.evaluate(
        "caller",
        r#"return brulion.require("Biblioteka żółć").v"#,
        "caller",
    );
    assert!(r.ok(), "{}", r.error);

    let expected_note = parse_note(
        mod_path,
        v2_with_write,
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    let expected_hash = read_page_extension(mod_path, &expected_note, v2_with_write).hash;
    let recorded = seen.borrow();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].0, mod_path);
    assert_eq!(
        recorded[0].1, expected_hash,
        "module_allowed must receive hash computed from fresh disk frontmatter/permissions, not stale index"
    );
    assert_eq!(
        recorded[0].2, v2_with_write,
        "module_allowed must receive the exact loaded disk content"
    );
    drop(recorded);

    // Overwrite on disk removing `tags: [extension]` without refreshing `index`.
    assert!(nb.fs.write_file(
        &format!("{}/{mod_path}", common::nb::ROOT),
        v3_not_ext.as_bytes(),
        None,
    ));
    let mut ext2 = Extension::new("caller2", "");
    ext2.permissions = vec!["write".into()];
    assert!(nb.engine.load(&ext2).ok());
    let r2 = nb.engine.evaluate(
        "caller2",
        r#"return brulion.require("Biblioteka żółć").v"#,
        "caller2",
    );
    assert!(
        !r2.ok() && r2.error.contains("is no extension page"),
        "note that is no longer an extension on disk must be refused, got: {:?}",
        r2
    );
}

#[test]
fn module_reads_disk_once_and_gates_dry_run_rewrites() {
    use std::io::Read;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use brulion_index::VaultIndex;
    use brulion_vault::{CreateError, FsWriter, MemFs, Meta, Replaced, Vault, VaultFs};

    struct CountingFs {
        inner: MemFs,
        target_abs: String,
        reads: Arc<AtomicUsize>,
    }

    impl VaultFs for CountingFs {
        fn metadata(&self, path: &str) -> Option<Meta> {
            self.inner.metadata(path)
        }
        fn canonical_path(&self, path: &str) -> Option<String> {
            self.inner.canonical_path(path)
        }
        fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
            self.inner.read_dir(path)
        }
        fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
            if path == self.target_abs {
                self.reads.fetch_add(1, Ordering::SeqCst);
            }
            self.inner.read(path, limit)
        }
        fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
            self.inner.open_read(path)
        }
        fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
            self.inner.create_new(path)
        }
        fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
            self.inner.create_truncate(path)
        }
        fn sync_file(&self, path: &str) -> Result<(), String> {
            self.inner.sync_file(path)
        }
        fn copy_permissions(&self, from: &str, to: &str) {
            self.inner.copy_permissions(from, to);
        }
        fn rename(&self, from: &str, to: &str) -> bool {
            self.inner.rename(from, to)
        }
        fn replace(&self, from: &str, to: &str) -> Replaced {
            self.inner.replace(from, to)
        }
        fn remove_file(&self, path: &str) -> bool {
            self.inner.remove_file(path)
        }
        fn remove_dir(&self, path: &str) -> bool {
            self.inner.remove_dir(path)
        }
        fn remove_dir_all(&self, path: &str) -> bool {
            self.inner.remove_dir_all(path)
        }
        fn create_dir(&self, path: &str) -> bool {
            self.inner.create_dir(path)
        }
        fn create_dir_all(&self, path: &str) -> bool {
            self.inner.create_dir_all(path)
        }
        fn storage_id(&self, path: &str) -> String {
            self.inner.storage_id(path)
        }
        fn monotonic_ns(&self) -> u64 {
            self.inner.monotonic_ns()
        }
        fn sleep_ms(&self, ms: u64) {
            self.inner.sleep_ms(ms);
        }
    }

    let mod_path = "Biblioteka żółć.md";
    let mod_abs = format!("{}/{mod_path}", common::nb::ROOT);
    let approved_v1 = "---\ntags: [extension]\n---\n\n```luau\nreturn { v = \"v1\" }\n```\n";
    let dry_v2 = "---\ntags: [extension]\n---\n\n```luau\nreturn { v = \"v2\" }\n```\n";

    let mem = MemFs::new();
    assert!(mem.mkdir_p(common::nb::ROOT));
    assert!(mem.write_file(&mod_abs, approved_v1.as_bytes(), None));
    let reads = Arc::new(AtomicUsize::new(0));
    let fs = Arc::new(CountingFs {
        inner: mem.clone(),
        target_abs: mod_abs.clone(),
        reads: reads.clone(),
    });

    let mut vault_raw = Vault::new(
        common::nb::ROOT,
        common::nb::STATE,
        fs,
        Arc::new(common::nb::TestClock),
    );
    vault_raw.open().expect("vault opens");
    let mut index_raw = VaultIndex::new(brulion_notebook::dialect_config(vault_raw.config()));
    index_raw.update(mod_path, approved_v1);
    vault_raw.take_events();
    reads.store(0, Ordering::SeqCst);

    let vault = Rc::new(RefCell::new(vault_raw));
    let index = Rc::new(RefCell::new(index_raw));

    // Gate approves ONLY the exact `approved_v1` content and never touches disk itself.
    let gate_calls: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let gate_calls_cb = gate_calls.clone();
    let approved_text = approved_v1.to_string();
    let mut opts = options_at(date(2026, 11, 14).at(10, 30, 0, 0), false);
    opts.module_allowed = Some(Rc::new(move |path: &str, hash: &str, content: &str| {
        gate_calls_cb
            .borrow_mut()
            .push((path.to_string(), content.to_string()));
        if content == approved_text && !hash.is_empty() {
            String::new()
        } else {
            "waits for approval on this device".to_string()
        }
    }));

    let mut host = NotebookHost::new(vault.clone(), index.clone(), opts.clone());
    let loaded = host.module("caller", "Biblioteka żółć");
    assert!(loaded.error.is_empty(), "{}", loaded.error);
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "NotebookHost::module must read disk exactly once (no double-read TOCTOU)"
    );
    assert_eq!(gate_calls.borrow().len(), 1);
    assert_eq!(gate_calls.borrow()[0].1, approved_v1);

    // Dry-run rewrite of the module page passes the exact dry-run text to `module_allowed`
    // without touching disk and refuses unapproved dry-run code.
    let mut dry_opts = opts;
    dry_opts.dry_run = true;
    let dry_host = Rc::new(RefCell::new(NotebookHost::new(vault, index, dry_opts)));
    let engine = Engine::new();
    engine.start(dry_host, ROOMY).expect("engine starts");
    let mut ext = Extension::new("caller", "");
    ext.permissions = vec!["write".into()];
    assert!(engine.load(&ext).ok());

    reads.store(0, Ordering::SeqCst);
    let script = format!(
        "brulion.write({mod_path:?}, {dry_v2:?})\nreturn brulion.require(\"Biblioteka żółć\").v"
    );
    let res = engine.evaluate("caller", &script, "caller");
    assert!(
        !res.ok() && res.error.contains("waits for approval on this device"),
        "dry-run rewrite must be checked by module_allowed and refused: {:?}",
        res
    );
    assert_eq!(
        gate_calls.borrow().last().map(|(_, c)| c.as_str()),
        Some(dry_v2),
        "module_allowed must receive the exact dry-run written content"
    );
}
