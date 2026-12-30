//! End-to-end integration tests for the compiled Rust WebAssembly Habits plugin (`nawyki.wasm`)
//! running inside `WasmEngine` over `NotebookHost`.

#![allow(clippy::useless_vec, clippy::type_complexity)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::macros::macro_view_from;
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::viewtree::{CheckState, Control, DayState, LineContent, parse_view};
use brulion_extensions::{CallResult, Status, Variant, VariantExt, VariantMap, vmap, vtext};
use brulion_index::VaultIndex;
use brulion_markdown::{macro_arguments, macro_view_text};
use brulion_notebook::dialect_config;
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, WasmPlugin};
use jiff::Span;
use jiff::civil::{Date, DateTime, Weekday, date};
use jiff::tz::TimeZone;

const ID: &str = "nawyki";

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

fn nawyki_wasm_bytes() -> Vec<u8> {
    brulion_wasm_plugins::builtin_wasm_plugin("nawyki")
        .expect("built-in nawyki.wasm must be embedded")
        .bytes
}

fn nov_3() -> DateTime {
    date(2026, 11, 3).at(9, 0, 0, 0)
}

fn plus_days(day: Date, n: i64) -> Date {
    day.checked_add(Span::new().days(n)).unwrap()
}

fn params<const N: usize>(entries: [(&str, Variant); N]) -> VariantMap {
    let mut map = VariantMap::new();
    for (k, v) in entries {
        map.insert(k.to_string(), v);
    }
    map
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[derive(Clone, Debug)]
struct Sched {
    kind: &'static str,
    interval: i64,
    weekdays: Vec<i64>,
    month_day: i64,
    times: i64,
    period: &'static str,
}

fn days(interval: i64) -> Sched {
    Sched {
        kind: "days",
        interval,
        weekdays: vec![],
        month_day: 0,
        times: 1,
        period: "week",
    }
}
fn weekdays(list: &[i64], interval: i64) -> Sched {
    Sched {
        kind: "weekdays",
        interval,
        weekdays: list.to_vec(),
        month_day: 0,
        times: 1,
        period: "week",
    }
}
fn month_day(day: i64, interval: i64) -> Sched {
    Sched {
        kind: "monthDay",
        interval,
        weekdays: vec![],
        month_day: day,
        times: 1,
        period: "week",
    }
}
fn times(n: i64, period: &'static str, interval: i64) -> Sched {
    Sched {
        kind: "times",
        interval,
        weekdays: vec![],
        month_day: 0,
        times: n,
        period,
    }
}

const WEEK: &str = "week";
const MONTH: &str = "month";
const YEAR: &str = "year";

fn int_list(v: &Variant) -> Vec<i64> {
    v.to_list().iter().map(|x| x.to_i64()).collect()
}

fn journals_of(spec: &str, name: &str) -> Vec<(String, String)> {
    spec.split(' ')
        .filter(|item| !item.is_empty())
        .map(|item| {
            let (day, mark) = item.split_once(':').unwrap_or((item, ""));
            let mark = match mark {
                "x" => "x",
                "-" => "-",
                _ => " ",
            };
            (
                format!("journals/{day}.md"),
                format!("- [{mark}] {name} #nawyk\n"),
            )
        })
        .collect()
}

fn states_text(days: &[Variant]) -> String {
    days.iter()
        .map(|d| match d.get("state").to_qstring().as_str() {
            "outside" => '.',
            "future" => 'f',
            "rest" => '_',
            "due" => '!',
            "done" => 'x',
            "skipped" => '-',
            "missed" => 'm',
            _ => '?',
        })
        .collect()
}

#[derive(Clone)]
struct Opts {
    language: &'static str,
    ui_language: &'static str,
    week_start: Weekday,
    journal_format: &'static str,
    write_permission: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            language: "pl",
            ui_language: "pl",
            week_start: Weekday::Monday,
            journal_format: "",
            write_permission: true,
        }
    }
}

struct Habits {
    fs: Arc<MemFs>,
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    host: Rc<RefCell<NotebookHost>>,
    engine: WasmEngine,
    logs: Rc<RefCell<Vec<String>>>,
}

fn open(files: &[(&str, &str)]) -> Habits {
    open_at(files, &Opts::default(), nov_3())
}

fn open_with(files: &[(&str, &str)], o: &Opts) -> Habits {
    open_at(files, o, nov_3())
}

fn open_at(files: &[(&str, &str)], o: &Opts, now: DateTime) -> Habits {
    let fs = Arc::new(MemFs::new());
    assert!(fs.mkdir_p("/vault"));
    for &(path, content) in files {
        assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
    }
    let mut vault = Vault::new("/vault", "/state", fs.clone(), Arc::new(FixedClock));
    vault.open().expect("open mem vault");
    let mut cfg = dialect_config(vault.config());
    cfg.week_starts_on = o.week_start;
    if !o.journal_format.is_empty() {
        cfg.journal_file_format = o.journal_format.into();
    }
    let mut index = VaultIndex::new(cfg);
    for &(path, content) in files {
        index.update(path, content);
    }
    vault.take_events();

    let vault = Rc::new(RefCell::new(vault));
    let index = Rc::new(RefCell::new(index));
    let clock = Rc::new(Cell::new(now));
    let options = HostOptions {
        now: Some(Rc::new(move || clock.get())),
        language: o.language.into(),
        ui_language: o.ui_language.into(),
        update_index: true,
        ..HostOptions::default()
    };
    let logs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let host = Rc::new(RefCell::new(NotebookHost::new(
        vault.clone(),
        index.clone(),
        options,
    )));
    {
        let logs_cb = logs.clone();
        host.borrow_mut().on_log = Some(Box::new(move |ext, msg| {
            logs_cb.borrow_mut().push(format!("{ext}: {msg}"));
        }));
    }

    let engine = WasmEngine::new();
    engine
        .start(host.clone(), WasmLimits::default())
        .expect("start wasm engine");

    let mut plugin = WasmPlugin::new(ID, nawyki_wasm_bytes());
    if o.write_permission {
        plugin = plugin.permissions(["write"]);
    }
    let loaded = engine.load(&plugin);
    assert!(loaded.ok(), "load nawyki.wasm failed: {}", loaded.error);

    Habits {
        fs,
        vault,
        index,
        host,
        engine,
        logs,
    }
}

impl Habits {
    fn on_disk(&self, path: &str) -> String {
        match self.fs.file(&format!("/vault/{path}")) {
            Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            None => "<missing>".into(),
        }
    }

    fn edit(&self, path: &str, content: &str) {
        assert!(
            self.vault
                .borrow_mut()
                .write_text(path, content, ChangeSource::User)
        );
        self.index.borrow_mut().update(path, content);
    }

    fn run(&self, name: &str, args: VariantMap) -> CallResult {
        self.engine.run_command(
            ID,
            name,
            &params([
                ("page", vtext("")),
                ("selection", vtext("")),
                ("args", Variant::Map(args)),
            ]),
        )
    }

    fn command(&self, name: &str, args: VariantMap) -> Variant {
        let r = self.run(name, args);
        assert!(r.ok(), "{name} failed: {}", r.error);
        Variant::Map(r.value.to_map())
    }

    fn schedule(&self, text: &str) -> Variant {
        self.command("schedule", params([("text", vtext(text))]))
    }

    fn list(&self, date: &str, days: i64) -> Variant {
        let mut args = params([("days", Variant::Int(days))]);
        if !date.is_empty() {
            args.insert("date".into(), vtext(date));
        }
        self.command("list", args)
    }

    fn list7(&self, date: &str) -> Variant {
        self.list(date, 7)
    }

    fn set(&self, name: &str, state: &str, date: &str) -> Variant {
        let mut args = params([("name", vtext(name)), ("state", vtext(state))]);
        if !date.is_empty() {
            args.insert("date".into(), vtext(date));
        }
        self.command("set", args)
    }

    fn render(&self, params: VariantMap) -> Variant {
        let r = self.engine.render(ID, "month", &params);
        assert!(r.ok(), "render month failed: {}", r.error);
        Variant::Map(r.value.to_map())
    }

    fn render0(&self) -> Variant {
        self.render(VariantMap::new())
    }

    fn act(&self, args: &VariantMap) -> CallResult {
        self.engine.act(ID, "month", "set", args)
    }

    fn act_named(&self, action: &str, args: &VariantMap) -> CallResult {
        self.engine.act(ID, "month", action, args)
    }

    fn tick_args(&self, name: &str, day: &str, state: &str) -> VariantMap {
        params([
            ("name", vtext(name)),
            ("page", Variant::Bool(false)),
            ("date", vtext(day)),
            ("state", vtext(state)),
        ])
    }

    fn run_macro_seria(&self, arguments: &str) -> CallResult {
        let ctx = params([
            (
                "args",
                Variant::List(macro_arguments(arguments).into_iter().map(vtext).collect()),
            ),
            ("text", vtext(arguments)),
            ("page", vtext("2026-11-03")),
            ("path", vtext("journals/2026-11-03.md")),
            ("date", vtext("2026-11-03")),
        ]);
        self.engine.run_macro(ID, "seria", &ctx, None)
    }
}

fn habit_in(list: &Variant, name: &str) -> Variant {
    list.get("habits")
        .to_list()
        .into_iter()
        .find(|h| h.get("name").to_qstring() == name)
        .unwrap_or(Variant::Null)
}

fn children(node: &Variant) -> Vec<Variant> {
    node.get("children").to_list()
}

fn child(node: &Variant, i: usize) -> Variant {
    children(node).get(i).cloned().unwrap_or(Variant::Null)
}

fn at(list: &[Variant], i: usize) -> Variant {
    list.get(i).cloned().unwrap_or(Variant::Null)
}

fn cards(view: &Variant) -> Vec<Variant> {
    children(view)
        .into_iter()
        .filter(|n| n.get("type").to_qstring() == "card")
        .collect()
}

fn card_of(view: &Variant, name: &str) -> Variant {
    for card in cards(view) {
        let c = children(&card);
        let Some(first) = c.first() else {
            continue;
        };
        let kind = first.get("type").to_qstring();
        if kind == "text" && first.get("text").to_qstring() == name {
            return card;
        }
        if kind == "row" && child(first, 1).get("text").to_qstring() == name {
            return card;
        }
    }
    Variant::Null
}

fn month_of(card: &Variant) -> Variant {
    children(card)
        .into_iter()
        .find(|n| n.get("type").to_qstring() == "month")
        .unwrap_or(Variant::Null)
}

fn text(v: &Variant, key: &str) -> String {
    v.get(key).to_qstring()
}

fn simplified(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn check_sched(s: &Variant, expected: &Sched, what: &str) {
    assert_eq!(text(s, "kind"), expected.kind, "{what}");
    assert_eq!(s.get("interval").to_i64(), expected.interval, "{what}");
    assert_eq!(int_list(&s.get("weekdays")), expected.weekdays, "{what}");
    assert_eq!(s.get("monthDay").to_i64(), expected.month_day, "{what}");
    assert_eq!(s.get("times").to_i64(), expected.times, "{what}");
}

// ---- Manifest metadata & localization ---------------------------------------------------------

#[test]
fn manifest_metadata_and_localization() {
    // Polish manifest
    let h_pl = open(&[]);
    let m_pl = h_pl.engine.manifest_of(ID).expect("pl manifest");
    assert_eq!(m_pl.id, "nawyki");
    assert_eq!(m_pl.name, "Nawyki");
    assert_eq!(m_pl.description, "Codzienne punkty odhaczane w dzienniku");
    assert_eq!(m_pl.permissions, vec!["write"]);

    let cmds_pl = h_pl.engine.commands();
    let palette_pl: Vec<(&str, &str)> = cmds_pl
        .iter()
        .filter(|c| c.palette)
        .map(|c| (c.name.as_str(), c.label.as_str()))
        .collect();
    assert_eq!(
        palette_pl,
        vec![
            ("add", "Nawyki: dodaj nawyk"),
            ("tick", "Nawyki: odhacz nawyk"),
        ]
    );
    let hidden_pl: Vec<&str> = cmds_pl
        .iter()
        .filter(|c| !c.palette)
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(
        hidden_pl,
        vec!["delete", "list", "schedule", "set", "stats", "update"]
    );

    let views_pl = h_pl.engine.views();
    assert_eq!(views_pl.len(), 2);
    let dzien_pl = views_pl.iter().find(|v| v.name == "dzien").unwrap();
    assert_eq!(dzien_pl.label, "Nawyki dnia");
    assert_eq!(dzien_pl.icon, "flame");
    assert_eq!(dzien_pl.panel, "journal");
    assert_eq!(dzien_pl.actions, vec!["set"]);
    let month_pl = views_pl.iter().find(|v| v.name == "month").unwrap();
    assert_eq!(month_pl.icon, "flame");
    assert!(month_pl.panel.is_empty());
    assert_eq!(month_pl.actions, vec!["set"]);

    let macros_pl = h_pl.engine.macros();
    assert_eq!(macros_pl.len(), 1);
    assert_eq!(macros_pl[0].name, "seria");
    assert_eq!(
        macros_pl[0].description,
        "Seria nawyku, najdłuższa i wykonanie"
    );
    assert_eq!(macros_pl[0].arguments, vec!["nawyk"]);
    assert_eq!(macros_pl[0].example, "Czytanie");

    // English manifest
    let h_en = open_with(
        &[],
        &Opts {
            language: "en",
            ui_language: "en",
            ..Opts::default()
        },
    );
    let m_en = h_en.engine.manifest_of(ID).expect("en manifest");
    assert_eq!(m_en.name, "Habits");
    assert_eq!(
        m_en.description,
        "Recurring points of the day, ticked in the journal"
    );
    let palette_en: Vec<String> = h_en
        .engine
        .commands()
        .into_iter()
        .filter(|c| c.palette)
        .map(|c| c.label)
        .collect();
    assert_eq!(
        palette_en,
        vec!["Habits: add a habit", "Habits: tick a habit"]
    );
    let dzien_en = h_en
        .engine
        .views()
        .into_iter()
        .find(|v| v.name == "dzien")
        .unwrap();
    assert_eq!(dzien_en.label, "The day's habits");
    let macro_en = &h_en.engine.macros()[0];
    assert_eq!(macro_en.arguments, vec!["habit"]);
    assert_eq!(macro_en.example, "Reading");

    // German manifest
    let h_de = open_with(
        &[],
        &Opts {
            language: "de",
            ui_language: "de",
            ..Opts::default()
        },
    );
    let m_de = h_de.engine.manifest_of(ID).expect("de manifest");
    assert_eq!(m_de.name, "Gewohnheiten");
    let dzien_de = h_de
        .engine
        .views()
        .into_iter()
        .find(|v| v.name == "dzien")
        .unwrap();
    assert_eq!(dzien_de.label, "Gewohnheiten des Tages");
    assert_eq!(h_de.engine.macros()[0].example, "Lesen");
}

// ---- Schedules --------------------------------------------------------------------------------

#[test]
fn schedule_parse_all_languages() {
    let rows: Vec<(&str, &str, Sched)> = vec![
        ("empty", "", days(1)),
        ("tak", "tak", days(1)),
        ("yes", "yes", days(1)),
        ("true", "true", days(1)),
        ("codziennie", "codziennie", days(1)),
        ("Codziennie capitalised", "  Codziennie ", days(1)),
        ("daily", "daily", days(1)),
        ("every day", "every day", days(1)),
        ("co 2 dni", "co 2 dni", days(2)),
        ("every 3 days", "every 3 days", days(3)),
        ("with repeat mark", "🔁 codziennie", days(1)),
        (
            "w dni robocze",
            "w dni robocze",
            weekdays(&[1, 2, 3, 4, 5], 1),
        ),
        (
            "every weekday",
            "every weekday",
            weekdays(&[1, 2, 3, 4, 5], 1),
        ),
        ("pn, śr, pt", "pn, śr, pt", weekdays(&[1, 3, 5], 1)),
        ("without diacritics", "pn, sr, pt", weekdays(&[1, 3, 5], 1)),
        (
            "poniedziałek i czwartek",
            "poniedziałek i czwartek",
            weekdays(&[1, 4], 1),
        ),
        ("mon, fri", "mon, fri", weekdays(&[1, 5], 1)),
        ("weekend", "sobota, niedziela", weekdays(&[6, 7], 1)),
        (
            "co tydzień w poniedziałek, piątek",
            "co tydzień w poniedziałek, piątek",
            weekdays(&[1, 5], 1),
        ),
        (
            "every 2 weeks on Monday",
            "every 2 weeks on Monday",
            weekdays(&[1], 2),
        ),
        ("w każdy piątek", "w każdy piątek", weekdays(&[5], 1)),
        ("co tydzień = once a week", "co tydzień", times(1, WEEK, 1)),
        ("every week", "every week", times(1, WEEK, 1)),
        ("every 2 weeks", "every 2 weeks", times(1, WEEK, 2)),
        ("co miesiąc", "co miesiąc", times(1, MONTH, 1)),
        ("every year", "every year", times(1, YEAR, 1)),
        ("co miesiąc 15.", "co miesiąc 15.", month_day(15, 1)),
        (
            "every month on the 15th",
            "every month on the 15th",
            month_day(15, 1),
        ),
        (
            "co miesiąc ostatniego",
            "co miesiąc ostatniego",
            month_day(0, 1),
        ),
        (
            "every month on the last",
            "every month on the last",
            month_day(0, 1),
        ),
        ("when done ignored", "codziennie po wykonaniu", days(1)),
        ("3 razy w tygodniu", "3 razy w tygodniu", times(3, WEEK, 1)),
        (
            "3 razy w tygodniu.",
            "3 razy w tygodniu.",
            times(3, WEEK, 1),
        ),
        ("3x w tygodniu", "3x w tygodniu", times(3, WEEK, 1)),
        ("3× w tygodniu", "3× w tygodniu", times(3, WEEK, 1)),
        ("3x/tydz", "3x/tydz", times(3, WEEK, 1)),
        ("3/tydzień", "3/tydzień", times(3, WEEK, 1)),
        ("3 dni w tygodniu", "3 dni w tygodniu", times(3, WEEK, 1)),
        ("raz w tygodniu", "raz w tygodniu", times(1, WEEK, 1)),
        (
            "dwa razy w miesiącu",
            "dwa razy w miesiącu",
            times(2, MONTH, 1),
        ),
        (
            "DWA RAZY W MIESIĄCU",
            "DWA RAZY W MIESIĄCU",
            times(2, MONTH, 1),
        ),
        (
            "5 razy na 2 tygodnie",
            "5 razy na 2 tygodnie",
            times(5, WEEK, 2),
        ),
        ("raz w roku", "raz w roku", times(1, YEAR, 1)),
        ("3 times a week", "3 times a week", times(3, WEEK, 1)),
        ("3x a week", "3x a week", times(3, WEEK, 1)),
        ("3 per week", "3 per week", times(3, WEEK, 1)),
        ("3x/week", "3x/week", times(3, WEEK, 1)),
        ("once a week", "once a week", times(1, WEEK, 1)),
        ("twice a month", "twice a month", times(2, MONTH, 1)),
        (
            "3 times every 2 weeks",
            "3 times every 2 weeks",
            times(3, WEEK, 2),
        ),
        ("3 times in a week", "3 times in a week", times(3, WEEK, 1)),
        ("7 a week", "7 razy w tygodniu", times(7, WEEK, 1)),
        ("31 a month", "31 razy w miesiącu", times(31, MONTH, 1)),
        (
            "14 every 2 weeks",
            "14 razy na 2 tygodnie",
            times(14, WEEK, 2),
        ),
        // German
        ("täglich", "täglich", days(1)),
        ("alle 2 Tage", "alle 2 Tage", days(2)),
        ("werktags", "werktags", weekdays(&[1, 2, 3, 4, 5], 1)),
        ("Mo, Mi, Fr", "Mo, Mi, Fr", weekdays(&[1, 3, 5], 1)),
        ("3-mal pro Woche", "3-mal pro Woche", times(3, WEEK, 1)),
        ("3 mal pro Woche", "3 mal pro Woche", times(3, WEEK, 1)),
        ("3x pro Woche", "3x pro Woche", times(3, WEEK, 1)),
        ("einmal im Monat", "einmal im Monat", times(1, MONTH, 1)),
        ("Zweimal pro Woche", "Zweimal pro Woche", times(2, WEEK, 1)),
        ("fünfmal im Jahr", "fünfmal im Jahr", times(5, YEAR, 1)),
        ("3 Tage pro Woche", "3 Tage pro Woche", times(3, WEEK, 1)),
        ("5-mal in 2 Wochen", "5-mal in 2 Wochen", times(5, WEEK, 2)),
        (
            "3-mal in 2 Monaten",
            "3-mal in 2 Monaten",
            times(3, MONTH, 2),
        ),
    ];
    let h = open(&[]);
    for (name, input, expected) in rows {
        let s = h.schedule(input);
        assert!(!s.to_map().contains_key("error"), "{name}: {input}");
        check_sched(&s, &expected, name);
        if expected.kind == "times" {
            assert_eq!(text(&s, "period"), expected.period, "{name}");
        }
    }
}

#[test]
fn schedule_malformed_refused() {
    let rows = [
        ("words", "kiedy mi się zachce"),
        ("every other tuesday", "co drugi wtorek"),
        ("nth weekday of a month", "every month on the 2nd Tuesday"),
        ("8 a week", "8 razy w tygodniu"),
        ("0 a week", "0 razy w tygodniu"),
        ("32 a month", "32 razy w miesiącu"),
        ("no period", "3 razy"),
        ("unknown period", "3 razy w dekadzie"),
        ("huge interval", "3 razy na 5000 tygodni"),
        ("huge days interval", "co 5000 dni"),
        ("every 2nd business day", "every 2 weekdays"),
        ("only punctuation", "!!!"),
        ("negative", "-3 razy w tygodniu"),
        ("huge count", "99999999999 razy w roku"),
        ("overflow count", "99999999999999999999999999 razy w roku"),
        ("8 mal pro Woche", "8-mal pro Woche"),
        ("German, no period", "3-mal"),
        ("replacement char", "\u{FFFD} razy w tygodniu"),
    ];
    let h = open(&[]);
    for (name, input) in rows {
        assert_eq!(
            text(&h.schedule(input), "error"),
            "not_understood",
            "{name}"
        );
    }
}

#[test]
fn schedule_format_roundtrip_and_words() {
    let roundtrip: Vec<(&str, &str, Sched)> = vec![
        ("daily", "codziennie", days(1)),
        ("every 2 days", "co 2 dni", days(2)),
        ("weekdays", "w dni robocze", weekdays(&[1, 2, 3, 4, 5], 1)),
        ("mon wed fri", "pn, śr, pt", weekdays(&[1, 3, 5], 1)),
        ("sat sun", "sob, nd", weekdays(&[6, 7], 1)),
        (
            "every 2 weeks on monday",
            "every 2 weeks on Monday",
            weekdays(&[1], 2),
        ),
        ("15th", "co miesiąc 15.", month_day(15, 1)),
        ("last", "co miesiąc ostatniego", month_day(0, 1)),
        (
            "every 3 months on the 1st",
            "every 3 months on the 1st",
            month_day(1, 3),
        ),
        ("once a week", "raz w tygodniu", times(1, WEEK, 1)),
        ("3 a week", "3 razy w tygodniu", times(3, WEEK, 1)),
        ("2 a month", "2 razy w miesiącu", times(2, MONTH, 1)),
        ("once a year", "raz w roku", times(1, YEAR, 1)),
        ("once every 2 weeks", "every 2 weeks", times(1, WEEK, 2)),
        ("5 every 2 weeks", "5 razy na 2 tygodnie", times(5, WEEK, 2)),
        (
            "3 every 2 months",
            "3 razy na 2 miesiące",
            times(3, MONTH, 2),
        ),
        ("2 every 5 years", "2 razy na 5 lat", times(2, YEAR, 5)),
    ];
    let h = open(&[]);
    for (name, input, expected) in roundtrip {
        for lang in ["pl", "en", "de"] {
            h.host.borrow_mut().set_languages("pl", lang);
            let first = h.schedule(input);
            assert_eq!(text(&first, "kind"), expected.kind, "{name} {lang}");
            let words = text(&first, "words");
            assert!(!words.is_empty(), "{name} {lang}");
            let back = h.schedule(&words);
            assert!(
                !back.to_map().contains_key("error"),
                "{name} {lang}: {words}"
            );
            check_sched(&back, &expected, &format!("{name} {lang}: {words}"));
            assert_eq!(text(&back, "period"), expected.period, "{name} {lang}");
        }
    }

    let exact_words = [
        ("codziennie", "tak", "pl", "codziennie"),
        ("every day", "codziennie", "en", "every day"),
        ("3 razy w tygodniu", "3x/tydz", "pl", "3 razy w tygodniu"),
        ("raz w miesiącu", "once a month", "pl", "raz w miesiącu"),
        (
            "twice a month",
            "dwa razy w miesiącu",
            "en",
            "twice a month",
        ),
        (
            "5 razy na 2 tygodnie",
            "5 times every 2 weeks",
            "pl",
            "5 razy na 2 tygodnie",
        ),
        (
            "3 razy na 5 lat",
            "3 razy na 5 lat",
            "pl",
            "3 razy na 5 lat",
        ),
        (
            "3 times every 2 months",
            "3 razy na 2 miesiące",
            "en",
            "3 times every 2 months",
        ),
        ("w dni robocze", "every weekday", "pl", "w dni robocze"),
        ("Mon, Wed, Fri", "pn, śr, pt", "en", "Mon, Wed, Fri"),
        ("pn, śr, pt", "mon, wed, fri", "pl", "pn, śr, pt"),
        ("täglich", "every day", "de", "täglich"),
        ("alle 2 Tage", "co 2 dni", "de", "alle 2 Tage"),
        ("werktags", "every weekday", "de", "werktags"),
        ("Mo., Mi., Fr.", "mon, wed, fri", "de", "Mo., Mi., Fr."),
        ("3-mal pro Woche", "3x/week", "de", "3-mal pro Woche"),
        ("einmal pro Monat", "once a month", "de", "einmal pro Monat"),
        (
            "zweimal pro Jahr",
            "2 razy w roku",
            "de",
            "zweimal pro Jahr",
        ),
        (
            "5-mal in 2 Wochen",
            "5 times every 2 weeks",
            "de",
            "5-mal in 2 Wochen",
        ),
        ("alle 2 Wochen", "every 2 weeks", "de", "alle 2 Wochen"),
    ];
    for (name, input, lang, words) in exact_words {
        h.host.borrow_mut().set_languages("pl", lang);
        assert_eq!(text(&h.schedule(input), "words"), words, "{name}");
    }
}

#[test]
fn scheduled_due_days() {
    struct Row {
        name: &'static str,
        schedule: &'static str,
        expected: Sched,
        start: Date,
        day: Date,
        week_start: i8,
        due: bool,
    }
    let row = |name, schedule, expected, start, day, week_start, due| Row {
        name,
        schedule,
        expected,
        start,
        day,
        week_start,
        due,
    };
    let nov1 = date(2026, 11, 1);
    let rows = vec![
        row("daily on start", "codziennie", days(1), nov1, nov1, 1, true),
        row(
            "daily before start",
            "codziennie",
            days(1),
            nov1,
            date(2026, 10, 31),
            1,
            false,
        ),
        row(
            "every 2 days, 2nd",
            "co 2 dni",
            days(2),
            nov1,
            date(2026, 11, 2),
            1,
            false,
        ),
        row(
            "every 2 days, 3rd",
            "co 2 dni",
            days(2),
            nov1,
            date(2026, 11, 3),
            1,
            true,
        ),
        row(
            "every 2 days across year",
            "co 2 dni",
            days(2),
            date(2026, 12, 31),
            date(2027, 1, 2),
            1,
            true,
        ),
        row(
            "mon/fri on friday",
            "pn, pt",
            weekdays(&[1, 5], 1),
            nov1,
            date(2026, 11, 6),
            1,
            true,
        ),
        row(
            "mon/fri on thursday",
            "pn, pt",
            weekdays(&[1, 5], 1),
            nov1,
            date(2026, 11, 5),
            1,
            false,
        ),
        row(
            "2 weeks: next week's mon",
            "co 2 tygodnie w poniedziałek",
            weekdays(&[1], 2),
            date(2026, 11, 4),
            date(2026, 11, 9),
            1,
            false,
        ),
        row(
            "2 weeks: mon after",
            "co 2 tygodnie w poniedziałek",
            weekdays(&[1], 2),
            date(2026, 11, 4),
            date(2026, 11, 16),
            1,
            true,
        ),
        row(
            "2 weeks across year",
            "every 2 weeks on Monday",
            weekdays(&[1], 2),
            date(2026, 12, 28),
            date(2027, 1, 11),
            1,
            true,
        ),
        row(
            "2 weeks across year, off",
            "every 2 weeks on Monday",
            weekdays(&[1], 2),
            date(2026, 12, 28),
            date(2027, 1, 4),
            1,
            false,
        ),
        row(
            "2 weeks Sunday weeks",
            "every 2 weeks on Sunday",
            weekdays(&[7], 2),
            date(2026, 11, 2),
            date(2026, 11, 8),
            7,
            false,
        ),
        row(
            "2 weeks Sunday weeks same week",
            "every 2 weeks on Monday, Sunday",
            weekdays(&[1, 7], 2),
            date(2026, 11, 1),
            date(2026, 11, 2),
            7,
            true,
        ),
        row(
            "31st in April is 30th",
            "every month on the 31st",
            month_day(31, 1),
            date(2026, 1, 1),
            date(2026, 4, 30),
            1,
            true,
        ),
        row(
            "last day of leap Feb",
            "co miesiąc ostatniego",
            month_day(0, 1),
            date(2028, 1, 1),
            date(2028, 2, 29),
            1,
            true,
        ),
        row(
            "last day 28th of leap year",
            "co miesiąc ostatniego",
            month_day(0, 1),
            date(2028, 1, 1),
            date(2028, 2, 28),
            1,
            false,
        ),
        row(
            "every 3 months off month",
            "every 3 months on the 1st",
            month_day(1, 3),
            date(2026, 11, 1),
            date(2026, 12, 1),
            1,
            false,
        ),
        row(
            "every 3 months across year",
            "every 3 months on the 1st",
            month_day(1, 3),
            date(2026, 11, 1),
            date(2027, 2, 1),
            1,
            true,
        ),
        row(
            "times: no due days",
            "3 razy w tygodniu",
            times(3, WEEK, 1),
            nov1,
            date(2026, 11, 2),
            1,
            false,
        ),
    ];
    for r in rows {
        let o = Opts {
            week_start: Weekday::from_monday_one_offset(r.week_start).unwrap(),
            ..Opts::default()
        };
        let page = format!(
            "- Medytacja\n  habit:: {}\n  start:: {}\n",
            r.schedule, r.start
        );
        let h = open_with(&[("Nawyki.md", page.as_str())], &o);
        let s = h.schedule(r.schedule);
        check_sched(&s, &r.expected, r.name);
        let day_after = plus_days(r.day, 1).to_string();
        let habit = habit_in(&h.list(&day_after, 2), "Medytacja");
        let state = text(&at(&habit.get("days").to_list(), 0), "state");
        assert_eq!(state == "missed", r.due, "{}: {state}", r.name);
    }
}

// ---- Names, Polish diacritics, definitions, checks --------------------------------------------

#[test]
fn names_and_polish_diacritics_keys() {
    let rows = [
        ("plain", "Medytacja", "Medytacja"),
        ("tag dropped", "Medytacja #nawyk", "Medytacja"),
        (
            "tags anywhere",
            "#habit Czytanie  książek   #zdrowie",
            "Czytanie książek",
        ),
        ("link as page", "[[Bieganie]] #nawyk", "Bieganie"),
        ("link with folder", "[[Zdrowie/Bieganie]]", "Bieganie"),
        ("link alias", "[[Zdrowie/Bieganie|Biegać]]", "Biegać"),
        ("link heading", "[[Bieganie#Plan]]", "Bieganie"),
        ("bracket tag", "#[[Jan Kowalski]] spacer", "spacer"),
        ("only a tag", "#nawyk", ""),
        (
            "code keeps hash",
            "Ćwiczenia `#nie-tag`",
            "Ćwiczenia `#nie-tag`",
        ),
        ("unclosed link", "[[Bieganie #nawyk", "[[Bieganie"),
    ];
    for (row, input, name) in rows {
        let page = format!("- {input}\n  habit:: codziennie\n");
        let h = open(&[("Nawyki.md", page.as_str())]);
        let habits = h.list7("").get("habits").to_list();
        if name.is_empty() {
            assert!(habits.is_empty(), "{row}");
            continue;
        }
        assert_eq!(habits.len(), 1, "{row}");
        assert_eq!(text(&habits[0], "name"), name, "{row}");
    }

    let h = open(&[
        (
            "Nawyki.md",
            "- żółw biegnie\n  habit:: codziennie\n- Łódź\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n",
        ),
        ("journals/2026-11-03.md", "- [x] Joga #nawyki\n"),
    ]);
    // Case, whitespace, and NFC decomposed ("Z\u{0307}O\u{0301}ŁW") match composed ("żółw").
    assert_eq!(
        text(
            &h.set("  Z\u{0307}O\u{0301}ŁW   biegnie ", "done", ""),
            "habit"
        ),
        "żółw biegnie"
    );
    assert!(!h.set("żółw biegnie", "done", "").get("changed").to_bool());
    // Diacritics matter: "Lodz" is not "Łódź".
    assert_eq!(text(&h.set("Lodz", "done", ""), "error"), "habit_not_found");
    assert_eq!(text(&h.set("   ", "done", ""), "error"), "habit_not_found");
    assert_eq!(text(&h.set("Joga\nz Anią", "skipped", ""), "habit"), "Joga");
    assert_eq!(
        h.on_disk("journals/2026-11-03.md"),
        "- [x] Joga #nawyki\n- [x] żółw biegnie #nawyk ✅ 2026-11-03\n- [-] Joga #nawyk ❌ 2026-11-03\n"
    );
}

#[test]
fn definitions_checks_and_journal_formats() {
    let page = "---\nhabit: 3 razy w tygodniu\nstart: 2026-10-01\n---\n- Medytacja\n  habit:: codziennie\n- Czytanie #zdrowie\n  nawyk:: pn, śr, pt\n  start:: [[2026-10-05]]\n- Coś dziwnego\n  habit:: kiedy mi się zachce\n- Zwykły punkt\n  kolor:: zielony\n- #tylko-tag\n  habit:: codziennie\n\nAkapit z nawykiem\nhabit:: co miesiąc 15.\n";
    let h = open(&[
        ("Zdrowie/Bieganie.md", page),
        ("Joga.md", "habit:: pn, czw\n\n- notatki\n"),
        (
            "Spacer.md",
            "- Spacer\n  habit:: codziennie\n  start:: wczoraj\n",
        ),
    ]);
    let result = h.list7("2026-11-03");
    let habits = result.get("habits").to_list();
    assert_eq!(habits.len(), 7);
    let names: Vec<String> = habits.iter().map(|x| text(x, "name")).collect();
    assert_eq!(
        names,
        vec![
            "Joga",
            "Spacer",
            "Bieganie",
            "Medytacja",
            "Czytanie",
            "Coś dziwnego",
            "Akapit z nawykiem"
        ]
    );
    assert_eq!(text(&habits[0], "scheduleText"), "pn, czw");
    assert_eq!(text(&habits[0], "ref"), "Joga.md");
    assert_eq!(text(&habits[1], "start"), "2026-11-03");
    assert_eq!(habits[2].get("line").to_i64(), 0);
    assert_eq!(text(&habits[2], "path"), "Zdrowie/Bieganie.md");
    assert_eq!(habits[2].get("period").get("target").to_i64(), 3);
    assert_eq!(habits[3].get("line").to_i64(), 4);
    assert!(text(&habits[3], "ref").starts_with("Zdrowie/Bieganie.md#L5@"));
    assert_eq!(text(&habits[4], "start"), "2026-10-05");
    assert_eq!(text(&habits[5], "problem"), "schedule_not_understood");
    assert!(!habits[5].get("valid").to_bool());
    assert!(!habits[5].to_map().contains_key("streak"));
    assert_eq!(text(&habits[6], "scheduleText"), "co miesiąc 15.");

    // Checks & undefined
    let journal = "- [x] Medytacja #nawyk ✅ 2026-11-03\n- [-] Czytanie #habit\n- [ ] [[Bieganie]] #nawyk\n- [x] Zakupy\n- Medytacja #nawyk\n- DONE Joga #nawyk\n- [/] Pływanie #nawyk\n- [x] #nawyk\n- [x] Definicja #nawyk\n  habit:: codziennie\n- Rano\n  - [x] Rozciąganie #nawyk\n";
    let h2 = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Czytanie\n  habit:: codziennie\n- Bieganie\n  habit:: codziennie\n- Zakupy\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n- Pływanie\n  habit:: codziennie\n",
        ),
        ("journals/2026-11-03.md", journal),
        ("Projekty/Plan.md", "- [x] Zakupy #nawyk\n"),
    ]);
    let res2 = h2.list7("2026-11-03");
    let mark = |n: &str| habit_in(&res2, n).get("today").get("mark").to_qstring();
    assert_eq!(mark("Medytacja"), "done");
    assert_eq!(mark("Czytanie"), "skipped");
    assert_eq!(mark("Bieganie"), "open");
    assert_eq!(mark("Zakupy"), ""); // untagged in journal, tagged only outside journal
    assert_eq!(mark("Joga"), "done");
    assert_eq!(mark("Pływanie"), "open");
    assert_eq!(mark("Definicja"), "");
    assert_eq!(res2.get("undefined").to_string_list(), vec!["rozciąganie"]);
    assert_eq!(
        text(&habit_in(&res2, "Medytacja"), "lastDone"),
        "2026-11-03"
    );

    // Alternate journal filename format
    let h3 = open_with(
        &[
            ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
            ("journals/03.11.2026.md", "- [x] Medytacja #nawyk\n"),
        ],
        &Opts {
            journal_format: "dd.MM.yyyy",
            ..Opts::default()
        },
    );
    assert_eq!(
        text(&habit_in(&h3.list7("2026-11-03"), "Medytacja"), "lastDone"),
        "2026-11-03"
    );
}

/// What the host's JSON escapes (a quotation mark, a backslash) is read like any other name or
/// state.
#[test]
fn checks_with_quotation_marks_and_backslashes_are_counted() {
    let name = r#"Lektura "Żółwie" C:\Książki"#;
    let line = |mark: &str| format!("- [{mark}] {name} #nawyk\n");
    let h = open(&[
        ("Nawyki.md", &format!("- {name}\n  habit:: codziennie\n")),
        ("journals/2026-10-31.md", &line("x")),
        ("journals/2026-11-01.md", &line("\\")),
        ("journals/2026-11-02.md", &line("\"")),
        ("journals/2026-11-03.md", &line("x")),
    ]);
    let list = h.list("2026-11-03", 4);
    let days = habit_in(&list, name).get("days").to_list();
    assert_eq!(states_text(&days), "xmmx");
    assert!(list.get("undefined").to_list().is_empty());
}

// ---- Statistics, streaks, grid ----------------------------------------------------------------

#[test]
fn streaks_stats_and_rates() {
    struct Stat {
        name: &'static str,
        schedule: &'static str,
        start: Option<Date>,
        marks: &'static str,
        today: Date,
        week_start: i8,
        current: i64,
        longest: i64,
        met: i64,
        expected: i64,
        due_today: bool,
    }
    let stat = |name,
                schedule,
                start,
                marks,
                today,
                week_start,
                (current, longest, met, expected),
                due_today| Stat {
        name,
        schedule,
        start,
        marks,
        today,
        week_start,
        current,
        longest,
        met,
        expected,
        due_today,
    };
    let some = Some;
    let rows = vec![
        stat(
            "daily, three in a row",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-02:x 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (3, 3, 3, 3),
            false,
        ),
        stat(
            "daily, today pending keeps streak",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-02:x",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 2),
            true,
        ),
        stat(
            "daily, open check today pending",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-02:x 2026-11-03:o",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 2),
            true,
        ),
        stat(
            "daily, gap breaks streak",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (1, 1, 2, 3),
            false,
        ),
        stat(
            "daily, open check yesterday missed",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-02:o 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (1, 1, 2, 3),
            false,
        ),
        stat(
            "daily, skipped day excused",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-02:- 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 2),
            false,
        ),
        stat(
            "daily, longest earlier",
            "codziennie",
            None,
            "2026-10-01:x 2026-10-02:x 2026-10-03:x 2026-10-05:x",
            date(2026, 10, 5),
            1,
            (1, 3, 4, 5),
            false,
        ),
        stat(
            "daily, explicit start before first check",
            "codziennie",
            some(date(2026, 10, 30)),
            "2026-11-02:x 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 5),
            false,
        ),
        stat(
            "daily, checks before start ignored",
            "codziennie",
            some(date(2026, 11, 2)),
            "2026-10-20:x 2026-11-02:x",
            date(2026, 11, 2),
            1,
            (1, 1, 1, 1),
            false,
        ),
        stat(
            "daily, across year",
            "codziennie",
            None,
            "2026-12-30:x 2026-12-31:x 2027-01-01:x",
            date(2027, 1, 1),
            1,
            (3, 3, 3, 3),
            false,
        ),
        stat(
            "daily, across DST",
            "codziennie",
            None,
            "2026-10-24:x 2026-10-25:x 2026-10-26:x",
            date(2026, 10, 26),
            1,
            (3, 3, 3, 3),
            false,
        ),
        stat(
            "daily, start after today",
            "codziennie",
            some(date(2026, 12, 1)),
            "",
            date(2026, 11, 3),
            1,
            (0, 0, 0, 0),
            false,
        ),
        stat(
            "daily, nothing yet",
            "codziennie",
            None,
            "",
            date(2026, 11, 3),
            1,
            (0, 0, 0, 0),
            true,
        ),
        stat(
            "every 2 days, today due",
            "co 2 dni",
            None,
            "2026-11-01:x 2026-11-03:x",
            date(2026, 11, 5),
            1,
            (2, 2, 2, 2),
            true,
        ),
        stat(
            "every 2 days, off-day extra",
            "co 2 dni",
            None,
            "2026-11-01:x 2026-11-04:x",
            date(2026, 11, 5),
            1,
            (0, 1, 1, 2),
            true,
        ),
        stat(
            "mon/wed/fri, done twice, thursday",
            "pn, śr, pt",
            some(date(2026, 11, 2)),
            "2026-11-02:x 2026-11-03:x 2026-11-04:x",
            date(2026, 11, 5),
            1,
            (2, 2, 2, 2),
            false,
        ),
        stat(
            "mon/wed/fri, wed missed, fri due",
            "pn, śr, pt",
            some(date(2026, 11, 2)),
            "2026-11-02:x",
            date(2026, 11, 6),
            1,
            (0, 1, 1, 2),
            true,
        ),
        stat(
            "weekdays across weekend",
            "w dni robocze",
            None,
            "2026-11-05:x 2026-11-06:x 2026-11-09:x",
            date(2026, 11, 9),
            1,
            (3, 3, 3, 3),
            false,
        ),
        stat(
            "15th monthly",
            "co miesiąc 15.",
            some(date(2026, 9, 1)),
            "2026-09-15:x 2026-10-15:x",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 2),
            false,
        ),
        stat(
            "15th monthly today",
            "co miesiąc 15.",
            some(date(2026, 9, 1)),
            "2026-09-15:x 2026-10-15:x",
            date(2026, 11, 15),
            1,
            (2, 2, 2, 2),
            true,
        ),
        stat(
            "3 a week: met then pending",
            "3 razy w tygodniu",
            some(date(2026, 10, 26)),
            "2026-10-26:x 2026-10-28:x 2026-10-30:x 2026-11-02:x",
            date(2026, 11, 4),
            1,
            (1, 1, 1, 1),
            true,
        ),
        stat(
            "3 a week: missed then met",
            "3 razy w tygodniu",
            some(date(2026, 10, 26)),
            "2026-10-26:x 2026-10-28:x 2026-11-02:x 2026-11-03:x 2026-11-04:x",
            date(2026, 11, 4),
            1,
            (1, 1, 1, 2),
            false,
        ),
        stat(
            "3 a week: skip lowers target",
            "3 razy w tygodniu",
            some(date(2026, 10, 26)),
            "2026-10-26:x 2026-10-27:- 2026-10-28:x",
            date(2026, 11, 2),
            1,
            (1, 1, 1, 1),
            true,
        ),
        stat(
            "3 a week: week all skipped excused",
            "3 razy w tygodniu",
            some(date(2026, 10, 19)),
            "2026-10-19:x 2026-10-20:x 2026-10-21:x 2026-10-26:- 2026-10-27:- 2026-10-28:- 2026-11-02:x 2026-11-03:x 2026-11-04:x",
            date(2026, 11, 4),
            1,
            (2, 2, 2, 2),
            false,
        ),
        stat(
            "3 a week: partial first week",
            "3 razy w tygodniu",
            None,
            "2026-10-31:x",
            date(2026, 11, 4),
            1,
            (0, 0, 0, 0),
            true,
        ),
        stat(
            "once a week, Sunday weeks",
            "raz w tygodniu",
            some(date(2026, 12, 27)),
            "2026-12-27:x 2027-01-05:x",
            date(2027, 1, 10),
            7,
            (2, 2, 2, 2),
            true,
        ),
        stat(
            "once a week, Monday weeks",
            "raz w tygodniu",
            some(date(2026, 12, 27)),
            "2026-12-27:x 2027-01-05:x",
            date(2027, 1, 10),
            1,
            (1, 1, 2, 3),
            false,
        ),
        stat(
            "twice a month, last missed",
            "dwa razy w miesiącu",
            some(date(2026, 9, 1)),
            "2026-09-03:x 2026-09-20:x 2026-10-10:x 2026-11-02:x",
            date(2026, 11, 3),
            1,
            (0, 1, 1, 2),
            true,
        ),
        stat(
            "once every 2 weeks",
            "every 2 weeks",
            some(date(2026, 10, 19)),
            "2026-10-20:x 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 2),
            false,
        ),
    ];

    for s in rows {
        let mut files = journals_of(s.marks, "Medytacja");
        let start = s
            .start
            .map(|d| format!("  start:: {d}\n"))
            .unwrap_or_default();
        files.push((
            "Nawyki.md".into(),
            format!("- Medytacja\n  habit:: {}\n{}", s.schedule, start),
        ));
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let o = Opts {
            week_start: Weekday::from_monday_one_offset(s.week_start).unwrap(),
            ..Opts::default()
        };
        let h = open_with(&refs, &o);
        let habit = habit_in(&h.list7(&s.today.to_string()), "Medytacja");
        assert!(habit.get("valid").to_bool(), "{}", s.name);
        let streak = habit.get("streak");
        assert_eq!(streak.get("current").to_i64(), s.current, "{}", s.name);
        assert_eq!(streak.get("longest").to_i64(), s.longest, "{}", s.name);
        assert_eq!(habit.get("met").to_i64(), s.met, "{}", s.name);
        assert_eq!(habit.get("expected").to_i64(), s.expected, "{}", s.name);
        assert_eq!(
            habit.get("today").get("due").to_bool(),
            s.due_today,
            "{}",
            s.name
        );
        if s.expected == 0 {
            assert!(!habit.to_map().contains_key("rate"), "{}", s.name);
        } else {
            // CLI contract expects `rate` to be a double (even when 1.0 or 0.0).
            assert!(
                matches!(habit.get("rate"), Variant::Double(_)),
                "{}: rate should be Double, got {:?}",
                s.name,
                habit.get("rate")
            );
            let rate = (s.met as f64 / s.expected as f64 * 1000.0).round() / 1000.0;
            assert!(approx(habit.get("rate").to_f64(), rate), "{}", s.name);
        }
    }
}

#[test]
fn grid_states_and_bounds() {
    let rows = [
        (
            "mon/wed/fri",
            "pn, śr, pt",
            date(2026, 10, 28),
            "2026-10-28:x 2026-10-29:x 2026-11-02:- 2026-11-05:o",
            "..xxm__-_m_fff",
        ),
        (
            "daily, today due",
            "codziennie",
            date(2026, 11, 1),
            "2026-11-01:x 2026-11-03:x",
            "......xmxm!fff",
        ),
        (
            "daily, today done",
            "codziennie",
            date(2026, 11, 4),
            "2026-11-04:x 2026-11-05:x",
            ".........xxfff",
        ),
        (
            "3 a week, open",
            "3 razy w tygodniu",
            date(2026, 10, 26),
            "2026-10-26:x 2026-11-03:x",
            "x_______x_!fff",
        ),
        (
            "3 a week, met",
            "3 razy w tygodniu",
            date(2026, 10, 26),
            "2026-11-02:x 2026-11-03:x 2026-11-04:x",
            "_______xxx_fff",
        ),
    ];
    for (name, schedule, start, marks, states) in rows {
        let mut files = journals_of(marks, "Medytacja");
        files.push((
            "Nawyki.md".into(),
            format!("- Medytacja\n  habit:: {schedule}\n  start:: {start}\n"),
        ));
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let h = open_at(&refs, &Opts::default(), date(2026, 11, 5).at(20, 0, 0, 0));
        let habit = habit_in(&h.list("2026-11-05", 11), "Medytacja");
        assert_eq!(
            states_text(&habit.get("days").to_list()),
            states[..11],
            "{name}"
        );

        let view = h.render(params([("month", vtext("2026-11"))]));
        let month = month_of(&card_of(&view, "Medytacja"));
        assert_eq!(text(&month, "month"), "2026-11", "{name}");
        let days = month.get("days").to_map();
        assert_eq!(days.len(), 30, "{name}");
        let november: Vec<Variant> = (1..=8)
            .map(|d| {
                days.get(&format!("2026-11-{d:02}"))
                    .cloned()
                    .unwrap_or(Variant::Null)
            })
            .collect();
        assert_eq!(states_text(&november), states[states.len() - 8..], "{name}");
        assert!(
            !days["2026-11-06"].to_map().contains_key("action"),
            "{name}"
        );
        assert_eq!(text(&days["2026-11-05"], "action"), "set", "{name}");
    }

    // Bounded grid (400 days max) and counted days (3660 max, pre-1970 start date)
    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n  start:: 1926-01-01\n- Bla\n  habit:: bla bla\n",
        ),
        (
            "journals/2026-11-03.md",
            "- [x] Medytacja #nawyk\n- [x] Bla #nawyk\n",
        ),
    ]);
    let result = h.list("2026-11-03", 1000);
    let habit = habit_in(&result, "Medytacja");
    assert_eq!(habit.get("days").to_list().len(), 400);
    assert_eq!(habit.get("expected").to_i64(), 3661);
    assert_eq!(habit.get("streak").get("current").to_i64(), 1);
    assert_eq!(text(&habit, "start"), "1926-01-01");
    let bla = habit_in(&result, "Bla");
    assert_eq!(text(&bla, "problem"), "schedule_not_understood");
    assert!(!bla.to_map().contains_key("done"));
    assert!(!bla.to_map().contains_key("days"));
    assert!(
        !habit_in(&h.list("2026-11-03", 0), "Medytacja")
            .to_map()
            .contains_key("days")
    );
    assert_eq!(text(&h.list7("2026-11-31"), "error"), "bad_argument");
}

// ---- Cache & duplicates -----------------------------------------------------------------------

#[test]
fn revision_cache_and_duplicates() {
    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Czytanie\n  habit:: pn, śr, pt\n",
        ),
        (
            "journals/2026-11-02.md",
            "- [x] Medytacja #nawyk\n- [x] Czytanie #nawyk\n",
        ),
        ("journals/2026-11-03.md", "- [ ] Medytacja #nawyk\n"),
    ]);
    let r = h.list("2026-11-03", 2);
    let states = |h: &Habits, name: &str| {
        states_text(
            &habit_in(&h.list("2026-11-03", 2), name)
                .get("days")
                .to_list(),
        )
    };
    assert_eq!(states(&h, "Medytacja"), "x!");
    assert_eq!(h.list("2026-11-03", 2), r);
    assert_eq!(h.render0(), h.render0());

    h.edit(
        "journals/2026-11-03.md",
        "- [x] Medytacja #nawyk ✅ 2026-11-03\n",
    );
    assert_eq!(states(&h, "Medytacja"), "xx");
    // Two daily notes of one day: done wins over skipped.
    h.edit("journals/2026_11_02.md", "- [-] Czytanie #habit\n");
    assert_eq!(states(&h, "Czytanie"), "x_");
    h.edit("journals/2026-11-02.md", "- [x] Medytacja #nawyk\n");
    assert_eq!(states(&h, "Czytanie"), "-_");
    h.edit(
        "Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n- Czytanie\n  habit:: 3 razy w tygodniu\n",
    );
    assert_eq!(
        text(
            &habit_in(&h.list7("2026-11-03"), "Czytanie"),
            "scheduleText"
        ),
        "3 razy w tygodniu"
    );
    h.index.borrow_mut().remove("journals/2026-11-03.md");
    assert_eq!(states(&h, "Medytacja"), "x!");

    // Duplicates & undefined
    let h2 = open(&[
        ("A.md", "- Joga\n  habit:: codziennie\n"),
        ("B.md", "- joga\n  habit:: pn, pt\n"),
        (
            "journals/2026-11-03.md",
            "- [x] Spacer #nawyk\n- [x] JOGA #nawyk\n",
        ),
    ]);
    let r2 = h2.list7("2026-11-03");
    let habits = r2.get("habits").to_list();
    assert_eq!(habits.len(), 2);
    assert!(habits[0].get("valid").to_bool());
    assert_eq!(text(&habits[1], "problem"), "duplicate");
    assert!(!habits[1].get("valid").to_bool());
    assert_eq!(r2.get("undefined").to_string_list(), vec!["spacer"]);
    assert_eq!(
        h2.set("Pływanie", "done", "")
            .get("habits")
            .to_string_list(),
        vec!["Joga"]
    );
    let dup = at(&cards(&h2.render0()), 1);
    assert_eq!(
        text(&child(&dup, 1), "text"),
        "Zapisany dwa razy — ta definicja nie jest używana"
    );
    assert_eq!(text(&child(&dup, 1), "tone"), "danger");
    h2.index.borrow_mut().remove("A.md");
    let after_rm = h2.list7("2026-11-03").get("habits").to_list();
    assert_eq!(after_rm.len(), 1);
    assert!(after_rm[0].get("valid").to_bool());
    assert_eq!(text(&after_rm[0], "path"), "B.md");
}

// ---- Writing checks & CLI `set` contract ------------------------------------------------------

#[test]
fn cli_contract_and_edit_checks() {
    // Mark names
    for (name, word, mark) in [
        ("Zrobione", "Zrobione", "done"),
        ("POMINIĘTE", "POMINIĘTE", "skipped"),
        ("skip", "skip", "skipped"),
        ("pomiń", " pomiń ", "skipped"),
        ("none", "none", "open"),
        ("brak", "brak", "open"),
        ("x", "x", "done"),
        ("może", "może", ""),
    ] {
        let h = open(&[
            ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
            ("journals/2026-11-03.md", "- [x] Medytacja #nawyk\n"),
        ]);
        let r = h.set("Medytacja", word, "");
        if mark.is_empty() {
            assert_eq!(text(&r, "error"), "bad_argument", "{name}");
            assert_eq!(
                h.on_disk("journals/2026-11-03.md"),
                "- [x] Medytacja #nawyk\n"
            );
        } else {
            assert_eq!(text(&r, "mark"), mark, "{name}");
            assert_eq!(text(&r, "before"), "done", "{name}");
        }
    }

    // Content-preserving check edits
    let path = "journals/2026-11-03.md";
    let edit_rows: Vec<(&str, &str, &str, &str, &str, bool)> = vec![
        (
            "empty note",
            "",
            "Medytacja",
            "done",
            "- [x] Medytacja #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "template empty bullet",
            "# Dziennik\n\n- \n",
            "Medytacja",
            "done",
            "# Dziennik\n\n- [x] Medytacja #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "appended after notes",
            "- Rano kawa\n- Spotkanie z Łucją\n",
            "Ćwiczenia",
            "done",
            "- Rano kawa\n- Spotkanie z Łucją\n- [x] Ćwiczenia #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "CRLF kept",
            "- [x] Joga #nawyk\r\n- Notatka\r\n",
            "Medytacja",
            "done",
            "- [x] Joga #nawyk\r\n- [x] Medytacja #nawyk ✅ 2026-11-03\r\n- Notatka\r\n",
            true,
        ),
        (
            "indented like checks",
            "- Nawyki\n  - [x] Joga #nawyk\n    - z Anią\n- Inne\n",
            "Spacer",
            "done",
            "- Nawyki\n  - [x] Joga #nawyk\n    - z Anią\n  - [x] Spacer #nawyk ✅ 2026-11-03\n- Inne\n",
            true,
        ),
        (
            "no trailing newline",
            "- [x] Joga #nawyk",
            "Medytacja",
            "done",
            "- [x] Joga #nawyk\n- [x] Medytacja #nawyk ✅ 2026-11-03",
            true,
        ),
        (
            "BOM kept",
            "\u{FEFF}- notatka\n",
            "Medytacja",
            "done",
            "\u{FEFF}- notatka\n- [x] Medytacja #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "open ticked",
            "# Wtorek  \n- [ ] Medytacja #nawyk\n- [ ] Zakupy 📅 2026-11-04\n",
            "medytacja",
            "done",
            "# Wtorek  \n- [x] Medytacja #nawyk ✅ 2026-11-03\n- [ ] Zakupy 📅 2026-11-04\n",
            false,
        ),
        (
            "already done noop",
            "- [x] Medytacja #nawyk\n",
            "Medytacja",
            "done",
            "- [x] Medytacja #nawyk\n",
            false,
        ),
        (
            "done reopened",
            "- [x] Medytacja #nawyk ✅ 2026-11-03\n- dalej\n",
            "Medytacja",
            "open",
            "- [ ] Medytacja #nawyk\n- dalej\n",
            false,
        ),
        (
            "all checks reopened",
            "- [x] Medytacja #nawyk\n- [-] medytacja #habit\n",
            "Medytacja",
            "open",
            "- [ ] Medytacja #nawyk\n- [ ] medytacja #habit\n",
            false,
        ),
        (
            "open without check noop",
            "- notatka\n",
            "Medytacja",
            "open",
            "- notatka\n",
            false,
        ),
        (
            "skipped",
            "- [ ] Medytacja #nawyk\n",
            "Medytacja",
            "skipped",
            "- [-] Medytacja #nawyk ❌ 2026-11-03\n",
            false,
        ),
        (
            "skipped new line",
            "",
            "Bieganie",
            "skipped",
            "- [-] Bieganie #nawyk ❌ 2026-11-03\n",
            true,
        ),
        (
            "done over skipped",
            "- [-] Medytacja #nawyk ❌ 2026-11-02\n",
            "Medytacja",
            "done",
            "- [x] Medytacja #nawyk ✅ 2026-11-03\n",
            false,
        ),
        (
            "name with diacritics",
            "",
            "  Zażółć   gęślą jaźń ",
            "done",
            "- [x] Zażółć gęślą jaźń #nawyk ✅ 2026-11-03\n",
            true,
        ),
    ];
    for (row, before, name, mark, after, created) in edit_rows {
        let clean = simplified(name);
        let def = format!("- {clean}\n  habit:: codziennie\n");
        let h = open(&[("Nawyki.md", def.as_str()), (path, before)]);
        let r = h.act(&params([
            ("name", vtext(name)),
            ("page", Variant::Bool(false)),
            ("date", vtext("2026-11-03")),
            ("state", vtext(mark)),
        ]));
        assert!(r.ok(), "{row}: {}", r.error);
        assert_eq!(h.on_disk(path), after, "{row}");
        if after == before {
            assert!(r.value.is_null(), "{row}");
        } else {
            assert!(!text(&r.value, "message").is_empty(), "{row}");
            assert_eq!(text(&r.value.get("button"), "action"), "set", "{row}");
        }
        let tags = |s: &str| s.matches("#nawyk").count() + s.matches("#habit").count();
        assert_eq!(tags(after) > tags(before), created, "{row}");
    }

    // `line`, `before`, `created`, missing daily note creation, and `open` on missing note
    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n",
        ),
        (path, "- notatka\n- [-] Medytacja #nawyk\n"),
        ("journals/2026-11-02.md", "- notatka\n"),
    ]);
    let r = h.set("Medytacja", "done", "");
    assert_eq!(r.get("line").to_i64(), 1);
    assert_eq!(text(&r, "before"), "skipped");
    assert!(r.get("changed").to_bool());
    let r = h.set("Joga", "done", "");
    assert_eq!(r.get("line").to_i64(), 2);
    assert_eq!(text(&r, "before"), "");
    assert!(r.get("created").to_bool());
    let r = h.set("Joga", "done", "2026-11-02");
    assert_eq!(r.get("line").to_i64(), 1);
    let r = h.set("Joga", "skipped", "2026-11-01");
    assert!(r.get("changed").to_bool());
    assert!(
        h.on_disk("journals/2026-11-01.md")
            .contains("- [-] Joga #nawyk ❌ 2026-11-03")
    );
    let r = h.set("Joga", "open", "2026-10-01");
    assert!(!r.get("changed").to_bool());
    assert_eq!(h.on_disk("journals/2026-10-01.md"), "<missing>");

    // Logseq keywords
    let h_ls = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n",
        ),
        (path, "- TODO Medytacja #nawyk\n- DONE Joga #nawyk\n"),
    ]);
    assert!(h_ls.set("Medytacja", "done", "").get("changed").to_bool());
    assert!(h_ls.on_disk(path).starts_with("- DONE Medytacja #nawyk"));
    h_ls.edit(path, "- TODO Medytacja #nawyk\n- DONE Joga #nawyk\n");
    assert!(h_ls.set("Joga", "open", "").get("changed").to_bool());
    assert_eq!(
        h_ls.on_disk(path),
        "- TODO Medytacja #nawyk\n- TODO Joga #nawyk\n"
    );

    // English `#habit` tag & page habit `[[Link]]`
    let h_en = open_with(
        &[
            ("Habits.md", "- Reading\n  habit:: every day\n"),
            (path, ""),
        ],
        &Opts {
            language: "en",
            ..Opts::default()
        },
    );
    assert!(h_en.set("reading", "done", "").get("changed").to_bool());
    assert_eq!(h_en.on_disk(path), "- [x] Reading #habit ✅ 2026-11-03\n");

    let h_pg = open(&[
        ("Bieganie.md", "---\nhabit: codziennie\n---\n# Bieganie\n"),
        (path, ""),
    ]);
    let r = h_pg.set("Bieganie", "done", "");
    assert!(r.get("isPage").to_bool());
    assert_eq!(
        h_pg.on_disk(path),
        "- [x] [[Bieganie]] #nawyk ✅ 2026-11-03\n"
    );
    assert!(!h_pg.set("Bieganie", "done", "").get("changed").to_bool());
    assert!(
        h_pg.act(&h_pg.tick_args("Bieganie", "2026-11-03", "done"))
            .value
            .is_null()
    );

    // Refused inputs & link-with-alias roundtrip
    for (row, name, day) in [
        ("empty", "", "2026-11-03"),
        ("only a tag", "#nawyk", "2026-11-03"),
        ("invalid date", "Medytacja", "2026-02-30"),
        ("no date", "Medytacja", "wczoraj"),
        (
            "a link with an alias",
            "[[Bieganie|Bieg]] rano",
            "2026-11-03",
        ),
    ] {
        let h_ref = open(&[(path, "- notatka\r\n")]);
        let r = h_ref.act(&h_ref.tick_args(name, day, "done"));
        assert!(r.ok(), "{row}");
        if row == "a link with an alias" {
            assert_eq!(
                h_ref.on_disk(path),
                "- notatka\r\n- [x] [[Bieganie|Bieg]] rano #nawyk ✅ 2026-11-03\r\n"
            );
            continue;
        }
        assert_eq!(text(&r.value, "tone"), "error", "{row}");
        assert_eq!(
            text(&r.value, "message"),
            "Nie udało się zapisać dziennika.",
            "{row}"
        );
        assert_eq!(h_ref.on_disk(path), "- notatka\r\n", "{row}");
    }

    // Page habit whose name contains `|` cannot round-trip inside `[[...]]` -> refused.
    let h_bad_page = open(&[(path, "- notatka\n")]);
    let bad_res = h_bad_page.act(&params([
        ("name", vtext("A|B")),
        ("page", Variant::Bool(true)),
        ("date", vtext("2026-11-03")),
        ("state", vtext("done")),
    ]));
    assert!(bad_res.ok());
    assert_eq!(text(&bad_res.value, "tone"), "error");
    assert_eq!(
        text(&bad_res.value, "message"),
        "Nie udało się zapisać dziennika."
    );
    assert_eq!(h_bad_page.on_disk(path), "- notatka\n");
}

// ---- Views (`month`, `dzien`) + `viewtree::parse_view` + `set` action & Undo ------------------

#[test]
fn month_view_parse_view_and_localization() {
    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n  start:: 2026-11-01\n- Czytanie\n  habit:: 3 razy w tygodniu\n  start:: 2026-11-02\n- Coś\n  habit:: kiedy mi się zachce\n",
        ),
        ("journals/2026-11-01.md", "- [x] Medytacja #nawyk\n"),
        (
            "journals/2026-11-02.md",
            "- [-] Medytacja #nawyk\n- [x] Czytanie #nawyk\n",
        ),
        ("journals/2026-11-03.md", "- [x] Czytanie #nawyk\n"),
    ]);

    // Standard block/embedded render + viewtree::parse_view validation
    let view = h.render0();
    assert_eq!(text(&view, "type"), "column");
    assert_eq!(
        text(&child(&view, 0), "text"),
        "1 z 2 zrobione dziś · 1 z problemem"
    );
    assert_eq!(cards(&view).len(), 3);

    let parsed = parse_view(&view.to_map());
    // Summary + 3 lines (row, streak, month) × 2 valid habits + 3 lines (text, danger, link) problem card = 10 lines
    assert_eq!(parsed.len(), 10, "parsed lines: {parsed:?}");
    match &parsed[1].content {
        LineContent::Row(row) => {
            assert_eq!(row.controls.len(), 4);
            match &row.controls[0] {
                Control::Check(chk) => {
                    assert_eq!(chk.state, CheckState::Open);
                    assert_eq!(chk.label, "Medytacja");
                    assert_eq!(chk.action.name, "set");
                    assert_eq!(chk.menu.len(), 5);
                }
                other => panic!("expected Check, got {other:?}"),
            }
        }
        other => panic!("expected Row, got {other:?}"),
    }
    match &parsed[2].content {
        LineContent::Text(t) => {
            assert_eq!(
                t.text,
                "Seria: 1 dzień · najdłuższa: 1 dzień · wykonano: 100%"
            );
            assert_eq!(t.icon, "flame");
            assert!(t.muted);
        }
        other => panic!("expected streak Text, got {other:?}"),
    }
    match &parsed[3].content {
        LineContent::Month(m) => {
            assert_eq!(m.month, "2026-11");
            assert!(m.label.is_empty());
            assert_eq!(m.days.len(), 30);
            assert_eq!(m.days[0].state, DayState::Done);
            assert_eq!(m.days[1].state, DayState::Skipped);
            assert_eq!(m.days[2].state, DayState::Due);
            assert!(m.days[2].action.is_some());
            assert_eq!(m.days[2].menu.len(), 5);
            assert_eq!(m.days[3].state, DayState::Future);
            assert!(m.days[3].action.is_none());
        }
        other => panic!("expected Month, got {other:?}"),
    }

    // Page mode (`shown: "page"`) with Header and Pager + year rollover
    let page_view = h.render(params([
        ("shown", vtext("page")),
        ("month", vtext("2027-01")),
    ]));
    let parsed_page = parse_view(&page_view.to_map());
    match &parsed_page[0].content {
        LineContent::Header(hdr) => {
            assert_eq!(hdr.title, "Nawyki");
            assert_eq!(hdr.text, "Codzienne punkty odhaczane w dzienniku");
            assert!(hdr.button.is_some());
        }
        other => panic!("expected Header, got {other:?}"),
    }
    match &parsed_page[1].content {
        LineContent::Pager(p) => {
            assert_eq!(p.title, "styczeń 2027");
            assert_eq!(
                p.previous.as_ref().unwrap().target.params["month"].to_qstring(),
                "2026-12"
            );
            assert_eq!(
                p.next.as_ref().unwrap().target.params["month"].to_qstring(),
                "2027-02"
            );
            assert_eq!(p.reset.as_ref().unwrap().label, "Ten miesiąc");
        }
        other => panic!("expected Pager, got {other:?}"),
    }

    // Set action & Undo
    let r1 = h.act(&h.tick_args("Medytacja", "2026-11-02", "done"));
    assert!(r1.ok());
    assert_eq!(text(&r1.value, "message"), "Odhaczono: Medytacja");
    assert_eq!(text(&r1.value, "tone"), "success");
    assert_eq!(text(&r1.value.get("button"), "label"), "Cofnij");
    assert_eq!(
        text(&r1.value.get("button").get("args"), "state"),
        "skipped"
    );
    let undo1 = h.act(&r1.value.get("button").get("args").to_map());
    assert!(undo1.ok());
    assert_eq!(text(&undo1.value, "message"), "Pominięto dzień: Medytacja");
    assert_eq!(text(&undo1.value, "tone"), "info");

    // Unknown action returns NotFound
    assert_eq!(
        h.act_named("nothing", &VariantMap::new()).status,
        Status::NotFound
    );

    // English view + action
    let h_en = open_with(
        &[
            (
                "Habits.md",
                "- Reading\n  habit:: mon, wed, fri\n  start:: 2026-10-26\n- Yoga\n  habit:: twice a week\n",
            ),
            ("journals/2026-10-28.md", "- [x] Reading #habit\n"),
            ("journals/2026-10-30.md", "- [x] Reading #habit\n"),
            ("journals/2026-11-02.md", "- [x] Reading #habit\n"),
        ],
        &Opts {
            language: "en",
            ui_language: "en",
            ..Opts::default()
        },
    );
    let view_en = h_en.render0();
    assert_eq!(text(&child(&view_en, 0), "text"), "0 of 1 done today");
    assert_eq!(
        text(&child(&card_of(&view_en, "Reading"), 1), "text"),
        "Streak: 3 times · longest: 3 times · completed: 75%"
    );
    assert_eq!(
        text(&child(&card_of(&view_en, "Yoga"), 1), "text"),
        "Streak: 0 weeks · longest: 0 weeks · 0 of 2 this week"
    );
    let r_en = h_en.act(&h_en.tick_args("Reading", "2026-11-03", "done"));
    assert_eq!(text(&r_en.value, "message"), "Done for today: Reading");
    assert_eq!(text(&r_en.value.get("button"), "label"), "Undo");

    // German view + action
    let h_de = open_with(
        &[
            (
                "Habits.md",
                "- Lesen\n  habit:: Mo, Mi, Fr\n  start:: 2026-10-26\n- Yoga\n  habit:: zweimal pro Woche\n",
            ),
            ("journals/2026-10-28.md", "- [x] Lesen #habit\n"),
            ("journals/2026-10-30.md", "- [x] Lesen #habit\n"),
            ("journals/2026-11-02.md", "- [x] Lesen #habit\n"),
        ],
        &Opts {
            language: "de",
            ui_language: "de",
            ..Opts::default()
        },
    );
    let view_de = h_de.render0();
    assert_eq!(text(&child(&view_de, 0), "text"), "0 von 1 heute erledigt");
    assert_eq!(
        text(&child(&card_of(&view_de, "Lesen"), 1), "text"),
        "Serie: 3-mal · längste: 3-mal · erfüllt: 75%"
    );
    let r_de = h_de.act(&h_de.tick_args("Lesen", "2026-11-03", "done"));
    assert_eq!(text(&r_de.value, "message"), "Für heute erledigt: Lesen");
    assert_eq!(text(&r_de.value.get("button"), "label"), "Rückgängig");

    // Empty state
    let h_empty = open(&[("Strona.md", "- zwykła strona\n")]);
    let empty_parsed = parse_view(&h_empty.render0().to_map());
    assert!(
        matches!(&empty_parsed[0].content, LineContent::Empty(e) if e.title == "Nie ma jeszcze nawyków" && e.icon == "flame")
    );
    assert!(matches!(&empty_parsed[1].content, LineContent::Run(r) if r.target.command == "add"));
}

#[test]
fn dzien_journal_panel_view_and_action() {
    let h = open(&[
        (
            "Nawyki.md",
            "- Czytanie\n  habit:: codziennie\n- Bieganie\n  habit:: pn, śr, pt\n- Popsuty\n  habit:: bla\n",
        ),
        ("journals/2026-11-02.md", "- [x] Czytanie #nawyk\n"),
        ("journals/2026-11-03.md", "- [x] Czytanie #nawyk\n"),
    ]);

    let res = h
        .engine
        .render(ID, "dzien", &params([("date", vtext("2026-11-03"))]));
    assert!(res.ok(), "render dzien failed: {}", res.error);
    let lines = parse_view(&res.value.to_map());
    // Invalid habit omitted; 2 valid habits shown.
    assert_eq!(lines.len(), 2, "dzien lines: {lines:?}");
    match &lines[0].content {
        LineContent::Row(row) => {
            assert_eq!(row.controls.len(), 3);
            assert!(
                matches!(&row.controls[0], Control::Check(c) if c.state == CheckState::Done && c.label == "Czytanie")
            );
            assert!(matches!(&row.controls[1], Control::Text(t) if t.text == "Czytanie"));
            assert!(
                matches!(&row.controls[2], Control::Text(t) if t.text == "2 dni" && t.icon == "flame" && t.muted)
            );
        }
        other => panic!("expected Row, got {other:?}"),
    }
    match &lines[1].content {
        LineContent::Row(row) => {
            assert!(
                matches!(&row.controls[0], Control::Check(c) if c.state == CheckState::Open && c.label == "Bieganie")
            );
        }
        other => panic!("expected Row, got {other:?}"),
    }

    // Trigger `set` action through the `dzien` view!
    let act = h.engine.act(
        ID,
        "dzien",
        "set",
        &h.tick_args("Bieganie", "2026-11-03", "done"),
    );
    assert!(act.ok(), "dzien/set failed: {}", act.error);
    assert_eq!(text(&act.value, "message"), "Zrobione na dziś: Bieganie");
    assert!(
        h.on_disk("journals/2026-11-03.md")
            .contains("- [x] Bieganie #nawyk ✅ 2026-11-03")
    );

    // Re-rendering `dzien` reflects the new check.
    let after = h.engine.render(ID, "dzien", &VariantMap::new());
    assert!(after.ok());
    let after_lines = parse_view(&after.value.to_map());
    assert!(matches!(
        &after_lines[1].content,
        LineContent::Row(r) if matches!(&r.controls[0], Control::Check(c) if c.state == CheckState::Done)
    ));

    // Empty notebook: empty column (0 parsed lines).
    let h_empty = open(&[]);
    let empty_day = h_empty.engine.render(ID, "dzien", &VariantMap::new());
    assert!(empty_day.ok());
    assert!(parse_view(&empty_day.value.to_map()).is_empty());
}

// ---- `seria` macro (read-only) ----------------------------------------------------------------

#[test]
fn seria_macro_readonly() {
    let h = open(&[
        (
            "Nawyki.md",
            "- Czytanie\n  habit:: codziennie\n- Bieganie\n  habit:: codziennie\n- Popsuty\n  habit:: bla\n",
        ),
        ("journals/2026-11-02.md", "- [x] Czytanie #nawyk\n"),
        ("journals/2026-11-03.md", "- [x] Czytanie #nawyk\n"),
    ]);

    // Active streak -> success tone
    let r = h.run_macro_seria("Czytanie");
    assert!(r.ok(), "seria failed: {}", r.error);
    assert_eq!(text(&r.value, "tone"), "success");
    let view = macro_view_from(&r.value, true);
    assert_eq!(
        macro_view_text(&view),
        "Seria: 2 dni · najdłuższa: 2 dni · wykonano: 100%"
    );
    assert_eq!(view.pieces[0].tone, "success");

    // Case-insensitive lookup + zero streak -> no success tone
    let r_zero = h.run_macro_seria("  bieganie ");
    assert!(r_zero.ok());
    assert!(!r_zero.value.to_map().contains_key("tone"));
    let view_zero = macro_view_from(&r_zero.value, true);
    assert_eq!(
        macro_view_text(&view_zero),
        "Seria: 0 dni · najdłuższa: 0 dni"
    );

    // Unknown habit -> muted message
    let r_unknown = h.run_macro_seria("Medytacja");
    assert!(r_unknown.ok());
    assert!(r_unknown.value.get("muted").to_bool());
    let view_unknown = macro_view_from(&r_unknown.value, true);
    assert_eq!(macro_view_text(&view_unknown), "nie ma nawyku „Medytacja”");
    assert_eq!(view_unknown.pieces[0].tone, "muted");

    // Invalid habit -> treated as unknown
    let r_invalid = h.run_macro_seria("Popsuty");
    assert!(r_invalid.ok());
    assert!(r_invalid.value.get("muted").to_bool());

    // English UI language
    h.host.borrow_mut().set_languages("en", "en");
    let r_en = h.run_macro_seria("Czytanie");
    assert!(r_en.ok());
    assert_eq!(
        macro_view_text(&macro_view_from(&r_en.value, false)),
        "Streak: 2 days · longest: 2 days · completed: 100%"
    );
}

// ---- Interactive commands: `tick` (`choose`) & `add` (`form`) ---------------------------------

#[test]
fn tick_command_choose_suspend_resume() {
    // Empty notebook
    let h_empty = open(&[]);
    let r_empty = h_empty.run("tick", VariantMap::new());
    assert!(r_empty.ok());
    assert_eq!(r_empty.value.to_qstring(), "Nie ma jeszcze nawyków");

    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n- Coś\n  habit:: bla\n",
        ),
        ("journals/2026-11-03.md", "- [x] Medytacja #nawyk\n"),
    ]);

    // Suspend on choose with only unfinished valid habits
    let r1 = h.run("tick", VariantMap::new());
    assert_eq!(r1.status, Status::Suspended);
    assert_eq!(text(&r1.value, "kind"), "choose");
    assert_eq!(text(&r1.value, "prompt"), "Który nawyk dziś zrobiony?");
    assert_eq!(r1.value.get("options").to_string_list(), vec!["Joga"]);
    assert!(h.engine.is_waiting());

    // Cancel returns null and writes nothing
    let r_cancel = h.engine.resume_call(r1.call, &Variant::Null);
    assert!(r_cancel.ok());
    assert!(r_cancel.value.is_null());
    assert_eq!(
        h.on_disk("journals/2026-11-03.md"),
        "- [x] Medytacja #nawyk\n"
    );

    // Pick "Joga" -> ticks it and returns toast
    let r2 = h.run("tick", VariantMap::new());
    assert_eq!(r2.status, Status::Suspended);
    let r_done = h.engine.resume_call(r2.call, &vtext("Joga"));
    assert!(r_done.ok(), "{}", r_done.error);
    assert_eq!(text(&r_done.value, "message"), "Zrobione na dziś: Joga");
    assert_eq!(
        h.on_disk("journals/2026-11-03.md"),
        "- [x] Medytacja #nawyk\n- [x] Joga #nawyk ✅ 2026-11-03\n"
    );

    // Everything done now
    let r_all = h.run("tick", VariantMap::new());
    assert!(r_all.ok());
    assert_eq!(
        r_all.value.to_qstring(),
        "Wszystkie nawyki na dziś zrobione"
    );
}

/// `tick` offers the habits not done today, in the order they are defined: of several checks of a
/// day the strongest counts, a habit defined twice is offered once, one whose schedule is not
/// understood not at all.
#[test]
fn tick_offers_what_is_not_done_today() {
    let h = open(&[
        (
            "A.md",
            "- Żółw\n  habit:: codziennie\n- Bieg\n  habit:: raz w tygodniu\n- Joga\n  habit:: codziennie\n",
        ),
        (
            "B.md",
            "- Leki\n  habit:: codziennie\n- BIEG\n  habit:: codziennie\n- Sen\n  habit:: kiedyś\n- Nauka\n  habit:: codziennie\n",
        ),
        ("Czytanie.md", "---\nnawyk: codziennie\n---\n"),
        (
            "journals/2026-11-02.md",
            "- [x] Leki #nawyk\n- [x] Nauka #nawyk\n",
        ),
        (
            "journals/2026-11-03.md",
            "- [x] ŻÓŁW #habit\n- [ ] Żółw #nawyk\n- [-] Joga #nawyk\n- [ ] Leki #nawyk\n- Nauka #nawyk\n",
        ),
    ]);
    let journal = "journals/2026-11-03.md";
    let before = h.on_disk(journal);
    let asked = h.run("tick", VariantMap::new());
    assert_eq!(asked.status, Status::Suspended, "{}", asked.error);
    assert_eq!(
        asked.value.get("options").to_string_list(),
        ["Bieg", "Joga", "Leki", "Nauka", "Czytanie"]
    );

    // Not among them: nothing is written.
    let other = h.engine.resume_call(asked.call, &vtext("Sen"));
    assert!(other.ok() && other.value.is_null(), "{other:?}");
    assert_eq!(h.on_disk(journal), before);

    // A skipped one is ticked where it was skipped.
    let asked = h.run("tick", VariantMap::new());
    let ticked = h.engine.resume_call(asked.call, &vtext("Joga"));
    assert!(ticked.ok(), "{}", ticked.error);
    let undo = ticked.value.get("button").get("args");
    assert_eq!(text(&undo, "state"), "skipped");
    let after = before.replace("[-] Joga #nawyk", "[x] Joga #nawyk ✅ 2026-11-03");
    assert_eq!(h.on_disk(journal), after);
}

#[test]
fn add_command_form_suspend_resume() {
    let h = open(&[("Strona.md", "- zwykła strona\n")]);
    let mut r = h.run("add", VariantMap::new());
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(text(&r.value, "kind"), "form");
    assert_eq!(text(&r.value, "title"), "Nowy nawyk");
    let fields = r.value.get("fields").to_list();
    assert_eq!(fields.len(), 2);
    assert_eq!(text(&fields[0], "label"), "Nazwa");
    assert_eq!(
        text(&fields[1], "placeholder"),
        "codziennie, pn śr pt, 3 razy w tygodniu…"
    );

    // Malformed schedule -> re-asks with explanation & preserved input
    r = h.engine.resume(&vmap([
        ("name", vtext(" Medytacja ")),
        ("schedule", vtext("kiedy mi się zachce")),
    ]));
    assert_eq!(r.status, Status::Suspended);
    assert!(text(&r.value, "title").starts_with("Nowy nawyk\nNie rozumiem"));
    assert_eq!(
        text(&r.value.get("fields").to_list()[1], "value"),
        "kiedy mi się zachce"
    );

    // Empty name (only tag) -> re-asks
    r = h
        .engine
        .resume(&vmap([("name", vtext("#tag")), ("schedule", vtext(""))]));
    assert_eq!(r.status, Status::Suspended);
    assert!(text(&r.value, "title").ends_with("Podaj nazwę nawyku"));

    // Valid name & schedule -> writes to Nawyki.md
    r = h.engine.resume(&vmap([
        ("name", vtext(" Medytacja ")),
        ("schedule", vtext("pn, śr, pt")),
    ]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        text(&r.value, "message"),
        "Dodano nawyk na stronie „Nawyki”"
    );
    assert_eq!(text(&r.value, "tone"), "success");
    assert_eq!(text(&r.value.get("button"), "label"), "Otwórz");
    assert_eq!(text(&r.value.get("button"), "page"), "Nawyki");
    assert!(
        h.on_disk("Nawyki.md")
            .contains("- Medytacja\n  habit:: pn, śr, pt")
    );

    // Duplicate name rejected; empty schedule defaults to "codziennie"
    h.run("add", VariantMap::new());
    r = h.engine.resume(&vmap([
        ("name", vtext("MEDYTACJA")),
        ("schedule", vtext("")),
    ]));
    assert_eq!(r.status, Status::Suspended);
    assert!(text(&r.value, "title").ends_with("Nawyk o tej nazwie już istnieje"));
    r = h
        .engine
        .resume(&vmap([("name", vtext("Joga")), ("schedule", vtext(""))]));
    assert!(r.ok());
    assert!(
        h.on_disk("Nawyki.md")
            .ends_with("- Joga\n  habit:: codziennie\n")
    );

    // Cancel writes nothing
    let before = h.on_disk("Nawyki.md");
    h.run("add", VariantMap::new());
    r = h.engine.resume(&Variant::Null);
    assert!(r.ok());
    assert!(r.value.is_null());
    assert_eq!(h.on_disk("Nawyki.md"), before);
    assert_eq!(h.list7("").get("habits").to_list().len(), 2);

    // English notebook with existing habit page appends there
    let en = Opts {
        language: "en",
        ui_language: "en",
        ..Opts::default()
    };
    let h_en = open_with(
        &[("Health/Routine.md", "- Yoga\n  habit:: every day\n")],
        &en,
    );
    r = h_en.run("add", VariantMap::new());
    assert_eq!(text(&r.value, "title"), "New habit");
    r = h_en
        .engine
        .resume(&vmap([("name", vtext("Reading")), ("schedule", vtext(""))]));
    assert!(r.ok());
    assert_eq!(text(&r.value, "message"), "Habit added to “Routine”");
    assert_eq!(
        h_en.on_disk("Health/Routine.md"),
        "- Yoga\n  habit:: every day\n- Reading\n  habit:: every day\n"
    );

    // Never writes into an extension/plugin page named Nawyki.md
    let ext_code = "---\ntags: [rozszerzenie]\nzastępuje: nawyki\n---\n```luau\n-- kod\n```\n";
    let h_ext = open(&[("Rozszerzenia/Nawyki.md", ext_code)]);
    h_ext.run("add", VariantMap::new());
    r = h_ext.engine.resume(&vmap([
        ("name", vtext("Medytacja")),
        ("schedule", vtext("")),
    ]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(h_ext.on_disk("Rozszerzenia/Nawyki.md"), ext_code);
    assert!(
        h_ext
            .on_disk("Lista nawyków.md")
            .contains("- Medytacja\n  habit:: codziennie")
    );

    let wasm_note = "---\ntags: [wtyczka]\n---\n";
    let h_wasm_pg = open(&[("Wtyczki/Nawyki.md", wasm_note)]);
    h_wasm_pg.run("add", VariantMap::new());
    r = h_wasm_pg.engine.resume(&vmap([
        ("name", vtext("Medytacja")),
        ("schedule", vtext("")),
    ]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(h_wasm_pg.on_disk("Wtyczki/Nawyki.md"), wasm_note);
    assert!(
        h_wasm_pg
            .on_disk("Lista nawyków.md")
            .contains("- Medytacja\n  habit:: codziennie")
    );
}

// ---- Permission enforcement -------------------------------------------------------------------

#[test]
fn write_permission_denied_when_readonly() {
    let h = open_with(
        &[("Nawyki.md", "- Medytacja\n  habit:: codziennie\n")],
        &Opts {
            write_permission: false,
            ..Opts::default()
        },
    );
    // Read-only commands, views, and macros still work without write permission.
    assert_eq!(h.list7("2026-11-03").get("habits").to_list().len(), 1);
    assert!(!parse_view(&h.render0().to_map()).is_empty());
    assert!(h.run_macro_seria("Medytacja").ok());

    // View `set` action catches the host write refusal, logs it, and returns an error toast.
    let res = h.act(&h.tick_args("Medytacja", "2026-11-03", "done"));
    assert!(res.ok());
    assert_eq!(text(&res.value, "tone"), "error");
    assert_eq!(
        text(&res.value, "message"),
        "Nie udało się zapisać dziennika."
    );
    assert_eq!(h.on_disk("journals/2026-11-03.md"), "<missing>");
    assert!(
        h.logs
            .borrow()
            .iter()
            .any(|line| line.contains("permission denied")),
        "expected permission error logged, got {:?}",
        h.logs.borrow()
    );
}

#[test]
fn polish_pluralization_in_streaks_and_schedules() {
    // Verify Polish 1 / 2-4 / 5-21 / 22-24 plural forms for weeks via `seria` macro.
    let cases = [
        (1, "1 tydzień"),
        (2, "2 tygodnie"),
        (4, "4 tygodnie"),
        (5, "5 tygodni"),
        (12, "12 tygodni"),
        (14, "14 tygodni"),
        (22, "22 tygodnie"),
    ];
    for (weeks, expected) in cases {
        let start = date(2026, 1, 5); // Monday
        let mut files: Vec<(String, String)> = vec![(
            "Nawyki.md".into(),
            format!("- Bieg\n  habit:: raz w tygodniu\n  start:: {start}\n"),
        )];
        for w in 0..weeks {
            let d = plus_days(start, w * 7);
            files.push((format!("journals/{d}.md"), "- [x] Bieg #nawyk\n".into()));
        }
        let today = plus_days(start, (weeks - 1) * 7 + 1);
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let h = open_at(&refs, &Opts::default(), today.at(12, 0, 0, 0));
        let r = h.run_macro_seria("Bieg");
        assert!(r.ok(), "weeks={weeks}: {}", r.error);
        let rendered = macro_view_text(&macro_view_from(&r.value, true));
        assert!(
            rendered.starts_with(&format!("Seria: {expected} · najdłuższa: {expected}")),
            "weeks={weeks}: got {rendered}"
        );
    }
}

// ---- The budget of instructions ---------------------------------------------------------------

/// `habits` habits, each checked on every one of the `days` days up to `last`.
fn daily_habits(habits: usize, days: i64, last: Date) -> Vec<(String, String)> {
    let names: Vec<String> = (0..habits)
        .map(|n| format!("Ćwiczenie żółwia {n}"))
        .collect();
    let defined = names
        .iter()
        .map(|name| format!("- {name}\n  habit:: codziennie\n"));
    let mut files = vec![("Nawyki.md".to_string(), defined.collect())];
    for ago in 0..days {
        let day = plus_days(last, -ago);
        let checks = names
            .iter()
            .map(|name| format!("- [x] {name} #nawyk ✅ {day}\n"));
        files.push((format!("journals/{day}.md"), checks.collect()));
    }
    files
}

/// A notebook opened on the evening of `today`, with a plugin that has read nothing of it yet (it
/// keeps what it read until the notebook changes).
fn open_on(files: &[(String, String)], today: Date) -> Habits {
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (&**p, &**t)).collect();
    open_at(&files, &Opts::default(), today.at(21, 0, 0, 0))
}

/// Ten habits checked every day for two years fit the budget any plugin has, whatever reads them
/// first. On the last day of a month of 31 days as well: a month's grid has a menu for every day up
/// to today, so that is when it takes the most.
#[test]
fn two_years_of_checks_fit_the_default_budget_on_the_last_day_of_a_month() {
    assert_eq!(WasmLimits::default().fuel, 500_000_000);
    let today = date(2026, 12, 31);
    let files = daily_habits(10, 730, today);

    let view = open_on(&files, today).render0();
    assert_eq!(cards(&view).len(), 10);
    for card in cards(&view) {
        let days = month_of(&card).get("days").to_map();
        assert_eq!(days.len(), 31);
        for (day, cell) in &days {
            assert_eq!(text(cell, "state"), "done", "{day}");
            assert_eq!(cell.get("menu").to_list().len(), 5, "{day}");
        }
    }

    let h = open_on(&files, today);
    let day = h.engine.render(ID, "dzien", &VariantMap::new());
    assert!(day.ok(), "dzien failed: {}", day.error);
    assert_eq!(parse_view(&day.value.to_map()).len(), 10);

    let habits = open_on(&files, today).list7("").get("habits").to_list();
    assert_eq!(habits.len(), 10);
    for habit in &habits {
        assert_eq!(habit.get("streak").get("current").to_i64(), 730);
    }
}

/// A macro has a tenth of that budget: enough for a habit checked every day for three years, or for
/// three of them for a year.
#[test]
fn the_macro_answers_for_a_thousand_checks() {
    let today = date(2026, 11, 3);
    for (habits, days) in [(1, 1095), (3, 365)] {
        let h = open_on(&daily_habits(habits, days, today), today);
        let r = h.run_macro_seria("Ćwiczenie żółwia 0");
        assert!(r.ok(), "{habits} habits, {days} days: {}", r.error);
        let shown = macro_view_text(&macro_view_from(&r.value, true));
        assert!(shown.starts_with(&format!("Seria: {days} dni")), "{shown}");
    }
}

/// A day is ticked with a hundredth of the budget, however long the history: only the checks of
/// that day are read.
#[test]
fn a_day_is_ticked_with_a_hundredth_of_the_budget() {
    let today = date(2026, 12, 31);
    let mut files = daily_habits(10, 730, plus_days(today, -1));
    let journal = format!("journals/{today}.md");
    files.push((journal.clone(), "- [x] Ćwiczenie żółwia 3 #nawyk\n".into()));
    let open_with_a_hundredth = || {
        let h = open_on(&files, today);
        h.engine.set_limits(WasmLimits {
            fuel: 5_000_000,
            ..WasmLimits::default()
        });
        h
    };

    let h = open_with_a_hundredth();
    let set = h.set("ćwiczenie ŻÓŁWIA 3", "skipped", "2025-01-02");
    assert_eq!(set.get("before").to_qstring(), "done");
    assert!(set.get("changed").to_bool());

    let h = open_with_a_hundredth();
    let asked = h.run("tick", VariantMap::new());
    assert_eq!(asked.status, Status::Suspended, "{}", asked.error);
    assert_eq!(asked.value.get("options").to_list().len(), 9);
    let ticked = h
        .engine
        .resume_call(asked.call, &vtext("Ćwiczenie żółwia 7"));
    assert!(ticked.ok(), "{}", ticked.error);
    assert_eq!(
        h.on_disk(&journal),
        "- [x] Ćwiczenie żółwia 3 #nawyk\n- [x] Ćwiczenie żółwia 7 #nawyk ✅ 2026-12-31\n"
    );
}

/// Long multi-line Polish notes nested under habit checks are ignored when counting streaks, so the
/// plugin must not waste its instruction budget UTF-8-checking skipped JSON payloads.
#[test]
fn long_polish_notes_below_checks_fit_the_default_budget() {
    assert_eq!(WasmLimits::default().fuel, 500_000_000);
    let today = date(2026, 12, 31);
    let days = 1_500i64;
    let mut files = vec![(
        "Nawyki.md".to_string(),
        "- Ćwiczenie żółwia\n  habit:: codziennie\n".to_string(),
    )];
    let notes: String = (1..=10)
        .map(|k| {
            format!(
                "  - Notatka {k}: zażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ; po ćwiczeniach krótki opis postępu i samopoczucia.\n"
            )
        })
        .collect();
    for ago in 0..days {
        let day = plus_days(today, -ago);
        files.push((
            format!("journals/{day}.md"),
            format!("- [x] Ćwiczenie żółwia #nawyk ✅ {day}\n{notes}"),
        ));
    }

    let view = open_on(&files, today).render0();
    let cards = cards(&view);
    assert_eq!(cards.len(), 1);
    let month_days = month_of(&cards[0]).get("days").to_map();
    assert_eq!(month_days.len(), 31);
    for (day, cell) in &month_days {
        assert_eq!(text(cell, "state"), "done", "{day}");
    }

    let habits = open_on(&files, today).list7("").get("habits").to_list();
    assert_eq!(habits.len(), 1);
    assert_eq!(habits[0].get("streak").get("current").to_i64(), days);
    assert_eq!(habits[0].get("done").to_i64(), days);

    let h = open_on(&files, today);
    h.engine.set_limits(WasmLimits {
        fuel: 5_000_000,
        ..WasmLimits::default()
    });
    let set = h.set("ćwiczenie ŻÓŁWIA", "skipped", "2026-12-30");
    assert_eq!(set.get("before").to_qstring(), "done");
    assert!(set.get("changed").to_bool());
}

#[test]
fn large_notebook_caching_and_fuel() {
    let habits = [
        ("Medytacja", "codziennie"),
        ("Czytanie", "3 razy w tygodniu"),
        ("Spacer", "w dni robocze"),
        ("Joga", "pn, śr, pt"),
    ];
    let mut defs = String::new();
    for (name, sched) in habits {
        defs.push_str(&format!("- {name}\n  habit:: {sched}\n"));
    }
    let mut files: Vec<(String, String)> = vec![("Nawyki.md".into(), defs)];
    let first = date(2026, 10, 1);
    let total_days = 15i64;
    for i in 0..total_days {
        let mut body = String::new();
        for (idx, (name, _)) in habits.iter().enumerate() {
            let mark = if (i + idx as i64) % 3 != 0 { "x" } else { " " };
            body.push_str(&format!("- [{mark}] {name} #nawyk\n"));
        }
        files.push((format!("journals/{}.md", plus_days(first, i)), body));
    }
    let last = plus_days(first, total_days - 1);
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let h = open_at(&refs, &Opts::default(), last.at(21, 0, 0, 0));

    // A tenth of the default budget is enough for 4 habits × 15 days: the list, the day's panel and
    // the month's grid (60 day menus).
    h.engine.set_limits(WasmLimits {
        fuel: 50_000_000,
        ..WasmLimits::default()
    });
    let listed_before = h.list(&last.to_string(), 15);
    assert_eq!(listed_before.get("habits").to_list().len(), 4);
    assert_eq!(
        habit_in(&listed_before, "Czytanie").get("done").to_i64(),
        10
    );
    let day_view = h.engine.render(ID, "dzien", &VariantMap::new());
    assert!(day_view.ok(), "dzien failed: {}", day_view.error);
    assert_eq!(parse_view(&day_view.value.to_map()).len(), 4);

    let view1 = h.render0();
    assert_eq!(cards(&view1).len(), 4);
    // Cached render must produce identical output.
    let view2 = h.render0();
    assert_eq!(view1, view2);

    // On i = 14 (`last`), Czytanie (idx = 1) has `(14 + 1) % 3 == 0` -> open.
    // Ticking it invalidates the revision cache and updates the rendered view.
    let act = h.act(&h.tick_args("Czytanie", &last.to_string(), "done"));
    assert!(act.ok(), "{}", act.error);
    let view3 = h.render0();
    assert_ne!(view3, view1);
    let listed_after = h.list(&last.to_string(), 30);
    assert_eq!(habit_in(&listed_after, "Czytanie").get("done").to_i64(), 11);
}

// ---- Wave A: Non-interactive `add`, `update`, `delete`, and docs/SYNTAX.md parity -------------

#[test]
fn add_command_non_interactive_structured_params_and_dedup() {
    // 1. Free-text Polish habit with goal, unit, icon, tag, start, explicit page & section.
    let initial = "# Moja rutyna\n\n## Poranek\n- Kawa\n\n## Wieczór\n- Sen\n";
    let h = open(&[("Zdrowie/Rutyna.md", initial)]);

    let res = h.command(
        "add",
        params([
            ("name", vtext("Żółw ąćęłńóśźż")),
            ("schedule", vtext("pn, śr, pt")),
            ("goal", Variant::Double(2.5)),
            ("unit", vtext("L")),
            ("icon", vtext("💧")),
            ("tag", vtext("zdrowie")),
            ("start", vtext("2026-10-05")),
            ("page", vtext("Zdrowie/Rutyna")),
            ("section", vtext("Poranek")),
        ]),
    );
    assert!(res.get("ok").to_bool(), "add failed: {res:?}");
    assert!(res.get("created").to_bool(), "{res:?}");
    assert_eq!(text(&res, "page"), "Zdrowie/Rutyna");
    assert_eq!(text(&res, "path"), "Zdrowie/Rutyna.md");
    let habit = res.get("habit");
    assert!(
        !text(&habit, "id").is_empty(),
        "habit id missing: {habit:?}"
    );
    assert_eq!(text(&habit, "name"), "Żółw ąćęłńóśźż");
    assert_eq!(text(&habit, "schedule"), "pn, śr, pt");
    assert_eq!(text(&habit, "unit"), "L");
    assert_eq!(text(&habit, "icon"), "💧");
    assert!(approx(habit.get("goal").to_f64(), 2.5));

    let disk = h.on_disk("Zdrowie/Rutyna.md");
    let morning_idx = disk.find("## Poranek").expect("Poranek heading kept");
    let habit_idx = disk
        .find("- Żółw ąćęłńóśźż #zdrowie")
        .expect("habit inserted");
    let evening_idx = disk.find("## Wieczór").expect("Wieczór heading kept");
    assert!(
        morning_idx < habit_idx && habit_idx < evening_idx,
        "habit should land inside ## Poranek section:\n{disk}"
    );
    assert!(disk.contains("  habit:: pn, śr, pt\n"), "{disk}");
    assert!(disk.contains("  start:: 2026-10-05\n"), "{disk}");
    assert!(disk.contains("  goal:: 2.5\n"), "{disk}");
    assert!(disk.contains("  unit:: L\n"), "{disk}");
    assert!(disk.contains("  icon:: 💧\n"), "{disk}");
    assert!(disk.contains("- Kawa\n"), "{disk}");
    assert!(disk.contains("- Sen\n"), "{disk}");

    // 2. Deduplication: case-insensitive duplicate & canonical/shown-name duplicate must fail
    // without appending a second definition.
    let dup_exact = h.command(
        "add",
        params([
            ("name", vtext("ŻÓŁW ĄĆĘŁŃÓŚŹŻ")),
            ("tag", vtext("zdrowie")),
            ("schedule", vtext("codziennie")),
        ]),
    );
    assert!(!dup_exact.get("ok").to_bool(), "{dup_exact:?}");
    assert!(!dup_exact.get("created").to_bool(), "{dup_exact:?}");
    assert_eq!(text(&dup_exact, "error"), "duplicate_habit");
    assert_eq!(h.on_disk("Zdrowie/Rutyna.md"), disk);

    // Shown-name duplicate: sole habit `Żółw ąćęłńóśźż #zdrowie` is shown as `Żółw ąćęłńóśźż`, so
    // adding untagged `Żółw ąćęłńóśźż` must NOT append a duplicate definition.
    let dup_shown = h.command(
        "add",
        params([
            ("name", vtext("Żółw ąćęłńóśźż")),
            ("schedule", vtext("codziennie")),
        ]),
    );
    assert!(!dup_shown.get("ok").to_bool(), "{dup_shown:?}");
    assert_eq!(text(&dup_shown, "error"), "duplicate_habit");
    assert_eq!(h.on_disk("Zdrowie/Rutyna.md"), disk);

    // 3. Tag-distinct habit with a different tag IS allowed!
    let distinct = h.command(
        "add",
        params([
            ("name", vtext("Żółw ąćęłńóśźż")),
            ("tag", vtext("wieczór")),
            ("scheduleKind", vtext("timesPerWeek")),
            ("targetPerWeek", Variant::Int(3)),
            ("page", vtext("Zdrowie/Rutyna")),
        ]),
    );
    assert!(distinct.get("ok").to_bool(), "{distinct:?}");
    assert!(distinct.get("created").to_bool(), "{distinct:?}");
    assert_eq!(
        text(&distinct.get("habit"), "schedule"),
        "3 razy w tygodniu"
    );

    // 4. Structured HabitsCreateParams in English (`language: "en"`) on a fresh notebook.
    let h_en = open(&[]);
    let res_en = h_en.command(
        "add",
        params([
            ("name", vtext("Deep Reading")),
            ("scheduleKind", vtext("weekdays")),
            (
                "weekdays",
                Variant::List(vec![Variant::Int(1), Variant::Int(3), Variant::Int(5)]),
            ),
            ("kind", vtext("numeric")),
            ("targetValue", Variant::Double(30.0)),
            ("unit", vtext("pages")),
            ("language", vtext("en")),
        ]),
    );
    assert!(res_en.get("ok").to_bool(), "{res_en:?}");
    assert_eq!(text(&res_en, "path"), "Habits.md");
    let en_disk = h_en.on_disk("Habits.md");
    assert!(en_disk.contains("- Deep Reading\n"), "{en_disk}");
    assert!(en_disk.contains("  habit:: Mon, Wed, Fri\n"), "{en_disk}");
    assert!(en_disk.contains("  goal:: 30\n"), "{en_disk}");
    assert!(en_disk.contains("  unit:: pages\n"), "{en_disk}");

    // 5. Validation errors: empty name, malformed schedule, non-positive goal, encrypted page, read-only.
    let bad_empty = h.command("add", params([("name", vtext("   "))]));
    assert!(!bad_empty.get("ok").to_bool());
    assert_eq!(text(&bad_empty, "error"), "bad_argument");

    let bad_sched = h.command(
        "add",
        params([
            ("name", vtext("Spacer")),
            ("schedule", vtext("co drugi wtorek")),
        ]),
    );
    assert!(!bad_sched.get("ok").to_bool());
    assert_eq!(text(&bad_sched, "error"), "invalid_schedule");

    let bad_goal = h.command(
        "add",
        params([("name", vtext("Spacer")), ("goal", Variant::Double(-5.0))]),
    );
    assert!(!bad_goal.get("ok").to_bool());
    assert_eq!(text(&bad_goal, "error"), "bad_argument");

    let enc = h.command(
        "add",
        params([
            ("name", vtext("Tajny nawyk")),
            ("page", vtext("Sekret.mdenc")),
        ]),
    );
    assert!(!enc.get("ok").to_bool());
    assert_eq!(text(&enc, "error"), "encrypted");
    assert_eq!(h.on_disk("Sekret.mdenc"), "<missing>");

    let h_ro = open_with(
        &[("Nawyki.md", "- Medytacja\n  habit:: codziennie\n")],
        &Opts {
            write_permission: false,
            ..Opts::default()
        },
    );
    let ro_res = h_ro.command(
        "add",
        params([("name", vtext("Joga")), ("schedule", vtext("codziennie"))]),
    );
    assert!(!ro_res.get("ok").to_bool());
    assert_eq!(text(&ro_res, "error"), "read_only");
    assert_eq!(
        h_ro.on_disk("Nawyki.md"),
        "- Medytacja\n  habit:: codziennie\n"
    );
}

#[test]
fn update_command_rename_schedule_goal_pause_archive_and_errors() {
    let page = "\
---
tags: [rutyna]
owner: Jan
---
<!-- komentarz początkowy -->
- Medytacja ^med-1
  nawyk:: codziennie
  start:: 2026-10-01
- Leki #rano
  habit:: codziennie
- Leki #wieczór
  habit:: codziennie
%% komentarz końcowy %%
";
    let journal = "- [x] Medytacja #nawyk ✅ 2026-11-02\n- [x] Leki #rano #nawyk ✅ 2026-11-02\n";
    let h = open(&[("Nawyki.md", page), ("journals/2026-11-02.md", journal)]);

    // 1. Rename Medytacja with Polish diacritics, change schedule (preserving `nawyk::`), set goal/unit/icon.
    let listed = h.list7("2026-11-03");
    let med_id = text(&habit_in(&listed, "Medytacja"), "id");
    assert!(!med_id.is_empty(), "list must expose habit id: {listed:?}");

    let u1 = h.command(
        "update",
        params([
            ("habitId", vtext(&med_id)),
            ("name", vtext("Medytacja źródłowa ąćęłńóśźż")),
            ("schedule", vtext("3 razy w tygodniu")),
            ("goal", Variant::Double(15.0)),
            ("unit", vtext("min")),
            ("icon", vtext("🧘")),
        ]),
    );
    assert!(u1.get("ok").to_bool(), "update failed: {u1:?}");
    assert!(u1.get("updated").to_bool());
    assert!(u1.get("changed").to_bool());
    assert_eq!(
        text(&u1.get("habit"), "name"),
        "Medytacja źródłowa ąćęłńóśźż"
    );
    assert_eq!(text(&u1.get("habit"), "schedule"), "3 razy w tygodniu");

    let disk1 = h.on_disk("Nawyki.md");
    // Surrounding frontmatter, comments, block id, `nawyk::` key, and other habits preserved intact!
    assert!(
        disk1.starts_with("---\ntags: [rutyna]\nowner: Jan\n---\n<!-- komentarz początkowy -->\n"),
        "{disk1}"
    );
    assert!(
        disk1.contains("- Medytacja źródłowa ąćęłńóśźż ^med-1\n  nawyk:: 3 razy w tygodniu\n  start:: 2026-10-01\n"),
        "{disk1}"
    );
    assert!(disk1.contains("  goal:: 15\n"), "{disk1}");
    assert!(disk1.contains("  unit:: min\n"), "{disk1}");
    assert!(disk1.contains("  icon:: 🧘\n"), "{disk1}");
    assert!(
        disk1.contains("- Leki #rano\n  habit:: codziennie\n"),
        "{disk1}"
    );
    assert!(
        disk1.contains("- Leki #wieczór\n  habit:: codziennie\n"),
        "{disk1}"
    );
    assert!(disk1.ends_with("%% komentarz końcowy %%\n"), "{disk1}");
    // Existing journal check history untouched!
    assert_eq!(h.on_disk("journals/2026-11-02.md"), journal);

    // 2. Tag-distinct disambiguation: ambiguous without tag/id -> error; with `tag` -> updates only that one.
    let ambig = h.command(
        "update",
        params([("name", vtext("Leki")), ("schedule", vtext("pn, śr, pt"))]),
    );
    assert!(!ambig.get("ok").to_bool(), "{ambig:?}");
    assert_eq!(text(&ambig, "error"), "ambiguous_habit");

    let u_tag = h.command(
        "update",
        params([
            ("name", vtext("Leki")),
            ("tag", vtext("wieczór")),
            ("scheduleKind", vtext("weekdays")),
            (
                "weekdays",
                Variant::List(vec![Variant::Int(1), Variant::Int(3), Variant::Int(5)]),
            ),
        ]),
    );
    assert!(u_tag.get("ok").to_bool(), "{u_tag:?}");
    let disk2 = h.on_disk("Nawyki.md");
    assert!(
        disk2.contains("- Leki #rano\n  habit:: codziennie\n"),
        "{disk2}"
    );
    assert!(
        disk2.contains("- Leki #wieczór\n  habit:: pn, śr, pt\n"),
        "{disk2}"
    );

    // 3. Collision check: changing Leki #rano's tag to wieczór collides with active Leki #wieczór!
    let collide = h.command(
        "update",
        params([("name", vtext("Leki #rano")), ("newTag", vtext("wieczór"))]),
    );
    assert!(!collide.get("ok").to_bool(), "{collide:?}");
    assert_eq!(text(&collide, "error"), "duplicate_habit");
    assert_eq!(h.on_disk("Nawyki.md"), disk2);

    // 4. Custom & N×/month schedules + clearing goal via `kind: "boolean"`.
    let u_month = h.command(
        "update",
        params([
            ("name", vtext("Medytacja źródłowa ąćęłńóśźż")),
            ("scheduleKind", vtext("timesPerPeriod")),
            ("schedulePeriod", vtext("month")),
            ("scheduleTimes", Variant::Int(4)),
            ("kind", vtext("boolean")),
        ]),
    );
    assert!(u_month.get("ok").to_bool(), "{u_month:?}");
    let disk3 = h.on_disk("Nawyki.md");
    assert!(disk3.contains("  nawyk:: 4 razy w miesiącu\n"), "{disk3}");
    assert!(!disk3.contains("goal::"), "{disk3}");
    assert!(!disk3.contains("unit::"), "{disk3}");

    // 5. Pause & resume.
    let u_pause = h.command(
        "update",
        params([
            ("name", vtext("Leki #rano")),
            ("paused", Variant::Bool(true)),
        ]),
    );
    assert!(u_pause.get("ok").to_bool(), "{u_pause:?}");
    assert!(u_pause.get("habit").get("paused").to_bool());
    let list_paused = h.list7("2026-11-03");
    let leki_rano = habit_in(&list_paused, "Leki #rano");
    assert!(leki_rano.get("paused").to_bool());
    assert!(!leki_rano.get("today").get("due").to_bool());

    let u_resume = h.command(
        "update",
        params([
            ("name", vtext("Leki #rano")),
            ("paused", Variant::Bool(false)),
        ]),
    );
    assert!(u_resume.get("ok").to_bool(), "{u_resume:?}");
    assert!(!u_resume.get("habit").get("paused").to_bool());
    assert!(!h.on_disk("Nawyki.md").contains("paused::"));

    // 6. Archive & unarchive.
    let u_arch = h.command(
        "update",
        params([
            ("name", vtext("Leki #wieczór")),
            ("archived", Variant::Bool(true)),
        ]),
    );
    assert!(u_arch.get("ok").to_bool(), "{u_arch:?}");
    assert!(u_arch.get("habit").get("archived").to_bool());
    let list_after_arch = h.list7("2026-11-03");
    assert_eq!(list_after_arch.get("habits").to_list().len(), 2);
    let list_with_arch = h.command(
        "list",
        params([
            ("date", vtext("2026-11-03")),
            ("days", Variant::Int(7)),
            ("includeArchived", Variant::Bool(true)),
        ]),
    );
    assert_eq!(list_with_arch.get("habits").to_list().len(), 3);

    let u_unarch = h.command(
        "update",
        params([
            ("name", vtext("Leki #wieczór")),
            ("archived", Variant::Bool(false)),
        ]),
    );
    assert!(u_unarch.get("ok").to_bool(), "{u_unarch:?}");
    assert!(!u_unarch.get("habit").get("archived").to_bool());
    assert_eq!(h.list7("2026-11-03").get("habits").to_list().len(), 3);

    // 7. Page habit in YAML frontmatter: schedule updates cleanly, rename is explicitly refused.
    let h_page = open(&[(
        "Rozciąganie.md",
        "---\ntags: [ciało]\nhabit: codziennie\nstart: 2026-10-01\n---\nNotatka o rozciąganiu.\n",
    )]);
    let up_page = h_page.command(
        "update",
        params([
            ("name", vtext("Rozciąganie")),
            ("schedule", vtext("co 2 dni")),
        ]),
    );
    assert!(up_page.get("ok").to_bool(), "{up_page:?}");
    assert_eq!(
        h_page.on_disk("Rozciąganie.md"),
        "---\ntags: [ciało]\nhabit: co 2 dni\nstart: 2026-10-01\n---\nNotatka o rozciąganiu.\n"
    );
    let rename_page = h_page.command(
        "update",
        params([
            ("name", vtext("Rozciąganie")),
            ("newName", vtext("Inna nazwa")),
        ]),
    );
    assert!(!rename_page.get("ok").to_bool());
    assert_eq!(text(&rename_page, "error"), "page_habit_rename_unsupported");

    // 8. Missing habit & read-only errors.
    let missing = h.command(
        "update",
        params([
            ("name", vtext("Nieistniejący")),
            ("schedule", vtext("codziennie")),
        ]),
    );
    assert!(!missing.get("ok").to_bool());
    assert_eq!(text(&missing, "error"), "habit_not_found");

    let h_ro = open_with(
        &[("Nawyki.md", "- Medytacja\n  habit:: codziennie\n")],
        &Opts {
            write_permission: false,
            ..Opts::default()
        },
    );
    let ro_up = h_ro.command(
        "update",
        params([
            ("name", vtext("Medytacja")),
            ("schedule", vtext("pn, śr, pt")),
        ]),
    );
    assert!(!ro_up.get("ok").to_bool());
    assert_eq!(text(&ro_up, "error"), "read_only");
}

#[test]
fn delete_command_removes_or_archives_without_corrupting_surrounding_markdown() {
    let page = "\
---
tags: [plan]
---
<!-- nie ruszać -->
- Rutyna poranna
  - Medytacja
    habit:: codziennie
    start:: 2026-10-01
    goal:: 10
    unit:: min
  - Rozciąganie
    habit:: pn, śr, pt
- Czytanie
  habit:: 3 razy w tygodniu
  - Książka: Lalka
- Leki #rano
  habit:: codziennie
- Leki #wieczór
  habit:: codziennie
";
    let h = open(&[("Nawyki.md", page)]);

    // 1. Delete nested habit `Medytacja` -> parent `- Rutyna poranna` and sibling `- Rozciąganie` stay intact.
    let d1 = h.command("delete", params([("name", vtext("Medytacja"))]));
    assert!(d1.get("ok").to_bool(), "{d1:?}");
    assert!(d1.get("deleted").to_bool());
    assert!(!d1.get("archived").to_bool());
    assert_eq!(text(&d1, "path"), "Nawyki.md");
    let disk1 = h.on_disk("Nawyki.md");
    assert!(!disk1.contains("Medytacja"), "{disk1}");
    assert!(!disk1.contains("goal:: 10"), "{disk1}");
    assert!(
        disk1.contains("---\ntags: [plan]\n---\n<!-- nie ruszać -->\n- Rutyna poranna\n  - Rozciąganie\n    habit:: pn, śr, pt\n"),
        "{disk1}"
    );

    // 2. Delete habit `Czytanie` that owns a nested child list `- Książka: Lalka` ->
    // strips `habit::` cleanly so nested list is NOT lost, while `Czytanie` is no longer a habit!
    let d2 = h.command("delete", params([("name", vtext("Czytanie"))]));
    assert!(d2.get("ok").to_bool(), "{d2:?}");
    assert!(d2.get("deleted").to_bool());
    let disk2 = h.on_disk("Nawyki.md");
    assert!(
        disk2.contains("- Czytanie\n  - Książka: Lalka\n"),
        "{disk2}"
    );
    assert!(!disk2.contains("3 razy w tygodniu"), "{disk2}");
    assert!(habit_in(&h.list7("2026-11-03"), "Czytanie").is_null());

    // 3. Archive mode (`archive: true`) on tag-distinct `Leki #rano` via `name` + `tag`.
    let ambig = h.command("delete", params([("name", vtext("Leki"))]));
    assert!(!ambig.get("ok").to_bool());
    assert_eq!(text(&ambig, "error"), "ambiguous_habit");

    let d_arch = h.command(
        "delete",
        params([
            ("name", vtext("Leki")),
            ("tag", vtext("rano")),
            ("archive", Variant::Bool(true)),
        ]),
    );
    assert!(d_arch.get("ok").to_bool(), "{d_arch:?}");
    assert!(d_arch.get("deleted").to_bool());
    assert!(d_arch.get("archived").to_bool());
    let disk3 = h.on_disk("Nawyki.md");
    assert!(
        disk3.contains("- Leki #rano\n  habit:: codziennie\n  archived:: true\n"),
        "{disk3}"
    );
    assert_eq!(h.list7("2026-11-03").get("habits").to_list().len(), 2);

    // 4. Deleting a page habit removes ONLY its `habit:` frontmatter line, keeping prose & other props.
    let h_page = open(&[(
        "Pływanie.md",
        "---\ntags: [sport]\nhabit: 2 razy w tygodniu\n---\nBasen olimpijski.\n",
    )]);
    let d_page = h_page.command("delete", params([("name", vtext("Pływanie"))]));
    assert!(d_page.get("ok").to_bool(), "{d_page:?}");
    assert!(d_page.get("deleted").to_bool());
    assert_eq!(
        h_page.on_disk("Pływanie.md"),
        "---\ntags: [sport]\n---\nBasen olimpijski.\n"
    );
    assert!(
        h_page
            .list7("2026-11-03")
            .get("habits")
            .to_list()
            .is_empty()
    );

    // 5. Not found & read-only errors.
    let missing = h.command("delete", params([("name", vtext("Brak"))]));
    assert!(!missing.get("ok").to_bool());
    assert!(!missing.get("deleted").to_bool());
    assert_eq!(text(&missing, "error"), "habit_not_found");

    let h_ro = open_with(
        &[("Nawyki.md", "- Medytacja\n  habit:: codziennie\n")],
        &Opts {
            write_permission: false,
            ..Opts::default()
        },
    );
    let ro_del = h_ro.command("delete", params([("name", vtext("Medytacja"))]));
    assert!(!ro_del.get("ok").to_bool());
    assert_eq!(text(&ro_del, "error"), "read_only");
    assert_eq!(
        h_ro.on_disk("Nawyki.md"),
        "- Medytacja\n  habit:: codziennie\n"
    );
}

/// Comprehensive `docs/SYNTAX.md` "Habits" Polish & English parity table: every definition form,
/// schedule class, check form, tag-distinct rule, and full CRUD + 5M fuel check on 1,000 checks.
#[test]
fn syntax_md_habits_polish_and_english_parity_table() {
    struct Case {
        label: &'static str,
        lang: &'static str,
        files: Vec<(&'static str, &'static str)>,
        habit_name: &'static str,
        valid: bool,
        expected_streak: i64,
        expected_done: i64,
        expected_today_mark: &'static str,
    }

    let cases = vec![
        Case {
            label: "PL block habit:: codziennie + [x]/[-]/[ ] checks",
            lang: "pl",
            files: vec![
                (
                    "Nawyki.md",
                    "- Medytacja\n  habit:: codziennie\n  start:: 2026-11-01\n",
                ),
                ("journals/2026-11-01.md", "- [x] Medytacja #nawyk\n"),
                ("journals/2026-11-02.md", "- [-] Medytacja #nawyk\n"),
                (
                    "journals/2026-11-03.md",
                    "- [x] Medytacja #nawyk ✅ 2026-11-03\n",
                ),
            ],
            habit_name: "Medytacja",
            valid: true,
            expected_streak: 2,
            expected_done: 2,
            expected_today_mark: "done",
        },
        Case {
            label: "PL block nawyk:: pn, śr, pt + Polish diacritics",
            lang: "pl",
            files: vec![
                (
                    "Nawyki.md",
                    "- Żółw ąćęłńóśźż\n  nawyk:: pn, śr, pt\n  od:: [[2026-10-30]]\n",
                ),
                ("journals/2026-10-30.md", "- [x] Żółw ąćęłńóśźż #nawyk\n"),
                ("journals/2026-11-02.md", "- [x] Żółw ąćęłńóśźż #nawyk\n"),
            ],
            habit_name: "Żółw ąćęłńóśźż",
            valid: true,
            expected_streak: 2,
            expected_done: 2,
            expected_today_mark: "",
        },
        Case {
            label: "EN block habit:: every day + Logseq DONE/CANCELLED",
            lang: "en",
            files: vec![
                (
                    "Habits.md",
                    "- Reading\n  habit:: every day\n  start:: 2026-11-01\n",
                ),
                ("journals/2026-11-01.md", "- DONE Reading #habit\n"),
                ("journals/2026-11-02.md", "- CANCELLED Reading #habit\n"),
                ("journals/2026-11-03.md", "- DONE Reading #habit\n"),
            ],
            habit_name: "Reading",
            valid: true,
            expected_streak: 2,
            expected_done: 2,
            expected_today_mark: "done",
        },
        Case {
            label: "EN YAML frontmatter page habit + wikilink check",
            lang: "en",
            files: vec![
                (
                    "Stretching.md",
                    "---\nhabit: every 2 days\nstart: 2026-11-01\n---\nBody.\n",
                ),
                ("journals/2026-11-01.md", "- [x] [[Stretching]] #habit\n"),
                ("journals/2026-11-03.md", "- [x] [[Stretching]] #habit\n"),
            ],
            habit_name: "Stretching",
            valid: true,
            expected_streak: 2,
            expected_done: 2,
            expected_today_mark: "done",
        },
        Case {
            label: "PL leading page property nawyk:: 3 razy w tygodniu",
            lang: "pl",
            files: vec![
                (
                    "Bieganie.md",
                    "nawyk:: 3 razy w tygodniu\nod:: 2026-10-26\n\nOpis.\n",
                ),
                ("journals/2026-10-26.md", "- [x] [[Bieganie]] #nawyk\n"),
                ("journals/2026-10-28.md", "- [x] [[Bieganie]] #nawyk\n"),
                ("journals/2026-10-30.md", "- [x] [[Bieganie]] #nawyk\n"),
            ],
            habit_name: "Bieganie",
            valid: true,
            expected_streak: 1,
            expected_done: 3,
            expected_today_mark: "",
        },
        Case {
            label: "EN tag-distinct habits Pills #morning vs Pills #evening",
            lang: "en",
            files: vec![
                (
                    "Habits.md",
                    "- Pills #morning\n  habit:: daily\n- Pills #evening\n  habit:: daily\n",
                ),
                ("journals/2026-11-02.md", "- [x] Pills #morning #habit\n"),
                (
                    "journals/2026-11-03.md",
                    "- [x] Pills #morning #habit\n- [ ] Pills #evening #habit\n",
                ),
            ],
            habit_name: "Pills #morning",
            valid: true,
            expected_streak: 2,
            expected_done: 2,
            expected_today_mark: "done",
        },
        Case {
            label: "PL malformed schedule co drugi wtorek -> invalid",
            lang: "pl",
            files: vec![("Nawyki.md", "- Zły\n  habit:: co drugi wtorek\n")],
            habit_name: "Zły",
            valid: false,
            expected_streak: 0,
            expected_done: 0,
            expected_today_mark: "",
        },
        Case {
            label: "EN malformed schedule every month on the 2nd Tuesday -> invalid",
            lang: "en",
            files: vec![(
                "Habits.md",
                "- Bad\n  habit:: every month on the 2nd Tuesday\n",
            )],
            habit_name: "Bad",
            valid: false,
            expected_streak: 0,
            expected_done: 0,
            expected_today_mark: "",
        },
    ];

    for c in cases {
        let opts = Opts {
            language: c.lang,
            ui_language: c.lang,
            ..Opts::default()
        };
        let h = open_with(&c.files, &opts);
        let listed = h.list7("2026-11-03");
        let item = habit_in(&listed, c.habit_name);
        assert!(!item.is_null(), "{}: missing {}", c.label, c.habit_name);
        assert_eq!(item.get("valid").to_bool(), c.valid, "{}", c.label);
        if c.valid {
            assert_eq!(
                item.get("streak").get("current").to_i64(),
                c.expected_streak,
                "{}",
                c.label
            );
            assert_eq!(item.get("done").to_i64(), c.expected_done, "{}", c.label);
            assert_eq!(
                item.get("today").get("mark").to_qstring(),
                c.expected_today_mark,
                "{}",
                c.label
            );
        } else {
            assert_eq!(
                text(&item, "problem"),
                "schedule_not_understood",
                "{}",
                c.label
            );
        }
    }

    // Fuel budget check: add / update / delete must all run well within 5M fuel even on a
    // 1,000-check history (never scanning all historical marks just to mutate a definition).
    let today = date(2026, 12, 31);
    let files = daily_habits(1, 1_000, today);
    let h = open_on(&files, today);
    h.engine.set_limits(WasmLimits {
        fuel: 5_000_000,
        ..WasmLimits::default()
    });
    let added = h.command(
        "add",
        params([
            ("name", vtext("Nowy nawyk")),
            ("schedule", vtext("codziennie")),
        ]),
    );
    assert!(added.get("ok").to_bool(), "add exceeded 5M fuel? {added:?}");

    let updated = h.command(
        "update",
        params([
            ("name", vtext("Nowy nawyk")),
            ("newName", vtext("Zmieniony nawyk")),
            ("schedule", vtext("pn, śr, pt")),
        ]),
    );
    assert!(
        updated.get("ok").to_bool(),
        "update exceeded 5M fuel? {updated:?}"
    );

    let deleted = h.command("delete", params([("name", vtext("Zmieniony nawyk"))]));
    assert!(
        deleted.get("ok").to_bool(),
        "delete exceeded 5M fuel? {deleted:?}"
    );
}
