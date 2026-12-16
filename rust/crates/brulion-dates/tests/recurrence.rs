//! Ported from tests/core/dates/tst_dates_recurrence.cpp (every row): parsing, formatting,
//! Logseq repeaters and occurrences; weekdays 1 = Monday … 7 = Sunday.

use brulion_dates::*;

/// The C++'s fluent rule builder for compact tables.
trait Fluent {
    fn on(self, days: &[i64]) -> Self;
    fn day(self, d: i64) -> Self;
    fn last(self) -> Self;
    fn workdays(self) -> Self;
    fn done(self) -> Self;
}

impl Fluent for RecurrenceRule {
    fn on(mut self, days: &[i64]) -> Self {
        self.weekdays = days.to_vec();
        self
    }
    fn day(mut self, d: i64) -> Self {
        self.month_day = Some(d);
        self
    }
    fn last(mut self) -> Self {
        self.last_day_of_month = true;
        self
    }
    fn workdays(mut self) -> Self {
        self.weekdays_only = true;
        self
    }
    fn done(mut self) -> Self {
        self.when_done = true;
        self
    }
}

fn rr(freq: Freq, interval: i64) -> RecurrenceRule {
    RecurrenceRule::new(freq, interval)
}

fn freq_name(f: Freq) -> &'static str {
    match f {
        Freq::Day => "day",
        Freq::Week => "week",
        Freq::Month => "month",
        Freq::Year => "year",
    }
}

/// "week/2 on 1,5 md 15 last workdays done" or "null".
fn describe(rule: Option<&RecurrenceRule>) -> String {
    let Some(r) = rule else { return "null".into() };
    let mut s = format!("{}/{}", freq_name(r.freq), r.interval);
    if !r.weekdays.is_empty() {
        s += &format!(
            " on {}",
            r.weekdays
                .iter()
                .map(|d| d.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
    }
    if let Some(md) = r.month_day {
        s += &format!(" md {md}");
    }
    if r.last_day_of_month {
        s += " last";
    }
    if r.weekdays_only {
        s += " workdays";
    }
    if r.when_done {
        s += " done";
    }
    s
}

fn parsed(text: &str) -> String {
    describe(parse_recurrence(text).as_ref())
}

fn spec(text: &str) -> DateSpec {
    parse_date_spec(text).unwrap()
}

fn d(iso: &str) -> Date {
    parse_iso_date(iso).unwrap()
}

fn rule(text: &str) -> RecurrenceRule {
    parse_recurrence(text).unwrap_or_else(|| panic!("cannot parse rule {text}"))
}

fn next(rule_text: &str, from: &str, completed_on: Option<Date>) -> String {
    next_occurrence(&rule(rule_text), &spec(from), completed_on)
        .map_or("null".to_string(), |s| s.to_string())
}

fn between(r: &RecurrenceRule, anchor: &str, from: &str, to: &str, max: usize) -> Vec<String> {
    occurrences_between(r, &spec(anchor), d(from), d(to), max)
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn check_parse(rows: &[(&str, Option<RecurrenceRule>)]) {
    let mut failures = Vec::new();
    for (input, expected) in rows {
        let (got, want) = (parsed(input), describe(expected.as_ref()));
        if got != want {
            failures.push(format!("{input:?}: got {got:?}, expected {want:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} rows failed:\n{}",
        failures.len(),
        rows.len(),
        failures.join("\n")
    );
}
#[test]
fn parse_canonical_english() {
    check_parse(&[
        ("every day", Some(rr(Freq::Day, 1))),
        ("every 3 days", Some(rr(Freq::Day, 3))),
        ("every weekday", Some(rr(Freq::Day, 1).workdays())),
        ("every week", Some(rr(Freq::Week, 1))),
        ("every 2 weeks", Some(rr(Freq::Week, 2))),
        (
            "every week on Monday, Friday",
            Some(rr(Freq::Week, 1).on(&[1, 5])),
        ),
        ("every month", Some(rr(Freq::Month, 1))),
        ("every month on the 15th", Some(rr(Freq::Month, 1).day(15))),
        ("every month on the last", Some(rr(Freq::Month, 1).last())),
        ("every year", Some(rr(Freq::Year, 1))),
        ("every 2 years", Some(rr(Freq::Year, 2))),
        ("every day when done", Some(rr(Freq::Day, 1).done())),
        (
            "every week on Monday, Friday when done",
            Some(rr(Freq::Week, 1).on(&[1, 5]).done()),
        ),
    ]);
}
#[test]
fn parse_polish() {
    check_parse(&[
        ("codziennie", Some(rr(Freq::Day, 1))),
        ("co 3 dni", Some(rr(Freq::Day, 3))),
        ("w dni robocze", Some(rr(Freq::Day, 1).workdays())),
        ("co tydzień", Some(rr(Freq::Week, 1))),
        ("co 2 tygodnie", Some(rr(Freq::Week, 2))),
        (
            "co tydzień w poniedziałek, piątek",
            Some(rr(Freq::Week, 1).on(&[1, 5])),
        ),
        ("co miesiąc", Some(rr(Freq::Month, 1))),
        ("co miesiąc 15.", Some(rr(Freq::Month, 1).day(15))),
        ("co miesiąc ostatniego", Some(rr(Freq::Month, 1).last())),
        ("co rok", Some(rr(Freq::Year, 1))),
        ("co 2 lata", Some(rr(Freq::Year, 2))),
        ("codziennie po wykonaniu", Some(rr(Freq::Day, 1).done())),
    ]);
}
#[test]
fn parse_german() {
    check_parse(&[
        ("täglich", Some(rr(Freq::Day, 1))),
        ("taeglich", Some(rr(Freq::Day, 1))),
        ("jeden Tag", Some(rr(Freq::Day, 1))),
        ("alle 3 Tage", Some(rr(Freq::Day, 3))),
        ("werktags", Some(rr(Freq::Day, 1).workdays())),
        ("an Werktagen", Some(rr(Freq::Day, 1).workdays())),
        ("jeden Werktag", Some(rr(Freq::Day, 1).workdays())),
        ("Montag bis Freitag", Some(rr(Freq::Day, 1).workdays())),
        ("alle 2 Werktage", Some(rr(Freq::Day, 2).workdays())),
        ("wöchentlich", Some(rr(Freq::Week, 1))),
        ("jede Woche", Some(rr(Freq::Week, 1))),
        ("alle 2 Wochen", Some(rr(Freq::Week, 2))),
        ("alle zwei Wochen", Some(rr(Freq::Week, 2))),
        ("jede zweite Woche", Some(rr(Freq::Week, 2))),
        ("zweiwöchentlich", Some(rr(Freq::Week, 2))),
        ("vierzehntägig", Some(rr(Freq::Week, 2))),
        ("zweiwoechentlich", Some(rr(Freq::Week, 2))),
        (
            "jede Woche am Montag, Freitag",
            Some(rr(Freq::Week, 1).on(&[1, 5])),
        ),
        (
            "jede Woche am Montag und Freitag",
            Some(rr(Freq::Week, 1).on(&[1, 5])),
        ),
        (
            "alle 2 Wochen am Dienstag",
            Some(rr(Freq::Week, 2).on(&[2])),
        ),
        ("jeden Montag", Some(rr(Freq::Week, 1).on(&[1]))),
        (
            "jeden Montag und Donnerstag",
            Some(rr(Freq::Week, 1).on(&[1, 4])),
        ),
        ("montags", Some(rr(Freq::Week, 1).on(&[1]))),
        (
            "dienstags und freitags",
            Some(rr(Freq::Week, 1).on(&[2, 5])),
        ),
        ("am Samstag", Some(rr(Freq::Week, 1).on(&[6]))),
        ("monatlich", Some(rr(Freq::Month, 1))),
        ("jeden Monat", Some(rr(Freq::Month, 1))),
        ("monatlich am 15.", Some(rr(Freq::Month, 1).day(15))),
        ("jeden Monat am 1.", Some(rr(Freq::Month, 1).day(1))),
        ("alle 3 Monate", Some(rr(Freq::Month, 3))),
        ("monatlich am letzten Tag", Some(rr(Freq::Month, 1).last())),
        (
            "jeden Monat am letzten Tag des Monats",
            Some(rr(Freq::Month, 1).last()),
        ),
        ("vierteljährlich", Some(rr(Freq::Month, 3))),
        ("quartalsweise", Some(rr(Freq::Month, 3))),
        ("halbjährlich", Some(rr(Freq::Month, 6))),
        ("jährlich", Some(rr(Freq::Year, 1))),
        ("jaehrlich", Some(rr(Freq::Year, 1))),
        ("jedes Quartal am 1.", Some(rr(Freq::Month, 3).day(1))),
        ("jedes Jahr", Some(rr(Freq::Year, 1))),
        ("alle 2 Jahre", Some(rr(Freq::Year, 2))),
        ("täglich nach Erledigung", Some(rr(Freq::Day, 1).done())),
        ("🔁 jede Woche am Freitag", Some(rr(Freq::Week, 1).on(&[5]))),
        ("jede Woche am Do", Some(rr(Freq::Week, 1).on(&[4]))),
        ("jede Woche Do.", Some(rr(Freq::Week, 1).on(&[4]))),
        ("alle 2 Wochen Mo, Do", Some(rr(Freq::Week, 2).on(&[1, 4]))),
        ("co tydzień w pt", Some(rr(Freq::Week, 1).on(&[5]))),
        ("every week on sat", Some(rr(Freq::Week, 1).on(&[6]))),
    ]);
}
#[test]
fn parse_variants() {
    check_parse(&[
        (
            "co tydzien w poniedzialek, piatek",
            Some(rr(Freq::Week, 1).on(&[1, 5])),
        ),
        ("co kwartał 15.", Some(rr(Freq::Month, 3).day(15))),
        ("CO TYDZIEŃ", Some(rr(Freq::Week, 1))),
        ("🔁 co tydzień", Some(rr(Freq::Week, 1))),
        ("🔁 every week", Some(rr(Freq::Week, 1))),
        ("🔁️ every week", Some(rr(Freq::Week, 1))),
        ("  every   2   weeks  ", Some(rr(Freq::Week, 2))),
        ("Every Week On Monday", Some(rr(Freq::Week, 1).on(&[1]))),
        ("co 5 lat", Some(rr(Freq::Year, 5))),
        ("co roku", Some(rr(Freq::Year, 1))),
        ("corocznie", Some(rr(Freq::Year, 1))),
        ("co 5 tygodni", Some(rr(Freq::Week, 5))),
        ("co 2 miesiące", Some(rr(Freq::Month, 2))),
        ("co 6 miesięcy", Some(rr(Freq::Month, 6))),
        ("co dzień", Some(rr(Freq::Day, 1))),
        ("każdego dnia", Some(rr(Freq::Day, 1))),
        ("co drugi dzień", Some(rr(Freq::Day, 2))),
        ("co dwa tygodnie", Some(rr(Freq::Week, 2))),
        ("co trzeci miesiąc", Some(rr(Freq::Month, 3))),
        ("co poniedziałek", Some(rr(Freq::Week, 1).on(&[1]))),
        ("co środę", Some(rr(Freq::Week, 1).on(&[3]))),
        ("w każdy piątek", Some(rr(Freq::Week, 1).on(&[5]))),
        (
            "w każdą sobotę i niedzielę",
            Some(rr(Freq::Week, 1).on(&[6, 7])),
        ),
        (
            "w poniedziałki i czwartki",
            Some(rr(Freq::Week, 1).on(&[1, 4])),
        ),
        ("we wtorek i czwartek", Some(rr(Freq::Week, 1).on(&[2, 4]))),
        (
            "co tydzień we wtorek oraz czwartek",
            Some(rr(Freq::Week, 1).on(&[2, 4])),
        ),
        (
            "co 2 tygodnie w pn, pt",
            Some(rr(Freq::Week, 2).on(&[1, 5])),
        ),
        (
            "co miesiąc ostatniego dnia",
            Some(rr(Freq::Month, 1).last()),
        ),
        (
            "co miesiąc w ostatni dzień",
            Some(rr(Freq::Month, 1).last()),
        ),
        ("co miesiąc 1-go", Some(rr(Freq::Month, 1).day(1))),
        ("co miesiąc dnia 15", Some(rr(Freq::Month, 1).day(15))),
        ("co miesiac 15", Some(rr(Freq::Month, 1).day(15))),
        ("w dni powszednie", Some(rr(Freq::Day, 1).workdays())),
        (
            "od poniedziałku do piątku",
            Some(rr(Freq::Day, 1).workdays()),
        ),
        ("co 2 dni robocze", Some(rr(Freq::Day, 2).workdays())),
        (
            "w dni robocze, po wykonaniu",
            Some(rr(Freq::Day, 1).workdays().done()),
        ),
        ("daily", Some(rr(Freq::Day, 1))),
        ("weekly", Some(rr(Freq::Week, 1))),
        ("weekly on tuesday", Some(rr(Freq::Week, 1).on(&[2]))),
        ("monthly", Some(rr(Freq::Month, 1))),
        ("yearly", Some(rr(Freq::Year, 1))),
        ("annually", Some(rr(Freq::Year, 1))),
        ("fortnightly", Some(rr(Freq::Week, 2))),
        ("every other week", Some(rr(Freq::Week, 2))),
        ("every two days", Some(rr(Freq::Day, 2))),
        ("every monday", Some(rr(Freq::Week, 1).on(&[1]))),
        ("every mon, fri", Some(rr(Freq::Week, 1).on(&[1, 5]))),
        (
            "every friday and monday",
            Some(rr(Freq::Week, 1).on(&[1, 5])),
        ),
        (
            "every 2 weeks on tuesday and thursday",
            Some(rr(Freq::Week, 2).on(&[2, 4])),
        ),
        (
            "every week on sunday, monday",
            Some(rr(Freq::Week, 1).on(&[1, 7])),
        ),
        ("every month on the 1st", Some(rr(Freq::Month, 1).day(1))),
        ("every month on the 31st", Some(rr(Freq::Month, 1).day(31))),
        (
            "every month on the last day",
            Some(rr(Freq::Month, 1).last()),
        ),
        ("every 3 months on the 2nd", Some(rr(Freq::Month, 3).day(2))),
        (
            "every weekday when done",
            Some(rr(Freq::Day, 1).workdays().done()),
        ),
        ("every 3 days, when done", Some(rr(Freq::Day, 3).done())),
        ("every business day", Some(rr(Freq::Day, 1).workdays())),
        ("pn, pt", Some(rr(Freq::Week, 1).on(&[1, 5]))),
        ("every 9999 days", Some(rr(Freq::Day, 9999))),
    ]);
}
#[test]
fn ordinals_and_numbers() {
    let rows: Vec<(&str, Option<RecurrenceRule>)> = vec![
        ("co drugi tydzień", Some(rr(Freq::Week, 2))),
        ("co druga tydzień", Some(rr(Freq::Week, 2))),
        ("co drugie tydzień", Some(rr(Freq::Week, 2))),
        ("co drugiego tydzień", Some(rr(Freq::Week, 2))),
        ("co trzeci tydzień", Some(rr(Freq::Week, 3))),
        ("co trzecia tydzień", Some(rr(Freq::Week, 3))),
        ("co trzecie tydzień", Some(rr(Freq::Week, 3))),
        ("co trzeciego tydzień", Some(rr(Freq::Week, 3))),
        ("co czwarty tydzień", Some(rr(Freq::Week, 4))),
        ("co czwarta tydzień", Some(rr(Freq::Week, 4))),
        ("co czwarte tydzień", Some(rr(Freq::Week, 4))),
        ("co czwartego tydzień", Some(rr(Freq::Week, 4))),
        ("co piąty tydzień", Some(rr(Freq::Week, 5))),
        ("co piąta tydzień", Some(rr(Freq::Week, 5))),
        ("co piąte tydzień", Some(rr(Freq::Week, 5))),
        ("co piątego tydzień", Some(rr(Freq::Week, 5))),
        ("co szósty tydzień", Some(rr(Freq::Week, 6))),
        ("co szósta tydzień", Some(rr(Freq::Week, 6))),
        ("co szóste tydzień", Some(rr(Freq::Week, 6))),
        ("co szóstego tydzień", Some(rr(Freq::Week, 6))),
        ("every other week", Some(rr(Freq::Week, 2))),
        ("every second week", Some(rr(Freq::Week, 2))),
        ("every third week", Some(rr(Freq::Week, 3))),
        ("every fourth week", Some(rr(Freq::Week, 4))),
        ("every fifth week", Some(rr(Freq::Week, 5))),
        ("every sixth week", Some(rr(Freq::Week, 6))),
        ("jede zweite Woche", Some(rr(Freq::Week, 2))),
        ("jede dritte Woche", Some(rr(Freq::Week, 3))),
        ("jede vierte Woche", Some(rr(Freq::Week, 4))),
        ("jede fünfte Woche", Some(rr(Freq::Week, 5))),
        ("jede sechste Woche", Some(rr(Freq::Week, 6))),
        ("alle fuenften Woche", Some(rr(Freq::Week, 5))),
        ("co pięć tygodni", Some(rr(Freq::Week, 5))),
        ("co dwa tygodnie", Some(rr(Freq::Week, 2))),
        ("alle drei Wochen", Some(rr(Freq::Week, 3))),
        ("every four weeks", Some(rr(Freq::Week, 4))),
    ];
    check_parse(&rows);
}
#[test]
fn parse_rejects() {
    for input in [
        "   ",
        "🔁",
        "every",
        "co",
        "every 0 days",
        "co 0 dni",
        "every month on the 32nd",
        "every month on the 0th",
        "every month on the 2nd Tuesday",
        "every year on October 15",
        "every day on monday",
        "every week on funday",
        "hello world",
        "every blah",
        "constructor",
        "toString",
        "when done",
        "every week on",
        "jutro",
        "every 99999999999999999999 days",
        "every 100000 years",
        "weekly on funday",
        "xwhen done",
        "co tydzień do",
        "every week so",
        "jede Woche mi",
    ] {
        assert_eq!(parsed(input), "null", "{input}");
    }
}
#[test]
fn format() {
    let rows: Vec<(RecurrenceRule, &str, &str, &str)> = vec![
        (rr(Freq::Day, 1), "every day", "codziennie", "täglich"),
        (rr(Freq::Day, 3), "every 3 days", "co 3 dni", "alle 3 Tage"),
        (
            rr(Freq::Day, 1).workdays(),
            "every weekday",
            "w dni robocze",
            "werktags",
        ),
        (
            rr(Freq::Day, 2).workdays(),
            "every 2 weekdays",
            "co 2 dni robocze",
            "alle 2 Werktage",
        ),
        (rr(Freq::Week, 1), "every week", "co tydzień", "wöchentlich"),
        (
            rr(Freq::Week, 2),
            "every 2 weeks",
            "co 2 tygodnie",
            "alle 2 Wochen",
        ),
        (
            rr(Freq::Week, 5),
            "every 5 weeks",
            "co 5 tygodni",
            "alle 5 Wochen",
        ),
        (
            rr(Freq::Week, 12),
            "every 12 weeks",
            "co 12 tygodni",
            "alle 12 Wochen",
        ),
        (
            rr(Freq::Week, 22),
            "every 22 weeks",
            "co 22 tygodnie",
            "alle 22 Wochen",
        ),
        (
            rr(Freq::Week, 1).on(&[1, 5]),
            "every week on Monday, Friday",
            "co tydzień w poniedziałek, piątek",
            "jede Woche am Montag, Freitag",
        ),
        (
            rr(Freq::Week, 1).on(&[2, 4]),
            "every week on Tuesday, Thursday",
            "co tydzień we wtorek, czwartek",
            "jede Woche am Dienstag, Donnerstag",
        ),
        (
            rr(Freq::Week, 2).on(&[3, 6, 7]),
            "every 2 weeks on Wednesday, Saturday, Sunday",
            "co 2 tygodnie w środę, sobotę, niedzielę",
            "alle 2 Wochen am Mittwoch, Samstag, Sonntag",
        ),
        (rr(Freq::Month, 1), "every month", "co miesiąc", "monatlich"),
        (
            rr(Freq::Month, 2),
            "every 2 months",
            "co 2 miesiące",
            "alle 2 Monate",
        ),
        (
            rr(Freq::Month, 5),
            "every 5 months",
            "co 5 miesięcy",
            "alle 5 Monate",
        ),
        (
            rr(Freq::Month, 1).day(15),
            "every month on the 15th",
            "co miesiąc 15.",
            "monatlich am 15.",
        ),
        (
            rr(Freq::Month, 1).day(1),
            "every month on the 1st",
            "co miesiąc 1.",
            "monatlich am 1.",
        ),
        (
            rr(Freq::Month, 1).day(22),
            "every month on the 22nd",
            "co miesiąc 22.",
            "monatlich am 22.",
        ),
        (
            rr(Freq::Month, 1).last(),
            "every month on the last",
            "co miesiąc ostatniego",
            "monatlich am letzten Tag",
        ),
        (rr(Freq::Year, 1), "every year", "co rok", "jährlich"),
        (
            rr(Freq::Year, 2),
            "every 2 years",
            "co 2 lata",
            "alle 2 Jahre",
        ),
        (
            rr(Freq::Year, 5),
            "every 5 years",
            "co 5 lat",
            "alle 5 Jahre",
        ),
        (
            rr(Freq::Year, 22),
            "every 22 years",
            "co 22 lata",
            "alle 22 Jahre",
        ),
        (
            rr(Freq::Day, 1).done(),
            "every day when done",
            "codziennie po wykonaniu",
            "täglich nach Erledigung",
        ),
    ];
    for (rule, english, polish, german) in rows {
        assert_eq!(format_recurrence(&rule, UiLocale::English), english);
        assert_eq!(format_recurrence(&rule, UiLocale::Polish), polish);
        assert_eq!(format_recurrence(&rule, UiLocale::German), german);
    }
}

#[test]
fn format_sanitises() {
    let en = |r: RecurrenceRule| format_recurrence(&r, UiLocale::English);
    assert_eq!(en(rr(Freq::Day, 0)), "every day");
    assert_eq!(en(rr(Freq::Day, -5)), "every day");
    assert_eq!(en(rr(Freq::Week, 1).on(&[])), "every week");
    assert_eq!(en(rr(Freq::Week, 1).on(&[9, 1, 0])), "every week on Monday");
    assert_eq!(
        en(rr(Freq::Week, 1).on(&[5, 1, 5])),
        "every week on Monday, Friday"
    );
    assert_eq!(en(rr(Freq::Month, 1).day(40)), "every month");
    assert_eq!(en(rr(Freq::Day, 1).day(3)), "every day");
    assert_eq!(en(rr(Freq::Year, 1).day(3)), "every year");
    assert_eq!(en(rr(Freq::Year, 1).last()), "every year");
    assert_eq!(
        en(rr(Freq::Month, 1).day(15).last()),
        "every month on the last"
    );
    assert_eq!(
        en(rr(Freq::Week, 1).workdays()),
        "every week on Monday, Tuesday, Wednesday, Thursday, Friday"
    );
    assert_eq!(
        format_recurrence(&rr(Freq::Week, 1).workdays(), UiLocale::Polish),
        "co tydzień w poniedziałek, wtorek, środę, czwartek, piątek"
    );
    assert_eq!(en(rr(Freq::Day, i64::from(i32::MAX))), "every 99999 days");
    // (The C++'s rule with a frequency outside the enum cannot be made in Rust.)
}

#[test]
fn round_trip() {
    let rules = [
        rr(Freq::Day, 1),
        rr(Freq::Day, 7).done(),
        rr(Freq::Day, 1).workdays(),
        rr(Freq::Day, 3).workdays().done(),
        rr(Freq::Week, 1),
        rr(Freq::Week, 3),
        rr(Freq::Week, 1).on(&[1, 2, 3, 4, 5, 6, 7]),
        rr(Freq::Week, 2).on(&[2]).done(),
        rr(Freq::Week, 1).on(&[6, 7]),
        rr(Freq::Month, 1),
        rr(Freq::Month, 12).day(31),
        rr(Freq::Month, 1).last().done(),
        rr(Freq::Year, 1),
        rr(Freq::Year, 25),
        rr(Freq::Month, 3).day(1),
    ];
    for rule in rules {
        for locale in [UiLocale::English, UiLocale::Polish, UiLocale::German] {
            assert_eq!(
                parsed(&format_recurrence(&rule, locale)),
                describe(Some(&rule)),
                "{locale:?}"
            );
        }
        assert_eq!(
            parse_recurrence(&format_recurrence(&rule, UiLocale::English)),
            Some(rule)
        );
    }
}
#[test]
fn canonical() {
    let rows: Vec<(&str, &str)> = vec![
        (
            "co tydzień w poniedziałek, piątek",
            "every week on Monday, Friday",
        ),
        ("w dni robocze po wykonaniu", "every weekday when done"),
        ("co miesiąc ostatniego", "every month on the last"),
        ("🔁 co 2 lata", "every 2 years"),
        ("every friday and monday", "every week on Monday, Friday"),
        ("Every Day", "every day"),
        ("sometimes", ""),
        (
            "every week on Monday, Friday,",
            "every week on Monday, Friday",
        ),
        ("co tydzień w poniedziałek;", "every week on Monday"),
        ("every day, when done,", "every day when done"),
        ("co kwartał", "every 3 months"),
        ("co kwartal", "every 3 months"),
        ("kwartalnie", "every 3 months"),
        ("every quarter", "every 3 months"),
        ("quarterly", "every 3 months"),
        ("co 2 kwartały", "every 6 months"),
        ("co pół roku", "every 6 months"),
        ("co pol roku po wykonaniu", "every 6 months when done"),
        ("every half year", "every 6 months"),
        ("półrocznie", "every 6 months"),
        ("every second week", "every 2 weeks"),
        ("every 2nd week", "every 2 weeks"),
        ("every third day", "every 3 days"),
        ("every 3rd month on the 15th", "every 3 months on the 15th"),
    ];
    for (input, expected) in rows {
        assert_eq!(canonical_recurrence(input), expected, "{input}");
    }
}
#[test]
fn weekday_lists() {
    assert_eq!(parse_weekday_list("poniedziałek i piątek"), [1, 5]);
    assert_eq!(parse_weekday_list("w środę, sobotę"), [3, 6]);
    assert_eq!(parse_weekday_list("monday, monday"), [1]);
    assert_eq!(parse_weekday_list("Mondays and Fridays"), [1, 5]);
    assert_eq!(parse_weekday_list("pn, pt"), [1, 5]);
    assert_eq!(parse_weekday_list("niedziela/sobota"), [6, 7]);
    assert_eq!(parse_weekday_list("Mo, Mi und Fr"), [1, 3, 5]);
    assert_eq!(parse_weekday_list("montags und donnerstags"), [1, 4]);
    assert_eq!(parse_weekday_list("am Dienstag oder Samstag"), [2, 6]);
    assert!(parse_weekday_list("monday, ").is_empty());
    assert!(parse_weekday_list("").is_empty());
    assert!(parse_weekday_list("monday, funday").is_empty());
}

#[test]
fn normalize() {
    let n = |r: RecurrenceRule| describe(Some(&normalize_rule(&r)));
    assert_eq!(n(rr(Freq::Day, 2).on(&[1]).day(3)), "day/2");
    assert_eq!(n(rr(Freq::Year, 1).last()), "year/1");
    assert_eq!(n(rr(Freq::Week, 1).on(&[1]).workdays()), "week/1 on 1");
    assert_eq!(n(rr(Freq::Week, 1).on(&[7, 3, 3, 0, 8])), "week/1 on 3,7");
    assert_eq!(
        normalize_rule(&rr(Freq::Day, i64::from(i32::MAX))).interval,
        MAX_RECURRENCE_INTERVAL
    );
    assert_eq!(n(rr(Freq::Month, 1).day(15).last()), "month/1 last");
}
#[test]
fn repeaters() {
    let rows: Vec<(&str, Option<RecurrenceRule>)> = vec![
        ("+1w", Some(rr(Freq::Week, 1))),
        ("++2d", Some(rr(Freq::Day, 2))),
        (".+1m", Some(rr(Freq::Month, 1).done())),
        ("+1y", Some(rr(Freq::Year, 1))),
        ("+1W", Some(rr(Freq::Week, 1))),
        (" +3d ", Some(rr(Freq::Day, 3))),
        ("+3h", None),
        ("+0d", None),
        ("+1x", None),
        ("1w", None),
        ("", None),
        ("+-1d", None),
        ("+99999999999999999999d", None),
        ("+100000d", None),
    ];
    for (input, expected) in rows {
        assert_eq!(
            describe(repeater_to_rule(input).as_ref()),
            describe(expected.as_ref()),
            "'{input}'"
        );
    }
}

#[test]
fn rule_to_repeater_rows() {
    assert_eq!(rule_to_repeater(&rr(Freq::Week, 1)), "+1w");
    assert_eq!(rule_to_repeater(&rr(Freq::Month, 2).done()), ".+2m");
    assert_eq!(rule_to_repeater(&rr(Freq::Year, 1)), "+1y");
    assert_eq!(rule_to_repeater(&rr(Freq::Day, 3)), "+3d");
    assert_eq!(rule_to_repeater(&rr(Freq::Week, 1).on(&[1])), "");
    assert_eq!(rule_to_repeater(&rr(Freq::Month, 1).last()), "");
    assert_eq!(rule_to_repeater(&rr(Freq::Month, 1).day(15)), "");
    assert_eq!(rule_to_repeater(&rr(Freq::Day, 1).workdays()), "");
}
#[test]
fn next_occurrence_rows() {
    let rows: Vec<(&str, &str, &str)> = vec![
        ("every day", "2026-10-14", "2026-10-15"),
        ("every 3 days", "2026-10-14", "2026-10-17"),
        ("every day", "2026-12-31", "2027-01-01"),
        ("every weekday", "2026-10-14", "2026-10-15"),
        ("every weekday", "2026-10-16", "2026-10-19"),
        ("every weekday", "2026-10-17", "2026-10-19"),
        ("every weekday", "2026-10-18", "2026-10-19"),
        ("co 2 dni robocze", "2026-10-15", "2026-10-19"),
        ("co 5 dni robocze", "2026-10-12", "2026-10-19"),
        ("co 6 dni robocze", "2026-10-17", "2026-10-26"),
        ("every week", "2026-10-14", "2026-10-21"),
        ("every 2 weeks", "2026-10-14", "2026-10-28"),
        ("every week on Monday, Friday", "2026-10-14", "2026-10-16"),
        ("every week on Monday, Friday", "2026-10-16", "2026-10-19"),
        ("every week on Monday, Friday", "2026-10-19", "2026-10-23"),
        ("every week on Wednesday", "2026-10-14", "2026-10-21"),
        ("every week on Sunday", "2026-10-14", "2026-10-18"),
        ("every week on Sunday", "2026-10-18", "2026-10-25"),
        (
            "every 2 weeks on Monday, Friday",
            "2026-10-14",
            "2026-10-16",
        ),
        (
            "every 2 weeks on Monday, Friday",
            "2026-10-16",
            "2026-10-26",
        ),
        ("every month", "2026-10-14", "2026-11-14"),
        ("every month", "2026-01-31", "2026-02-28"),
        ("every month", "2028-01-31", "2028-02-29"),
        ("every month", "2026-12-15", "2027-01-15"),
        ("every 3 months", "2026-11-30", "2027-02-28"),
        ("every month on the 15th", "2026-10-14", "2026-10-15"),
        ("every month on the 15th", "2026-10-15", "2026-11-15"),
        ("every month on the 15th", "2026-10-20", "2026-11-15"),
        ("every 2 months on the 15th", "2026-10-20", "2026-12-15"),
        ("every month on the 31st", "2026-10-31", "2026-11-30"),
        ("every month on the 31st", "2026-11-30", "2026-12-31"),
        ("every month on the last", "2026-10-14", "2026-10-31"),
        ("every month on the last", "2026-10-31", "2026-11-30"),
        ("every month on the last", "2027-01-31", "2027-02-28"),
        ("every 2 months on the last", "2026-10-31", "2026-12-31"),
        ("every year", "2026-10-14", "2027-10-14"),
        ("every year", "2028-02-29", "2029-02-28"),
        ("every 2 years", "2026-10-14", "2028-10-14"),
        ("every day", "2026-10-14T09:00", "2026-10-15 09:00"),
        ("every day", "2026-10-14 09:00", "2026-10-15 09:00"),
        (
            "every week on Friday",
            "2026-10-14T18:30",
            "2026-10-16 18:30",
        ),
        (
            "co tydzień w niedzielę",
            "2026-10-25 07:00",
            "2026-11-01 07:00",
        ),
        ("every year", "9999-06-01", "null"),
        ("every 10 days", "9999-12-25 09:00", "null"),
        ("every month", "9999-11-30", "9999-12-30"),
    ];
    for (rule_text, from, expected) in rows {
        assert_eq!(
            next(rule_text, from, None),
            expected,
            "{rule_text} from {from}"
        );
    }
}
#[test]
fn next_occurrence_when_done() {
    assert_eq!(
        next("every week when done", "2026-10-01", Some(d("2026-10-14"))),
        "2026-10-21"
    );
    assert_eq!(
        next(
            "every day when done",
            "2026-10-01 08:00",
            Some(d("2026-10-14"))
        ),
        "2026-10-15 08:00"
    );
    assert_eq!(
        next(
            "every month on the 15th when done",
            "2026-09-15",
            Some(d("2026-10-20"))
        ),
        "2026-11-15"
    );
    assert_eq!(
        next("every week when done", "2026-10-01", None),
        "2026-10-08"
    );
    assert_eq!(
        next("every week", "2026-10-01", Some(d("2026-10-14"))),
        "2026-10-08"
    );
}

#[test]
fn next_occurrence_invalid() {
    let at = |r: RecurrenceRule, s: &str| {
        next_occurrence(&r, &spec(s), None).map_or("null".to_string(), |x| x.to_string())
    };
    // (The C++'s invalid DateSpec: a date outside 1–9999 here.)
    let year0 = DateSpec::day(Date::new(0, 6, 1).unwrap());
    assert!(next_occurrence(&rule("every day"), &year0, None).is_none());
    assert_eq!(at(rr(Freq::Day, 0), "2026-10-14"), "2026-10-15");
    assert_eq!(at(rr(Freq::Week, 1).on(&[]), "2026-10-14"), "2026-10-21");
    assert_eq!(
        at(rr(Freq::Year, i64::from(i32::MAX)), "2026-10-14"),
        "null"
    );
}

#[test]
fn next_occurrence_strictly_later() {
    let rules = [
        rule("every day"),
        rule("every weekday"),
        rule("every week on Monday, Friday"),
        rule("every month on the last"),
        rule("every year"),
        rule("every 2 months on the 31st"),
    ];
    let mut day = d("2026-01-01");
    for _ in 0..400 {
        for r in &rules {
            let n = next_occurrence(r, &DateSpec::day(day), None).unwrap();
            assert!(
                n.date > day,
                "{} {}",
                format_recurrence(r, UiLocale::English),
                iso_date(day)
            );
        }
        day = add_days(day, 1).unwrap();
    }
}

#[test]
fn occurrences_basics() {
    assert_eq!(
        between(
            &rule("every day"),
            "2026-10-14",
            "2026-10-14",
            "2026-10-17",
            500
        ),
        ["2026-10-14", "2026-10-15", "2026-10-16", "2026-10-17"]
    );
    assert_eq!(
        between(
            &rule("every 3 days"),
            "2026-10-01",
            "2026-10-14",
            "2026-10-20",
            500
        ),
        ["2026-10-16", "2026-10-19"]
    );
    assert!(
        between(
            &rule("every day"),
            "2026-11-01",
            "2026-10-01",
            "2026-10-31",
            500
        )
        .is_empty()
    );
    assert!(
        between(
            &rule("every day"),
            "2026-10-01",
            "2026-10-31",
            "2026-10-01",
            500
        )
        .is_empty()
    );
    assert!(
        between(
            &rule("every day"),
            "2026-10-01",
            "2026-10-01",
            "2026-10-31",
            0
        )
        .is_empty()
    );
    // (The C++'s invalid anchor "bad": a spec outside 1–9999 here.)
    let year0 = DateSpec::day(Date::new(0, 6, 1).unwrap());
    assert!(
        occurrences_between(
            &rule("every day"),
            &year0,
            d("2026-10-01"),
            d("2026-10-31"),
            500
        )
        .is_empty()
    );
}

#[test]
fn occurrences_anchor_not_on_weekday() {
    assert_eq!(
        between(
            &rule("every week on Monday, Friday"),
            "2026-10-14",
            "2026-10-01",
            "2026-10-31",
            500
        ),
        [
            "2026-10-14",
            "2026-10-16",
            "2026-10-19",
            "2026-10-23",
            "2026-10-26",
            "2026-10-30"
        ]
    );
}

#[test]
fn occurrences_remember_month_day() {
    assert_eq!(
        between(
            &rule("every month"),
            "2026-01-31",
            "2026-01-01",
            "2026-06-30",
            500
        ),
        [
            "2026-01-31",
            "2026-02-28",
            "2026-03-31",
            "2026-04-30",
            "2026-05-31",
            "2026-06-30"
        ]
    );
    assert_eq!(
        between(
            &rule("every year"),
            "2028-02-29",
            "2028-01-01",
            "2032-12-31",
            500
        ),
        [
            "2028-02-29",
            "2029-02-28",
            "2030-02-28",
            "2031-02-28",
            "2032-02-29"
        ]
    );
}

#[test]
fn occurrences_keep_time() {
    assert_eq!(
        between(
            &rule("every week"),
            "2026-10-14T07:30",
            "2026-10-15",
            "2026-10-31",
            500
        ),
        ["2026-10-21 07:30", "2026-10-28 07:30"]
    );
}

#[test]
fn occurrences_business_days() {
    assert_eq!(
        between(
            &rule("every weekday"),
            "2026-10-16",
            "2026-10-16",
            "2026-10-23",
            500
        ),
        [
            "2026-10-16",
            "2026-10-19",
            "2026-10-20",
            "2026-10-21",
            "2026-10-22",
            "2026-10-23"
        ]
    );
}

#[test]
fn occurrences_cap() {
    assert_eq!(
        between(
            &rule("every day"),
            "2026-01-01",
            "2026-01-01",
            "2026-12-31",
            10
        )
        .len(),
        10
    );
    assert_eq!(
        between(
            &rule("every day"),
            "2020-01-01",
            "2020-01-01",
            "2030-12-31",
            DEFAULT_MAX_OCCURRENCES
        )
        .len(),
        500
    );
    assert_eq!(
        between(
            &rule("every day"),
            "2026-10-01",
            "2026-10-01",
            "2026-10-31",
            2
        ),
        ["2026-10-01", "2026-10-02"]
    );
    assert_eq!(
        between(
            &rule("every day"),
            "2026-10-01",
            "2026-10-01",
            "2026-10-03",
            i32::MAX as usize
        )
        .len(),
        3
    );
}
#[test]
fn occurrences_fast_forward() {
    let rows: Vec<(&str, &str)> = vec![
        ("every day", "1990-01-01"),
        ("every 3 days", "2001-02-03"),
        ("every 2 weeks", "2015-06-07"),
        ("every 2 weeks on Monday, Thursday", "2019-03-06"),
        ("every week on Sunday", "2010-01-01"),
        ("every month", "2004-01-31"),
        ("every 5 months on the last", "2003-08-12"),
        ("every month on the 30th", "2012-02-10"),
        ("every year", "2000-02-29"),
        ("every 3 years", "1999-12-31"),
        ("every weekday", "2024-05-05"),
        ("co 4 dni robocze", "2001-06-02"),
    ];
    for (rule_text, anchor) in rows {
        let r = rule(rule_text);
        let fast = between(&r, anchor, "2026-10-01", "2027-03-31", 500);
        let mut slow = between(&r, anchor, anchor, "2027-03-31", 1_000_000);
        slow.retain(|s| s.as_str() >= "2026-10-01");
        assert_eq!(fast, slow, "{rule_text} @ {anchor}");
        assert!(!fast.is_empty());
    }
}

#[test]
fn occurrences_business_days_old_anchors() {
    for (interval, anchor) in [(1i64, "1400-03-03"), (3, "1500-01-01"), (7, "1800-06-30")] {
        let a = d(anchor);
        assert!(day_of_week(a) <= 5);
        let (lo, hi) = (d("2026-10-01"), d("2026-11-15"));
        let mut reference = Vec::new();
        let mut count = 0i64;
        let mut day = a;
        while day <= hi {
            if day_of_week(day) <= 5 {
                if count % interval == 0 && day >= lo {
                    reference.push(iso_date(day));
                }
                count += 1;
            }
            day = add_days(day, 1).unwrap();
        }
        let start = std::time::Instant::now();
        let got = between(
            &rr(Freq::Day, interval).workdays(),
            anchor,
            "2026-10-01",
            "2026-11-15",
            500,
        );
        assert!(start.elapsed().as_secs() < 2);
        assert!(!got.is_empty());
        assert_eq!(got, reference, "{interval} @ {anchor}");
    }
}

#[test]
fn occurrences_end_of_range() {
    assert_eq!(
        between(
            &rule("every year"),
            "9997-03-01",
            "9990-01-01",
            "9999-12-31",
            500
        ),
        ["9997-03-01", "9998-03-01", "9999-03-01"]
    );
    assert_eq!(
        between(
            &rr(Freq::Year, i64::from(i32::MAX)),
            "2026-10-14",
            "2026-10-01",
            "9999-12-31",
            500
        ),
        ["2026-10-14"]
    );
    let huge = between(
        &rr(Freq::Day, i64::from(i32::MAX)),
        "2026-10-14",
        "2026-10-01",
        "9999-12-31",
        500,
    );
    assert!(huge.len() >= 2);
    assert_eq!(huge[..2], ["2026-10-14", "2300-07-29"]);
    for s in &huge {
        assert!(s.as_str() <= "9999-12-31" && s.len() == 10);
    }
}

#[test]
fn long_separator_runs() {
    let start = std::time::Instant::now();
    assert_eq!(
        parsed(&format!("{}x when done", " ,".repeat(20_000))),
        "null"
    );
    assert_eq!(
        parsed(&format!("every week on monday{}x", ", ".repeat(20_000))),
        "null"
    );
    assert!(parse_weekday_list(&format!("monday{}x", " ".repeat(40_000))).is_empty());
    assert_eq!(
        parse_weekday_list(&format!("monday{}, friday", " ".repeat(40_000))),
        [1, 5]
    );
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// Iterates [`next_occurrence_in_series`] from `anchor` `steps` times.
fn iterate_series(r: &RecurrenceRule, anchor: Date, steps: usize) -> Vec<Date> {
    let mut out = vec![anchor];
    let mut cur = DateSpec::day(anchor);
    for _ in 0..steps {
        let Some(n) = next_occurrence_in_series(r, anchor, &cur, None) else {
            break;
        };
        out.push(n.date);
        cur = n;
    }
    out
}

#[test]
fn month_end_anchors_keep_their_day() {
    // The calendar (occurrences_between) and completing the task agree once the series' anchor
    // is known: Jan 31 monthly → Feb 28 → Mar 31, Feb 29 yearly → 2029-02-28 → … → 2032-02-29.
    let monthly = rule("every month");
    let jan31 = d("2027-01-31");
    assert_eq!(
        iterate_series(&monthly, jan31, 3),
        [
            d("2027-01-31"),
            d("2027-02-28"),
            d("2027-03-31"),
            d("2027-04-30")
        ]
    );
    let yearly = rule("every year");
    let leap = d("2028-02-29");
    assert_eq!(
        iterate_series(&yearly, leap, 4),
        [
            d("2028-02-29"),
            d("2029-02-28"),
            d("2030-02-28"),
            d("2031-02-28"),
            d("2032-02-29")
        ]
    );
    // The completion date still drives `when_done` rules, with the anchor's day.
    let done = rule("every month when done");
    assert_eq!(
        next_occurrence_in_series(&done, jan31, &spec("2027-02-28"), Some(d("2027-03-05")))
            .map(|s| s.date),
        Some(d("2027-03-31"))
    );
    // The time of `from` is kept.
    assert_eq!(
        next_occurrence_in_series(&monthly, jan31, &spec("2027-02-28 09:30"), None)
            .map(|s| s.to_string())
            .as_deref(),
        Some("2027-03-31 09:30")
    );
}

#[test]
fn next_occurrence_without_anchor_takes_the_day_of_from() {
    // Pinned: without the series' anchor, `next_occurrence` can only aim for `from`'s own day, so
    // a clamped date drifts (Feb 28 → Mar 28). Callers that know the anchor use
    // `next_occurrence_in_series`.
    assert_eq!(next("every month", "2027-02-28", None), "2027-03-28");
    assert_eq!(next("every year", "2029-02-28", None), "2030-02-28");
    assert_eq!(next("every month", "2027-01-31", None), "2027-02-28");
    assert_eq!(next("every year", "2028-02-29", None), "2029-02-28");
    // With `from` = the anchor the two agree.
    for r in [
        "every month",
        "every 2 months",
        "every year",
        "every month on the 30th",
    ] {
        let a = d("2027-01-31");
        assert_eq!(
            next_occurrence(&rule(r), &DateSpec::day(a), None),
            next_occurrence_in_series(&rule(r), a, &DateSpec::day(a), None),
            "{r}"
        );
    }
}

#[test]
fn series_iteration_matches_occurrences_between() {
    let anchors = [
        "2027-01-29",
        "2027-01-30",
        "2027-01-31",
        "2027-03-31",
        "2027-05-30",
        "2027-08-31",
        "2027-12-31",
        "2028-02-29",
        "2024-02-29",
        "2028-01-29",
    ];
    let mut rules = Vec::new();
    for interval in 1..=13 {
        for freq in [Freq::Day, Freq::Week, Freq::Month, Freq::Year] {
            rules.push(RecurrenceRule::new(freq, interval));
        }
        rules.push(RecurrenceRule {
            last_day_of_month: true,
            ..RecurrenceRule::new(Freq::Month, interval)
        });
        for day in [29, 30, 31] {
            rules.push(RecurrenceRule {
                month_day: Some(day),
                ..RecurrenceRule::new(Freq::Month, interval)
            });
        }
        rules.push(RecurrenceRule {
            weekdays_only: true,
            ..RecurrenceRule::new(Freq::Day, interval)
        });
        rules.push(RecurrenceRule {
            weekdays: vec![1, 5],
            ..RecurrenceRule::new(Freq::Week, interval)
        });
    }
    for r in &rules {
        for a in anchors {
            let anchor = d(a);
            let calendar: Vec<Date> =
                occurrences_between(r, &DateSpec::day(anchor), anchor, d("9999-12-31"), 30)
                    .iter()
                    .map(|s| s.date)
                    .collect();
            assert_eq!(iterate_series(r, anchor, 29), calendar, "{r:?} from {a}");
            // A window that starts later (fast-forwarded) shows the same dates.
            let later = calendar[calendar.len() / 2];
            let window: Vec<Date> =
                occurrences_between(r, &DateSpec::day(anchor), later, d("9999-12-31"), 5)
                    .iter()
                    .map(|s| s.date)
                    .collect();
            let tail: Vec<Date> = calendar
                .iter()
                .copied()
                .filter(|&x| x >= later)
                .take(5)
                .collect();
            assert_eq!(window, tail, "{r:?} from {a}, window from {later}");
        }
    }
}
