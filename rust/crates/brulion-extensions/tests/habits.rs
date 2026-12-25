//! The built-in habits extension (`src/core/extensions/builtin/nawyki.luau`, docs/SYNTAX.md §5
//! "Habits") on a real notebook (`tst_extensions_habits.cpp`): a vault, its index and the
//! `NotebookHost` writing to the (in-memory) disk.
//!
//! * schedules in Polish, English and German through the `schedule` command (the recurrence parser
//!   where it fits, counts per week / month / year, weekday lists), malformed ones refused, the
//!   words reading back in the interface languages;
//! * names (links as labels, tags dropped), keys (NFC, case folded, not diacritic-insensitive),
//!   definitions (blocks, a page's frontmatter, a Logseq page), checks (#nawyk / #habit tasks of
//!   daily notes only), duplicates and undefined names — through the `list` command;
//! * streaks, rates and what counts as missed under each schedule (skipped days, a today not done
//!   yet, days without a note, partial first periods, year boundaries, DST, weekStart), the grid;
//! * writing a check (`set`): a new `- [x] Name #nawyk ✅ today` line next to the other checks or
//!   as the note's last block, an existing check ticked, skipped or opened again — every other
//!   byte kept (CRLF, a BOM, a last line without a break), Logseq keywords, the English tag, a
//!   page habit's link, names that cannot be written;
//! * the month view's node tree, the `set` action with its Undo, `add` with its form (asked again
//!   when not understood or taken), `tick`, the interface languages, the empty state;
//! * a notebook of 2000 daily notes × 8 habits drawn within the time limit.

// The rows of the tables are `Vec`s: their element types come from the annotation.
#![allow(clippy::useless_vec, clippy::type_complexity)]

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::Options;
use brulion_extensions::{CallResult, Status, Variant, VariantExt, VariantMap, vmap, vtext};
use common::nb::Nb;
use common::params;
use jiff::Span;
use jiff::civil::{Date, DateTime, Weekday, date};

const ID: &str = "nawyki";

fn nov_3() -> DateTime {
    date(2026, 11, 3).at(9, 0, 0, 0)
}

fn plus_days(day: Date, n: i64) -> Date {
    day.checked_add(Span::new().days(n)).unwrap()
}

/// A schedule as the `schedule` command gives it.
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

/// "2026-11-01:x 2026-11-02:- 2026-11-03:o" → daily notes with a check of Medytacja each.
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

/// How a test notebook is opened.
#[derive(Clone)]
struct Opts {
    language: &'static str,
    ui_language: &'static str,
    week_start: Weekday,
    journal_format: &'static str,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            language: "pl",
            ui_language: "pl",
            week_start: Weekday::Monday,
            journal_format: "",
        }
    }
}

struct Habits {
    nb: Nb,
}

fn open(files: &[(&str, &str)]) -> Habits {
    open_at(files, &Opts::default(), nov_3())
}

fn open_with(files: &[(&str, &str)], o: &Opts) -> Habits {
    open_at(files, o, nov_3())
}

fn open_at(files: &[(&str, &str)], o: &Opts, now: DateTime) -> Habits {
    let clock = Rc::new(Cell::new(now));
    let options = Options {
        now: Some(Rc::new(move || clock.get())),
        language: o.language.into(),
        ui_language: o.ui_language.into(),
        update_index: true,
        ..Options::default()
    };
    let week_start = o.week_start;
    let journal_format = o.journal_format;
    let nb = Nb::open_configured(files, options, move |config| {
        config.week_starts_on = week_start;
        if !journal_format.is_empty() {
            config.journal_file_format = journal_format.into();
        }
    });
    let loaded = nb.engine.load(&builtin_extension(ID));
    assert!(loaded.ok(), "{}", loaded.error);
    Habits { nb }
}

impl Habits {
    fn on_disk(&self, path: &str) -> String {
        self.nb.on_disk(path)
    }

    /// A note changed as the editor would change it: on disk and in the index.
    fn edit(&self, path: &str, content: &str) {
        self.nb.write_outside(path, content);
    }

    fn run(&self, name: &str, args: VariantMap) -> CallResult {
        self.nb.command(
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
        if !r.ok() {
            eprintln!("{name}: {}", r.error);
        }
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
        let r = self.nb.engine.render(ID, "month", &params);
        if !r.ok() {
            eprintln!("{}", r.error);
        }
        Variant::Map(r.value.to_map())
    }

    fn render0(&self) -> Variant {
        self.render(VariantMap::new())
    }

    fn act(&self, args: &VariantMap) -> CallResult {
        self.nb.engine.act(ID, "month", "set", args)
    }

    fn act_named(&self, action: &str, args: &VariantMap) -> CallResult {
        self.nb.engine.act(ID, "month", action, args)
    }

    /// The `set` action of the view for a habit's day.
    fn tick_args(&self, name: &str, day: &str, state: &str) -> VariantMap {
        params([
            ("name", vtext(name)),
            ("page", Variant::Bool(false)),
            ("date", vtext(day)),
            ("state", vtext(state)),
        ])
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

/// The cards of the month view.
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

// ---- schedules ----------------------------------------------------------------------------

#[test]
fn parse() {
    let rows: Vec<(&str, &str, Sched)> = vec![
        ("empty", "", days(1)),
        ("tak", "tak", days(1)),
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
        // German (the words a German interface shows and suggests)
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
fn malformed() {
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
        ("8 mal pro Woche", "8-mal pro Woche"),
        ("German, no period", "3-mal"),
        // (a lone surrogate of the C++'s QString cannot be a Rust text: it becomes U+FFFD at the
        // boundary of the engine, which is what this row sends)
        ("lone surrogate", "\u{FFFD} razy w tygodniu"),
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
fn format_reads_back() {
    let rows: Vec<(&str, &str, Sched)> = vec![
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
    for (name, input, expected) in rows {
        for lang in ["pl", "en", "de"] {
            h.nb.host.borrow_mut().set_languages("pl", lang);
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
    h.nb.host.borrow_mut().set_languages("pl", "pl");
}

#[test]
fn format_words() {
    let rows = [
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
    let h = open(&[]);
    for (name, input, lang, words) in rows {
        h.nb.host.borrow_mut().set_languages("pl", lang);
        assert_eq!(text(&h.schedule(input), "words"), words, "{name}");
        h.nb.host.borrow_mut().set_languages("pl", "pl");
    }
}

/// Due days (isScheduled): a day of the habit, the day after it today, no check — missed when it
/// was due, a rest day (or before the start) when not.
#[test]
fn scheduled() {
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
            "every 2 days across the year",
            "co 2 dni",
            days(2),
            date(2026, 12, 31),
            date(2027, 1, 2),
            1,
            true,
        ),
        row(
            "mon/fri on a friday",
            "pn, pt",
            weekdays(&[1, 5], 1),
            nov1,
            date(2026, 11, 6),
            1,
            true,
        ),
        row(
            "mon/fri on a thursday",
            "pn, pt",
            weekdays(&[1, 5], 1),
            nov1,
            date(2026, 11, 5),
            1,
            false,
        ),
        // Every 2 weeks from a Wednesday: weeks counted from the start's week (Monday-based).
        row(
            "2 weeks: next week's monday",
            "co 2 tygodnie w poniedziałek",
            weekdays(&[1], 2),
            date(2026, 11, 4),
            date(2026, 11, 9),
            1,
            false,
        ),
        row(
            "2 weeks: the monday after",
            "co 2 tygodnie w poniedziałek",
            weekdays(&[1], 2),
            date(2026, 11, 4),
            date(2026, 11, 16),
            1,
            true,
        ),
        row(
            "2 weeks across the year",
            "every 2 weeks on Monday",
            weekdays(&[1], 2),
            date(2026, 12, 28),
            date(2027, 1, 11),
            1,
            true,
        ),
        row(
            "2 weeks across the year, off",
            "every 2 weeks on Monday",
            weekdays(&[1], 2),
            date(2026, 12, 28),
            date(2027, 1, 4),
            1,
            false,
        ),
        // Weeks starting on Sunday: Sunday 8 Nov begins the week after the start's.
        row(
            "2 weeks, Sunday weeks",
            "every 2 weeks on Sunday",
            weekdays(&[7], 2),
            date(2026, 11, 2),
            date(2026, 11, 8),
            7,
            false,
        ),
        row(
            "2 weeks, Sunday weeks, same week",
            "every 2 weeks on Monday, Sunday",
            weekdays(&[1, 7], 2),
            date(2026, 11, 1),
            date(2026, 11, 2),
            7,
            true,
        ),
        row(
            "31st in April is the 30th",
            "every month on the 31st",
            month_day(31, 1),
            date(2026, 1, 1),
            date(2026, 4, 30),
            1,
            true,
        ),
        row(
            "last day of a leap February",
            "co miesiąc ostatniego",
            month_day(0, 1),
            date(2028, 1, 1),
            date(2028, 2, 29),
            1,
            true,
        ),
        row(
            "last day, the 28th of a leap year",
            "co miesiąc ostatniego",
            month_day(0, 1),
            date(2028, 1, 1),
            date(2028, 2, 28),
            1,
            false,
        ),
        row(
            "every 3 months, off month",
            "every 3 months on the 1st",
            month_day(1, 3),
            date(2026, 11, 1),
            date(2026, 12, 1),
            1,
            false,
        ),
        row(
            "every 3 months across the year",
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

// ---- names, definitions, checks -----------------------------------------------------------

#[test]
fn names() {
    let rows = [
        ("plain", "Medytacja", "Medytacja"),
        ("tag dropped", "Medytacja #nawyk", "Medytacja"),
        (
            "tags anywhere",
            "#habit Czytanie  książek   #zdrowie",
            "Czytanie książek",
        ),
        ("link as its page", "[[Bieganie]] #nawyk", "Bieganie"),
        ("link with folder", "[[Zdrowie/Bieganie]]", "Bieganie"),
        ("link alias", "[[Zdrowie/Bieganie|Biegać]]", "Biegać"),
        ("link heading", "[[Bieganie#Plan]]", "Bieganie"),
        ("bracket tag", "#[[Jan Kowalski]] spacer", "spacer"),
        ("only a tag", "#nawyk", ""),
        (
            "code keeps its hash",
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
}

#[test]
fn keys() {
    let h = open(&[
        (
            "Nawyki.md",
            "- żółw biegnie\n  habit:: codziennie\n- Łódź\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n",
        ),
        ("journals/2026-11-03.md", "- [x] Joga #nawyki\n"),
    ]);
    // Case and white space do not matter; NFC: decomposed = composed.
    assert_eq!(
        text(&h.set("  ŻÓŁW   biegnie ", "done", ""), "habit"),
        "żółw biegnie"
    );
    assert!(!h.set("żółw biegnie", "done", "").get("changed").to_bool());
    // Diacritics do: "Lodz" is no "Łódź"; nothing is no name.
    assert_eq!(text(&h.set("Lodz", "done", ""), "error"), "habit_not_found");
    assert_eq!(text(&h.set("   ", "done", ""), "error"), "habit_not_found");
    // The first line of a name only.
    assert_eq!(text(&h.set("Joga\nz Anią", "skipped", ""), "habit"), "Joga");
    // #nawyki is no check tag; #nawyk and #habit are, and Polish notes get #nawyk.
    assert_eq!(
        h.on_disk("journals/2026-11-03.md"),
        "- [x] Joga #nawyki\n- [x] żółw biegnie #nawyk ✅ 2026-11-03\n- [-] Joga #nawyk ❌ 2026-11-03\n"
    );
}

/// Two pages of one title: the one that has the property is the habit, also in a folder with a
/// `#` in its name.
#[test]
fn a_page_habit_beside_another_page_of_its_title() {
    let h = open(&[
        ("Bieg.md", "Notatka o bieganiu.\n"),
        ("C# i ja/Bieg.md", "---\nhabit: pn\n---\n"),
        (" X/Joga.md", "---\nhabit: pn\n---\n"),
    ]);
    let habits = h.list7("2026-11-03").get("habits").to_list();
    let found: Vec<(String, String)> = habits
        .iter()
        .map(|x| (text(x, "name"), text(x, "ref")))
        .collect();
    let expected = [("Joga", " X/Joga.md"), ("Bieg", "C# i ja/Bieg.md")];
    let expected = expected.map(|(name, path)| (name.to_string(), path.to_string()));
    assert_eq!(found, expected);
}

#[test]
fn definitions() {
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
    // Notes by path (Joga.md, Spacer.md, Zdrowie/…), the page's own definition first.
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
    let joga = &habits[0];
    assert_eq!(text(joga, "scheduleText"), "pn, czw");
    assert_eq!(text(joga, "ref"), "Joga.md");
    // A malformed start is no start: it starts today (nothing recorded).
    assert_eq!(text(&habits[1], "start"), "2026-11-03");
    let run = &habits[2];
    assert_eq!(run.get("line").to_i64(), 0);
    assert_eq!(text(run, "path"), "Zdrowie/Bieganie.md");
    assert_eq!(text(run, "scheduleText"), "3 razy w tygodniu");
    assert_eq!(text(run, "start"), "2026-10-01");
    assert_eq!(run.get("period").get("target").to_i64(), 3);
    let med = &habits[3];
    assert_eq!(med.get("line").to_i64(), 4);
    assert!(text(med, "ref").starts_with("Zdrowie/Bieganie.md#L5@"));
    assert_eq!(text(med, "scheduleText"), "codziennie");
    assert_eq!(text(med, "start"), "2026-11-03");
    let read = &habits[4];
    assert_eq!(text(read, "schedule"), "pn, śr, pt");
    assert_eq!(text(read, "start"), "2026-10-05");
    let odd = &habits[5];
    assert_eq!(text(odd, "problem"), "schedule_not_understood");
    assert!(!odd.get("valid").to_bool());
    assert!(!odd.to_map().contains_key("streak"));
    assert_eq!(text(&habits[6], "scheduleText"), "co miesiąc 15.");
}

#[test]
fn checks() {
    let journal = "- [x] Medytacja #nawyk ✅ 2026-11-03\n- [-] Czytanie #habit\n- [ ] [[Bieganie]] #nawyk\n- [x] Zakupy\n- Medytacja #nawyk\n- DONE Joga #nawyk\n- [/] Pływanie #nawyk\n- [x] #nawyk\n- [x] Definicja #nawyk\n  habit:: codziennie\n- Rano\n  - [x] Rozciąganie #nawyk\n";
    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Czytanie\n  habit:: codziennie\n- Bieganie\n  habit:: codziennie\n- Zakupy\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n- Pływanie\n  habit:: codziennie\n",
        ),
        ("journals/2026-11-03.md", journal),
    ]);
    let result = h.list7("2026-11-03");
    let mark = |name: &str| {
        habit_in(&result, name)
            .get("today")
            .get("mark")
            .to_qstring()
    };
    assert_eq!(mark("Medytacja"), "done");
    assert_eq!(mark("Czytanie"), "skipped");
    assert_eq!(mark("Bieganie"), "open");
    assert_eq!(mark("Zakupy"), ""); // an untagged task is no check
    assert_eq!(mark("Joga"), "done"); // a Logseq keyword
    assert_eq!(mark("Pływanie"), "open");
    // A block defining a habit is no check, even tagged; the defined name is a habit.
    assert_eq!(mark("Definicja"), "");
    // Nested checks count; names no habit has are listed by their key.
    assert_eq!(
        result.get("undefined").to_string_list(),
        vec!["rozciąganie"]
    );
    assert_eq!(
        text(&habit_in(&result, "Medytacja"), "lastDone"),
        "2026-11-03"
    );
}

#[test]
fn checks_only_in_journals() {
    let h = open(&[
        ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
        ("Projekty/Plan.md", "- [x] Medytacja #nawyk\n"),
    ]);
    assert_eq!(
        habit_in(&h.list7("2026-11-03"), "Medytacja")
            .get("done")
            .to_i64(),
        0
    );
    // Another file name format of the journal folder.
    let o = Opts {
        journal_format: "dd.MM.yyyy",
        ..Opts::default()
    };
    let h = open_with(
        &[
            ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
            ("journals/03.11.2026.md", "- [x] Medytacja #nawyk\n"),
        ],
        &o,
    );
    assert_eq!(
        text(&habit_in(&h.list7("2026-11-03"), "Medytacja"), "lastDone"),
        "2026-11-03"
    );
}

// ---- statistics ---------------------------------------------------------------------------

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

#[allow(clippy::too_many_arguments)]
fn stat(
    name: &'static str,
    schedule: &'static str,
    start: Option<Date>,
    marks: &'static str,
    today: Date,
    week_start: i8,
    (current, longest, met, expected): (i64, i64, i64, i64),
    due_today: bool,
) -> Stat {
    Stat {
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
    }
}

#[test]
fn stats() {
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
            "daily, today not done yet keeps the streak",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-02:x",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 2),
            true,
        ),
        stat(
            "daily, an open check today is pending too",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-02:x 2026-11-03:o",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 2),
            true,
        ),
        stat(
            "daily, a day without a note breaks it",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (1, 1, 2, 3),
            false,
        ),
        stat(
            "daily, an open check yesterday is missed",
            "codziennie",
            None,
            "2026-11-01:x 2026-11-02:o 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (1, 1, 2, 3),
            false,
        ),
        stat(
            "daily, a skipped day is excused",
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
            "daily, explicit start before the first check",
            "codziennie",
            some(date(2026, 10, 30)),
            "2026-11-02:x 2026-11-03:x",
            date(2026, 11, 3),
            1,
            (2, 2, 2, 5),
            false,
        ),
        stat(
            "daily, checks before the start are not counted",
            "codziennie",
            some(date(2026, 11, 2)),
            "2026-10-20:x 2026-11-02:x",
            date(2026, 11, 2),
            1,
            (1, 1, 1, 1),
            false,
        ),
        stat(
            "daily, across the year",
            "codziennie",
            None,
            "2026-12-30:x 2026-12-31:x 2027-01-01:x",
            date(2027, 1, 1),
            1,
            (3, 3, 3, 3),
            false,
        ),
        stat(
            "daily, across the DST change",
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
            "daily, nothing yet: starts today",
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
            "every 2 days, off-day extra does not count",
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
            "mon/wed/fri, wednesday missed, friday due",
            "pn, śr, pt",
            some(date(2026, 11, 2)),
            "2026-11-02:x",
            date(2026, 11, 6),
            1,
            (0, 1, 1, 2),
            true,
        ),
        stat(
            "weekdays across the weekend",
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
            "15th monthly, today",
            "co miesiąc 15.",
            some(date(2026, 9, 1)),
            "2026-09-15:x 2026-10-15:x",
            date(2026, 11, 15),
            1,
            (2, 2, 2, 2),
            true,
        ),
        stat(
            "3 a week: met, then pending",
            "3 razy w tygodniu",
            some(date(2026, 10, 26)),
            "2026-10-26:x 2026-10-28:x 2026-10-30:x 2026-11-02:x",
            date(2026, 11, 4),
            1,
            (1, 1, 1, 1),
            true,
        ),
        stat(
            "3 a week: missed, then met this week",
            "3 razy w tygodniu",
            some(date(2026, 10, 26)),
            "2026-10-26:x 2026-10-28:x 2026-11-02:x 2026-11-03:x 2026-11-04:x",
            date(2026, 11, 4),
            1,
            (1, 1, 1, 2),
            false,
        ),
        stat(
            "3 a week: a skip lowers the need",
            "3 razy w tygodniu",
            some(date(2026, 10, 26)),
            "2026-10-26:x 2026-10-27:- 2026-10-28:x",
            date(2026, 11, 2),
            1,
            (1, 1, 1, 1),
            true,
        ),
        stat(
            "3 a week: a week all skipped is excused",
            "3 razy w tygodniu",
            some(date(2026, 10, 19)),
            "2026-10-19:x 2026-10-20:x 2026-10-21:x 2026-10-26:- 2026-10-27:- 2026-10-28:- 2026-11-02:x 2026-11-03:x 2026-11-04:x",
            date(2026, 11, 4),
            1,
            (2, 2, 2, 2),
            false,
        ),
        stat(
            "3 a week: a partial first week counts only when met",
            "3 razy w tygodniu",
            None,
            "2026-10-31:x",
            date(2026, 11, 4),
            1,
            (0, 0, 0, 0),
            true,
        ),
        stat(
            "once a week, Sunday weeks across the year",
            "raz w tygodniu",
            some(date(2026, 12, 27)),
            "2026-12-27:x 2027-01-05:x",
            date(2027, 1, 10),
            7,
            (2, 2, 2, 2),
            true,
        ),
        // Monday weeks: 27 Dec ends its week (met), 28 Dec – 3 Jan has nothing (missed).
        stat(
            "once a week, Monday weeks: a week missed",
            "raz w tygodniu",
            some(date(2026, 12, 27)),
            "2026-12-27:x 2027-01-05:x",
            date(2027, 1, 10),
            1,
            (1, 1, 2, 3),
            false,
        ),
        stat(
            "twice a month, last month missed",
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
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let o = Opts {
            week_start: Weekday::from_monday_one_offset(s.week_start).unwrap(),
            ..Opts::default()
        };
        let h = open_with(&files, &o);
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
        assert!(s.current <= s.longest);
        if s.expected == 0 {
            assert!(!habit.to_map().contains_key("rate"), "{}", s.name);
        } else {
            let rate = (s.met as f64 / s.expected as f64 * 1000.0).round() / 1000.0;
            assert!(
                common::approx(habit.get("rate").to_f64(), rate),
                "{}",
                s.name
            );
        }
    }
}

#[test]
fn grid() {
    // Mon 26 Oct … Sun 8 Nov 2026, today Thursday 5 Nov.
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
            "3 a week, period open",
            "3 razy w tygodniu",
            date(2026, 10, 26),
            "2026-10-26:x 2026-11-03:x",
            "x_______x_!fff",
        ),
        (
            "3 a week, period met",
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
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let h = open_at(&files, &Opts::default(), date(2026, 11, 5).at(20, 0, 0, 0));
        // Up to today from the list: 26 Oct … 5 Nov.
        let habit = habit_in(&h.list("2026-11-05", 11), "Medytacja");
        assert_eq!(
            states_text(&habit.get("days").to_list()),
            states[..11],
            "{name}"
        );
        // The month view: its days in November, the future ones not tappable.
        let month = month_of(&card_of(
            &h.render(params([("month", vtext("2026-11"))])),
            "Medytacja",
        ));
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
}

#[test]
fn grid_bounded() {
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
    // A start a century ago: only the last 3660 days are walked.
    assert_eq!(habit.get("expected").to_i64(), 3660 + 1);
    assert_eq!(habit.get("streak").get("current").to_i64(), 1);
    assert_eq!(text(&habit, "start"), "1926-01-01");
    // An invalid schedule has no statistics.
    let bla = habit_in(&result, "Bla");
    assert_eq!(text(&bla, "problem"), "schedule_not_understood");
    assert!(!bla.to_map().contains_key("done"));
    assert!(!bla.to_map().contains_key("days"));
    // No days asked for: none.
    assert!(
        !habit_in(&h.list("2026-11-03", 0), "Medytacja")
            .to_map()
            .contains_key("days")
    );
    assert_eq!(text(&h.list7("2026-11-31"), "error"), "bad_argument");
}

#[test]
fn mark_names() {
    let rows = [
        ("Zrobione", "Zrobione", "done"),
        ("POMINIĘTE", "POMINIĘTE", "skipped"),
        ("skip", "skip", "skipped"),
        ("pomiń", " pomiń ", "skipped"),
        ("none", "none", "open"),
        ("brak", "brak", "open"),
        ("x", "x", "done"),
        ("może", "może", ""),
        // German (case-insensitive, umlauts NFC & NFD, digraphs, stripped diacritics)
        ("erledigt", "erledigt", "done"),
        ("ERLEDIGT", "ERLEDIGT", "done"),
        ("Fertig", "Fertig", "done"),
        ("JA", " JA ", "done"),
        ("übersprungen", "übersprungen", "skipped"),
        ("Übersprungen", "Übersprungen", "skipped"),
        ("ÜBERSPRUNGEN", "ÜBERSPRUNGEN", "skipped"),
        ("NFD Übersprungen", "U\u{0308}bersprungen", "skipped"),
        ("uebersprungen", "uebersprungen", "skipped"),
        ("UEBERSPRUNGEN", "UEBERSPRUNGEN", "skipped"),
        ("ubersprungen", "ubersprungen", "skipped"),
        ("Überspringen", " Überspringen ", "skipped"),
        ("ueberspringen", "ueberspringen", "skipped"),
        ("uberspringen", "uberspringen", "skipped"),
        ("Abgebrochen", "Abgebrochen", "skipped"),
        ("offen", "offen", "open"),
        ("OFFEN", "OFFEN", "open"),
        ("keine", "keine", "open"),
        ("Kein", "Kein", "open"),
        ("NEIN", "NEIN", "open"),
        ("Rückgängig", "Rückgängig", "open"),
        ("RÜCKGÄNGIG", "RÜCKGÄNGIG", "open"),
        ("rueckgaengig", "rueckgaengig", "open"),
        ("ruckgangig", "ruckgangig", "open"),
        ("vielleicht", "vielleicht", ""),
    ];
    for (name, word, mark) in rows {
        let h = open(&[
            ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
            ("journals/2026-11-03.md", "- [x] Medytacja #nawyk\n"),
        ]);
        let r = h.set("Medytacja", word, "");
        if mark.is_empty() {
            assert_eq!(text(&r, "error"), "bad_argument", "{name}");
            assert_eq!(
                h.on_disk("journals/2026-11-03.md"),
                "- [x] Medytacja #nawyk\n",
                "{name}"
            );
            continue;
        }
        assert_eq!(text(&r, "mark"), mark, "{name}");
        assert_eq!(text(&r, "before"), "done", "{name}");
    }
}

#[test]
fn german_state_words_and_mixed_habit_names() {
    for ui_lang in ["de", "en", "pl"] {
        let h = open_with(
            &[("Habits.md", "- Ćwiczenia für Rücken\n  habit:: täglich\n")],
            &Opts {
                language: "de",
                ui_language: ui_lang,
                ..Opts::default()
            },
        );
        let bad = h.set("Ćwiczenia für Rücken", "vielleicht", "");
        assert_eq!(text(&bad, "error"), "bad_argument", "{ui_lang}");
        let msg = text(&bad, "message");
        for word in ["erledigt", "übersprungen", "offen"] {
            assert!(
                msg.contains(word),
                "{ui_lang} error message lacks {word:?}: {msg}"
            );
        }
        if ui_lang == "de" {
            assert!(
                msg.starts_with("Der Stand ist erledigt, übersprungen oder offen"),
                "German error should lead with German words: {msg}"
            );
        }
        let skipped = h.set("Ćwiczenia für Rücken", "Übersprungen", "");
        assert_eq!(text(&skipped, "mark"), "skipped", "{ui_lang}");
        let done = h.set("Ćwiczenia für Rücken", "Erledigt", "");
        assert_eq!(text(&done, "mark"), "done", "{ui_lang}");
        assert_eq!(text(&done, "before"), "skipped", "{ui_lang}");
        let open = h.set("Ćwiczenia für Rücken", "Offen", "");
        assert_eq!(text(&open, "mark"), "open", "{ui_lang}");
        assert_eq!(text(&open, "before"), "done", "{ui_lang}");
    }
}

// ---- the notebook changing ----------------------------------------------------------------

#[test]
fn cache() {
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
        (
            "Projekty/Dom.md",
            "- [x] Medytacja #nawyk\n- zwykła strona\n",
        ),
    ]);
    let r = h.list("2026-11-03", 2);
    assert_eq!(r.get("habits").to_list().len(), 2);
    let states = |h: &Habits, name: &str| {
        states_text(
            &habit_in(&h.list("2026-11-03", 2), name)
                .get("days")
                .to_list(),
        )
    };
    assert_eq!(
        states_text(&habit_in(&r, "Medytacja").get("days").to_list()),
        "x!"
    );
    // Nothing changed: the same answer (from what was kept).
    assert_eq!(h.list("2026-11-03", 2), r);
    assert_eq!(h.render0(), h.render0());
    // Ticking today's check in the editor: it shows.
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
    // A schedule changed.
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
    // A journal removed: its checks go.
    h.nb.index.borrow_mut().remove("journals/2026-11-03.md");
    assert_eq!(states(&h, "Medytacja"), "x!");
}

#[test]
fn duplicates_and_undefined() {
    let h = open(&[
        ("A.md", "- Joga\n  habit:: codziennie\n"),
        ("B.md", "- joga\n  habit:: pn, pt\n"),
        (
            "journals/2026-11-03.md",
            "- [x] Spacer #nawyk\n- [x] JOGA #nawyk\n",
        ),
    ]);
    let r = h.list7("2026-11-03");
    let habits = r.get("habits").to_list();
    assert_eq!(habits.len(), 2);
    assert_eq!(text(&habits[0], "path"), "A.md");
    assert!(habits[0].get("valid").to_bool());
    assert_eq!(text(&habits[1], "problem"), "duplicate");
    assert!(!habits[1].get("valid").to_bool());
    assert_eq!(habits[0].get("done").to_i64(), 1);
    assert_eq!(r.get("undefined").to_string_list(), vec!["spacer"]);
    // `set` names the first; the duplicate is not offered.
    assert_eq!(
        h.set("Pływanie", "done", "").get("habits").to_string_list(),
        vec!["Joga"]
    );
    // The month view shows the duplicate as a problem.
    let dup = at(&cards(&h.render0()), 1);
    assert_eq!(
        text(&child(&dup, 1), "text"),
        "Zapisany dwa razy — ta definicja nie jest używana"
    );
    assert_eq!(text(&child(&dup, 1), "tone"), "danger");
    // The first one goes: the other takes over.
    h.nb.index.borrow_mut().remove("A.md");
    let habits = h.list7("2026-11-03").get("habits").to_list();
    assert_eq!(habits.len(), 1);
    assert!(habits[0].get("valid").to_bool());
    assert_eq!(text(&habits[0], "path"), "B.md");
}

// ---- writing a check ----------------------------------------------------------------------

#[test]
fn edit_checks() {
    // (name, before, name, mark, after, created)
    let rows: Vec<(&str, &str, &str, &str, &str, bool)> = vec![
        (
            "empty note",
            "",
            "Medytacja",
            "done",
            "- [x] Medytacja #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "template's empty bullet filled",
            "# Dziennik\n\n- \n",
            "Medytacja",
            "done",
            "# Dziennik\n\n- [x] Medytacja #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "appended after other notes",
            "- Rano kawa\n- Spotkanie z Łucją\n",
            "Ćwiczenia",
            "done",
            "- Rano kawa\n- Spotkanie z Łucją\n- [x] Ćwiczenia #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "next to the other checks, CRLF kept",
            "- [x] Joga #nawyk\r\n- Notatka\r\n",
            "Medytacja",
            "done",
            "- [x] Joga #nawyk\r\n- [x] Medytacja #nawyk ✅ 2026-11-03\r\n- Notatka\r\n",
            true,
        ),
        (
            "indented like the other checks",
            "- Nawyki\n  - [x] Joga #nawyk\n    - z Anią\n- Inne\n",
            "Spacer",
            "done",
            "- Nawyki\n  - [x] Joga #nawyk\n    - z Anią\n  - [x] Spacer #nawyk ✅ 2026-11-03\n- Inne\n",
            true,
        ),
        (
            "last line without a line ending",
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
            "open check ticked, the rest untouched",
            "# Wtorek  \n- [ ] Medytacja #nawyk\n- [ ] Zakupy 📅 2026-11-04\n",
            "medytacja",
            "done",
            "# Wtorek  \n- [x] Medytacja #nawyk ✅ 2026-11-03\n- [ ] Zakupy 📅 2026-11-04\n",
            false,
        ),
        (
            "already done: nothing changes",
            "- [x] Medytacja #nawyk\n",
            "Medytacja",
            "done",
            "- [x] Medytacja #nawyk\n",
            false,
        ),
        (
            "done opened again",
            "- [x] Medytacja #nawyk ✅ 2026-11-03\n- dalej\n",
            "Medytacja",
            "open",
            "- [ ] Medytacja #nawyk\n- dalej\n",
            false,
        ),
        (
            "every done check opened again",
            "- [x] Medytacja #nawyk\n- [-] medytacja #habit\n",
            "Medytacja",
            "open",
            "- [ ] Medytacja #nawyk\n- [ ] medytacja #habit\n",
            false,
        ),
        (
            "open without a check: nothing written",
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
            "skipped, new line",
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
            "a check of another habit is not touched",
            "- [ ] Joga #nawyk\n",
            "Medytacja",
            "done",
            "- [ ] Joga #nawyk\n- [x] Medytacja #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "a plain task of that name is no check",
            "- [ ] Medytacja\n",
            "Medytacja",
            "done",
            "- [ ] Medytacja\n- [x] Medytacja #nawyk ✅ 2026-11-03\n",
            true,
        ),
        (
            "name with diacritics and spaces",
            "",
            "  Zażółć   gęślą jaźń ",
            "done",
            "- [x] Zażółć gęślą jaźń #nawyk ✅ 2026-11-03\n",
            true,
        ),
    ];
    let path = "journals/2026-11-03.md";
    for (row, before, name, mark, after, created) in rows {
        let clean = simplified(name);
        let definition = format!("- {clean}\n  habit:: codziennie\n");
        let h = open(&[("Nawyki.md", definition.as_str()), (path, before)]);
        let r = h.act(&params([
            ("name", vtext(name)),
            ("page", Variant::Bool(false)),
            ("date", vtext("2026-11-03")),
            ("state", vtext(mark)),
        ]));
        assert!(r.ok(), "{row}: {}", r.error);
        assert_eq!(h.on_disk(path), after, "{row}");
        // Nothing changed: no message; else what was done, with its undo.
        if after == before {
            assert!(r.value.is_null(), "{row}");
        } else {
            assert!(!text(&r.value, "message").is_empty(), "{row}");
            assert_eq!(text(&r.value.get("button"), "action"), "set", "{row}");
        }
        let tags = |s: &str| s.matches("#nawyk").count() + s.matches("#habit").count();
        assert_eq!(tags(after) > tags(before), created, "{row}");
        // The day reads back with that mark.
        let read = habit_in(&h.list7("2026-11-03"), &clean)
            .get("today")
            .get("mark")
            .to_qstring();
        assert_eq!(
            if read.is_empty() {
                "open".to_string()
            } else {
                read
            },
            mark,
            "{row}"
        );
    }
}

#[test]
fn line_and_before() {
    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n",
        ),
        (
            "journals/2026-11-03.md",
            "- notatka\n- [-] Medytacja #nawyk\n",
        ),
        ("journals/2026-11-02.md", "- notatka\n"),
    ]);
    let mut r = h.set("Medytacja", "done", "");
    assert_eq!(r.get("line").to_i64(), 1);
    assert_eq!(text(&r, "before"), "skipped");
    assert!(r.get("changed").to_bool());
    r = h.set("Joga", "done", "");
    assert_eq!(r.get("line").to_i64(), 2); // after the check of Medytacja
    assert_eq!(text(&r, "before"), "");
    assert!(r.get("created").to_bool());
    r = h.set("Joga", "done", "2026-11-02");
    assert_eq!(r.get("line").to_i64(), 1); // the note's last block
    assert_eq!(
        h.on_disk("journals/2026-11-02.md"),
        "- notatka\n- [x] Joga #nawyk ✅ 2026-11-03\n"
    );
    // A missing daily note is made (from the journal template when there is one).
    r = h.set("Joga", "skipped", "2026-11-01");
    assert!(r.get("changed").to_bool());
    assert!(
        h.on_disk("journals/2026-11-01.md")
            .contains("- [-] Joga #nawyk ❌ 2026-11-03")
    );
    // Open on a day without a note writes nothing.
    r = h.set("Joga", "open", "2026-10-01");
    assert!(!r.get("changed").to_bool());
    assert_eq!(h.on_disk("journals/2026-10-01.md"), "<missing>");
}

#[test]
fn logseq_keywords() {
    let path = "journals/2026-11-03.md";
    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n",
        ),
        (path, "- TODO Medytacja #nawyk\n- DONE Joga #nawyk\n"),
    ]);
    assert!(h.set("Medytacja", "done", "").get("changed").to_bool());
    assert!(h.on_disk(path).starts_with("- DONE Medytacja #nawyk"));
    assert!(h.on_disk(path).ends_with("\n- DONE Joga #nawyk\n"));
    h.edit(path, "- TODO Medytacja #nawyk\n- DONE Joga #nawyk\n");
    assert!(h.set("Joga", "open", "").get("changed").to_bool());
    assert_eq!(
        h.on_disk(path),
        "- TODO Medytacja #nawyk\n- TODO Joga #nawyk\n"
    );
}

#[test]
fn tag_and_page_link() {
    let path = "journals/2026-11-03.md";
    let english = Opts {
        language: "en",
        ..Opts::default()
    };
    let h = open_with(
        &[
            ("Habits.md", "- Reading\n  habit:: every day\n"),
            (path, ""),
        ],
        &english,
    );
    assert!(h.set("reading", "done", "").get("changed").to_bool());
    assert_eq!(h.on_disk(path), "- [x] Reading #habit ✅ 2026-11-03\n");
    // A page habit: its check links to the page; written either way, it is one habit.
    let h = open(&[
        ("Bieganie.md", "---\nhabit: codziennie\n---\n# Bieganie\n"),
        (path, ""),
    ]);
    let r = h.set("Bieganie", "done", "");
    assert!(r.get("isPage").to_bool());
    assert_eq!(h.on_disk(path), "- [x] [[Bieganie]] #nawyk ✅ 2026-11-03\n");
    assert!(!h.set("Bieganie", "done", "").get("changed").to_bool());
    assert!(
        h.act(&h.tick_args("Bieganie", "2026-11-03", "done"))
            .value
            .is_null()
    );
    assert_eq!(h.on_disk(path), "- [x] [[Bieganie]] #nawyk ✅ 2026-11-03\n");
}

#[test]
fn refused() {
    let rows = [
        ("empty", "", "2026-11-03"),
        ("only a tag", "#nawyk", "2026-11-03"),
        ("invalid date", "Medytacja", "2026-02-30"),
        ("no date", "Medytacja", "wczoraj"),
        // Reads back as another name: the link's label.
        (
            "a link with an alias",
            "[[Bieganie|Bieg]] rano",
            "2026-11-03",
        ),
    ];
    let path = "journals/2026-11-03.md";
    for (row, name, day) in rows {
        let h = open(&[(path, "- notatka\r\n")]);
        let r = h.act(&h.tick_args(name, day, "done"));
        assert!(r.ok(), "{row}: {}", r.error);
        if row == "a link with an alias" {
            // brulion.plain("[[Bieganie|Bieg]] rano") is "Bieg rano": the written line reads back so.
            assert_eq!(
                h.on_disk(path),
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
        assert_eq!(h.on_disk(path), "- notatka\r\n", "{row}");
    }
}

// ---- the view, its action, the commands ---------------------------------------------------

#[test]
fn month_view() {
    // Tuesday 3 Nov 2026.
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
    let view = h.render0();
    assert_eq!(text(&view, "type"), "column");
    let nodes = children(&view);
    let summary = at(&nodes, 0);
    assert_eq!(text(&summary, "type"), "text");
    assert!(summary.get("muted").to_bool());
    assert_eq!(
        text(&summary, "text"),
        "1 z 2 zrobione dziś · 1 z problemem"
    );
    assert_eq!(cards(&view).len(), 3);

    // A habit's card: today's check, its name, its schedule, its menu; streaks; the month.
    let med = card_of(&view, "Medytacja");
    let row = child(&med, 0);
    assert_eq!(text(&row, "type"), "row");
    let controls = children(&row);
    let check = at(&controls, 0);
    assert_eq!(text(&check, "type"), "check");
    assert_eq!(text(&check, "state"), "open");
    assert_eq!(text(&check, "label"), "Medytacja");
    assert_eq!(text(&check, "action"), "set");
    let args = check.get("args");
    assert_eq!(text(&args, "name"), "Medytacja");
    assert_eq!(text(&args, "date"), "2026-11-03");
    assert_eq!(text(&args, "state"), "done");
    assert!(!args.get("page").to_bool());
    assert_eq!(check.get("menu").to_list().len(), 5);
    assert_eq!(text(&at(&controls, 1), "text"), "Medytacja");
    assert_eq!(text(&at(&controls, 2), "text"), "codziennie");
    assert!(at(&controls, 2).get("muted").to_bool());
    let menu = at(&controls, 3);
    assert_eq!(text(&menu, "type"), "menu");
    let items = menu.get("items").to_list();
    assert_eq!(text(&at(&items, 0), "label"), "Zrobione dziś");
    assert_eq!(text(&at(&items, 1).get("args"), "state"), "skipped");
    assert_eq!(text(&at(&items, 2).get("args"), "state"), "open");
    assert_eq!(text(&at(&items, 3), "page"), "Nawyki.md");
    assert_eq!(at(&items, 3).get("line").to_i64(), 1);
    assert_eq!(text(&at(&items, 4), "journal"), "2026-11-03");
    let streak = child(&med, 1);
    assert_eq!(
        text(&streak, "text"),
        "Seria: 1 dzień · najdłuższa: 1 dzień · wykonano: 100%"
    );
    assert_eq!(text(&streak, "icon"), "flame");
    let month = month_of(&med);
    assert!(!month.to_map().contains_key("label")); // the view's header names the month
    let mdays = month.get("days").to_map();
    assert_eq!(mdays.len(), 30);
    assert_eq!(text(&mdays["2026-11-01"], "state"), "done");
    assert_eq!(text(&mdays["2026-11-01"].get("args"), "state"), "open");
    assert_eq!(text(&mdays["2026-11-02"], "state"), "skipped");
    let today = &mdays["2026-11-03"];
    assert_eq!(text(today, "state"), "due");
    assert_eq!(text(&today.get("args"), "state"), "done");
    let day_menu = today.get("menu").to_list();
    assert_eq!(text(&at(&day_menu, 0), "label"), "Zrobione");
    assert_eq!(text(&at(&day_menu, 1), "label"), "Pominięte (seria trwa)");
    assert_eq!(text(&at(&day_menu, 3), "journal"), "2026-11-03");
    assert_eq!(mdays["2026-11-04"], vmap([("state", vtext("future"))]));

    // A times habit: its period's progress; today done.
    let read = card_of(&view, "Czytanie");
    let first = child(&child(&read, 0), 0);
    assert_eq!(text(&first, "state"), "done");
    assert!(first.get("checked").to_bool());
    assert!(text(&child(&read, 1), "text").ends_with(" · 2 z 3 w tym tygodniu"));
    assert_eq!(
        text(&month_of(&read).get("days").get("2026-11-01"), "state"),
        "outside"
    );

    // A problem: the name, the reason, a link to the definition; no statistics.
    let odd = card_of(&view, "Coś");
    assert_eq!(children(&odd).len(), 3);
    assert_eq!(
        text(&child(&odd, 1), "text"),
        "Niezrozumiały harmonogram: „kiedy mi się zachce”"
    );
    let link = child(&odd, 2);
    assert_eq!(text(&link, "type"), "link");
    assert_eq!(text(&link, "page"), "Nawyki.md");
    assert_eq!(link.get("line").to_i64(), 7);

    // Another month's grid (the arrows are the view's header, not nodes).
    assert_eq!(text(nodes.last().unwrap(), "type"), "card");
    let december = h.render(params([("month", vtext("2026-12"))]));
    assert_eq!(
        month_of(&card_of(&december, "Medytacja"))
            .get("days")
            .to_map()
            .len(),
        31
    );
    assert_eq!(
        text(
            &month_of(&card_of(
                &h.render(params([("month", vtext("2026-13"))])),
                "Medytacja"
            )),
            "month"
        ),
        "2026-11"
    );
}

#[test]
fn month_view_on_its_page() {
    // On the habits' page (Tuesday 3 Nov 2026) the view begins with its header and the month's
    // pager; in a block or a panel it is its lines alone.
    let h = open(&[("Nawyki.md", "- Medytacja\n  habit:: codziennie\n")]);
    let nodes = children(&h.render(params([("shown", vtext("page"))])));
    let header = at(&nodes, 0);
    assert_eq!(text(&header, "type"), "header");
    assert_eq!(text(&header, "title"), "Nawyki");
    assert_eq!(
        text(&header, "text"),
        "Codzienne punkty odhaczane w dzienniku"
    );
    let add = header.get("button");
    assert_eq!(text(&add, "command"), "add");
    assert_eq!(text(&add, "icon"), "plus");
    let pager = at(&nodes, 1);
    assert_eq!(text(&pager, "type"), "pager");
    assert_eq!(text(&pager, "title"), "listopad 2026");
    let month_of_way = |p: &Variant, way: &str| p.get(way).get("params").get("month").to_qstring();
    assert_eq!(month_of_way(&pager, "previous"), "2026-10");
    assert_eq!(month_of_way(&pager, "next"), "2026-12");
    assert_eq!(text(&pager.get("previous"), "label"), "Poprzedni miesiąc");
    assert!(!pager.to_map().contains_key("reset")); // (this month)
    assert_eq!(text(&at(&nodes, 2), "type"), "text"); // today's summary
    // Another month, across the year's end: a way back to this one.
    let january = child(
        &h.render(params([
            ("shown", vtext("page")),
            ("month", vtext("2027-01")),
        ])),
        1,
    );
    assert_eq!(text(&january, "title"), "styczeń 2027");
    assert_eq!(month_of_way(&january, "previous"), "2026-12");
    assert_eq!(month_of_way(&january, "next"), "2027-02");
    assert_eq!(text(&january.get("reset"), "label"), "Ten miesiąc");
    assert!(january.get("reset").to_map().contains_key("params"));
    assert_eq!(text(&child(&h.render0(), 0), "type"), "text");
    assert_eq!(
        text(
            &child(&h.render(params([("shown", vtext("block"))])), 0),
            "type"
        ),
        "text"
    );
    // No habits: the header and the pager over the empty state.
    let h = open(&[("Inne.md", "- nic\n")]);
    let empty = children(&h.render(params([("shown", vtext("page"))])));
    assert_eq!(text(&at(&empty, 0), "type"), "header");
    assert_eq!(text(&at(&empty, 2), "type"), "empty");
}

#[test]
fn month_view_in_english() {
    let o = Opts {
        language: "en",
        ui_language: "en",
        ..Opts::default()
    };
    let h = open_with(
        &[
            (
                "Habits.md",
                "- Reading\n  habit:: mon, wed, fri\n  start:: 2026-10-26\n- Yoga\n  habit:: twice a week\n",
            ),
            ("journals/2026-10-28.md", "- [x] Reading #habit\n"),
            ("journals/2026-10-30.md", "- [x] Reading #habit\n"),
            ("journals/2026-11-02.md", "- [x] Reading #habit\n"),
        ],
        &o,
    );
    let view = h.render0();
    // Tuesday: Reading is not due, Yoga's week still needs two days.
    assert_eq!(text(&child(&view, 0), "text"), "0 of 1 done today");
    let reading = card_of(&view, "Reading");
    assert_eq!(
        text(&child(&child(&reading, 0), 2), "text"),
        "Mon, Wed, Fri"
    );
    assert_eq!(
        text(&child(&reading, 1), "text"),
        "Streak: 3 times · longest: 3 times · completed: 75%"
    );
    assert!(!month_of(&reading).to_map().contains_key("label"));
    assert_eq!(
        text(&child(&card_of(&view, "Yoga"), 1), "text"),
        "Streak: 0 weeks · longest: 0 weeks · 0 of 2 this week"
    );
    // The action's message and its undo, in English.
    let r = h.act(&h.tick_args("Reading", "2026-11-03", "done"));
    assert_eq!(text(&r.value, "message"), "Done for today: Reading");
    assert_eq!(text(&r.value, "tone"), "success");
    assert_eq!(text(&r.value.get("button"), "label"), "Undo");
    assert!(
        h.on_disk("journals/2026-11-03.md")
            .contains("- [x] Reading #habit ✅ 2026-11-03")
    );
    assert_eq!(text(&child(&h.render0(), 0), "text"), "1 of 2 done today");
}

/// A German interface over a German notebook: the interface's words German, what is written into
/// the journal English (the notes' words have no German).
#[test]
fn month_view_in_german() {
    let o = Opts {
        language: "de",
        ui_language: "de",
        ..Opts::default()
    };
    let h = open_with(
        &[
            (
                "Habits.md",
                "- Lesen\n  habit:: Mo, Mi, Fr\n  start:: 2026-10-26\n- Yoga\n  habit:: zweimal pro Woche\n",
            ),
            ("journals/2026-10-28.md", "- [x] Lesen #habit\n"),
            ("journals/2026-10-30.md", "- [x] Lesen #habit\n"),
            ("journals/2026-11-02.md", "- [x] Lesen #habit\n"),
        ],
        &o,
    );
    let view = h.render0();
    assert_eq!(text(&child(&view, 0), "text"), "0 von 1 heute erledigt");
    let reading = card_of(&view, "Lesen");
    assert_eq!(
        text(&child(&child(&reading, 0), 2), "text"),
        "Mo., Mi., Fr."
    );
    assert_eq!(
        text(&child(&reading, 1), "text"),
        "Serie: 3-mal · längste: 3-mal · erfüllt: 75%"
    );
    assert_eq!(
        text(&child(&child(&card_of(&view, "Yoga"), 0), 2), "text"),
        "zweimal pro Woche"
    );
    assert_eq!(
        text(&child(&card_of(&view, "Yoga"), 1), "text"),
        "Serie: 0 Wochen · längste: 0 Wochen · 0 von 2 diese Woche"
    );
    let r = h.act(&h.tick_args("Lesen", "2026-11-03", "done"));
    assert_eq!(text(&r.value, "message"), "Für heute erledigt: Lesen");
    assert_eq!(text(&r.value.get("button"), "label"), "Rückgängig");
    assert!(
        h.on_disk("journals/2026-11-03.md")
            .contains("- [x] Lesen #habit ✅ 2026-11-03")
    );
}

#[test]
fn set_action_and_undo() {
    let path = "journals/2026-11-02.md";
    let h = open(&[
        ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
        (path, "- [-] Medytacja #nawyk ❌ 2026-11-02\n"),
    ]);
    // A past day's cell: done ("Marked done"), the undo brings the skipped day back.
    let cell = month_of(&card_of(&h.render0(), "Medytacja"))
        .get("days")
        .get("2026-11-02");
    assert_eq!(text(&cell.get("args"), "state"), "open");
    let mut r = h.act(&at(&cell.get("menu").to_list(), 0).get("args").to_map());
    let mut result = r.value.clone();
    assert_eq!(text(&result, "message"), "Odhaczono: Medytacja");
    assert_eq!(text(&result, "tone"), "success");
    assert_eq!(h.on_disk(path), "- [x] Medytacja #nawyk ✅ 2026-11-03\n");
    let button = result.get("button");
    assert_eq!(text(&button, "label"), "Cofnij");
    assert_eq!(text(&button.get("args"), "state"), "skipped");
    r = h.act(&button.get("args").to_map());
    assert_eq!(text(&r.value, "message"), "Pominięto dzień: Medytacja");
    assert_eq!(text(&r.value, "tone"), "info");
    assert_eq!(h.on_disk(path), "- [-] Medytacja #nawyk ❌ 2026-11-03\n");
    // Today: a new check, its undo opens it again ("Check removed").
    r = h.act(&h.tick_args("Medytacja", "2026-11-03", "done"));
    assert_eq!(text(&r.value, "message"), "Zrobione na dziś: Medytacja");
    assert_eq!(text(&r.value.get("button").get("args"), "state"), "open");
    result = r.value.clone();
    r = h.act(&result.get("button").get("args").to_map());
    assert_eq!(text(&r.value, "message"), "Cofnięto odhaczenie: Medytacja");
    assert_eq!(
        h.on_disk("journals/2026-11-03.md"),
        "- [ ] Medytacja #nawyk\n"
    );
    // An action the view does not have.
    assert_eq!(
        h.act_named("nothing", &VariantMap::new()).status,
        Status::NotFound
    );
}

#[test]
fn empty_state() {
    let h = open(&[("Strona.md", "- zwykła strona\n")]);
    let view = h.render0();
    let empty = child(&view, 0);
    assert_eq!(text(&empty, "type"), "empty");
    assert_eq!(text(&empty, "title"), "Nie ma jeszcze nawyków");
    assert_eq!(text(&empty, "icon"), "flame");
    assert_eq!(text(&child(&view, 1), "command"), "add");
    let o = Opts {
        ui_language: "en",
        ..Opts::default()
    };
    let h = open_with(&[], &o);
    let empty = child(&h.render0(), 0);
    assert_eq!(text(&empty, "title"), "No habits yet");
    assert!(text(&empty, "text").contains("habit:: every day"));
    assert_eq!(h.list7("").get("habits").to_list().len(), 0);
}

#[test]
fn add_habit() {
    let h = open(&[("Strona.md", "- zwykła strona\n")]);
    let mut r = h.run("add", VariantMap::new());
    assert_eq!(r.status, Status::Suspended);
    let mut question = r.value.clone();
    assert_eq!(text(&question, "kind"), "form");
    assert_eq!(text(&question, "title"), "Nowy nawyk");
    let fields = question.get("fields").to_list();
    assert_eq!(fields.len(), 2);
    assert_eq!(text(&fields[0], "kind"), "text");
    assert_eq!(text(&fields[0], "label"), "Nazwa");
    assert_eq!(
        text(&fields[1], "placeholder"),
        "codziennie, pn śr pt, 3 razy w tygodniu…"
    );
    // A schedule not understood: asked again, saying why, with what was typed.
    r = h.nb.engine.resume(&vmap([
        ("name", vtext(" Medytacja ")),
        ("schedule", vtext("kiedy mi się zachce")),
    ]));
    assert_eq!(r.status, Status::Suspended);
    question = r.value.clone();
    assert!(text(&question, "title").starts_with("Nowy nawyk\nNie rozumiem"));
    assert_eq!(
        text(&question.get("fields").to_list()[1], "value"),
        "kiedy mi się zachce"
    );
    // No name: asked again.
    r =
        h.nb.engine
            .resume(&vmap([("name", vtext("#tag")), ("schedule", vtext(""))]));
    assert_eq!(r.status, Status::Suspended);
    assert!(text(&r.value, "title").ends_with("Podaj nazwę nawyku"));
    r = h.nb.engine.resume(&vmap([
        ("name", vtext(" Medytacja ")),
        ("schedule", vtext("pn, śr, pt")),
    ]));
    assert!(r.ok(), "{}", r.error);
    let result = r.value.clone();
    assert_eq!(text(&result, "message"), "Dodano nawyk na stronie „Nawyki”");
    assert_eq!(text(&result, "tone"), "success");
    assert_eq!(text(&result.get("button"), "label"), "Otwórz");
    assert_eq!(text(&result.get("button"), "page"), "Nawyki");
    assert!(
        h.on_disk("Nawyki.md")
            .contains("- Medytacja\n  habit:: pn, śr, pt")
    );
    // The next goes to the page of the first habit; an empty schedule is every day; a name in
    // use is asked again; cancelled: nothing written.
    h.run("add", VariantMap::new());
    r = h.nb.engine.resume(&vmap([
        ("name", vtext("MEDYTACJA")),
        ("schedule", vtext("")),
    ]));
    assert_eq!(r.status, Status::Suspended);
    assert!(text(&r.value, "title").ends_with("Nawyk o tej nazwie już istnieje"));
    r =
        h.nb.engine
            .resume(&vmap([("name", vtext("Joga")), ("schedule", vtext(""))]));
    assert!(r.ok());
    assert!(
        h.on_disk("Nawyki.md")
            .ends_with("- Joga\n  habit:: codziennie\n")
    );
    let before = h.on_disk("Nawyki.md");
    h.run("add", VariantMap::new());
    r = h.nb.engine.resume(&Variant::Null);
    assert!(r.ok());
    assert!(r.value.is_null());
    assert_eq!(h.on_disk("Nawyki.md"), before);
    // Both are habits now.
    assert_eq!(h.list7("").get("habits").to_list().len(), 2);

    // English notes: "Habits" and "every day"; a page whose habits are blocks gets the next.
    let o = Opts {
        language: "en",
        ui_language: "en",
        ..Opts::default()
    };
    let h = open_with(
        &[("Health/Routine.md", "- Yoga\n  habit:: every day\n")],
        &o,
    );
    r = h.run("add", VariantMap::new());
    assert_eq!(text(&r.value, "title"), "New habit");
    r =
        h.nb.engine
            .resume(&vmap([("name", vtext("Reading")), ("schedule", vtext(""))]));
    assert!(r.ok());
    assert_eq!(text(&r.value, "message"), "Habit added to “Routine”");
    assert_eq!(
        h.on_disk("Health/Routine.md"),
        "- Yoga\n  habit:: every day\n- Reading\n  habit:: every day\n"
    );
    let h = open_with(&[], &o);
    h.run("add", VariantMap::new());
    r =
        h.nb.engine
            .resume(&vmap([("name", vtext("Yoga")), ("schedule", vtext(""))]));
    assert!(r.ok());
    assert!(
        h.on_disk("Habits.md")
            .contains("- Yoga\n  habit:: every day")
    );

    // The habits' own code as a page ("Edit the code": Rozszerzenia/Nawyki.md) is never where
    // habits go: a page of its own.
    let code = "---\ntags: [rozszerzenie]\nzastępuje: nawyki\n---\n```luau\n-- kod\n```\n";
    let h = open(&[("Rozszerzenia/Nawyki.md", code)]);
    h.run("add", VariantMap::new());
    r = h.nb.engine.resume(&vmap([
        ("name", vtext("Medytacja")),
        ("schedule", vtext("")),
    ]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(h.on_disk("Rozszerzenia/Nawyki.md"), code);
    assert!(
        h.on_disk("Lista nawyków.md")
            .contains("- Medytacja\n  habit:: codziennie")
    );
}

#[test]
fn tick() {
    let h = open(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Joga\n  habit:: codziennie\n- Coś\n  habit:: bla\n",
        ),
        ("journals/2026-11-03.md", "- [x] Medytacja #nawyk\n"),
    ]);
    let mut r = h.run("tick", VariantMap::new());
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(text(&r.value, "kind"), "choose");
    assert_eq!(r.value.get("options").to_string_list(), vec!["Joga"]);
    r = h.nb.engine.resume(&vtext("Joga"));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(text(&r.value, "message"), "Zrobione na dziś: Joga");
    assert_eq!(
        h.on_disk("journals/2026-11-03.md"),
        "- [x] Medytacja #nawyk\n- [x] Joga #nawyk ✅ 2026-11-03\n"
    );
    r = h.run("tick", VariantMap::new());
    assert_eq!(r.value.to_qstring(), "Wszystkie nawyki na dziś zrobione");
    // The palette's labels in the interface's language; list, set, schedule are not offered.
    let mut labels: Vec<String> =
        h.nb.engine
            .commands()
            .into_iter()
            .filter(|c| c.extension == ID && c.palette)
            .map(|c| c.label)
            .collect();
    labels.sort();
    assert_eq!(labels, vec!["Nawyki: dodaj nawyk", "Nawyki: odhacz nawyk"]);
}

#[test]
fn big_notebook() {
    // 2000 daily notes of 8 habits and 1000 other pages.
    let habits = [
        "Medytacja",
        "Czytanie",
        "Spacer",
        "Joga",
        "Woda",
        "Języki",
        "Sen",
        "Ćwiczenia",
    ];
    let schedules = [
        "codziennie",
        "3 razy w tygodniu",
        "w dni robocze",
        "pn, śr, pt",
        "co 2 dni",
        "co miesiąc 15.",
        "raz w tygodniu",
        "5 razy na 2 tygodnie",
    ];
    let mut files: Vec<(String, String)> = Vec::new();
    let mut defs = String::new();
    for (h, s) in habits.iter().zip(schedules) {
        defs.push_str(&format!("- {h}\n  habit:: {s}\n"));
    }
    files.push(("Nawyki.md".into(), defs));
    let first = date(2021, 5, 13);
    for i in 0..2000i64 {
        let mut body = String::new();
        for (h, name) in habits.iter().enumerate() {
            let mark = if (i + h as i64) % 3 != 0 { "x" } else { " " };
            body.push_str(&format!("- [{mark}] {name} #nawyk\n"));
        }
        body.push_str(&format!("- notatka dnia {i}\n"));
        files.push((format!("journals/{}.md", plus_days(first, i)), body));
    }
    for i in 0..1000 {
        files.push((
            format!("Strony/Strona {i}.md"),
            format!("- treść {i} #praca\n"),
        ));
    }
    let last = plus_days(first, 1999);
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let h = open_at(&files, &Opts::default(), last.at(21, 0, 0, 0));
    // A wall clock here (the C++ counts the thread's CPU time): five times the C++'s bounds.
    let timer = Instant::now();
    let view = h.render0();
    let first_render = timer.elapsed().as_millis();
    assert_eq!(cards(&view).len(), 8);
    let timer = Instant::now();
    let again = h.render0();
    let cached = timer.elapsed().as_millis();
    assert_eq!(again, view);
    // A tick: written, then drawn again from the notes.
    let timer = Instant::now();
    let r = h.act(&h.tick_args("Spacer", &last.to_string(), "done"));
    assert!(r.ok(), "{}", r.error);
    let action = timer.elapsed().as_millis();
    let timer = Instant::now();
    let after = h.render0();
    let redraw = timer.elapsed().as_millis();
    assert_ne!(after, view);
    let timer = Instant::now();
    let listed = h.list(&last.to_string(), 30);
    let listing = timer.elapsed().as_millis();
    assert_eq!(habit_in(&listed, "Spacer").get("done").to_i64(), 1334);
    eprintln!(
        "2000 daily notes × 8 habits: first render {first_render} ms, cached {cached} ms, action {action} ms, render after it {redraw} ms, list {listing} ms"
    );
    assert!(first_render < 1500 * 5, "{first_render}");
    assert!(redraw < 1500 * 5, "{redraw}");
    assert!(cached < 200 * 5, "{cached}");
}
