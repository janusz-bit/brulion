//! `brulion.app` (`tst_extensions_app.cpp`; docs/EXTENSIONS.md "The app (`brulion.app`)"): the
//! theme's tokens and their checks, the items an extension puts into the UI (slots, fields,
//! limits, replacing, removing, dropped with the extension), the app's operations as the host sees
//! them (arguments, the permission "app", refused while loading and in macros), the "route" hook,
//! a dry run's notes, hostile input.

mod common;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_extensions::appapi::{
    MAX_VIEW_REPLACEMENT_PARAMS, ThemeLayer, ThemeTokenKind, ViewReplacement, contribution_from,
    contribution_limits, input_rule_from, is_app_change, is_contribution_slot, merged_theme,
    normalized_theme_color, replaced_route, tag_style_from, tag_style_key, theme_layer_from,
    theme_layer_table, theme_token, theme_tokens, view_replacement_from,
};
use brulion_extensions::notebookhost::{NotebookHost, Options};
use brulion_extensions::sandbox::check_extension;
use brulion_extensions::{
    BlockQuery, CallResult, Engine, Extension, Host, Limits, Status, Variant, VariantExt,
    VariantMap, vmap, vtext,
};
use brulion_vault::{MemFs, Vault};
use common::nb::{ROOT, STATE, TestClock};
use std::sync::Arc;

const ROOMY: Limits = Limits {
    timeout_ms: 5000,
    memory_bytes: 32 << 20,
};

fn map<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// A host whose app answers and remembers: every operation asked, the changes noted.
#[derive(Default)]
struct AppHost {
    /// (operation, args)
    asked: Vec<(String, VariantMap)>,
    asked_by: Vec<String>,
    settings: VariantMap,
    /// `app_changed(extension)`
    changed: Vec<String>,
    logs: Vec<String>,
}

impl AppHost {
    fn new() -> Self {
        AppHost {
            settings: map([
                ("density", vtext("comfortable")),
                ("vim", Variant::Bool(false)),
            ]),
            ..AppHost::default()
        }
    }
}

impl Host for AppHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        Vec::new()
    }
    fn read(&mut self, _page: &str) -> Option<String> {
        None
    }
    fn page(&mut self, _page: &str) -> VariantMap {
        VariantMap::new()
    }
    fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
        Vec::new()
    }
    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }
    fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, String> {
        Ok(map([
            ("total", Variant::Int(0)),
            ("items", Variant::List(Vec::new())),
        ]))
    }
    fn write(&mut self, _e: &str, _page: &str, _content: &str) -> Result<(), String> {
        Ok(())
    }
    fn append_to_journal(&mut self, _e: &str, _date: &str, _markdown: &str) -> Result<(), String> {
        Ok(())
    }
    fn replace_block(
        &mut self,
        _e: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, String> {
        Ok(String::new())
    }
    fn today(&mut self) -> String {
        "2026-11-21".into()
    }
    fn language(&mut self) -> String {
        "pl".into()
    }
    fn ui_language(&mut self) -> String {
        "en".into()
    }
    fn timer(&mut self, _e: &str, _seconds: i64, _label: &str) {}
    fn log(&mut self, _e: &str, message: &str) {
        self.logs.push(message.to_string());
    }

    fn app(
        &mut self,
        extension: &str,
        operation: &str,
        args: &VariantMap,
    ) -> Result<Variant, String> {
        self.asked.push((operation.to_string(), args.clone()));
        self.asked_by.push(extension.to_string());
        match operation {
            "state" => Ok(vmap([
                ("view", vtext("journals")),
                ("dark", Variant::Bool(true)),
                ("platform", vtext("linux")),
            ])),
            "commands" => Ok(Variant::List(vec![vmap([
                ("id", vtext("go.calendar")),
                ("title", vtext("Calendar")),
            ])])),
            "settings" => Ok(Variant::List(vec![vmap([
                ("key", vtext("density")),
                ("kind", vtext("choice")),
            ])])),
            "get" => {
                let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                match self.settings.get(&key) {
                    Some(v) => Ok(v.clone()),
                    None => Err(format!("no setting “{key}”")),
                }
            }
            "set" => {
                let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                let value = args.get("value").cloned().unwrap_or(Variant::Null);
                self.settings.insert(key, value);
                Ok(Variant::Null)
            }
            "run" if args.get("id").map(Variant::to_qstring).as_deref() == Some("nope") => {
                Err("no command “nope”".into())
            }
            _ => Ok(Variant::Null),
        }
    }

    fn app_changed(&mut self, extension: &str) {
        self.changed.push(extension.to_string());
    }
}

fn ext(id: &str, source: &str, permissions: &[&str]) -> Extension {
    let mut e = Extension::new(id, source);
    e.permissions = permissions.iter().map(|s| s.to_string()).collect();
    e
}

struct App {
    host: Rc<RefCell<AppHost>>,
    engine: Engine,
}

fn start() -> App {
    let host = Rc::new(RefCell::new(AppHost::new()));
    let engine = Engine::new();
    engine
        .start(host.clone(), ROOMY)
        .expect("the engine starts");
    App { host, engine }
}

impl App {
    fn load(&self, id: &str, source: &str) -> CallResult {
        self.engine.load(&ext(id, source, &["app"]))
    }
    fn load_with(&self, id: &str, source: &str, permissions: &[&str]) -> CallResult {
        self.engine.load(&ext(id, source, permissions))
    }
    fn eval(&self, code: &str, extension: &str) -> CallResult {
        self.engine.evaluate(extension, code, "t")
    }
    fn ok(&self, id: &str, source: &str) {
        let r = self.load(id, source);
        assert!(r.ok(), "{}", r.error);
    }
    fn changed(&self) -> Vec<String> {
        self.host.borrow().changed.clone()
    }
}

// ---- the theme -------------------------------------------------------------------------------------

#[test]
fn tokens_are_known() {
    assert!(theme_token("bg").is_some());
    assert!(theme_token("accent").is_some());
    assert!(theme_token("chipReminderFg").is_some());
    assert_eq!(theme_token("radius").unwrap().kind, ThemeTokenKind::Number);
    assert_eq!(theme_token("fontMono").unwrap().kind, ThemeTokenKind::Font);
    assert!(theme_token("Bg").is_none());
    assert!(theme_token("").is_none());
    let mut names = HashSet::new();
    for t in theme_tokens() {
        assert!(names.insert(t.name), "{}", t.name);
    }
    assert!(theme_tokens().len() > 80);
}

#[test]
fn colors_are_normalized() {
    let rows = [
        ("short", "#ABC", "#aabbcc"),
        ("long", "#0B0D10", "#0b0d10"),
        ("alpha", "#80ff7a66", "#80ff7a66"),
        ("spaces", "  #fff ", "#ffffff"),
        ("no hash", "fff", ""),
        ("name", "red", ""),
        ("five", "#12345", ""),
        ("not hex", "#ggg", ""),
        ("rgb()", "rgb(1,2,3)", ""),
        ("empty", "", ""),
        ("polish", "#żółw", ""),
    ];
    for (name, typed, normal) in rows {
        assert_eq!(normalized_theme_color(typed), normal, "{name}");
    }
}

#[test]
fn layers_are_checked() {
    let rows: Vec<(&str, VariantMap, &str)> = vec![
        ("empty", VariantMap::new(), ""),
        ("colour", map([("accent", vtext("#3a7"))]), ""),
        (
            "modes",
            map([
                ("dark", vmap([("bg", vtext("#000"))])),
                ("light", vmap([("bg", vtext("#fff"))])),
            ]),
            "",
        ),
        ("radius", map([("radius", Variant::Int(12))]), ""),
        ("font", map([("fontMono", vtext("Iosevka"))]), ""),
        (
            "misspelt",
            map([("bgg", vtext("#000"))]),
            "did you mean “bg”",
        ),
        (
            "unknown far",
            map([("wallpaper", vtext("#000"))]),
            "unknown token “wallpaper”",
        ),
        ("not a colour", map([("fg", vtext("red"))]), "is a colour"),
        (
            "number as colour",
            map([("fg", Variant::Int(3))]),
            "is a colour",
        ),
        (
            "radius too big",
            map([("radius", Variant::Int(1000))]),
            "from 0 to 32",
        ),
        (
            "radius negative",
            map([("radius", Variant::Int(-1))]),
            "from 0 to 32",
        ),
        (
            "radius as text",
            map([("radius", vtext("12"))]),
            "is a number",
        ),
        (
            "font of two lines",
            map([("fontUi", vtext("A\nB"))]),
            "font family",
        ),
        (
            "mode not a table",
            map([("dark", vtext("#000"))]),
            "table of tokens",
        ),
        (
            "mode in a mode",
            map([("dark", vmap([("light", Variant::Map(VariantMap::new()))]))]),
            "inside a mode",
        ),
    ];
    for (name, table, error) in rows {
        match theme_layer_from(&table) {
            Ok(_) => assert!(error.is_empty(), "{name}"),
            Err(why) => assert!(why.contains(error) && !error.is_empty(), "{name}: {why}"),
        }
    }
}

#[test]
fn too_many_tokens() {
    // 82+ colours, both modes: more than MaxThemeTokens in all.
    let mut table = VariantMap::new();
    for t in theme_tokens() {
        if t.kind == ThemeTokenKind::Color {
            table.insert(t.name.to_string(), vtext("#123456"));
        }
    }
    let dark = table.clone();
    let light = table.clone();
    table.insert("dark".into(), Variant::Map(dark));
    table.insert("light".into(), Variant::Map(light));
    let error = theme_layer_from(&table).unwrap_err();
    assert!(error.contains("at most"), "{error}");
}

#[test]
fn modes_merge_in_order() {
    let a = theme_layer_from(&map([
        ("accent", vtext("#111111")),
        ("bg", vtext("#222222")),
        ("dark", vmap([("bg", vtext("#000000"))])),
    ]))
    .unwrap();
    let b = theme_layer_from(&map([("accent", vtext("#333333"))])).unwrap();
    assert_eq!(a.for_mode(true)["bg"], vtext("#000000"));
    assert_eq!(a.for_mode(false)["bg"], vtext("#222222"));
    let merged = merged_theme(&[a.clone(), b], false);
    assert_eq!(merged["accent"], vtext("#333333")); // the later one wins
    assert_eq!(merged["bg"], vtext("#222222"));
    let table = theme_layer_table(&a);
    assert_eq!(table["dark"].get("bg"), vtext("#000000"));
    assert!(!table.contains_key("light"));
}

#[test]
fn theme_from_luau() {
    let app = start();
    app.ok(
        "motyw",
        r#"
            brulion.app.theme({ accent = string.char(35) .. "3A7", radius = 10, dark = { bg = string.char(35) .. "0b0d10" } })
        "#,
    );
    let themes = app.engine.themes();
    assert_eq!(themes.len(), 1);
    let t = &themes[0];
    assert_eq!(t.extension, "motyw");
    assert_eq!(t.layer.both["accent"], vtext("#33aa77"));
    assert_eq!(t.layer.both["radius"], Variant::Double(10.0));
    assert_eq!(t.layer.dark["bg"], vtext("#0b0d10"));
    assert!(app.changed().contains(&"motyw".to_string()));
    let revision = app.engine.app_revision();
    // The same layer again changes nothing; nil takes it away.
    assert!(
        app.eval(
            r##"brulion.app.theme({ accent = "#33aa77", radius = 10, dark = { bg = "#0b0d10" } })"##,
            "motyw"
        )
        .ok()
    );
    assert_eq!(app.engine.app_revision(), revision);
    assert!(app.eval("brulion.app.theme(nil)", "motyw").ok());
    assert!(app.engine.themes().is_empty());
    assert!(app.engine.app_revision() > revision);
}

#[test]
fn theme_errors_name_the_token() {
    let app = start();
    let r = app.load("zly", r##"brulion.app.theme({ bgg = "#000" })"##);
    assert!(!r.ok());
    assert!(
        r.error
            .contains("brulion.app.theme: unknown token “bgg” (did you mean “bg”?)"),
        "{}",
        r.error
    );
    assert!(r.error.contains("zly:1:"), "{}", r.error);
    assert!(app.engine.themes().is_empty());
    let not_table = app.load("zly", r#"brulion.app.theme("dark")"#);
    assert!(!not_table.ok());
    assert!(
        not_table.error.contains("table of tokens"),
        "{}",
        not_table.error
    );
}

#[test]
fn later_theme_wins() {
    let app = start();
    app.ok("a", r##"brulion.app.theme({ accent = "#111111" })"##);
    app.ok("b", r##"brulion.app.theme({ accent = "#222222" })"##);
    assert_eq!(app.engine.themes().len(), 2);
    assert_eq!(app.engine.themes().last().unwrap().extension, "b");
    // Setting again moves it last: whoever set it last wins.
    assert!(
        app.eval(r##"brulion.app.theme({ accent = "#333333" })"##, "a")
            .ok()
    );
    assert_eq!(app.engine.themes().last().unwrap().extension, "a");
    let layers: Vec<ThemeLayer> = app.engine.themes().into_iter().map(|t| t.layer).collect();
    assert_eq!(merged_theme(&layers, false)["accent"], vtext("#333333"));
    // Unloaded, its layer goes with it.
    app.engine.unload("a");
    assert_eq!(app.engine.themes().len(), 1);
    assert_eq!(app.engine.themes()[0].extension, "b");
}

// ---- items of the UI -------------------------------------------------------------------------------

#[test]
fn items_are_checked() {
    let button = || {
        map([
            ("id", vtext("gym")),
            ("label", vtext("Gym")),
            ("icon", vtext("dumbbell")),
            ("view", vtext("today")),
        ])
    };
    let t = |s: &str| vtext(s);
    let rows: Vec<(&str, &str, VariantMap, &str)> = vec![
        ("button", "toolbar", button(), ""),
        (
            "status text",
            "statusbar",
            map([("id", t("words")), ("label", t("321 słów"))]),
            "",
        ),
        (
            "slash insert",
            "slash",
            map([
                ("id", t("sig")),
                ("label", t("Podpis")),
                ("insert", t("— Ala, ąćęłńóśźż")),
            ]),
            "",
        ),
        (
            "page menu run",
            "pageMenu",
            map([
                ("id", t("cal")),
                ("label", t("Calendar")),
                ("run", t("go.calendar")),
            ]),
            "",
        ),
        (
            "sidebar page",
            "sidebar",
            map([
                ("id", t("home")),
                ("label", t("Dom")),
                ("page", t("Projekty/Dom")),
            ]),
            "",
        ),
        (
            "view params",
            "toolbar",
            map([
                ("id", t("m")),
                ("label", t("M")),
                ("view", t("month")),
                ("params", vmap([("month", t("2026-11"))])),
            ]),
            "",
        ),
        (
            "tab menu command",
            "tabMenu",
            map([
                ("id", t("kopia")),
                ("label", t("Kopia karty")),
                ("command", t("kopia")),
            ]),
            "",
        ),
        (
            "tab menu insert",
            "tabMenu",
            map([("id", t("a")), ("label", t("x")), ("insert", t("x"))]),
            "slash menu only",
        ),
        (
            "folder menu view",
            "folderMenu",
            map([
                ("id", t("spis")),
                ("label", t("Spis folderu")),
                ("view", t("spis")),
            ]),
            "",
        ),
        (
            "folder menu no action",
            "folderMenu",
            map([("id", t("a")), ("label", t("Żółw"))]),
            "needs what it does",
        ),
        ("bottom nav view", "bottomNav", button(), ""),
        (
            "bottom nav no icon",
            "bottomNav",
            map([
                ("id", t("a")),
                ("label", t("Siłownia")),
                ("view", t("today")),
            ]),
            "it needs an “icon”",
        ),
        (
            "bottom nav no label",
            "bottomNav",
            map([
                ("id", t("a")),
                ("icon", t("dumbbell")),
                ("view", t("today")),
            ]),
            "a button needs a “label”",
        ),
        (
            "keyboard toolbar command",
            "keyboardToolbar",
            map([
                ("id", t("seria")),
                ("label", t("Dodaj serię")),
                ("icon", t("plus")),
                ("command", t("seria")),
            ]),
            "",
        ),
        (
            "keyboard toolbar no icon",
            "keyboardToolbar",
            map([("id", t("a")), ("label", t("x")), ("command", t("seria"))]),
            "needs an “icon”",
        ),
        (
            "keyboard toolbar insert",
            "keyboardToolbar",
            map([
                ("id", t("a")),
                ("label", t("x")),
                ("icon", t("plus")),
                ("insert", t("→")),
            ]),
            "slash menu only",
        ),
        (
            "share command",
            "share",
            map([
                ("id", t("zakladka")),
                ("label", t("Zapisz jako zakładkę")),
                ("icon", t("bookmark")),
                ("command", t("zakladka")),
            ]),
            "",
        ),
        (
            "share without icon",
            "share",
            map([
                ("id", t("a")),
                ("label", t("Wyślij")),
                ("command", t("wyslij")),
            ]),
            "",
        ),
        (
            "share view",
            "share",
            map([("id", t("a")), ("label", t("x")), ("view", t("v"))]),
            "a “command”",
        ),
        (
            "share run",
            "share",
            map([("id", t("a")), ("label", t("x")), ("run", t("go.calendar"))]),
            "a “command”",
        ),
        (
            "share nothing",
            "share",
            map([("id", t("a")), ("label", t("x"))]),
            "needs what it does",
        ),
        (
            "slot in another case",
            "BottomNav",
            button(),
            "unknown slot “BottomNav”",
        ),
        (
            "unknown slot",
            "titlebar",
            button(),
            "unknown slot “titlebar”",
        ),
        (
            "no id",
            "toolbar",
            map([("label", t("x")), ("run", t("go.calendar"))]),
            "needs an “id”",
        ),
        (
            "bad id",
            "toolbar",
            map([
                ("id", t("a b")),
                ("label", t("x")),
                ("run", t("go.calendar")),
            ]),
            "needs an “id”",
        ),
        (
            "misspelt field",
            "toolbar",
            map([("id", t("a")), ("label", t("x")), ("comand", t("go"))]),
            "no field “comand”",
        ),
        (
            "two actions",
            "toolbar",
            map([
                ("id", t("a")),
                ("label", t("x")),
                ("command", t("go")),
                ("page", t("Dom")),
            ]),
            "does one thing",
        ),
        (
            "no action",
            "sidebar",
            map([("id", t("a")), ("label", t("x"))]),
            "needs what it does",
        ),
        (
            "insert outside slash",
            "pageMenu",
            map([("id", t("a")), ("label", t("x")), ("insert", t("x"))]),
            "slash menu only",
        ),
        (
            "slash view",
            "slash",
            map([("id", t("a")), ("label", t("x")), ("view", t("v"))]),
            "not a view",
        ),
        (
            "no label",
            "toolbar",
            map([("id", t("a")), ("run", t("go.calendar"))]),
            "needs a “label”",
        ),
        (
            "long label",
            "toolbar",
            map([
                ("id", t("a")),
                ("label", vtext("x".repeat(101))),
                ("run", t("go.calendar")),
            ]),
            "at most 100",
        ),
        (
            "bad icon",
            "toolbar",
            map([
                ("id", t("a")),
                ("label", t("x")),
                ("icon", t("../../etc")),
                ("run", t("go.calendar")),
            ]),
            "app's icons",
        ),
        (
            "bad tone",
            "statusbar",
            map([("id", t("a")), ("label", t("x")), ("tone", t("pink"))]),
            "“tone”",
        ),
        (
            "params without view",
            "toolbar",
            map([
                ("id", t("a")),
                ("label", t("x")),
                ("run", t("go.calendar")),
                ("params", Variant::Map(VariantMap::new())),
            ]),
            "go with a “view”",
        ),
        (
            "order as text",
            "toolbar",
            map([
                ("id", t("a")),
                ("label", t("x")),
                ("run", t("go.calendar")),
                ("order", t("1")),
            ]),
            "“order” is a number",
        ),
        (
            "label not text",
            "toolbar",
            map([
                ("id", t("a")),
                ("label", Variant::Int(5)),
                ("run", t("go.calendar")),
            ]),
            "“label” is a text",
        ),
    ];
    for (name, slot, item, error) in rows {
        match contribution_from(slot, &item) {
            Ok(c) => {
                assert!(error.is_empty(), "{name}");
                assert_eq!(c.slot, slot, "{name}");
            }
            Err(why) => assert!(!error.is_empty() && why.contains(error), "{name}: {why}"),
        }
    }
}

#[test]
fn labels_are_one_line() {
    let c = contribution_from(
        "statusbar",
        &map([("id", vtext("a")), ("label", vtext("  dwa\n  wiersze  "))]),
    )
    .unwrap();
    assert_eq!(c.label, "dwa wiersze");
}

#[test]
fn contribute_from_luau() {
    let app = start();
    app.ok(
        "gym",
        r#"
            brulion.command("start", function(ctx) return "go" end, { label = "Start" })
            brulion.view("today", function(params) return brulion.ui.text("Dziś") end)
            brulion.app.contribute("toolbar", { id = "gym", icon = "dumbbell", label = "Siłownia", view = "today" })
            brulion.app.contribute("statusbar", { id = "sets", label = "3 serie", tone = "success", command = "start" })
            brulion.app.contribute("slash", { id = "set", label = "Seria", insert = "- Przysiad 3×5 100 kg" })
        "#,
    );
    assert_eq!(app.engine.contributions("").len(), 3);
    assert_eq!(app.engine.contributions("toolbar").len(), 1);
    let c = app.engine.contributions("toolbar").remove(0);
    assert_eq!(c.extension, "gym");
    assert_eq!(c.label, "Siłownia");
    assert_eq!(c.view, "today");
    // The same id replaces the item in its place (a status bar's counter).
    assert!(
        app.eval(
            r#"brulion.app.contribute("statusbar", { id = "sets", label = "4 serie", command = "start" })"#,
            "gym"
        )
        .ok()
    );
    assert_eq!(app.engine.contributions("statusbar").len(), 1);
    assert_eq!(app.engine.contributions("statusbar")[0].label, "4 serie");
    // Read back as tables.
    let list = app.eval(r#"return brulion.app.contributions("statusbar")"#, "gym");
    assert!(list.ok(), "{}", list.error);
    let first = list.value.to_list().remove(0);
    assert_eq!(first.get("label").to_qstring(), "4 serie");
    assert_eq!(first.get("extension").to_qstring(), "gym");
    // Removed one by one, or a whole slot.
    let removed = app.eval(r#"return brulion.app.remove("toolbar", "gym")"#, "gym");
    assert!(removed.ok() && removed.value.to_bool());
    let again = app.eval(r#"return brulion.app.remove("toolbar", "gym")"#, "gym");
    assert!(again.ok() && !again.value.to_bool());
    assert!(app.eval(r#"brulion.app.remove("slash")"#, "gym").ok());
    assert_eq!(app.engine.contributions("").len(), 1);
    // The extension goes: so do its items.
    app.engine.unload("gym");
    assert!(app.engine.contributions("").is_empty());
}

#[test]
fn items_name_their_own_commands() {
    // At the top level a command may come later; afterwards it must exist.
    let app = start();
    app.ok(
        "x",
        r#"
            brulion.app.contribute("toolbar", { id = "a", label = "A", command = "later" })
            brulion.command("later", function() end)
        "#,
    );
    let r = app.eval(
        r#"brulion.app.contribute("toolbar", { id = "b", label = "B", command = "missing" })"#,
        "x",
    );
    assert!(!r.ok());
    assert!(r.error.contains("has no command “missing”"), "{}", r.error);
    let v = app.eval(
        r#"brulion.app.contribute("toolbar", { id = "b", label = "B", view = "missing" })"#,
        "x",
    );
    assert!(!v.ok());
    assert!(v.error.contains("has no view “missing”"), "{}", v.error);
}

#[test]
fn items_are_ordered() {
    let app = start();
    app.ok(
        "x",
        r#"
            brulion.app.contribute("sidebar", { id = "c", label = "C", page = "C" })
            brulion.app.contribute("sidebar", { id = "a", label = "A", page = "A", order = -1 })
            brulion.app.contribute("sidebar", { id = "b", label = "B", page = "B" })
        "#,
    );
    let ids: Vec<String> = app
        .engine
        .contributions("sidebar")
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, vec!["a", "c", "b"]);
}

#[test]
fn slots_have_limits() {
    let app = start();
    let r = app.load(
        "x",
        r#"
            for i = 1, 17 do
                brulion.app.contribute("toolbar", { id = "b" .. i, label = "B" .. i, run = "go.calendar" })
            end
        "#,
    );
    assert!(!r.ok());
    assert!(
        r.error.contains("at most 16 items of one extension"),
        "{}",
        r.error
    );
    assert!(app.engine.contributions("").is_empty()); // a failed load leaves nothing
    // Four extensions of 16 fill a slot.
    for e in 0..4 {
        app.ok(
            &format!("e{e}"),
            r#"
                for i = 1, 16 do brulion.app.contribute("statusbar", { id = "s" .. i, label = "S" }) end
            "#,
        );
    }
    let full = app.load(
        "e4",
        r#"brulion.app.contribute("statusbar", { id = "s", label = "S" })"#,
    );
    assert!(!full.ok());
    assert!(full.error.contains("is full"), "{}", full.error);
}

#[test]
fn new_slots_have_their_limits() {
    let rows = [
        ("tabMenu", 16usize, 64usize),
        ("folderMenu", 16, 64),
        ("bottomNav", 2, 2),
        ("keyboardToolbar", 4, 8),
        ("share", 4, 8),
    ];
    for (slot, per_extension, all) in rows {
        let app = start();
        assert_eq!(contribution_limits(slot).per_extension, per_extension);
        assert_eq!(contribution_limits(slot).all, all);
        assert!(is_contribution_slot(slot));
        let item = format!(
            r#"brulion.app.contribute("{slot}", {{ id = "p" .. i, label = "Przycisk " .. i, icon = "flame", command = "klik" }})"#
        );
        let code = |count: usize| {
            format!(
                "brulion.command(\"klik\", function(ctx) end)\nfor i = 1, {count} do {item} end\n"
            )
        };
        // One more than an extension may have: the load fails, nothing is kept.
        let over = app.load("x", &code(per_extension + 1));
        assert!(!over.ok(), "{slot}");
        assert!(
            over.error.contains(&format!(
                "at most {per_extension} items of one extension in “{slot}”"
            )),
            "{slot}: {}",
            over.error
        );
        assert!(app.engine.contributions(slot).is_empty());
        // Extensions with their most fill the slot; one item more is refused.
        let mut loaded = 0;
        let mut e = 0;
        while loaded + per_extension <= all {
            app.ok(&format!("e{e}"), &code(per_extension));
            e += 1;
            loaded += per_extension;
        }
        assert_eq!(app.engine.contributions(slot).len(), all, "{slot}");
        let full = app.load("pelny", &code(1));
        assert!(!full.ok(), "{slot}");
        assert!(
            full.error
                .contains(&format!("“{slot}” is full ({all} items")),
            "{slot}: {}",
            full.error
        );
        // The same id again replaces its item, also in a full slot.
        assert!(
            app.eval(
                &format!(
                    r#"brulion.app.contribute("{slot}", {{ id = "p1", label = "Nowa etykieta", icon = "flame", command = "klik" }})"#
                ),
                "e0"
            )
            .ok(),
            "{slot}"
        );
        assert_eq!(app.engine.contributions(slot).len(), all);
        assert_eq!(app.engine.contributions(slot)[0].label, "Nowa etykieta");
        // Removed, there is room again; an extension unloaded takes its items along.
        let removed = app.eval(&format!(r#"return brulion.app.remove("{slot}")"#), "e0");
        assert!(removed.ok() && removed.value.to_bool(), "{slot}");
        assert_eq!(app.engine.contributions(slot).len(), all - per_extension);
        app.ok("pelny", &code(1));
        for e in 0..(all / per_extension) {
            app.engine.unload(&format!("e{e}"));
        }
        app.engine.unload("pelny");
        assert!(app.engine.contributions(slot).is_empty(), "{slot}");
    }
}

#[test]
fn new_slots_from_luau() {
    let app = start();
    app.ok(
        "zakladki",
        r#"
            brulion.command("zapisz", function(ctx) return ctx.shared and ctx.shared.text or "" end, { label = "Zapisz" })
            brulion.view("spis", function(params) return brulion.ui.text("Spis") end)
            brulion.app.contribute("tabMenu", { id = "karta", label = "Kopiuj nazwę karty", command = "zapisz" })
            brulion.app.contribute("folderMenu", { id = "spis", label = "Spis folderu", icon = "list", view = "spis" })
            brulion.app.contribute("bottomNav", { id = "spis", label = "Spis", icon = "list", view = "spis" })
            brulion.app.contribute("keyboardToolbar", { id = "zapisz", label = "Zapisz blok", icon = "bookmark", command = "zapisz" })
            brulion.app.contribute("share", { id = "zapisz", label = "Zapisz jako zakładkę", icon = "bookmark", command = "zapisz" })
        "#,
    );
    for slot in [
        "tabMenu",
        "folderMenu",
        "bottomNav",
        "keyboardToolbar",
        "share",
    ] {
        assert_eq!(app.engine.contributions(slot).len(), 1, "{slot}");
        assert_eq!(app.engine.contributions(slot)[0].extension, "zakladki");
    }
    let all = app.eval("return #brulion.app.contributions()", "zakladki");
    assert!(all.ok());
    assert_eq!(all.value.to_i64(), 5);
    let one = app.eval(
        r#"return brulion.app.contributions("share")[1].label"#,
        "zakladki",
    );
    assert!(one.ok());
    assert_eq!(one.value.to_qstring(), "Zapisz jako zakładkę");
    // A command gets what the app passes (here as a caller would: ctx.shared).
    let shared = app.engine.run_command(
        "zakladki",
        "zapisz",
        &map([
            ("page", vtext("")),
            ("selection", vtext("")),
            ("args", Variant::Map(VariantMap::new())),
            (
                "shared",
                vmap([
                    ("text", vtext("Zupa z ąćęłńóśźż")),
                    ("incoming", Variant::Bool(true)),
                ]),
            ),
        ]),
    );
    assert!(shared.ok(), "{}", shared.error);
    assert_eq!(shared.value.to_qstring(), "Zupa z ąćęłńóśźż");
    // A misspelt slot names the right ones; removing from an unknown one is an error too.
    let typo = app.eval(
        r#"brulion.app.contribute("bottomnav", { id = "a", label = "A", icon = "x", view = "spis" })"#,
        "zakladki",
    );
    assert!(!typo.ok());
    assert!(
        typo.error.contains("unknown slot “bottomnav”") && typo.error.contains("bottomNav"),
        "{}",
        typo.error
    );
    assert!(
        !app.eval(r#"brulion.app.remove("udostępnij")"#, "zakladki")
            .ok()
    );
    // A share action names its own command: after the top level, a missing one is an error.
    let missing = app.eval(
        r#"brulion.app.contribute("share", { id = "b", label = "B", command = "brak" })"#,
        "zakladki",
    );
    assert!(!missing.ok());
    assert!(
        missing.error.contains("has no command “brak”"),
        "{}",
        missing.error
    );
    app.engine.unload("zakladki");
    assert!(app.engine.contributions("").is_empty());
}

#[test]
fn contributions_of_others_are_seen() {
    let app = start();
    app.ok(
        "a",
        r#"brulion.app.contribute("statusbar", { id = "x", label = "X" })"#,
    );
    assert!(
        app.load_with("b", "seen = #brulion.app.contributions()", &[])
            .ok()
    );
    let r = app.eval("return seen", "b");
    assert!(r.ok());
    assert_eq!(r.value.to_i64(), 1);
    // … but one cannot remove another's.
    app.ok("c", r#"gone = brulion.app.remove("statusbar", "x")"#);
    assert_eq!(app.engine.contributions("").len(), 1);
}

// ---- input rules and styles of blocks by tag ---------------------------------------------------------

#[test]
fn input_rules_are_checked() {
    let t = |s: &str| vtext(s);
    let rows: Vec<(&str, VariantMap, &str)> = vec![
        ("arrow", map([("match", t("->")), ("replace", t("→"))]), ""),
        (
            "word",
            map([
                ("match", t("zolw")),
                ("replace", t("żółw")),
                ("word", Variant::Bool(true)),
            ]),
            "",
        ),
        (
            "spaces in the match",
            map([("match", t(" - ")), ("replace", t(" – "))]),
            "",
        ),
        (
            "removing the match",
            map([("match", t("!!")), ("replace", t(""))]),
            "",
        ),
        ("no match", map([("replace", t("→"))]), "needs “match”"),
        (
            "empty match",
            map([("match", t("")), ("replace", t("→"))]),
            "needs “match”",
        ),
        (
            "match not text",
            map([("match", Variant::Int(5)), ("replace", t("→"))]),
            "needs “match”",
        ),
        ("no replace", map([("match", t("->"))]), "needs “replace”"),
        (
            "misspelt field",
            map([("match", t("->")), ("replce", t("→"))]),
            "no field “replce”",
        ),
        (
            "long match",
            map([("match", vtext("ą".repeat(33))), ("replace", t("x"))]),
            "at most 32",
        ),
        (
            "long replace",
            map([("match", t("x")), ("replace", vtext("ż".repeat(201)))]),
            "at most 200",
        ),
        (
            "line break",
            map([("match", t("--")), ("replace", t("a\nb"))]),
            "one line",
        ),
        (
            "the same",
            map([("match", t("--")), ("replace", t("--"))]),
            "itself",
        ),
        (
            "word with spaces",
            map([
                ("match", t("teh ")),
                ("replace", t("the")),
                ("word", Variant::Bool(true)),
            ]),
            "no spaces around",
        ),
        (
            "word not a boolean",
            map([
                ("match", t("teh")),
                ("replace", t("the")),
                ("word", t("yes")),
            ]),
            "“word” is true or false",
        ),
    ];
    for (name, table, error) in rows {
        match input_rule_from(&table) {
            Ok(rule) => {
                assert!(error.is_empty(), "{name}");
                assert_eq!(rule.match_text, table["match"].to_qstring(), "{name}");
            }
            Err(why) => assert!(!error.is_empty() && why.contains(error), "{name}: {why}"),
        }
    }
}

#[test]
fn input_rules_from_luau() {
    let app = start();
    app.ok(
        "strzalki",
        r#"
            brulion.app.inputRule({ match = "->", replace = "→" })
            brulion.app.inputRule({ match = "<-", replace = "←" })
            brulion.app.inputRule({ match = "zolw", replace = "żółw", word = true })
        "#,
    );
    assert_eq!(app.engine.input_rules().len(), 3);
    assert_eq!(app.engine.input_rules()[0].extension, "strzalki");
    assert_eq!(app.engine.input_rules()[0].replace, "→");
    assert!(app.engine.input_rules()[2].word);
    assert!(app.changed().contains(&"strzalki".to_string()));
    let revision = app.engine.app_revision();
    // The same rule again changes nothing; the same match replaces the rule in its place.
    assert!(
        app.eval(
            r#"brulion.app.inputRule({ match = "->", replace = "→" })"#,
            "strzalki"
        )
        .ok()
    );
    assert_eq!(app.engine.app_revision(), revision);
    assert!(
        app.eval(
            r#"brulion.app.inputRule({ match = "->", replace = "⇒" })"#,
            "strzalki"
        )
        .ok()
    );
    assert_eq!(app.engine.input_rules().len(), 3);
    assert_eq!(app.engine.input_rules()[0].replace, "⇒");
    assert!(app.engine.app_revision() > revision);
    // Listed as tables, with their extension.
    let list = app.eval(
        "local r = brulion.app.inputRules() return r[3].match .. r[3].replace .. tostring(r[3].word) .. r[1].extension",
        "strzalki",
    );
    assert!(list.ok(), "{}", list.error);
    assert_eq!(list.value.to_qstring(), "zolwżółwtruestrzalki");
    // Taken away one by one, or all of them.
    let removed = app.eval(
        r#"return brulion.app.remove("inputRule", "<-")"#,
        "strzalki",
    );
    assert!(removed.ok() && removed.value.to_bool());
    assert_eq!(app.engine.input_rules().len(), 2);
    let again = app.eval(
        r#"return brulion.app.remove("inputRule", "<-")"#,
        "strzalki",
    );
    assert!(again.ok() && !again.value.to_bool());
    // An error names the function and keeps nothing.
    let bad = app.eval(
        r#"brulion.app.inputRule({ match = "", replace = "x" })"#,
        "strzalki",
    );
    assert!(!bad.ok());
    assert!(
        bad.error
            .contains("brulion.app.inputRule: an input rule needs “match”"),
        "{}",
        bad.error
    );
    let not_table = app.eval(r#"brulion.app.inputRule("->")"#, "strzalki");
    assert!(!not_table.ok());
    assert!(
        not_table.error.contains("argument 1 is the rule"),
        "{}",
        not_table.error
    );
    assert_eq!(app.engine.input_rules().len(), 2);
    // Loaded again, the old version's rules go first; unloaded, all of them.
    app.ok(
        "strzalki",
        r#"brulion.app.inputRule({ match = "(c)", replace = "©" })"#,
    );
    assert_eq!(app.engine.input_rules().len(), 1);
    assert_eq!(app.engine.input_rules()[0].match_text, "(c)");
    assert!(
        app.eval(r#"brulion.app.remove("inputRule")"#, "strzalki")
            .ok()
    );
    assert!(app.engine.input_rules().is_empty());
    assert!(
        app.eval(
            r#"brulion.app.inputRule({ match = "(c)", replace = "©" })"#,
            "strzalki"
        )
        .ok()
    );
    app.engine.unload("strzalki");
    assert!(app.engine.input_rules().is_empty());
}

#[test]
fn input_rules_have_limits() {
    let app = start();
    let r = app.load(
        "x",
        r#"
            for i = 1, 65 do brulion.app.inputRule({ match = "r" .. i, replace = "R" }) end
        "#,
    );
    assert!(!r.ok());
    assert!(
        r.error.contains("at most 64 rules of one extension"),
        "{}",
        r.error
    );
    assert!(app.engine.input_rules().is_empty());
    for e in 0..4 {
        app.ok(
            &format!("e{e}"),
            r#"
                for i = 1, 64 do brulion.app.inputRule({ match = "r" .. i, replace = "R" }) end
            "#,
        );
    }
    let full = app.load(
        "e4",
        r#"brulion.app.inputRule({ match = "q", replace = "Q" })"#,
    );
    assert!(!full.ok());
    assert!(full.error.contains("of all extensions"), "{}", full.error);
}

#[test]
fn hostile_rules_and_styles() {
    // Thousands of calls with the same match or tag: one rule, one style, the engine fine.
    let app = start();
    let looped = app.load(
        "h",
        r#"
            for i = 1, 100000 do
                brulion.app.inputRule({ match = "->", replace = "→" .. (i % 3) })
                brulion.app.tagStyle({ tag = "t", tint = if i % 2 == 0 then "info" else "danger" })
            end
        "#,
    );
    assert!(
        looped.ok() || looped.status == Status::Timeout,
        "{}",
        looped.error
    );
    assert!(app.engine.input_rules().len() <= 1);
    assert!(app.engine.tag_styles().len() <= 1);
    let big = app.load(
        "h",
        r#"brulion.app.inputRule({ match = "x", replace = string.rep("ą", 1e6) })"#,
    );
    assert!(!big.ok());
    assert!(big.error.contains("at most 200"), "{}", big.error);
}

#[test]
fn tag_styles_are_checked() {
    let t = |s: &str| vtext(s);
    // (name, table, tag, tint, error)
    let rows: Vec<(&str, VariantMap, &str, &str, &str)> = vec![
        (
            "theme tint",
            map([("tag", t("pilne")), ("tint", t("danger"))]),
            "pilne",
            "danger",
            "",
        ),
        (
            "with its hash",
            map([("tag", t("#ważne")), ("tint", t("warning"))]),
            "ważne",
            "warning",
            "",
        ),
        (
            "a tag with spaces",
            map([("tag", t("#[[Jan Kowalski]]")), ("tint", t("info"))]),
            "Jan Kowalski",
            "info",
            "",
        ),
        (
            "nested tag",
            map([("tag", t("Projekt/Dom/")), ("tint", t("neutral"))]),
            "Projekt/Dom",
            "neutral",
            "",
        ),
        (
            "colour",
            map([("tag", t("x")), ("tint", t("#12AB34"))]),
            "x",
            "#12ab34",
            "",
        ),
        (
            "short colour",
            map([("tag", t("x")), ("tint", t("#abc"))]),
            "x",
            "#aabbcc",
            "",
        ),
        (
            "bar only",
            map([
                ("tag", t("x")),
                ("tint", t("accent")),
                ("fill", Variant::Bool(false)),
            ]),
            "x",
            "accent",
            "",
        ),
        (
            "no tag",
            map([("tint", t("danger"))]),
            "",
            "",
            "needs “tag”",
        ),
        (
            "no tag's name",
            map([("tag", t("a]b")), ("tint", t("danger"))]),
            "",
            "",
            "no tag's name",
        ),
        (
            "alpha colour",
            map([("tag", t("x")), ("tint", t("#80ff0000"))]),
            "",
            "",
            "“tint” is one of",
        ),
        (
            "CSS",
            map([("tag", t("x")), ("tint", t("red; background: url(x)"))]),
            "",
            "",
            "“tint” is one of",
        ),
        (
            "unknown tint",
            map([("tag", t("x")), ("tint", t("pink"))]),
            "",
            "",
            "“tint” is one of",
        ),
        (
            "nothing shown",
            map([
                ("tag", t("x")),
                ("tint", t("info")),
                ("fill", Variant::Bool(false)),
                ("bar", Variant::Bool(false)),
            ]),
            "",
            "",
            "a “fill”, a “bar” or both",
        ),
        (
            "misspelt field",
            map([
                ("tag", t("x")),
                ("tint", t("info")),
                ("colour", Variant::Int(1)),
            ]),
            "",
            "",
            "no field “colour”",
        ),
    ];
    for (name, table, tag, tint, error) in rows {
        match tag_style_from(&table) {
            Ok(style) => {
                assert!(error.is_empty(), "{name}");
                assert_eq!(style.tag, tag, "{name}");
                assert_eq!(style.tint, tint, "{name}");
                let fill = table.get("fill").is_none_or(Variant::to_bool);
                assert_eq!(style.fill, fill, "{name}");
            }
            Err(why) => assert!(!error.is_empty() && why.contains(error), "{name}: {why}"),
        }
    }
}

#[test]
fn tag_style_keys() {
    assert_eq!(tag_style_key("#Pilne"), "pilne");
    assert_eq!(tag_style_key("ŻÓŁW"), "żółw");
    assert_eq!(tag_style_key("#[[Jan Kowalski]]"), "jan kowalski");
    assert_eq!(tag_style_key("Projekt/Dom/"), "projekt/dom");
    assert_eq!(tag_style_key("#"), "");
    assert_eq!(tag_style_key("a|b"), "");
}

#[test]
fn tag_styles_from_luau() {
    let app = start();
    app.ok(
        "kolory",
        r#"
            brulion.app.tagStyle({ tag = "pilne", tint = "danger" })
            brulion.app.tagStyle({ tag = "projekt", tint = string.char(35) .. "1f8a80", fill = false })
        "#,
    );
    let styles = app.engine.tag_styles();
    assert_eq!(styles.len(), 2);
    assert_eq!(styles[0].tint, "danger");
    assert_eq!(styles[1].tint, "#1f8a80");
    assert!(!styles[1].fill);
    // The same tag (any case, with its '#'): replaced, and last now.
    assert!(
        app.eval(
            r##"brulion.app.tagStyle({ tag = "#PILNE", tint = "warning" })"##,
            "kolory"
        )
        .ok()
    );
    let styles = app.engine.tag_styles();
    assert_eq!(styles.len(), 2);
    assert_eq!(styles[1].tint, "warning");
    assert_eq!(styles[1].tag, "PILNE");
    // Another extension's style of the tag is declared after it: it wins.
    app.ok(
        "inne",
        r#"brulion.app.tagStyle({ tag = "pilne", tint = "info" })"#,
    );
    assert_eq!(app.engine.tag_styles().last().unwrap().extension, "inne");
    let list = app.eval(
        "local s = brulion.app.tagStyles() return #s .. s[1].tag .. s[1].tint .. tostring(s[1].fill)",
        "inne",
    );
    assert!(list.ok(), "{}", list.error);
    assert_eq!(list.value.to_qstring(), "3projekt#1f8a80false");
    // Removed by its tag (one cannot remove another's), then by the extension going.
    let removed = app.eval(
        r##"return brulion.app.remove("tagStyle", "#Pilne")"##,
        "kolory",
    );
    assert!(removed.ok() && removed.value.to_bool());
    assert_eq!(app.engine.tag_styles().len(), 2);
    app.engine.unload("kolory");
    assert_eq!(app.engine.tag_styles().len(), 1);
    assert_eq!(app.engine.tag_styles()[0].extension, "inne");
    let bad = app.eval(
        r#"brulion.app.tagStyle({ tag = "pilne", tint = "red" })"#,
        "inne",
    );
    assert!(!bad.ok());
    assert!(
        bad.error.contains("brulion.app.tagStyle: “tint” is one of"),
        "{}",
        bad.error
    );
    assert_eq!(app.engine.tag_styles()[0].tint, "info");
}

// ---- built-in views replaced (brulion.app.replaceView) ------------------------------------------------

#[test]
fn views_replaced() {
    let app = start();
    // Declared at the top level, before its view or after it; a view it lacks is kept, not shown.
    app.ok(
        "zadania",
        r#"
            brulion.app.replaceView("tasks", "tablica", { kolumny = 3, nazwa = "Zażółć" })
            brulion.view("tablica", function() return brulion.ui.text("tablica") end)
            brulion.app.replaceView("journals", "brak")
        "#,
    );
    assert_eq!(app.engine.view_replacements().len(), 2);
    let tasks = app
        .engine
        .view_replacement("tasks")
        .expect("tasks replaced");
    assert_eq!(tasks.extension, "zadania");
    assert_eq!(tasks.view, "tablica");
    assert_eq!(tasks.params["kolumny"].to_i64(), 3);
    assert_eq!(tasks.params["nazwa"].to_qstring(), "Zażółć");
    assert!(app.engine.view_replacement("journals").is_none()); // no view "brak": the built-in shows
    assert!(app.engine.view_replacement("calendar").is_none());
    let list = app.eval(
        "local r = brulion.app.replacedViews() return #r .. r[1].extension .. r[1].builtin .. r[1].view .. r[1].params.kolumny",
        "zadania",
    );
    assert!(list.ok(), "{}", list.error);
    assert_eq!(list.value.to_qstring(), "2zadaniataskstablica3");
    // Declared again: the same entry, its params new.
    let revision = app.engine.app_revision();
    assert!(
        app.eval(r#"brulion.app.replaceView("tasks", "tablica")"#, "zadania")
            .ok()
    );
    assert_eq!(app.engine.view_replacements().len(), 2);
    assert!(
        app.engine
            .view_replacement("tasks")
            .unwrap()
            .params
            .is_empty()
    );
    assert!(app.engine.app_revision() > revision);
    // Once loaded, a view it does not have is an error; so is a view that cannot be replaced.
    let missing = app.eval(r#"brulion.app.replaceView("calendar", "nic")"#, "zadania");
    assert!(!missing.ok());
    assert!(
        missing
            .error
            .contains("brulion.app.replaceView: the extension has no view “nic”"),
        "{}",
        missing.error
    );
    let settings = app.eval(
        r#"brulion.app.replaceView("settings", "tablica")"#,
        "zadania",
    );
    assert!(!settings.ok());
    assert!(
        settings
            .error
            .contains("“settings” cannot be replaced (one of journals, tasks"),
        "{}",
        settings.error
    );
    let bad_params = app.eval(
        r#"brulion.app.replaceView("tasks", "tablica", 7)"#,
        "zadania",
    );
    assert!(!bad_params.ok());
    assert!(
        bad_params.error.contains("argument 3 is the view's params"),
        "{}",
        bad_params.error
    );
    // Another extension's, declared later, wins the view.
    app.ok(
        "inne",
        r#"
            brulion.view("lista", function() return brulion.ui.text("lista") end)
            brulion.app.replaceView("tasks", "lista")
        "#,
    );
    assert_eq!(
        app.engine.view_replacement("tasks").unwrap().extension,
        "inne"
    );
    // Taken away by the built-in view's name (only one's own), then with its extension.
    let removed = app.eval(
        r#"return brulion.app.remove("replaceView", "tasks")"#,
        "inne",
    );
    assert!(removed.ok() && removed.value.to_bool(), "{}", removed.error);
    assert_eq!(
        app.engine.view_replacement("tasks").unwrap().extension,
        "zadania"
    );
    app.engine.unload("zadania");
    assert!(app.engine.view_replacement("tasks").is_none());
    assert!(app.engine.view_replacements().is_empty());
    // It changes the app: the permission "app".
    let denied = app.load_with(
        "bez",
        "brulion.view(\"v\", function() return brulion.ui.text(\"v\") end)\nbrulion.app.replaceView(\"tasks\", \"v\")",
        &[],
    );
    assert!(!denied.ok());
    assert!(
        denied.error.contains("brulion.app.replaceView"),
        "{}",
        denied.error
    );
}

#[test]
fn view_replacements_are_checked() {
    // {"x":"…"} is 8 bytes and the text.
    let rows: Vec<(&str, String, String, usize, &str)> = vec![
        ("tasks", "tasks".into(), "tablica".into(), 0, ""),
        (
            "journals, params",
            "journals".into(),
            "dziennik".into(),
            40,
            "",
        ),
        (
            "a view's longest name",
            "search".into(),
            "w".repeat(100),
            0,
            "",
        ),
        (
            "the largest params",
            "tags".into(),
            "v".into(),
            MAX_VIEW_REPLACEMENT_PARAMS,
            "",
        ),
        (
            "params too large",
            "tags".into(),
            "v".into(),
            MAX_VIEW_REPLACEMENT_PARAMS + 1,
            "params are at most 16384 bytes",
        ),
        (
            "no view",
            "tasks".into(),
            String::new(),
            0,
            "argument 2 is the name",
        ),
        (
            "a view's name too long",
            "tasks".into(),
            "w".repeat(101),
            0,
            "argument 2 is the name",
        ),
        (
            "the settings",
            "settings".into(),
            "v".into(),
            0,
            "“settings” cannot be replaced",
        ),
        (
            "a page",
            "page".into(),
            "v".into(),
            0,
            "“page” cannot be replaced",
        ),
        (
            "case matters",
            "Tasks".into(),
            "v".into(),
            0,
            "“Tasks” cannot be replaced",
        ),
    ];
    for (name, builtin, view, params_bytes, error) in rows {
        let params = if params_bytes > 0 {
            map([("x", vtext("a".repeat(params_bytes - 8)))])
        } else {
            VariantMap::new()
        };
        match view_replacement_from(&builtin, &view, &params) {
            Ok(r) => {
                assert!(error.is_empty(), "{name}");
                assert_eq!(r.builtin, builtin, "{name}");
                assert_eq!(r.view, view, "{name}");
                assert_eq!(r.params, params, "{name}");
                assert!(r.extension.is_empty(), "{name}");
            }
            Err(why) => assert!(!error.is_empty() && why.contains(error), "{name}: {why}"),
        }
    }
}

#[test]
fn view_replacements_name_at_most_100_of_an_unknown_view() {
    // A hostile name is not echoed whole.
    let why = view_replacement_from(&"x".repeat(1000), "v", &VariantMap::new()).unwrap_err();
    assert!(why.contains(&"x".repeat(100)));
    assert!(!why.contains(&"x".repeat(101)));
}

#[test]
fn view_replacements_tell_the_app() {
    // A declaration tells the app; the same one again changes nothing and gives nothing back.
    let app = start();
    app.ok(
        "t",
        r#"brulion.view("v", function() return brulion.ui.text("v") end)"#,
    );
    app.host.borrow_mut().changed.clear();
    let first = app.eval(
        r#"return brulion.app.replaceView("tasks", "v", { a = 1 })"#,
        "t",
    );
    assert!(first.ok(), "{}", first.error);
    assert!(first.value.is_null());
    assert_eq!(app.changed(), vec!["t"]);
    let revision = app.engine.app_revision();
    let again = app.eval(
        r#"return brulion.app.replaceView("tasks", "v", { a = 1 })"#,
        "t",
    );
    assert!(again.ok(), "{}", again.error);
    assert!(again.value.is_null());
    assert_eq!(app.engine.app_revision(), revision);
    assert_eq!(app.changed().len(), 1);
    // An item and a replaced view: the extension's unloading drops both and tells the app.
    assert!(
        app.eval(
            r#"brulion.app.contribute("statusbar", { id = "s", label = "S" })"#,
            "t"
        )
        .ok()
    );
    let before = app.engine.app_revision();
    app.engine.unload("t");
    assert!(app.engine.app_revision() > before);
    assert!(app.engine.view_replacements().is_empty());
}

#[test]
fn at_most_64_views_replaced() {
    // Eight extensions replace the eight views: 64; one more is refused, the 64 stay.
    let app = start();
    for i in 0..8 {
        app.ok(
            &format!("z{i}"),
            r#"
                brulion.view("v", function() return brulion.ui.text("v") end)
                for _, name in { "journals", "tasks", "calendar", "habits", "graph", "allPages", "tags", "search" } do
                    brulion.app.replaceView(name, "v")
                end
            "#,
        );
    }
    assert_eq!(app.engine.view_replacements().len(), 64);
    let more = app.load(
        "jeszcze",
        r#"
            brulion.view("v", function() return brulion.ui.text("v") end)
            brulion.app.replaceView("tasks", "v")
        "#,
    );
    assert!(!more.ok());
    assert!(
        more.error.contains("at most 64 views replaced"),
        "{}",
        more.error
    );
    assert_eq!(app.engine.view_replacements().len(), 64);
}

#[test]
fn unload_tells_the_app_what_it_had() {
    // Unloaded, an extension's app state goes and the app is told — whatever it had.
    let view = "brulion.view(\"v\", function() return brulion.ui.text(\"v\") end)\n";
    let rows = [
        (
            "a replaced view alone",
            format!("{view}brulion.app.replaceView(\"tasks\", \"v\")"),
        ),
        (
            "a theme and a style",
            "brulion.app.theme({ radius = 9 })\nbrulion.app.tagStyle({ tag = \"a\", tint = \"info\" })"
                .to_string(),
        ),
        (
            "a rule and a replaced view",
            format!(
                "{view}brulion.app.inputRule({{ match = \"->\", replace = \"→\" }})\nbrulion.app.replaceView(\"tasks\", \"v\")"
            ),
        ),
        (
            "a style and a replaced view",
            format!(
                "{view}brulion.app.tagStyle({{ tag = \"a\", tint = \"info\" }})\nbrulion.app.replaceView(\"tasks\", \"v\")"
            ),
        ),
    ];
    for (name, code) in rows {
        let app = start();
        app.ok("u", &code);
        let before = app.engine.app_revision();
        app.host.borrow_mut().changed.clear();
        app.engine.unload("u");
        assert!(app.engine.app_revision() > before, "{name}");
        assert!(app.changed().contains(&"u".to_string()), "{name}");
        assert!(
            app.engine.view_replacements().is_empty() && app.engine.tag_styles().is_empty(),
            "{name}"
        );
    }
}

#[test]
fn replaced_routes() {
    let r = ViewReplacement {
        extension: "zadania".into(),
        builtin: "tasks".into(),
        view: "tablica".into(),
        params: map([
            ("kolumny", Variant::Int(3)),
            ("query", vtext("status:open")),
            ("view", vtext("zły")),
        ]),
    };
    // The route's own parameters win over the declared ones; the reserved keys are the
    // replacement's.
    let shown = replaced_route(
        &map([
            ("view", vtext("tasks")),
            ("query", vtext("#pilne")),
            ("name", vtext("inna")),
        ]),
        &r,
    );
    assert_eq!(shown["view"], vtext("extension"));
    assert_eq!(shown["extension"], vtext("zadania"));
    assert_eq!(shown["name"], vtext("tablica"));
    assert_eq!(shown["replaces"], vtext("tasks"));
    assert_eq!(shown["query"], vtext("#pilne"));
    assert_eq!(shown["kolumny"].to_i64(), 3);
    assert_eq!(shown.len(), 6);
    // The built-in asked for, or another view: the route itself.
    let builtin = map([("view", vtext("tasks")), ("builtin", Variant::Bool(true))]);
    assert_eq!(replaced_route(&builtin, &r), builtin);
    let calendar = map([("view", vtext("calendar"))]);
    assert_eq!(replaced_route(&calendar, &r), calendar);
}

#[test]
fn stop_tells_the_app_only_what_it_had() {
    // Stopped, the engine's app state goes: a new revision when there was some, none when not.
    let rows = [
        (
            "an item",
            r#"brulion.app.contribute("statusbar", { id = "a", label = "A" })"#,
        ),
        ("a theme", "brulion.app.theme({ radius = 9 })"),
        (
            "an input rule",
            r#"brulion.app.inputRule({ match = "->", replace = "→" })"#,
        ),
        (
            "a tag style",
            r#"brulion.app.tagStyle({ tag = "pilne", tint = "danger" })"#,
        ),
        (
            "a replaced view",
            "brulion.view(\"v\", function() return brulion.ui.text(\"v\") end)\nbrulion.app.replaceView(\"tasks\", \"v\")",
        ),
    ];
    for (name, code) in rows {
        let app = start();
        app.ok("s", code);
        let before = app.engine.app_revision();
        app.engine.stop();
        assert!(app.engine.app_revision() > before, "{name}");
        let empty = app.engine.app_revision();
        app.engine.stop();
        assert_eq!(app.engine.app_revision(), empty, "{name}");
    }
}

// ---- the app's operations -----------------------------------------------------------------------------

#[test]
fn reading_needs_no_permission() {
    let app = start();
    let loaded = app.load_with(
        "r",
        r#"
            state = brulion.app.state()
            commands = brulion.app.commands()
            settings = brulion.app.settings()
            density = brulion.app.get("density")
        "#,
        &[],
    );
    assert!(loaded.ok(), "{}", loaded.error);
    let r = app.eval(
        r#"return state.view .. "," .. commands[1].id .. "," .. density"#,
        "r",
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "journals,go.calendar,comfortable");
    assert_eq!(app.host.borrow().asked_by[0], "r");
}

#[test]
fn changes_need_the_permission() {
    let rows = [
        ("set", r#"brulion.app.set("density", "compact")"#),
        ("navigate", r#"brulion.app.navigate("calendar")"#),
        ("open", r#"brulion.app.open("Dom")"#),
        ("back", "brulion.app.back()"),
        ("run", r#"brulion.app.run("go.calendar")"#),
        ("toast", r#"brulion.app.toast("Cześć")"#),
        ("theme", r##"brulion.app.theme({ accent = "#000" })"##),
        (
            "contribute",
            r#"brulion.app.contribute("statusbar", { id = "a", label = "A" })"#,
        ),
        ("remove", r#"brulion.app.remove("statusbar")"#),
        (
            "inputRule",
            r#"brulion.app.inputRule({ match = "->", replace = "→" })"#,
        ),
        (
            "tagStyle",
            r#"brulion.app.tagStyle({ tag = "pilne", tint = "danger" })"#,
        ),
        ("remove inputRule", r#"brulion.app.remove("inputRule")"#),
    ];
    for (name, code) in rows {
        let app = start();
        let loaded = app.load_with(
            "p",
            &format!("brulion.command(\"go\", function() {code} end)"),
            &["write"],
        );
        assert!(loaded.ok(), "{name}: {}", loaded.error);
        let r = app.engine.run_command("p", "go", &VariantMap::new());
        assert!(!r.ok(), "{name}");
        assert!(
            r.error.contains("permission denied: app"),
            "{name}: {}",
            r.error
        );
        for (operation, _) in &app.host.borrow().asked {
            assert!(!is_app_change(operation), "{name}: {operation}");
        }
    }
}

#[test]
fn changes_reach_the_host() {
    let app = start();
    app.ok(
        "c",
        r#"
            brulion.command("go", function(ctx)
                brulion.app.set("density", "compact")
                brulion.app.navigate({ view = "page", path = "Dom.md" })
                brulion.app.navigate("calendar")
                brulion.app.open("Projekty/Dom", { line = 3, side = true })
                brulion.app.back()
                brulion.app.run("go.calendar")
                brulion.app.toast("Gotowe — zażółć gęślą jaźń", { tone = "success", button = { label = "Cofnij", command = "go" } })
                return brulion.app.get("density")
            end)
        "#,
    );
    let r = app.engine.run_command("c", "go", &VariantMap::new());
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "compact");
    let host = app.host.borrow();
    let operations: Vec<&str> = host.asked.iter().map(|(o, _)| o.as_str()).collect();
    assert_eq!(
        operations,
        vec![
            "set", "navigate", "navigate", "open", "back", "run", "toast", "get"
        ]
    );
    assert_eq!(host.asked[1].1["route"].get("path").to_qstring(), "Dom.md");
    assert_eq!(host.asked[2].1["route"].to_qstring(), "calendar");
    assert_eq!(host.asked[3].1["line"].to_i64(), 3);
    assert!(host.asked[3].1["side"].to_bool());
    let toast = &host.asked[6].1;
    assert_eq!(toast["text"].to_qstring(), "Gotowe — zażółć gęślą jaźń");
    assert_eq!(toast["tone"].to_qstring(), "success");
    assert_eq!(toast["button"].get("command").to_qstring(), "go");
}

#[test]
fn host_errors_are_script_errors() {
    let app = start();
    app.ok(
        "e",
        r#"brulion.command("go", function() brulion.app.run("nope") end)"#,
    );
    let r = app.engine.run_command("e", "go", &VariantMap::new());
    assert!(!r.ok());
    assert!(
        r.error.contains("brulion.app.run: no command “nope”"),
        "{}",
        r.error
    );
    let g = app.eval(r#"return brulion.app.get("nothing")"#, "e");
    assert!(!g.ok());
    assert!(
        g.error.contains("brulion.app.get: no setting “nothing”"),
        "{}",
        g.error
    );
}

#[test]
fn arguments_are_checked() {
    let rows = [
        (
            "get no key",
            "brulion.app.get()",
            "argument 1 must be a string",
        ),
        (
            "set no value",
            r#"brulion.app.set("vim")"#,
            "argument 2 is the setting's new value",
        ),
        (
            "set a function",
            r#"brulion.app.set("vim", print)"#,
            "cannot pass a value of type function",
        ),
        (
            "navigate number",
            "brulion.app.navigate(3)",
            "a view's name",
        ),
        (
            "open empty",
            r#"brulion.app.open("  ")"#,
            "the page's name is empty",
        ),
        (
            "open bad option",
            r#"brulion.app.open("Dom", { lien = 3 })"#,
            "no option “lien”",
        ),
        (
            "open line zero",
            r#"brulion.app.open("Dom", { line = 0 })"#,
            "counted from 1",
        ),
        (
            "open options text",
            r#"brulion.app.open("Dom", "side")"#,
            "argument 2 is a table",
        ),
        (
            "toast empty",
            r#"brulion.app.toast("")"#,
            "the text is empty",
        ),
        (
            "toast tone",
            r#"brulion.app.toast("x", { tone = "pink" })"#,
            "“tone” is success",
        ),
        (
            "toast button",
            r#"brulion.app.toast("x", { button = { label = "x" } })"#,
            "a button is",
        ),
        (
            "toast option",
            r#"brulion.app.toast("x", { colour = "red" })"#,
            "no option “colour”",
        ),
        (
            "run number",
            "brulion.app.run(1)",
            "argument 1 must be a string",
        ),
        (
            "remove slot",
            r#"brulion.app.remove("nowhere")"#,
            "unknown slot “nowhere”",
        ),
        (
            "contribute no table",
            r#"brulion.app.contribute("toolbar", "x")"#,
            "argument 2 is the item",
        ),
        (
            "contributions slot",
            r#"brulion.app.contributions("x")"#,
            "unknown slot “x”",
        ),
    ];
    for (name, code, error) in rows {
        let app = start();
        app.ok(
            "a",
            &format!("brulion.command(\"go\", function() {code} end)"),
        );
        let r = app.engine.run_command("a", "go", &VariantMap::new());
        assert!(!r.ok(), "{name}");
        assert!(r.error.contains(error), "{name}: {}", r.error);
    }
}

#[test]
fn not_while_loading() {
    // What moves the UI never runs at the top level (it would on every save of the page).
    let rows = [
        ("set", r#"brulion.app.set("vim", true)"#),
        ("navigate", r#"brulion.app.navigate("calendar")"#),
        ("run", r#"brulion.app.run("go.calendar")"#),
        ("toast", r#"brulion.app.toast("x")"#),
    ];
    for (name, code) in rows {
        let app = start();
        let r = app.load("l", code);
        assert!(!r.ok(), "{name}");
        assert!(
            r.error.contains("cannot run while the extension loads"),
            "{name}: {}",
            r.error
        );
        assert!(app.host.borrow().asked.is_empty(), "{name}");
    }
}

#[test]
fn macros_cannot_change_the_app() {
    let app = start();
    app.ok(
        "m",
        r#"
            brulion.macro("theme", function(ctx) brulion.app.theme({ accent = string.char(35) .. "000" }) return "x" end)
            brulion.macro("set", function(ctx) brulion.app.set("vim", true) return "x" end)
            brulion.macro("item", function(ctx) brulion.app.contribute("statusbar", { id = "a", label = "A" }) return "x" end)
            brulion.macro("state", function(ctx) return brulion.app.state().view end)
        "#,
    );
    let args = map([("args", vtext(""))]);
    for name in ["theme", "set", "item"] {
        let r = app.engine.run_macro("m", name, &args, 250);
        assert!(
            !r.ok() && r.error.contains("cannot change the app"),
            "{name}: {}",
            r.error
        );
    }
    let state = app.engine.run_macro("m", "state", &args, 250);
    assert!(state.ok(), "{}", state.error);
    assert_eq!(state.value.to_qstring(), "journals");
    assert!(app.engine.themes().is_empty());
    assert!(app.engine.contributions("").is_empty());
}

#[test]
fn app_is_read_only() {
    let app = start();
    app.ok(
        "h",
        "brulion.command(\"go\", function() brulion.app.state = nil end)",
    );
    let r = app.engine.run_command("h", "go", &VariantMap::new());
    assert!(!r.ok());
    assert!(
        r.error.contains("readonly") || r.error.contains("read-only"),
        "{}",
        r.error
    );
}

#[test]
fn route_is_a_hook_event() {
    assert!(Engine::hook_events().contains(&"route"));
    let app = start();
    let loaded = app.load_with(
        "r",
        r#"
            seen = {}
            brulion.on("route", function(e) table.insert(seen, e.view .. ":" .. (e.page or "")) end)
        "#,
        &[],
    );
    assert!(loaded.ok(), "{}", loaded.error);
    let hooks = app.engine.hooks("route");
    assert_eq!(hooks.len(), 1);
    assert!(
        app.engine
            .run_hook(
                hooks[0].id,
                &map([("view", vtext("page")), ("page", vtext("Dom"))])
            )
            .ok()
    );
    let r = app.eval("return seen[1]", "r");
    assert_eq!(r.value.to_qstring(), "page:Dom");
}

#[test]
fn hostile_items() {
    // Megabytes of label, thousands of calls, nesting: refused or bounded, the engine fine.
    let app = start();
    let big = app.load(
        "h",
        r#"brulion.app.contribute("statusbar", { id = "a", label = string.rep("ą", 1e6) })"#,
    );
    assert!(!big.ok());
    assert!(big.error.contains("at most 100"), "{}", big.error);
    let looped = app.load(
        "h",
        r#"
            for i = 1, 100000 do
                brulion.app.contribute("statusbar", { id = "a", label = "n" .. (i % 7) })
            end
        "#,
    );
    assert!(
        looped.ok() || looped.status == Status::Timeout,
        "{}",
        looped.error
    );
    assert!(app.engine.contributions("statusbar").len() <= 1);
    assert!(app.eval("return 1 + 1", "h").ok() || !app.engine.is_loaded("h"));
}

// ---- a dry run (brulion-cli extension run / check) -------------------------------------------------------

/// A vault in memory with a dry-run host over it.
#[allow(clippy::type_complexity)]
fn dry_run_host(
    config: Option<&str>,
) -> (
    Rc<RefCell<Vault>>,
    Rc<RefCell<brulion_index::VaultIndex>>,
    Rc<RefCell<NotebookHost>>,
    Options,
) {
    let fs = MemFs::new();
    assert!(fs.mkdir_p(ROOT));
    if let Some(config) = config {
        assert!(fs.write_file(
            &format!("{ROOT}/.brulion/config.json"),
            config.as_bytes(),
            None
        ));
    }
    let mut vault = Vault::new(ROOT, STATE, Arc::new(fs), Arc::new(TestClock));
    vault.open().expect("the vault opens");
    let index = brulion_notebook::build_index(&mut vault);
    let options = Options {
        dry_run: true,
        ..Options::default()
    };
    let vault = Rc::new(RefCell::new(vault));
    let index = Rc::new(RefCell::new(index));
    let host = Rc::new(RefCell::new(NotebookHost::new(
        vault.clone(),
        index.clone(),
        options.clone(),
    )));
    (vault, index, host, options)
}

#[test]
fn dry_run_notes_the_changes() {
    let (vault, index, host, options) = dry_run_host(None);
    let engine = Engine::new();
    engine
        .start(host.clone(), ROOMY)
        .expect("the engine starts");
    let loaded = engine.load(&ext(
        "d",
        r#"
            brulion.command("go", function()
                brulion.app.set("density", "compact")
                brulion.app.navigate("calendar")
                return brulion.app.state().platform
            end)
        "#,
        &["app"],
    ));
    assert!(loaded.ok(), "{}", loaded.error);
    let r = engine.run_command("d", "go", &VariantMap::new());
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "cli");
    let host = host.borrow();
    let app = host.dry_app();
    assert_eq!(app.len(), 2);
    assert_eq!(app[0].get("operation").to_qstring(), "set");
    assert_eq!(app[0].get("key").to_qstring(), "density");
    assert_eq!(app[1].get("route").to_qstring(), "calendar");
    // A check reports the items and the theme a page's top level sets.
    let e = ext(
        "k",
        r#"
            brulion.command("go", function() end)
            brulion.app.contribute("toolbar", { id = "go", label = "Go", icon = "play", command = "go" })
            brulion.app.theme({ accent = string.char(35) .. "123456" })
            brulion.app.inputRule({ match = "->", replace = "→" })
            brulion.app.tagStyle({ tag = "pilne", tint = "danger", bar = false })
            brulion.view("tablica", function() return brulion.ui.text("t") end)
            brulion.app.replaceView("tasks", "tablica")
        "#,
        &["app"],
    );
    let report = check_extension(vault, index, &e, &options, ROOMY);
    assert!(
        report["ok"].to_bool(),
        "{}",
        report
            .get("error")
            .map(Variant::to_qstring)
            .unwrap_or_default()
    );
    assert_eq!(report["contributions"].to_list().len(), 1);
    assert_eq!(report["theme"].get("accent").to_qstring(), "#123456");
    assert_eq!(report["inputRules"].to_list().len(), 1);
    assert_eq!(
        report["inputRules"].to_list()[0]
            .get("replace")
            .to_qstring(),
        "→"
    );
    assert!(!report["tagStyles"].to_list()[0].get("bar").to_bool());
    assert_eq!(
        report["replacedViews"].to_list()[0]
            .get("builtin")
            .to_qstring(),
        "tasks"
    );
}

#[test]
fn dry_run_reads_the_notebooks_settings() {
    // brulion-cli has no app, but the notebook's own settings are in its config: brulion.app.get
    // and brulion.app.settings() read them; a device's setting is an error that says why.
    let (_vault, _index, host, _options) = dry_run_host(Some(
        "{\"journalsFolder\": \"Dziennik żółwia\", \"weekStartsOn\": 7, \"flashcards\": {\"tags\": \"fiszki, słówka\", \"clozeBold\": true}}",
    ));
    let engine = Engine::new();
    engine
        .start(host.clone(), ROOMY)
        .expect("the engine starts");
    let loaded = engine.load(&ext(
        "n",
        r#"
            brulion.command("go", function()
                local rows = {}
                for _, s in brulion.app.settings() do
                    rows[s.key] = s
                end
                return {
                    folder = brulion.app.get("journalsFolder"),
                    week = brulion.app.get("weekStartsOn"),
                    tags = brulion.app.get("flashcards.tags"),
                    bold = brulion.app.get("flashcards.clozeBold"),
                    mode = rows.journalMode.value,
                    modes = #rows.journalMode.options,
                    scope = rows.journalsFolder.scope,
                    label = rows.themePage.label,
                    density = rows.density == nil,
                }
            end)
        "#,
        &["app"],
    ));
    assert!(loaded.ok(), "{}", loaded.error);
    let r = engine.run_command("n", "go", &VariantMap::new());
    assert!(r.ok(), "{}", r.error);
    let v = &r.value;
    assert_eq!(v.get("folder").to_qstring(), "Dziennik żółwia");
    assert_eq!(v.get("week").to_qstring(), "sunday");
    assert_eq!(v.get("tags").to_qstring(), "fiszki, słówka");
    assert!(v.get("bold").to_bool());
    assert_eq!(v.get("mode").to_qstring(), "outline");
    assert_eq!(v.get("modes").to_i64(), 2);
    assert_eq!(v.get("scope").to_qstring(), "notebook");
    assert!(
        v.get("label")
            .to_qstring()
            .contains("Settings → Appearance"),
        "{}",
        v.get("label").to_qstring()
    );
    assert!(v.get("density").to_bool()); // (a device's setting is not listed)
    // A device's setting, and one there is not at all: errors that say what is there.
    let loaded = engine.load(&ext(
        "m",
        r#"
            brulion.command("device", function() return brulion.app.get("density") end)
        "#,
        &["app"],
    ));
    assert!(loaded.ok(), "{}", loaded.error);
    let device = engine.run_command("m", "device", &VariantMap::new());
    assert!(!device.ok());
    assert!(
        device.error.contains("no setting “density” here"),
        "{}",
        device.error
    );
    assert!(
        device.error.contains("only the notebook's own"),
        "{}",
        device.error
    );
    assert!(host.borrow().dry_app().is_empty()); // (reading changes nothing)
}

#[test]
fn app_is_not_there_without_the_app() {
    let fs = MemFs::new();
    assert!(fs.mkdir_p(ROOT));
    let mut vault = Vault::new(ROOT, STATE, Arc::new(fs), Arc::new(TestClock));
    vault.open().expect("the vault opens");
    let index = brulion_notebook::build_index(&mut vault);
    let host = Rc::new(RefCell::new(NotebookHost::new(
        Rc::new(RefCell::new(vault)),
        Rc::new(RefCell::new(index)),
        Options::default(),
    )));
    let engine = Engine::new();
    engine.start(host, ROOMY).expect("the engine starts");
    let loaded = engine.load(&ext(
        "n",
        "brulion.command(\"go\", function() return brulion.app.state() end)",
        &["app"],
    ));
    assert!(loaded.ok(), "{}", loaded.error);
    let r = engine.run_command("n", "go", &VariantMap::new());
    assert!(!r.ok());
    assert!(
        r.error.contains("the app is not running here"),
        "{}",
        r.error
    );
}
