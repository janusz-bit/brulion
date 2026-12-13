//! Ported from tests/core/dates/tst_dates_natural.cpp (every row): natural-language dates,
//! stripping and protected spans. "Now" is always injected: Wednesday 14 October 2026, 10:00.
//! The C++'s UTF-16 offsets are converted with brulion-text-offsets where they are compared.

use brulion_dates::*;
use brulion_text::fold_key;
use brulion_text_offsets::utf8_offset;

fn at(y: i16, m: i8, d: i8, h: i8, mi: i8, s: i8) -> Now {
    Now::floating(Date::new(y, m, d).unwrap().at(h, mi, s, 0))
}

fn now() -> Now {
    at(2026, 10, 14, 10, 0, 0)
}

fn when_at(input: &str, now: &Now, week_start: Weekday, locale: UiLocale) -> String {
    parse_natural_date(input, now, week_start, locale)
        .map_or("null".to_string(), |r| r.spec.to_string())
}

fn when(input: &str) -> String {
    when_at(input, &now(), Weekday::Monday, UiLocale::Polish)
}

fn when_now(input: &str, now: &Now) -> String {
    when_at(input, now, Weekday::Monday, UiLocale::Polish)
}

fn matched(input: &str) -> String {
    parse_natural_date(input, &now(), Weekday::Monday, UiLocale::Polish)
        .map_or("null".to_string(), |r| input[r.range()].to_string())
}

fn when_de(input: &str) -> String {
    when_at(input, &now(), Weekday::Monday, UiLocale::German)
}

fn matched_de(input: &str) -> String {
    parse_natural_date(input, &now(), Weekday::Monday, UiLocale::German)
        .map_or("null".to_string(), |r| input[r.range()].to_string())
}

fn strip(input: &str) -> String {
    match parse_natural_date(input, &now(), Weekday::Monday, UiLocale::Polish) {
        Some(r) => strip_natural_date(input, &r),
        None => "<no date>".to_string(),
    }
}

fn find(input: &str) -> Vec<NaturalDate> {
    find_natural_dates(input, &now(), Weekday::Monday, UiLocale::Polish)
}

/// The protected substrings of `input` (folded first, as the parser does).
fn protected_spans(input: &str) -> Vec<String> {
    let folded = fold_key(input);
    let mask = protected_mask(&folded);
    let mut out = Vec::new();
    let mut start = None;
    for i in 0..=folded.len() {
        let on = i < folded.len() && mask[i];
        if on && start.is_none() {
            start = Some(i);
        }
        if !on && let Some(s) = start.take() {
            out.push(folded[s..i].to_string());
        }
    }
    out
}

fn check_rows(rows: &[(&str, &str)], f: impl Fn(&str) -> String) {
    let mut failures = Vec::new();
    for (input, expected) in rows {
        let got = f(input);
        if got != *expected {
            failures.push(format!("{input:?}: got {got:?}, expected {expected:?}"));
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

fn check_rows3(rows: &[(&str, &str, &str)], f: impl Fn(&str) -> (String, String)) {
    let mut failures = Vec::new();
    for (input, expected, m) in rows {
        let got = f(input);
        if got.0 != *expected || got.1 != *m {
            failures.push(format!(
                "{input:?}: got {got:?}, expected ({expected:?}, {m:?})"
            ));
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
fn documented_example() {
    let input = "Zadzwoń do mamy jutro o 18";
    let r = parse_natural_date(input, &now(), Weekday::Monday, UiLocale::Polish).unwrap();
    assert_eq!(
        r.spec,
        DateSpec::new(Date::new(2026, 10, 15).unwrap(), make_time(18, 0))
    );
    assert_eq!(r.start, utf8_offset(input, 16));
    assert_eq!(r.end(), utf8_offset(input, 26));
    assert_eq!(&input[r.range()], "jutro o 18");
}
#[test]
fn day_words() {
    check_rows(
        &[
            ("dziś", "2026-10-14"),
            ("dzisiaj", "2026-10-14"),
            ("dzis", "2026-10-14"),
            ("DZIŚ", "2026-10-14"),
            ("jutro", "2026-10-15"),
            ("Jutro", "2026-10-15"),
            ("pojutrze", "2026-10-16"),
            ("wczoraj", "2026-10-13"),
            ("przedwczoraj", "2026-10-12"),
            ("today", "2026-10-14"),
            ("tomorrow", "2026-10-15"),
            ("yesterday", "2026-10-13"),
            ("the day after tomorrow", "2026-10-16"),
            ("day before yesterday", "2026-10-12"),
            ("do jutra", "2026-10-15"),
            ("do pojutrza", "2026-10-16"),
            ("w ciągu jednego dnia", "2026-10-15"),
            ("w ciągu jednej godziny", "2026-10-14 11:00"),
            ("za jedną godzinę", "2026-10-14 11:00"),
            ("od jutra", "2026-10-15"),
            ("na dziś", "2026-10-14"),
            ("jutra nie będzie", "null"),
            ("todays", "null"),
            ("dzisiejszy", "null"),
        ],
        when,
    );
}
#[test]
fn preposition_included() {
    let input = "Kupić mleko na jutro";
    let r = parse_natural_date(input, &now(), Weekday::Monday, UiLocale::Polish).unwrap();
    assert_eq!(r.start, utf8_offset(input, 12));
    assert_eq!(matched(input), "na jutro");
}
#[test]
fn weekdays() {
    check_rows(
        &[
            ("poniedziałek", "2026-10-19"),
            ("w poniedziałek", "2026-10-19"),
            ("wtorek", "2026-10-20"),
            ("we wtorek", "2026-10-20"),
            ("środa", "2026-10-21"),
            ("w środę", "2026-10-21"),
            ("w srode", "2026-10-21"),
            ("czwartek", "2026-10-15"),
            ("w czwartek", "2026-10-15"),
            ("piątek", "2026-10-16"),
            ("w piątek", "2026-10-16"),
            ("W PIĄTEK", "2026-10-16"),
            ("w piatek", "2026-10-16"),
            ("sobota", "2026-10-17"),
            ("w sobotę", "2026-10-17"),
            ("niedziela", "2026-10-18"),
            ("w niedzielę", "2026-10-18"),
            ("do piątku", "2026-10-16"),
            ("monday", "2026-10-19"),
            ("on Friday", "2026-10-16"),
            ("wednesday", "2026-10-21"),
            ("pn", "2026-10-19"),
            ("pon", "2026-10-19"),
            ("wt", "2026-10-20"),
            ("śr", "2026-10-21"),
            ("czw", "2026-10-15"),
            ("pt", "2026-10-16"),
            ("pt.", "2026-10-16"),
            ("sob", "2026-10-17"),
            ("nd", "2026-10-18"),
            ("ndz", "2026-10-18"),
            ("fri", "2026-10-16"),
            ("w pt", "2026-10-16"),
            ("Pt. Pan Tadeusz", "null"),
            ("I sat down", "null"),
            ("Wed nothing", "null"),
            ("pt 18:00", "2026-10-16 18:00"),
            ("sat 10am", "2026-10-17 10:00"),
            ("w przyszły poniedziałek", "2026-10-19"),
            ("w przyszły piątek", "2026-10-23"),
            ("w przyszłą środę", "2026-10-21"),
            ("w następną sobotę", "2026-10-24"),
            ("w przyszłą niedzielę", "2026-10-25"),
            ("przyszły czwartek", "2026-10-22"),
            ("następny piątek", "2026-10-23"),
            ("do przyszłego piątku", "2026-10-23"),
            ("next friday", "2026-10-23"),
            ("next wednesday", "2026-10-21"),
            ("next sunday", "2026-10-25"),
            ("ten piątek", "2026-10-16"),
            ("w tę środę", "2026-10-14"),
            ("this wednesday", "2026-10-14"),
            ("w najbliższy wtorek", "2026-10-20"),
            ("w zeszły piątek", "2026-10-09"),
            ("w ubiegłą środę", "2026-10-07"),
            ("last tuesday", "2026-10-13"),
        ],
        when,
    );
}
#[test]
fn week_start() {
    let w = |s: &str, ws: Weekday| when_at(s, &now(), ws, UiLocale::Polish);
    assert_eq!(w("next sunday", Weekday::Sunday), "2026-10-18");
    assert_eq!(w("next saturday", Weekday::Sunday), "2026-10-24");
    assert_eq!(w("w przyszły poniedziałek", Weekday::Sunday), "2026-10-19");
    assert_eq!(w("w przyszłym tygodniu", Weekday::Sunday), "2026-10-18");
    assert_eq!(w("koniec tygodnia", Weekday::Sunday), "2026-10-17");
    let zero = sanitize_week_start(0);
    assert_eq!(w("w przyszły poniedziałek", zero), "2026-10-19");
    assert_eq!(w("next week", zero), "2026-10-18");
    assert_eq!(w("koniec tygodnia", zero), "2026-10-17");
    let bad = sanitize_week_start(42);
    assert_eq!(w("w przyszły poniedziałek", bad), "2026-10-19");
    assert_eq!(w("next week", bad), "2026-10-19");
    assert_eq!(w("koniec tygodnia", bad), "2026-10-18");
}
#[test]
fn offsets() {
    check_rows(
        &[
            ("za 1 dzień", "2026-10-15"),
            ("za dzień", "2026-10-15"),
            ("za 5 dni", "2026-10-19"),
            ("za dwa dni", "2026-10-16"),
            ("za tydzień", "2026-10-21"),
            ("za tydzien", "2026-10-21"),
            ("za 2 tygodnie", "2026-10-28"),
            ("za trzy tygodnie", "2026-11-04"),
            ("za 5 tygodni", "2026-11-18"),
            ("za miesiąc", "2026-11-14"),
            ("za 2 miesiące", "2026-12-14"),
            ("za 5 miesięcy", "2027-03-14"),
            ("za rok", "2027-10-14"),
            ("za 2 lata", "2028-10-14"),
            ("za 5 lat", "2031-10-14"),
            ("za pół roku", "2027-04-14"),
            ("za półtora roku", "2028-04-14"),
            ("w ciągu 3 dni", "2026-10-17"),
            ("in 2 days", "2026-10-16"),
            ("in two days", "2026-10-16"),
            ("in a week", "2026-10-21"),
            ("in 2 weeks", "2026-10-28"),
            ("in 3 months", "2027-01-14"),
            ("in 1 year", "2027-10-14"),
            ("2 dni temu", "2026-10-12"),
            ("tydzień temu", "2026-10-07"),
            ("3 weeks ago", "2026-09-23"),
            ("za godzinę", "2026-10-14 11:00"),
            ("za 3 godziny", "2026-10-14 13:00"),
            ("za 5 godzin", "2026-10-14 15:00"),
            ("za 15 godzin", "2026-10-15 01:00"),
            ("za 2h", "2026-10-14 12:00"),
            ("za minutę", "2026-10-14 10:01"),
            ("za 2 minuty", "2026-10-14 10:02"),
            ("za 30 minut", "2026-10-14 10:30"),
            ("za 90 min", "2026-10-14 11:30"),
            ("za pół godziny", "2026-10-14 10:30"),
            ("za półtorej godziny", "2026-10-14 11:30"),
            ("za pół dnia", "2026-10-14 22:00"),
            ("za kwadrans", "2026-10-14 10:15"),
            ("za trzy kwadranse", "2026-10-14 10:45"),
            ("in 3 hours", "2026-10-14 13:00"),
            ("in an hour", "2026-10-14 11:00"),
            ("in 45 minutes", "2026-10-14 10:45"),
            ("in half an hour", "2026-10-14 10:30"),
            ("2 hours ago", "2026-10-14 08:00"),
            ("za 9999 lat", "null"),
            ("za 100 lat", "2126-10-14"),
            ("za dni", "null"),
            ("in week", "null"),
            ("dni temu", "null"),
        ],
        when,
    );
}
#[test]
fn offset_crosses_midnight_and_drops_seconds() {
    assert_eq!(
        when_now("za 3 godziny", &at(2026, 12, 31, 22, 30, 45)),
        "2027-01-01 01:30"
    );
}

#[test]
fn offset_uses_elapsed_time_across_dst() {
    // 25 Oct 2026, 01:30 in Warsaw: clocks go back at 03:00 CEST -> 02:00 CET, so three elapsed
    // hours later the wall clock shows 03:30 (not 04:30).
    let before_change = Now::new(
        Date::new(2026, 10, 25).unwrap().at(1, 30, 0, 0),
        TimeZone::get("Europe/Warsaw").unwrap(),
    );
    assert_eq!(when_now("za 3 godziny", &before_change), "2026-10-25 03:30");
    // Calendar offsets ignore DST: tomorrow is the next calendar day.
    assert_eq!(when_now("jutro o 9", &before_change), "2026-10-26 09:00");
}

#[test]
fn exact_not_merged() {
    let r = parse_natural_date(
        "za 3 godziny jutro",
        &now(),
        Weekday::Monday,
        UiLocale::Polish,
    )
    .unwrap();
    assert_eq!(matched("za 3 godziny jutro"), "za 3 godziny");
    assert_eq!(r.spec.time, make_time(13, 0));
}
#[test]
fn explicit_dates() {
    check_rows(
        &[
            ("15 października", "2026-10-15"),
            ("15 października 2027", "2027-10-15"),
            ("15 października 2027 r.", "2027-10-15"),
            ("15 paź", "2026-10-15"),
            ("15 paz", "2026-10-15"),
            ("15 październik", "2026-10-15"),
            ("14 października", "2026-10-14"),
            ("13 października", "2027-10-13"),
            ("31 grudnia", "2026-12-31"),
            ("3 maja", "2027-05-03"),
            ("1 stycznia", "2027-01-01"),
            ("29 lutego", "2028-02-29"),
            ("15-go października", "2026-10-15"),
            ("1 sty", "2027-01-01"),
            ("1 lut", "2027-02-01"),
            ("1 mar", "2027-03-01"),
            ("1 kwi", "2027-04-01"),
            ("1 maj", "2027-05-01"),
            ("1 cze", "2027-06-01"),
            ("1 lip", "2027-07-01"),
            ("1 sie", "2027-08-01"),
            ("1 wrz", "2027-09-01"),
            ("1 paź", "2027-10-01"),
            ("1 lis", "2026-11-01"),
            ("1 gru", "2026-12-01"),
            ("15.10", "2026-10-15"),
            ("15.10.2026", "2026-10-15"),
            ("15.10.2026r.", "2026-10-15"),
            ("15.10.27", "2027-10-15"),
            ("1.10", "2027-10-01"),
            ("01.11", "2026-11-01"),
            ("15/10", "2026-10-15"),
            ("15/10/2026", "2026-10-15"),
            ("15-10-2026", "2026-10-15"),
            ("2026-10-15", "2026-10-15"),
            ("2026/10/15", "2026-10-15"),
            ("do 20.10", "2026-10-20"),
            ("Oct 15", "2026-10-15"),
            ("15 Oct", "2026-10-15"),
            ("October 15th", "2026-10-15"),
            ("October 15, 2027", "2027-10-15"),
            ("1st of November", "2026-11-01"),
            ("November 20", "2026-11-20"),
            ("April 15", "2027-04-15"),
            ("December 24", "2026-12-24"),
            ("May 3", "2027-05-03"),
            ("sept 1", "2027-09-01"),
            ("the 20th", "2026-10-20"),
            ("on the 1st", "2026-11-01"),
            ("20-go", "2026-10-20"),
            ("31 lutego", "null"),
            ("31.04", "null"),
            ("32.10", "null"),
            ("15.13.2026", "null"),
            ("2026-02-30", "null"),
            ("29.02.2027", "null"),
        ],
        when,
    );
}
#[test]
fn slash_dates_by_locale() {
    let en = |s: &str| when_at(s, &now(), Weekday::Monday, UiLocale::English);
    assert_eq!(when("10/11"), "2026-11-10");
    assert_eq!(en("10/11"), "2027-10-11"); // Oct 11 already passed
    assert_eq!(en("11/10"), "2026-11-10");
    assert_eq!(when("10/15"), "2026-10-15");
    assert_eq!(en("15/10"), "2026-10-15");
}

#[test]
fn dates_inside_sentences() {
    let input = "Spotkanie 15.10 w biurze";
    let r = parse_natural_date(input, &now(), Weekday::Monday, UiLocale::Polish).unwrap();
    assert_eq!(r.start, 10);
    assert_eq!(matched(input), "15.10");
    assert_eq!(when("Urodziny Ani 3 maja!"), "2027-05-03");
    assert_eq!(matched("Urodziny Ani 3 maja!"), "3 maja");
}
#[test]
fn german() {
    check_rows(
        &[
            ("heute", "2026-10-14"),
            ("Heute", "2026-10-14"),
            ("morgen", "2026-10-15"),
            ("übermorgen", "2026-10-16"),
            ("uebermorgen", "2026-10-16"),
            ("gestern", "2026-10-13"),
            ("vorgestern", "2026-10-12"),
            ("bis morgen", "2026-10-15"),
            ("ab heute", "2026-10-14"),
            ("für heute", "2026-10-14"),
            ("tomorrow", "2026-10-15"),
            ("jeden Morgen", "null"),
            ("morgendlich", "null"),
            ("heutzutage", "null"),
            ("Montag", "2026-10-19"),
            ("am Montag", "2026-10-19"),
            ("Dienstag", "2026-10-20"),
            ("Mittwoch", "2026-10-21"),
            ("Donnerstag", "2026-10-15"),
            ("am Freitag", "2026-10-16"),
            ("Samstag", "2026-10-17"),
            ("Sonnabend", "2026-10-17"),
            ("Sonntag", "2026-10-18"),
            ("bis Freitag", "2026-10-16"),
            ("Mo", "2026-10-19"),
            ("Fr.", "2026-10-16"),
            ("am Fr", "2026-10-16"),
            ("So.", "2026-10-18"),
            ("Fr 18:00", "2026-10-16 18:00"),
            ("so um 18 Uhr", "2026-10-14 18:00"),
            ("nächsten Montag", "2026-10-19"),
            ("nächsten Freitag", "2026-10-23"),
            ("am nächsten Mittwoch", "2026-10-21"),
            ("naechsten Freitag", "2026-10-23"),
            ("kommenden Freitag", "2026-10-16"),
            ("diesen Mittwoch", "2026-10-14"),
            ("letzten Dienstag", "2026-10-13"),
            ("vergangenen Mittwoch", "2026-10-07"),
            ("letzten Freitag", "2026-10-09"),
            ("in 2 Tagen", "2026-10-16"),
            ("in zwei Wochen", "2026-10-28"),
            ("in einer Woche", "2026-10-21"),
            ("in einem Monat", "2026-11-14"),
            ("in einem Jahr", "2027-10-14"),
            ("in 3 Stunden", "2026-10-14 13:00"),
            ("in 30 Minuten", "2026-10-14 10:30"),
            ("in einer halben Stunde", "2026-10-14 10:30"),
            ("in einer Viertelstunde", "2026-10-14 10:15"),
            ("in anderthalb Stunden", "2026-10-14 11:30"),
            ("in eineinhalb Stunden", "2026-10-14 11:30"),
            ("in einem halben Jahr", "2027-04-14"),
            ("in anderthalb Jahren", "2028-04-14"),
            ("in einem halben Tag", "2026-10-14 22:00"),
            ("innerhalb von 3 Tagen", "2026-10-17"),
            ("vor 3 Tagen", "2026-10-11"),
            ("vor einer Woche", "2026-10-07"),
            ("nächste Woche", "2026-10-19"),
            ("nächsten Monat", "2026-11-01"),
            ("nächstes Jahr", "2027-01-01"),
            ("Ende des Monats", "2026-10-31"),
            ("Ende der Woche", "2026-10-18"),
            ("Ende nächster Woche", "2026-10-25"),
            ("bis Ende des Jahres", "2026-12-31"),
            ("am Wochenende", "2026-10-17"),
            ("nächstes Wochenende", "2026-10-24"),
            ("15. Oktober", "2026-10-15"),
            ("15. Oktober 2027", "2027-10-15"),
            ("3. März", "2027-03-03"),
            ("15. Okt.", "2026-10-15"),
            ("1. Mai", "2027-05-01"),
            ("am 20. Januar", "2027-01-20"),
            ("20. Jänner", "2027-01-20"),
            ("3. August", "2027-08-03"),
            ("24. Dezember", "2026-12-24"),
            ("1. Sept.", "2027-09-01"),
            ("Freitag Nachmittag", "2026-10-16 15:00"),
            ("um 18 Uhr Kaffee", "2026-10-14 18:00"),
            ("um 18:30 Kaffee", "2026-10-14 18:30"),
            ("am 20.", "2026-10-20"),
            ("15.10.", "2026-10-15"),
            ("am 15.10.2026", "2026-10-15"),
            ("um 18 Uhr", "2026-10-14 18:00"),
            ("18 Uhr", "2026-10-14 18:00"),
            ("um 18:30", "2026-10-14 18:30"),
            ("18.30 Uhr", "2026-10-14 18:30"),
            ("um 9 Uhr", "2026-10-15 09:00"),
            ("um halb 1", "2026-10-14 12:30"),
            ("heute um Mitternacht", "2026-10-15 00:00"),
            ("morgen um Mitternacht", "2026-10-16 00:00"),
            ("morgen um 18 Uhr", "2026-10-15 18:00"),
            ("Freitag 18:30", "2026-10-16 18:30"),
            ("nächsten Montag um 10", "2026-10-19 10:00"),
            ("kostet um die 5 Euro", "null"),
            ("um 5 Euro teurer", "null"),
            ("der 2. Platz", "null"),
            ("So geht das", "null"),
            ("Morgenrot", "null"),
        ],
        when_de,
    );
}
#[test]
fn number_words() {
    let polish: &[(&str, i64)] = &[
        ("jeden", 1),
        ("dwa", 2),
        ("dwóch", 2),
        ("trzy", 3),
        ("cztery", 4),
        ("pięć", 5),
        ("sześć", 6),
        ("siedem", 7),
        ("osiem", 8),
        ("dziewięć", 9),
        ("dziesięć", 10),
        ("jedenaście", 11),
        ("dwanaście", 12),
        ("piętnaście", 15),
        ("dwadzieścia", 20),
        ("trzydzieści", 30),
        ("czterdzieści", 40),
    ];
    let english: &[(&str, i64)] = &[
        ("one", 1),
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("nine", 9),
        ("ten", 10),
        ("eleven", 11),
        ("twelve", 12),
        ("fifteen", 15),
        ("twenty", 20),
        ("thirty", 30),
        ("forty", 40),
    ];
    let german: &[(&str, i64)] = &[
        ("zwei", 2),
        ("drei", 3),
        ("vier", 4),
        ("fünf", 5),
        ("fuenf", 5),
        ("sechs", 6),
        ("sieben", 7),
        ("acht", 8),
        ("neun", 9),
        ("zehn", 10),
        ("elf", 11),
        ("zwölf", 12),
        ("zwoelf", 12),
        ("fünfzehn", 15),
        ("fuenfzehn", 15),
        ("zwanzig", 20),
        ("dreißig", 30),
        ("dreissig", 30),
        ("vierzig", 40),
    ];
    let mut rows: Vec<(String, i64, UiLocale)> = Vec::new();
    rows.extend(
        polish
            .iter()
            .map(|(w, n)| (format!("za {w} dni"), *n, UiLocale::Polish)),
    );
    rows.extend(
        english
            .iter()
            .map(|(w, n)| (format!("in {w} days"), *n, UiLocale::English)),
    );
    rows.extend(
        german
            .iter()
            .map(|(w, n)| (format!("in {w} Tagen"), *n, UiLocale::German)),
    );
    rows.push(("in einem Monat".to_string(), 31, UiLocale::German));
    for (input, days, locale) in rows {
        let expected = iso_date(add_days(now().date(), days).unwrap());
        assert_eq!(
            when_at(&input, &now(), Weekday::Monday, locale),
            expected,
            "{input}"
        );
    }
}

#[test]
fn german_as_polish() {
    let rows = [
        ("morgen früh", "jutro rano"),
        ("heute Abend", "dziś wieczorem"),
        ("heute Morgen", "dziś rano"),
        ("gestern Abend", "wczoraj wieczorem"),
        ("morgen um 7:30", "jutro o 7:30"),
        ("am Freitag abends", "w piątek wieczorem"),
        ("Freitag nachmittags", "w piątek po południu"),
        ("um Mitternacht", "o północy"),
        ("mittags", "w południe"),
        ("vormittags", "przed południem"),
        ("in der Nacht", "w nocy"),
        ("8 Uhr abends", "8 wieczorem"),
        ("7 Uhr morgens", "7 rano"),
        ("15.10. um 9", "15.10 o 9"),
        ("am Wochenende", "w weekend"),
    ];
    for (de, pl) in rows {
        assert_ne!(when(pl), "null", "{pl}");
        assert_eq!(when_de(de), when(pl), "{de}");
    }
}

#[test]
fn german_matches() {
    assert_eq!(
        matched_de("Zahnarzt morgen um 18 Uhr anrufen"),
        "morgen um 18 Uhr"
    );
    assert_eq!(matched_de("Abgabe bis 15. Oktober!"), "bis 15. Oktober");
    assert_eq!(matched_de("Treffen am Freitag"), "am Freitag");
    // The Polish and English UIs read no German.
    assert_eq!(when("morgen um 18 Uhr"), "null");
    assert_eq!(
        when_at("übermorgen", &now(), Weekday::Monday, UiLocale::English),
        "null"
    );
}
#[test]
fn false_positives() {
    for input in [
        "majonez",
        "Maj był ciepły",
        "wersja 1.2.3",
        "IP 192.168.1.10",
        "pi to 3.14",
        "kosztuje 12.5 zł",
        "cena 12.05 zł",
        "rabat 10.10 %",
        "koszt $15.10",
        "1/2 szklanki",
        "ocena 8/10",
        "podwyżka o 5 zł",
        "zwiększyć o 10%",
        "przesunąć o 2 dni",
        "rozmowa o 5 rzeczach",
        "zapisało się 15 osób",
        "Dobry wieczór",
        "Good morning",
        "pokój 12",
        "o 25",
        "13pm",
        "waga 15.10 kg",
        "€ 12.10",
        "za półtora dnia",
        "",
    ] {
        assert_eq!(when(input), "null", "{input}");
    }
}
#[test]
fn times() {
    check_rows(
        &[
            ("o 9", "2026-10-15 09:00"),
            ("o 11", "2026-10-14 11:00"),
            ("o 9:30", "2026-10-15 09:30"),
            ("o 18.30", "2026-10-14 18:30"),
            ("o godz. 18", "2026-10-14 18:00"),
            ("o godzinie 7", "2026-10-15 07:00"),
            ("godz. 18", "2026-10-14 18:00"),
            ("o 18h", "2026-10-14 18:00"),
            ("9:30", "2026-10-15 09:30"),
            ("18:30", "2026-10-14 18:30"),
            ("10:00", "2026-10-15 10:00"),
            ("10:01", "2026-10-14 10:01"),
            ("6pm", "2026-10-14 18:00"),
            ("6 pm", "2026-10-14 18:00"),
            ("6:30pm", "2026-10-14 18:30"),
            ("6:30 p.m.", "2026-10-14 18:30"),
            ("11am", "2026-10-14 11:00"),
            ("12am", "2026-10-15 00:00"),
            ("12pm", "2026-10-14 12:00"),
            ("at 9", "2026-10-15 09:00"),
            ("at 9:15", "2026-10-15 09:15"),
            ("5 o’clock", "2026-10-15 05:00"),
            ("5 o'clock", "2026-10-15 05:00"),
            ("noon", "2026-10-14 12:00"),
            ("at noon", "2026-10-14 12:00"),
            ("midnight", "2026-10-15 00:00"),
            ("rano", "2026-10-15 08:00"),
            ("przed południem", "2026-10-15 10:00"),
            ("w południe", "2026-10-14 12:00"),
            ("po południu", "2026-10-14 15:00"),
            ("po poludniu", "2026-10-14 15:00"),
            ("wieczorem", "2026-10-14 19:00"),
            ("w nocy", "2026-10-14 22:00"),
            ("o północy", "2026-10-15 00:00"),
            ("in the evening", "2026-10-14 19:00"),
            ("in the afternoon", "2026-10-14 15:00"),
            ("this afternoon", "2026-10-14 15:00"),
            ("tomorrow in the afternoon", "2026-10-15 15:00"),
            ("tonight", "2026-10-14 19:00"),
            ("this morning", "2026-10-14 08:00"),
            ("o 7 rano", "2026-10-15 07:00"),
            ("o 8 wieczorem", "2026-10-14 20:00"),
            ("o 3 po południu", "2026-10-14 15:00"),
            ("o 10 w nocy", "2026-10-14 22:00"),
            ("o 2 w nocy", "2026-10-15 02:00"),
            ("o 12 w nocy", "2026-10-15 00:00"),
            ("rano o 7", "2026-10-15 07:00"),
            ("o\u{00A0}9", "2026-10-15 09:00"),
            ("Spotkanie o\u{00A0}9 w\u{00A0}biurze", "2026-10-15 09:00"),
            ("w\u{00A0}piątek o\u{00A0}18", "2026-10-16 18:00"),
        ],
        when,
    );
}
#[test]
fn bare_hour_needs_context() {
    let r = parse_natural_date(
        "Spotkanie o 9 w biurze",
        &now(),
        Weekday::Monday,
        UiLocale::Polish,
    )
    .unwrap();
    assert_eq!(r.spec.to_string(), "2026-10-15 09:00");
    assert_eq!(matched("Spotkanie o 9 w biurze"), "o 9");
    assert_eq!(when("Zadzwoń o 18."), "2026-10-14 18:00");
    assert_eq!(when("o 18, potem kino"), "2026-10-14 18:00");
    assert_eq!(when("o 18 zadzwonić do Ani"), "2026-10-14 18:00");
    assert_eq!(when("o 15 się spotkamy"), "2026-10-14 15:00");
    assert_eq!(when("meet at 7 with Bob"), "2026-10-15 07:00");
    assert_eq!(when("o 9 kotów"), "null");
}
#[test]
fn combinations() {
    let rows: &[(&str, &str)] = &[
        ("jutro o 18", "2026-10-15 18:00"),
        ("jutro o 7:30", "2026-10-15 07:30"),
        ("o 18 jutro", "2026-10-15 18:00"),
        ("dziś o 9", "2026-10-14 09:00"),
        ("jutro rano", "2026-10-15 08:00"),
        ("dzisiaj wieczorem", "2026-10-14 19:00"),
        ("jutro wieczorem o 8", "2026-10-15 20:00"),
        ("w piątek wieczorem", "2026-10-16 19:00"),
        ("w piątek o 10", "2026-10-16 10:00"),
        ("o 10 w piątek", "2026-10-16 10:00"),
        ("15.10 o 18:30", "2026-10-15 18:30"),
        ("15.10.2026 18:30", "2026-10-15 18:30"),
        ("15 października o 9", "2026-10-15 09:00"),
        ("2026-10-15 18:30", "2026-10-15 18:30"),
        ("2026-10-15T18:30", "2026-10-15 18:30"),
        ("jutro, o 18", "2026-10-15 18:00"),
        ("tomorrow at 6pm", "2026-10-15 18:00"),
        ("tomorrow morning", "2026-10-15 08:00"),
        ("tonight at 9", "2026-10-14 21:00"),
        ("Oct 15 6pm", "2026-10-15 18:00"),
        ("next friday at 5pm", "2026-10-23 17:00"),
        ("za 2 dni o 9", "2026-10-16 09:00"),
        ("w piątek 16.10 o 18", "2026-10-16 18:00"),
        ("w przyszły piątek o 17:45", "2026-10-23 17:45"),
    ];
    check_rows(rows, when);
    for (input, _) in rows {
        assert_eq!(matched(input), *input, "{input}");
    }
}
#[test]
fn combination_edges() {
    assert_eq!(when("dziś o 8"), "2026-10-14 08:00"); // explicit date kept although past
    let r = parse_natural_date("jutro 20.10", &now(), Weekday::Monday, UiLocale::Polish).unwrap();
    assert_eq!(r.spec.to_string(), "2026-10-15");
    assert_eq!(matched("jutro 20.10"), "jutro"); // two different dates are not merged
}
/// "pon.", "wt.", "paź.", "Fri.", "Do.": an abbreviation is written with its dot. The dot is part
/// of the phrase — a time after it still joins the day, and no stray dot stays in the text.
#[test]
fn a_dot_after_an_abbreviation_belongs_to_the_phrase() {
    check_rows3(
        &[
            ("Spotkanie w pon. o 9", "2026-10-19 09:00", "w pon. o 9"),
            ("Zebranie we wt. 17:00", "2026-10-20 17:00", "we wt. 17:00"),
            (
                "Zażółcić gęślą jaźń w śr. o 7:30",
                "2026-10-21 07:30",
                "w śr. o 7:30",
            ),
            ("Wizyta 15 paź. o 10", "2026-10-15 10:00", "15 paź. o 10"),
            ("Pt. 18:00 kino", "2026-10-16 18:00", "Pt. 18:00"),
            (
                "Meeting on Fri. at 5pm",
                "2026-10-16 17:00",
                "on Fri. at 5pm",
            ),
            ("Dentist 3 Nov. at 5pm", "2026-11-03 17:00", "3 Nov. at 5pm"),
            // With a year the dot was the phrase's already.
            (
                "Wizyta 15 paź. 2026 o 10",
                "2026-10-15 10:00",
                "15 paź. 2026 o 10",
            ),
            ("pt.", "2026-10-16", "pt."),
        ],
        |s| (when(s), matched(s)),
    );
    check_rows3(
        &[
            ("Treffen am Do. um 9", "2026-10-15 09:00", "am Do. um 9"),
            ("15. Okt. um 9", "2026-10-15 09:00", "15. Okt. um 9"),
            ("So. 18 Uhr Kino", "2026-10-18 18:00", "So. 18 Uhr"),
        ],
        |s| (when_de(s), matched_de(s)),
    );
    check_rows(
        &[
            ("Spotkanie w pon. o 9", "Spotkanie"),
            ("Zadzwonić do Żanety w śr.", "Zadzwonić do Żanety"),
            ("Odebrać w niedz. o 8:30 paczkę", "Odebrać paczkę"),
            ("Pt. 18:00 kino", "kino"),
            // A whole word keeps the sentence's full stop.
            ("Zadzwoń w piątek.", "Zadzwoń."),
        ],
        strip,
    );
    // An abbreviation alone in a sentence stays a word, with or without its dot.
    assert_eq!(when("Pt. Pan Tadeusz"), "null");
    assert_eq!(when("Fri. was fun"), "null");
    assert_eq!(when_de("So. geht das"), "null");
}
#[test]
fn periods() {
    check_rows(
        &[
            ("koniec miesiąca", "2026-10-31"),
            ("na koniec miesiąca", "2026-10-31"),
            ("do końca miesiąca", "2026-10-31"),
            ("koniec tygodnia", "2026-10-18"),
            ("do końca przyszłego tygodnia", "2026-10-25"),
            ("koniec roku", "2026-12-31"),
            ("do końca przyszłego roku", "2027-12-31"),
            ("end of month", "2026-10-31"),
            ("by the end of the month", "2026-10-31"),
            ("end of next month", "2026-11-30"),
            ("w przyszłym tygodniu", "2026-10-19"),
            ("w przyszłym miesiącu", "2026-11-01"),
            ("w przyszłym roku", "2027-01-01"),
            ("next week", "2026-10-19"),
            ("next month", "2026-11-01"),
            ("next year", "2027-01-01"),
            ("przyszły tydzień", "2026-10-19"),
            ("w weekend", "2026-10-17"),
            ("na weekend", "2026-10-17"),
            ("this weekend", "2026-10-17"),
            ("w przyszły weekend", "2026-10-24"),
            ("weekend", "2026-10-17"),
            ("Udany weekend!", "null"),
        ],
        when,
    );
}
#[test]
fn period_edges() {
    assert_eq!(
        when_now("w weekend", &at(2026, 10, 18, 9, 0, 0)),
        "2026-10-18"
    );
    assert_eq!(
        when_now("koniec miesiąca", &at(2028, 2, 10, 0, 0, 0)),
        "2028-02-29"
    );
}

#[test]
fn unicode_offsets() {
    let input = "Zażółć gęślą jaźń w środę o 9:15";
    let r = parse_natural_date(input, &now(), Weekday::Monday, UiLocale::Polish).unwrap();
    assert_eq!(r.spec.to_string(), "2026-10-21 09:15");
    assert_eq!(&input[r.range()], "w środę o 9:15");
}

#[test]
fn decomposed_input() {
    let phrase = "w s\u{0301}rode\u{0328}";
    let input = format!("Termin: {phrase}");
    let r = parse_natural_date(&input, &now(), Weekday::Monday, UiLocale::Polish).unwrap();
    assert_eq!(r.spec.date, Date::new(2026, 10, 21).unwrap());
    assert_eq!(&input[r.range()], phrase);
    assert_eq!(r.start, 8);
}

#[test]
fn emoji_before_phrase() {
    let input = "🎂 urodziny 3 maja";
    let r = parse_natural_date(input, &now(), Weekday::Monday, UiLocale::Polish).unwrap();
    assert_eq!(r.start, utf8_offset(input, 12));
    assert_eq!(&input[r.range()], "3 maja");
}

#[test]
fn replacement_character() {
    // (The C++ row with a lone surrogate: a facade turns it into U+FFFD.)
    assert_eq!(when("\u{FFFD} jutro"), "2026-10-15");
    assert_eq!(matched("\u{FFFD} jutro"), "jutro");
}

#[test]
fn now_outside_the_supported_years() {
    // (The C++'s invalid QDateTime: a "now" in year 0 here.)
    let year0 = at(0, 6, 1, 10, 0, 0);
    assert_eq!(when_now("jutro", &year0), "null");
    assert!(find_natural_dates("jutro", &year0, Weekday::Monday, UiLocale::Polish).is_empty());
}

#[test]
fn find_all() {
    let input = "jutro o 9 i 20.10 wieczorem";
    let all = find(input);
    assert_eq!(all.len(), 2);
    assert_eq!(&input[all[0].range()], "jutro o 9");
    assert_eq!(all[0].spec.to_string(), "2026-10-15 09:00");
    assert_eq!(&input[all[1].range()], "20.10 wieczorem");
    assert_eq!(all[1].spec.to_string(), "2026-10-20 19:00");
    assert!(find("").is_empty());
}

#[test]
fn ranges_stay_apart() {
    let times = find("12:30 - 14:00");
    assert_eq!(times.len(), 2);
    assert_eq!(times[0].spec.time, make_time(12, 30));
    assert_eq!(times[1].spec.time, make_time(14, 0));
    let dates = find("15.10 - 20.10");
    assert_eq!(dates.len(), 2);
    assert_eq!(dates[0].spec.date, Date::new(2026, 10, 15).unwrap());
    assert_eq!(dates[1].spec.date, Date::new(2026, 10, 20).unwrap());
}
#[test]
fn strip_rows() {
    check_rows(
        &[
            ("Zadzwoń do mamy jutro o 18", "Zadzwoń do mamy"),
            ("jutro o 18 zadzwonić do mamy", "zadzwonić do mamy"),
            ("Kupić mleko na jutro", "Kupić mleko"),
            ("Spotkanie 15.10 w biurze", "Spotkanie w biurze"),
            ("Zadzwoń, jutro o 18, do mamy", "Zadzwoń do mamy"),
            ("Zadzwoń jutro.", "Zadzwoń."),
            ("jutro", ""),
            ("Finish the report by the 15th", "Finish the report"),
            ("Kupić mleko (jutro)", "Kupić mleko"),
            ("Kupić (jutro) mleko", "Kupić mleko"),
            ("Zadzwoń (w piątek o 18) do mamy", "Zadzwoń do mamy"),
            ("(jutro) Kupić mleko", "Kupić mleko"),
            ("Kupić mleko [jutro]", "Kupić mleko"),
            ("Kupić mleko „jutro”", "Kupić mleko"),
            ("Termin \"jutro\" mija", "Termin mija"),
            ("(jutro)", ""),
            ("Kupić mleko (jutro, 2 l)", "Kupić mleko (2 l)"),
            ("Zakupy (mleko) jutro", "Zakupy (mleko)"),
            ("jutro. Kupić mleko", "Kupić mleko"),
        ],
        strip,
    );
}
#[test]
fn strip_linear() {
    let start = std::time::Instant::now();
    let nd = |s: usize, l: usize| NaturalDate {
        spec: DateSpec::day(Date::new(2026, 10, 15).unwrap()),
        start: s,
        length: l,
    };
    let input = format!("{}x jutro", " ".repeat(50_000));
    assert_eq!(strip_natural_date(&input, &nd(input.len() - 5, 5)), "x");
    let commas = format!("a jutro{}b", " ,".repeat(25_000));
    assert_eq!(strip_natural_date(&commas, &nd(2, 5)), "a b");
    assert_eq!(strip_natural_date("abc", &nd(10, 5)), "abc"); // out of range is harmless
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn sie_and_maja() {
    assert_eq!(when("o 15 sie spotkamy"), "2026-10-14 15:00");
    assert_eq!(when("o 18 sie zobaczymy"), "2026-10-14 18:00");
    assert_eq!(when("jutro o 15 sie spotkamy"), "2026-10-15 15:00");
    assert_eq!(matched("jutro o 15 sie spotkamy"), "jutro o 15");
    assert_eq!(when("urodziny 15 sie"), "2027-08-15");
    assert_eq!(when("15 sie 2027"), "2027-08-15");
    assert_eq!(when("Pamiętaj o 15 sierpnia"), "2027-08-15");
    assert_eq!(when("Oni 5 mają wolne"), "null");
    assert_eq!(when("Jutro o 5 mają spotkanie"), "2026-10-15 05:00");
    assert_eq!(when("Pamiętaj o 5 maja"), "2027-05-05");
    assert_eq!(when("urodziny 3 maja"), "2027-05-03");
}
/// "ul. 3 Maja", "plac 1 Maja", "rondo 11 Listopada", "Straße des 17. Juni", "12 May Street": a
/// day and a month in a street's name are no date (a capture would lose a part of the address
/// and gain a due date months away). A real date next to such words stays one.
#[test]
fn street_names_are_no_dates() {
    check_rows(
        &[
            ("Odebrać paczkę z ul. 3 Maja 12", "null"),
            ("Spotkanie na placu 1 Maja", "null"),
            ("Dojechać na Rondo 11 Listopada", "null"),
            ("ulica 11 Listopada 5", "null"),
            ("ul 3-go Maja 7", "null"),
            ("os. 1 Maja, klatka B", "null"),
            ("Przesiadka: pl. 3 Maja", "null"),
            // The rest of the line is read as before.
            ("al. 3 Maja 5, jutro o 9", "2026-10-15 09:00"),
            ("ul. 3 Maja 12 w piątek o 18", "2026-10-16 18:00"),
            // Dates: no street word before the day,
            ("Urodziny Ani 3 maja", "2027-05-03"),
            ("Zażółć gęślą jaźń 11 listopada", "2026-11-11"),
            ("3 Maja", "2027-05-03"),
            // a date's preposition or a year,
            ("Plac od 1 maja zamknięty", "2027-05-01"),
            ("Remont ulicy 3 maja 2027", "2027-05-03"),
            // the end of a sentence, and words that only look like the abbreviations.
            ("Zamknięta ulica. 3 maja otwarcie", "2027-05-03"),
            ("Mecz PL 3 maja", "2027-05-03"),
            ("Call Al 3 May", "2027-05-03"),
        ],
        when,
    );
    assert_eq!(
        strip("ul. 3 Maja 12 w piątek o 18"),
        "ul. 3 Maja 12",
        "the address stays whole"
    );
    // German: the name's article stands between the street's word and the day.
    check_rows(
        &[
            ("Treffen Straße des 17. Juni 135", "null"),
            ("Demo am Platz des 18. März", "null"),
            ("Str. des 17. Juni, Ecke Bachstraße", "null"),
            ("Feier des 3. Oktober", "2027-10-03"),
            ("Straße bis 17. Juni gesperrt", "2027-06-17"),
        ],
        when_de,
    );
    // English: a house number and a street named after a month, the street's word capitalised.
    check_rows(
        &[
            ("Pick up the parcel from 12 May Street", "null"),
            ("Send flowers to 5 August Avenue", "null"),
            ("Viewing at 3 March Road, flat 2", "null"),
            ("Odebrać paczkę z ul. 3 Maja 12", "null"),
            ("Meet at 12 May Street at 5pm", "2026-10-14 17:00"),
            ("5 May road trip", "2027-05-05"),
            ("17 March St Patrick's parade", "2027-03-17"),
            ("Party on 4 July", "2027-07-04"),
        ],
        |s| when_at(s, &now(), Weekday::Monday, UiLocale::English),
    );
}
/// "Koniec roku szkolnego" is not 31 December, and the number after "wersji", "chapter" or
/// "Kapitel" is no day and month: such a line is a note, not a task with a date. The calendar's
/// periods and plain numeric dates are read as before.
#[test]
fn other_years_and_numbered_things_are_no_dates() {
    check_rows(
        &[
            ("Koniec roku szkolnego", "null"),
            ("Akademia na koniec roku szkolnego", "null"),
            ("do końca roku podatkowego", "null"),
            ("do końca miesiąca rozliczeniowego", "null"),
            ("koniec tygodnia roboczego", "null"),
            ("koniec roku", "2026-12-31"),
            ("do końca roku oddać raport", "2026-12-31"),
            ("koniec roku kalendarzowego", "2026-12-31"),
            ("koniec roku, szkolnego balu nie będzie", "2026-12-31"),
            ("Bug w wersji 2.11", "null"),
            ("ver. 2.11 gotowa", "null"),
            ("pkt 3.10 regulaminu", "null"),
            ("Przeczytać rozdział 3.10", "null"),
            ("Spotkanie 2.11", "2026-11-02"),
            // A date's preposition or a year: a date again.
            ("Wydać nową wersję do 15.11", "2026-11-15"),
            ("wersja 15.10.2026", "2026-10-15"),
            ("wersja z 15.10", "2026-10-15"),
        ],
        when,
    );
    check_rows(
        &[
            ("Read chapter 3.10", "null"),
            ("Release notes for version 2.11", "null"),
            ("end of the school year", "null"),
            ("Section 3.10 review tomorrow", "2026-10-15"),
            ("end of the year", "2026-12-31"),
            ("Meeting 2.11", "2026-11-02"),
        ],
        |s| when_at(s, &now(), Weekday::Monday, UiLocale::English),
    );
    check_rows(
        &[
            ("Lies Kapitel 3.10", "null"),
            ("Version 2.11 testen", "null"),
            ("Punkt 3.10 der Tagesordnung", "null"),
            ("Ende des Schuljahres", "null"),
            ("Abgabe bis Ende des Jahres", "2026-12-31"),
            ("Treffen 2.11", "2026-11-02"),
        ],
        when_de,
    );
}
#[test]
fn hour_with_daypart() {
    check_rows3(
        &[
            ("7 rano", "2026-10-15 07:00", "7 rano"),
            ("jutro 7 rano", "2026-10-15 07:00", "jutro 7 rano"),
            (
                "Pobudka jutro 6:30 rano",
                "2026-10-15 06:30",
                "jutro 6:30 rano",
            ),
            ("8 wieczorem", "2026-10-14 20:00", "8 wieczorem"),
            (
                "w piątek 9 wieczorem",
                "2026-10-16 21:00",
                "w piątek 9 wieczorem",
            ),
            ("3 po południu", "2026-10-14 15:00", "3 po południu"),
            ("11 w nocy", "2026-10-14 23:00", "11 w nocy"),
            (
                "tomorrow 7 in the morning",
                "2026-10-15 07:00",
                "tomorrow 7 in the morning",
            ),
            ("2 kg rano", "2026-10-15 08:00", "rano"),
            ("Jutro: 18:00", "2026-10-15 18:00", "Jutro: 18:00"),
            ("jutro - 18:00", "2026-10-15 18:00", "jutro - 18:00"),
            ("15.10 – 18:30", "2026-10-15 18:30", "15.10 – 18:30"),
            ("Fri - 6pm", "2026-10-16 18:00", "Fri - 6pm"),
        ],
        |s| (when(s), matched(s)),
    );
}
#[test]
fn following_night() {
    check_rows(
        &[
            ("dziś o północy", "2026-10-15 00:00"),
            ("jutro o północy", "2026-10-16 00:00"),
            ("w piątek o północy", "2026-10-17 00:00"),
            ("15.10 o północy", "2026-10-16 00:00"),
            ("tonight at midnight", "2026-10-15 00:00"),
            ("tomorrow at midnight", "2026-10-16 00:00"),
            ("dziś o 2 w nocy", "2026-10-15 02:00"),
            ("jutro o 12 w nocy", "2026-10-16 00:00"),
            ("wieczorem o północy", "2026-10-15 00:00"),
            ("this evening at midnight", "2026-10-15 00:00"),
            ("tonight at 0:00", "2026-10-15 00:00"),
            ("tonight at 1am", "2026-10-15 01:00"),
            ("jutro w nocy", "2026-10-15 22:00"),
            ("jutro o 11 w nocy", "2026-10-15 23:00"),
            ("jutro o 0:00", "2026-10-15 00:00"),
            ("o północy", "2026-10-15 00:00"),
            ("o 2 w nocy", "2026-10-15 02:00"),
            ("tonight at 12", "2026-10-15 00:00"),
            ("this evening at 12", "2026-10-15 00:00"),
            ("wieczorem o 12", "2026-10-15 00:00"),
            ("dziś wieczorem o 12", "2026-10-15 00:00"),
            ("12 wieczorem", "2026-10-15 00:00"),
            ("jutro wieczorem o 12", "2026-10-16 00:00"),
            ("tonight at 11", "2026-10-14 23:00"),
            ("tonight at 12pm", "2026-10-14 12:00"),
            ("po południu o 12", "2026-10-14 12:00"),
        ],
        when,
    );
}
/// "24:00" is the midnight that ends the day, as "o północy" is: with a named day the day after
/// it. A bare "o 24" is one only as the whole phrase or next to a day — in a sentence it is an
/// amount, as "o 25" is.
#[test]
fn twenty_four_is_the_midnight_that_ends_the_day() {
    check_rows(
        &[
            ("o 24:00", "2026-10-15 00:00"),
            ("24:00", "2026-10-15 00:00"),
            ("dziś o 24:00", "2026-10-15 00:00"),
            ("jutro o 24:00", "2026-10-16 00:00"),
            ("w piątek 24:00", "2026-10-17 00:00"),
            ("jutro o północy", "2026-10-16 00:00"),
            ("godz. 24", "2026-10-15 00:00"),
            ("o 24", "2026-10-15 00:00"),
            ("jutro o 24", "2026-10-16 00:00"),
            ("tomorrow at 24:00", "2026-10-16 00:00"),
            ("o 24:30", "null"),
            ("o 25:00", "null"),
            ("24:01", "null"),
            // (No midnight in the morning: "rano" alone is read, as before.)
            ("24 rano", "2026-10-15 08:00"),
            ("Cena wzrosła o 24.", "null"),
            ("Przesunąć o 24 i sprawdzić", "null"),
            ("Podwyżka o 24.00 zł", "null"),
        ],
        when,
    );
    assert_eq!(strip("Oddać raport jutro o 24:00"), "Oddać raport");
    assert_eq!(matched("Oddać raport jutro o 24:00"), "jutro o 24:00");
    check_rows(
        &[
            ("24 Uhr", "2026-10-15 00:00"),
            ("heute um 24 Uhr", "2026-10-15 00:00"),
            ("morgen um 24:00", "2026-10-16 00:00"),
            ("Der Preis stieg um 24.", "null"),
        ],
        when_de,
    );
}

#[test]
fn end_of_supported_range() {
    let last_day = at(9999, 12, 31, 10, 0, 0);
    let all = find_natural_dates(
        "jutro, za tydzień, za 2 godziny, w przyszłym roku, next friday",
        &last_day,
        Weekday::Monday,
        UiLocale::Polish,
    );
    for r in all {
        assert!(r.spec.date.year() <= 9999);
    }
    assert_eq!(when_now("jutro", &last_day), "null");
    assert_eq!(when_now("dziś", &last_day), "9999-12-31");
    assert_eq!(when_now("za 2 godziny", &last_day), "9999-12-31 12:00");
    assert_eq!(when_now("o północy", &last_day), "null");
}

#[test]
fn long_inputs_stay_fast() {
    let start = std::time::Instant::now();
    assert!(!find(&"15.10 ".repeat(20_000)).is_empty());
    assert!(find(&"o 9 x ".repeat(20_000)).is_empty());
    assert_eq!(find(&"jutro ".repeat(20_000)).len(), 1);
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

#[test]
fn long_whitespace_gaps() {
    let start = std::time::Instant::now();
    let gap = " ".repeat(40_000);
    let input = format!("jutro{gap}x o 18 w biurze");
    let all = find(&input);
    assert_eq!(all.len(), 2);
    assert_eq!(&input[all[0].range()], "jutro");
    assert_eq!(&input[all[1].range()], "o 18");
    assert_eq!(when(&format!("jutro{gap}18:00")), "2026-10-15 18:00");
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
#[test]
fn ordinals_before_nouns() {
    for input in [
        "Fix the 2nd bug",
        "Read the 3rd chapter",
        "the 21st century",
        "Meeting on the 3rd floor",
        "Zadanie 2-go stopnia",
        "Mieszkanie na 2-go piętrze",
    ] {
        assert_eq!(when(input), "null", "{input}");
    }
}
#[test]
fn day_of_month_phrases() {
    check_rows3(
        &[
            ("the 15th", "2026-10-15", "the 15th"),
            ("Pay rent on the 1st", "2026-11-01", "on the 1st"),
            ("Pay rent on the 1st.", "2026-11-01", "on the 1st"),
            ("Finish the report by the 15th", "2026-10-15", "by the 15th"),
            ("Keep it until the 20th", "2026-10-20", "until the 20th"),
            ("the 15th at 6pm", "2026-10-15 18:00", "the 15th at 6pm"),
            (
                "Call on the 20th and email Tom",
                "2026-10-20",
                "on the 20th",
            ),
            ("the 1st of every month", "2026-11-01", "the 1st"),
            ("Spotkanie 15-go w biurze", "2026-10-15", "15-go"),
            ("do 20-tego zapłacić czynsz", "2026-10-20", "do 20-tego"),
            ("czynsz do 20-tego", "2026-10-20", "do 20-tego"),
            ("20-go", "2026-10-20", "20-go"),
            (
                "Czynsz płatny do 10-go każdego miesiąca",
                "2026-11-10",
                "do 10-go",
            ),
            ("na 15-go mamy spotkanie", "2026-10-15", "na 15-go"),
            ("za dzień", "2026-10-15", "za dzień"),
            ("za tydzień", "2026-10-21", "za tydzień"),
            ("za rok", "2027-10-14", "za rok"),
            ("za godzinę", "2026-10-14 11:00", "za godzinę"),
            ("za minutę", "2026-10-14 10:01", "za minutę"),
            ("za kwadrans", "2026-10-14 10:15", "za kwadrans"),
            ("w ciągu tygodnia", "2026-10-21", "w ciągu tygodnia"),
            ("w ciągu godziny", "2026-10-14 11:00", "w ciągu godziny"),
            ("w ciągu kwadransa", "2026-10-14 10:15", "w ciągu kwadransa"),
            ("tydzień temu", "2026-10-07", "tydzień temu"),
            ("rok temu", "2025-10-14", "rok temu"),
            ("o 9h30", "2026-10-15 09:30", "o 9h30"),
            ("jutro o 18h15", "2026-10-15 18:15", "jutro o 18h15"),
            ("o 18h", "2026-10-14 18:00", "o 18h"),
        ],
        |s| (when(s), matched(s)),
    );
}
#[test]
fn genitive_unit_after_za() {
    for input in [
        "za dnia",
        "Wrócę do domu za dnia",
        "za tygodnia",
        "za roku",
        "za godziny",
        "za minuty",
        "o 9h3",
        "o 9h305",
    ] {
        assert_eq!(when(input), "null", "{input}");
    }
}
#[test]
fn never_inside_protected_spans() {
    for input in [
        "Przeczytać https://blog.example.com/2026/10/15/wpis",
        "Read https://news.com/tomorrow-show later",
        "Obejrzeć https://yt.com/watch?v=abc&t=1:30",
        "www.example.com/2026/10/15",
        "Notatka do [[2026-10-15]]",
        "Zobacz [[Spotkanie w piątek]]",
        "Zobacz ![[2026-10-15]]",
        "Link [jutro](https://x.pl/2026-10-15)",
        "Kod `o 9`",
        "Mail jan.jutro@x.pl",
        "Tag #jutro",
        "Tag #2026-10-15",
        "Tag #[[w piątek]]",
        "Zadanie 📅 2026-10-15",
        "Zadanie ⏰ 2026-10-15 09:00",
        "Zadanie ⏰! 2026-10-15 06:30",
        "Zadanie (@2026-10-15 09:00)",
        "Podlać kwiaty 🔁 co tydzień w sobotę",
        "Czynsz 🔁 every month on the 15th",
        "Trening 🔁 every week on Monday, Friday when done",
        "Raport 🔁 co 2 tygodnie we wtorek i czwartek",
        "SCHEDULED: <2026-10-15 Thu 10:00 .+1w>",
        "DEADLINE: <2026-10-20 Tue>",
        "Zadanie [2026-10-15 Thu]",
        "termin:: 2026-10-15",
        "  - status:: do zrobienia jutro",
    ] {
        assert_eq!(when(input), "null", "{input}");
    }
}
#[test]
fn next_to_protected_spans() {
    check_rows3(
        &[
            (
                "Przeczytać https://blog.example.com/2026/10/15/wpis jutro",
                "Przeczytać https://blog.example.com/2026/10/15/wpis",
                "jutro",
            ),
            (
                "Sprawdź https://x.pl/a?d=15.10 jutro o 9",
                "Sprawdź https://x.pl/a?d=15.10",
                "jutro o 9",
            ),
            ("[[Projekty/Dom]] w piątek", "[[Projekty/Dom]]", "w piątek"),
            (
                "Zobacz [[Spotkanie w piątek]] jutro",
                "Zobacz [[Spotkanie w piątek]]",
                "jutro",
            ),
            ("Kod `o 9` jutro", "Kod `o 9`", "jutro"),
            ("((abc123)) jutro", "((abc123))", "jutro"),
            ("#praca jutro o 9", "#praca", "jutro o 9"),
            (
                "Zadanie 📅 2026-10-15 przypomnij jutro",
                "Zadanie 📅 2026-10-15 przypomnij",
                "jutro",
            ),
            (
                "Zadanie 🔁 every week on Monday jutro",
                "Zadanie 🔁 every week on Monday",
                "jutro",
            ),
            (
                "Kupić mleko 🔁 co tydzień jutro o 9",
                "Kupić mleko 🔁 co tydzień",
                "jutro o 9",
            ),
            (
                "Czynsz 🔁 co miesiąc 15. do jutra",
                "Czynsz 🔁 co miesiąc 15.",
                "do jutra",
            ),
            (
                "Basen 🔁 co tydzień w piątek, jutro",
                "Basen 🔁 co tydzień w piątek",
                "jutro",
            ),
            (
                "Basen 🔁 co tydzień w piątek 📅 2026-10-16 jutro",
                "Basen 🔁 co tydzień w piątek 📅 2026-10-16",
                "jutro",
            ),
            ("🔁 jutro", "🔁", "jutro"),
            (
                "termin:: 2026-10-15\nzadzwonić jutro",
                "termin:: 2026-10-15\nzadzwonić",
                "jutro",
            ),
            ("Raport [2026-10-15]", "Raport", "2026-10-15"),
        ],
        |s| (strip(s), matched(s)),
    );
}
#[test]
fn date_right_after_url() {
    assert_eq!(when("https://x.pl 15.10"), "2026-10-15");
}

#[test]
fn protected_spans_stay_linear() {
    let start = std::time::Instant::now();
    assert_eq!(find(&format!("{} jutro", "[[".repeat(20_000))).len(), 1);
    assert_eq!(find(&format!("{} jutro", "[a".repeat(20_000))).len(), 1);
    assert_eq!(find(&"`a".repeat(20_000)).len(), 0);
    assert_eq!(find(&format!("{} jutro", "a@".repeat(20_000))).len(), 1);
    assert_eq!(find(&format!("{} jutro", "a".repeat(40_000))).len(), 1);
    assert_eq!(find(&format!("{} jutro", "#a ".repeat(20_000))).len(), 1);
    assert_eq!(find(&format!("{} jutro", "🔁 ".repeat(20_000))).len(), 1);
    assert_eq!(find(&format!("🔁 a{} jutro", " a".repeat(30_000))).len(), 1);
    assert_eq!(find(&"🔁 co tydzień w piątek ".repeat(5_000)).len(), 0);
    // An unclosed "<" protects nothing: every ISO date is found (the last one merged with "jutro").
    assert_eq!(
        find(&format!("{}jutro", "<2026-10-15 ".repeat(10_000))).len(),
        10_000
    );
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}
#[test]
fn protected_mask_rows() {
    let rows: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "url",
            "Czytaj https://blog.pl/2026/10/15/wpis teraz".to_string(),
            vec!["https://blog.pl/2026/10/15/wpis"],
        ),
        (
            "url case",
            "HTTPS://Example.com/Jutro".to_string(),
            vec!["https://example.com/jutro"],
        ),
        (
            "mailto",
            "mailto:jan@x.pl".to_string(),
            vec!["mailto:jan@x.pl"],
        ),
        (
            "www",
            "www.zażółć.pl/2026/10/15 i dalej".to_string(),
            vec!["www.zazolc.pl/2026/10/15"],
        ),
        (
            "wiki",
            "Zobacz [[Spotkanie w piątek]] dziś".to_string(),
            vec!["[[spotkanie w piatek]]"],
        ),
        (
            "embed",
            "Osadź ![[Notatka#^abc123]]".to_string(),
            vec!["![[notatka#^abc123]]"],
        ),
        (
            "md links",
            "Link [jutro](https://x.pl/a) i ![img](a.png)".to_string(),
            vec!["[jutro](https://x.pl/a)", "![img](a.png)"],
        ),
        (
            "code",
            "Kod `o 9` i `jutro`".to_string(),
            vec!["`o 9`", "`jutro`"],
        ),
        (
            "tags",
            "#praca i #Łódź/2026-10 oraz (#jutro)".to_string(),
            vec!["#praca", "#lodz/2026-10", "#jutro"],
        ),
        (
            "tag link",
            "#[[w piątek]]".to_string(),
            vec!["[[w piatek]]"],
        ),
        (
            "email",
            "Napisz do jan.jutro@firma.pl.".to_string(),
            vec!["jan.jutro@firma.pl"],
        ),
        (
            "task tokens",
            "Zadanie 📅 2026-10-15 i ⏳ 2026-10-16".to_string(),
            vec!["📅 2026-10-15", "⏳ 2026-10-16"],
        ),
        (
            "alarm",
            "Budzik ⏰! 2026-10-15 06:30 rano".to_string(),
            vec!["⏰! 2026-10-15 06:30"],
        ),
        (
            "variation selector",
            "Budzik \u{23F0}\u{FE0F} 2026-10-15T06:30".to_string(),
            vec!["⏰ 2026-10-15t06:30"],
        ),
        (
            "reminder plugin",
            "Plugin (@2026-10-15 09:00)".to_string(),
            vec!["(@2026-10-15 09:00)"],
        ),
        (
            "recurrence",
            "Basen 🔁 co tydzień w piątek, jutro o 9".to_string(),
            vec!["🔁 co tydzien w piatek,"],
        ),
        (
            "recurrence until next token",
            "Raport 🔁 every 2 weeks on Monday when done 📅 2026-10-19".to_string(),
            vec!["🔁 every 2 weeks on monday when done", "📅 2026-10-19"],
        ),
        (
            "recurrence until line end",
            "🔁 co miesiąc ostatniego\njutro".to_string(),
            vec!["🔁 co miesiac ostatniego"],
        ),
        (
            "recurrence without rule",
            "🔁 jutro".to_string(),
            vec!["🔁"],
        ),
        (
            "logseq planning",
            "SCHEDULED: <2026-10-15 Thu 10:00 .+1w>\nDEADLINE: <2026-10-20 Tue>".to_string(),
            vec!["<2026-10-15 thu 10:00 .+1w>", "<2026-10-20 tue>"],
        ),
        (
            "org inactive timestamp",
            "Utworzono [2026-10-14 Wed 09:12]".to_string(),
            vec!["[2026-10-14 wed 09:12]"],
        ),
        (
            "properties",
            "Spotkanie\ntermin:: 2026-10-15\n  - Status:: jutro\nkoniec".to_string(),
            vec!["termin:: 2026-10-15", "  - status:: jutro"],
        ),
        (
            "property crlf",
            "id:: 6a1f\r\njutro".to_string(),
            vec!["id:: 6a1f"],
        ),
        (
            "empty property",
            "termin::\njutro".to_string(),
            vec!["termin::"],
        ),
        ("nothing: empty", "".to_string(), vec![]),
    ];
    for (name, input, spans) in rows {
        assert_eq!(protected_spans(&input), spans, "{name}");
    }
    for input in [
        "Zadzwoń jutro o 18",
        "issue#12 and #1 or # heading",
        "a@b and x@y. too",
        "[niezamknięty link",
        "`niezamknięty kod",
        "[[niezamknięty wiki",
        "cena 5 zł @ sklep",
        "📅 bez daty",
        "Notatka: jutro",
        "std::sort jutro",
        "<15.10 jutro>",
        "[2026 jutro]",
        "a::b jutro",
        &"key::".repeat(3),
    ] {
        let input: &str = input;
        assert!(protected_spans(input).is_empty(), "{input}");
    }
}
#[test]
fn protected_mask_linear() {
    let start = std::time::Instant::now();
    let inputs = [
        "[[".repeat(30_000),
        "[a".repeat(30_000),
        "`a".repeat(30_000),
        "a@".repeat(30_000),
        format!("a@{}b", ".".repeat(60_000)),
        format!("{}@x", "a.".repeat(30_000)),
        format!("#{}", "1".repeat(60_000)),
        "#1 ".repeat(20_000),
        "http:".repeat(12_000),
        "🔁 a".repeat(20_000),
        format!("🔁{}", " a".repeat(40_000)),
        "<2026-10-15 ".repeat(10_000),
        "[2026-10-15 ".repeat(10_000),
        "a:: ".repeat(20_000),
        "\na::".repeat(20_000),
    ];
    for s in &inputs {
        protected_mask(s);
    }
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}
