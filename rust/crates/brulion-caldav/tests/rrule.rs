//! iCalendar recurrence rules in full: parsing and formatting, and the expansion of every example
//! of RFC 5545 §3.8.5.3, rules that never match or never end (hostile feeds), windows far from the
//! start, COUNT and UNTIL (`tst_caldav_rrule`).

use std::time::Instant;

use brulion_caldav::rrule::{ExpandLimits, NaiveDateTime, expand_rrule, format_rrule, parse_rrule};
use jiff::civil::{Date, Time};
use proptest::prelude::*;

fn at(text: &str) -> NaiveDateTime {
    let date = Date::new(
        text[..4].parse().unwrap(),
        text[4..6].parse().unwrap(),
        text[6..8].parse().unwrap(),
    )
    .unwrap();
    let mut time = Time::midnight();
    if text.len() >= 13 {
        time = Time::new(
            text[9..11].parse().unwrap(),
            text[11..13].parse().unwrap(),
            0,
            0,
        )
        .unwrap();
    }
    NaiveDateTime { date, time }
}

fn format(list: &[NaiveDateTime], with_time: bool) -> String {
    list.iter()
        .map(|t| {
            let day = format!(
                "{:04}{:02}{:02}",
                t.date.year(),
                t.date.month(),
                t.date.day()
            );
            if with_time {
                format!("{day}T{:02}{:02}", t.time.hour(), t.time.minute())
            } else {
                day
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn parse() {
    let rows = [
        ("daily", "FREQ=DAILY", "FREQ=DAILY"),
        (
            "lower case, spaces",
            " freq=weekly; byday=mo,fr ;interval=2",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR",
        ),
        (
            "ordinals",
            "FREQ=MONTHLY;BYDAY=-1FR,+2TU",
            "FREQ=MONTHLY;BYDAY=-1FR,2TU",
        ),
        (
            "until utc",
            "FREQ=DAILY;UNTIL=19971224T000000Z",
            "FREQ=DAILY;UNTIL=19971224T000000Z",
        ),
        (
            "until date",
            "FREQ=YEARLY;UNTIL=20301231",
            "FREQ=YEARLY;UNTIL=20301231",
        ),
        (
            "everything",
            "FREQ=YEARLY;COUNT=3;BYMONTH=3;BYDAY=TH;BYSETPOS=1;WKST=SU;X-FOO=1",
            "FREQ=YEARLY;COUNT=3;BYDAY=TH;BYMONTH=3;BYSETPOS=1;WKST=SU",
        ),
    ];
    for (name, text, formatted) in rows {
        let rule = parse_rrule(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(format_rrule(&rule), formatted, "{name}");
        assert_eq!(parse_rrule(&format_rrule(&rule)), Ok(rule), "{name}");
    }
}

#[test]
fn refused() {
    let rows = [
        ("empty", ""),
        ("no freq", "INTERVAL=2"),
        ("unknown freq", "FREQ=FORTNIGHTLY"),
        ("interval 0", "FREQ=DAILY;INTERVAL=0"),
        ("bad day", "FREQ=WEEKLY;BYDAY=PN"),
        ("ordinal 0", "FREQ=MONTHLY;BYDAY=0MO"),
        ("month 13", "FREQ=YEARLY;BYMONTH=13"),
        ("monthday 0", "FREQ=MONTHLY;BYMONTHDAY=0"),
        ("bad until", "FREQ=DAILY;UNTIL=jutro"),
        ("no equals", "FREQ=DAILY;COUNT"),
        ("polish garbage", "FREQ=CODZIENNIE;ŻÓŁW=1"),
    ];
    for (name, text) in rows {
        let error = parse_rrule(text).expect_err(name);
        assert!(!error.is_empty(), "{name}");
    }
}

#[test]
fn rfc_examples() {
    let rows = [
        (
            "daily count",
            "19970902T0900",
            "FREQ=DAILY;COUNT=10",
            "",
            "20000101",
            10,
            "19970902,19970903,19970904,19970905,19970906,19970907,19970908,19970909,19970910,19970911",
            10,
        ),
        (
            "daily until",
            "19970902T0900",
            "FREQ=DAILY",
            "19971223T1900",
            "20000101",
            2,
            "19970902,19970903",
            113,
        ),
        (
            "every other day",
            "19970902T0900",
            "FREQ=DAILY;INTERVAL=2",
            "",
            "19970913",
            6,
            "19970902,19970904,19970906,19970908,19970910,19970912",
            6,
        ),
        (
            "every 10 days",
            "19970902T0900",
            "FREQ=DAILY;INTERVAL=10;COUNT=5",
            "",
            "20000101",
            5,
            "19970902,19970912,19970922,19971002,19971012",
            5,
        ),
        (
            "january yearly",
            "19980101T0900",
            "FREQ=YEARLY;BYMONTH=1;BYDAY=SU,MO,TU,WE,TH,FR,SA",
            "20000131T0900",
            "20010101",
            3,
            "19980101,19980102,19980103",
            93,
        ),
        (
            "january daily",
            "19980101T0900",
            "FREQ=DAILY;BYMONTH=1",
            "20000131T0900",
            "20010101",
            2,
            "19980101,19980102",
            93,
        ),
        (
            "weekly count",
            "19970902T0900",
            "FREQ=WEEKLY;COUNT=10",
            "",
            "20000101",
            10,
            "19970902,19970909,19970916,19970923,19970930,19971007,19971014,19971021,19971028,19971104",
            10,
        ),
        (
            "weekly tu th until",
            "19970902T0900",
            "FREQ=WEEKLY;WKST=SU;BYDAY=TU,TH",
            "19971007T0000",
            "20000101",
            10,
            "19970902,19970904,19970909,19970911,19970916,19970918,19970923,19970925,19970930,19971002",
            10,
        ),
        (
            "every other week mo we fr",
            "19970901T0900",
            "FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=MO,WE,FR",
            "19971224T0000",
            "20000101",
            6,
            "19970901,19970903,19970905,19970915,19970917,19970919",
            25,
        ),
        (
            "every other week tu th count",
            "19970902T0900",
            "FREQ=WEEKLY;INTERVAL=2;COUNT=8;WKST=SU;BYDAY=TU,TH",
            "",
            "20000101",
            8,
            "19970902,19970904,19970916,19970918,19970930,19971002,19971014,19971016",
            8,
        ),
        (
            "first friday",
            "19970905T0900",
            "FREQ=MONTHLY;COUNT=10;BYDAY=1FR",
            "",
            "20000101",
            10,
            "19970905,19971003,19971107,19971205,19980102,19980206,19980306,19980403,19980501,19980605",
            10,
        ),
        (
            "first and last sunday",
            "19970907T0900",
            "FREQ=MONTHLY;INTERVAL=2;COUNT=10;BYDAY=1SU,-1SU",
            "",
            "20000101",
            10,
            "19970907,19970928,19971102,19971130,19980104,19980125,19980301,19980329,19980503,19980531",
            10,
        ),
        (
            "second to last monday",
            "19970922T0900",
            "FREQ=MONTHLY;COUNT=6;BYDAY=-2MO",
            "",
            "20000101",
            6,
            "19970922,19971020,19971117,19971222,19980119,19980216",
            6,
        ),
        (
            "third to last day",
            "19970928T0900",
            "FREQ=MONTHLY;BYMONTHDAY=-3",
            "",
            "19980301",
            6,
            "19970928,19971029,19971128,19971229,19980129,19980226",
            6,
        ),
        (
            "2nd and 15th",
            "19970902T0900",
            "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=2,15",
            "",
            "20000101",
            10,
            "19970902,19970915,19971002,19971015,19971102,19971115,19971202,19971215,19980102,19980115",
            10,
        ),
        (
            "first and last day",
            "19970930T0900",
            "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=1,-1",
            "",
            "20000101",
            10,
            "19970930,19971001,19971031,19971101,19971130,19971201,19971231,19980101,19980131,19980201",
            10,
        ),
        (
            "every 18 months",
            "19970910T0900",
            "FREQ=MONTHLY;INTERVAL=18;COUNT=10;BYMONTHDAY=10,11,12,13,14,15",
            "",
            "20010101",
            10,
            "19970910,19970911,19970912,19970913,19970914,19970915,19990310,19990311,19990312,19990313",
            10,
        ),
        (
            "every tuesday every other month",
            "19970902T0900",
            "FREQ=MONTHLY;INTERVAL=2;BYDAY=TU",
            "",
            "19980101",
            6,
            "19970902,19970909,19970916,19970923,19970930,19971104",
            9,
        ),
        (
            "june and july",
            "19970610T0900",
            "FREQ=YEARLY;COUNT=10;BYMONTH=6,7",
            "",
            "20100101",
            10,
            "19970610,19970710,19980610,19980710,19990610,19990710,20000610,20000710,20010610,20010710",
            10,
        ),
        (
            "every other year jan feb mar",
            "19970310T0900",
            "FREQ=YEARLY;INTERVAL=2;COUNT=10;BYMONTH=1,2,3",
            "",
            "20100101",
            10,
            "19970310,19990110,19990210,19990310,20010110,20010210,20010310,20030110,20030210,20030310",
            10,
        ),
        (
            "year days",
            "19970101T0900",
            "FREQ=YEARLY;INTERVAL=3;COUNT=10;BYYEARDAY=1,100,200",
            "",
            "20100101",
            10,
            "19970101,19970410,19970719,20000101,20000409,20000718,20030101,20030410,20030719,20060101",
            10,
        ),
        (
            "20th monday",
            "19970519T0900",
            "FREQ=YEARLY;BYDAY=20MO",
            "",
            "20000101",
            3,
            "19970519,19980518,19990517",
            3,
        ),
        (
            "week 20 monday",
            "19970512T0900",
            "FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO",
            "",
            "20000101",
            3,
            "19970512,19980511,19990517",
            3,
        ),
        (
            "thursdays in march",
            "19970313T0900",
            "FREQ=YEARLY;BYMONTH=3;BYDAY=TH",
            "",
            "20000101",
            11,
            "19970313,19970320,19970327,19980305,19980312,19980319,19980326,19990304,19990311,19990318,19990325",
            11,
        ),
        (
            "thursdays in summer",
            "19970605T0900",
            "FREQ=YEARLY;BYDAY=TH;BYMONTH=6,7,8",
            "",
            "19980101",
            4,
            "19970605,19970612,19970619,19970626",
            13,
        ),
        // DTSTART is no Friday the 13th but always counts (RFC 5545 excludes it with an EXDATE).
        (
            "friday 13th",
            "19970902T0900",
            "FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13",
            "",
            "20001101",
            6,
            "19970902,19980213,19980313,19981113,19990813,20001013",
            6,
        ),
        (
            "saturday after first sunday",
            "19970913T0900",
            "FREQ=MONTHLY;BYDAY=SA;BYMONTHDAY=7,8,9,10,11,12,13",
            "",
            "19980401",
            7,
            "19970913,19971011,19971108,19971213,19980110,19980207,19980307",
            7,
        ),
        (
            "election day",
            "19961105T0900",
            "FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=TU;BYMONTHDAY=2,3,4,5,6,7,8",
            "",
            "20050101",
            3,
            "19961105,20001107,20041102",
            3,
        ),
        (
            "third tu we th",
            "19970904T0900",
            "FREQ=MONTHLY;COUNT=3;BYDAY=TU,WE,TH;BYSETPOS=3",
            "",
            "20000101",
            3,
            "19970904,19971007,19971106",
            3,
        ),
        (
            "second to last weekday",
            "19970929T0900",
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2",
            "",
            "19980401",
            7,
            "19970929,19971030,19971127,19971230,19980129,19980226,19980330",
            7,
        ),
        (
            "wkst monday",
            "19970805T0900",
            "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO",
            "",
            "20000101",
            4,
            "19970805,19970810,19970819,19970824",
            4,
        ),
        (
            "wkst sunday",
            "19970805T0900",
            "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU",
            "",
            "20000101",
            4,
            "19970805,19970817,19970819,19970831",
            4,
        ),
        (
            "no 30th of february",
            "20070115T0900",
            "FREQ=MONTHLY;BYMONTHDAY=15,30;COUNT=5",
            "",
            "20100101",
            5,
            "20070115,20070130,20070215,20070315,20070330",
            5,
        ),
        (
            "leap day yearly",
            "20240229T0900",
            "FREQ=YEARLY;COUNT=3",
            "",
            "21000101",
            3,
            "20240229,20280229,20320229",
            3,
        ),
    ];
    for (name, dtstart, rule, until, to, first, expected, total) in rows {
        let rule = parse_rrule(rule).unwrap_or_else(|e| panic!("{name}: {e}"));
        let start = at(dtstart);
        let until = (!until.is_empty()).then(|| at(until));
        let (list, truncated) = expand_rrule(
            &rule,
            &start,
            false,
            &start,
            &at(to),
            until.as_ref(),
            &ExpandLimits::default(),
        );
        assert!(!truncated, "{name}");
        let head: Vec<NaiveDateTime> = list.iter().take(first).copied().collect();
        assert_eq!(format(&head, false), expected, "{name}");
        if total >= 0 {
            assert_eq!(list.len() as i64, total, "{name}");
        }
        for t in &list {
            assert_eq!(t.time, start.time, "{name}");
        }
    }
}

#[test]
fn hostile_rules_end() {
    // A rule no date ever matches: only DTSTART, and quickly.
    let timer = Instant::now();
    let never = parse_rrule("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30").unwrap();
    let start = at("20260101T1000");
    let (list, _) = expand_rrule(
        &never,
        &start,
        false,
        &start,
        &at("99991231"),
        None,
        &ExpandLimits::default(),
    );
    assert_eq!(list.len(), 1);
    // Every second for a year: cut at the limit of results.
    let every_second = parse_rrule("FREQ=SECONDLY").unwrap();
    let limits = ExpandLimits {
        max_occurrences: 500,
        ..ExpandLimits::default()
    };
    let (list, truncated) = expand_rrule(
        &every_second,
        &start,
        false,
        &start,
        &at("20270101"),
        None,
        &limits,
    );
    assert_eq!(list.len(), 500);
    assert!(truncated);
    assert_eq!(list.last().copied(), start.add_secs(499));
    // A huge interval goes beyond year 9999 and stops.
    let huge = parse_rrule("FREQ=DAILY;INTERVAL=1000000").unwrap();
    let (list, _) = expand_rrule(
        &huge,
        &start,
        false,
        &start,
        &at("99991231"),
        None,
        &ExpandLimits::default(),
    );
    // a million days is 2738 years: 2026, 4764, 7502 — then beyond 9999
    assert_eq!(list.len(), 3);
    assert!(timer.elapsed().as_millis() < 5000);
}

#[test]
fn window_far_from_start() {
    // A daily stand-up since 1990, shown in November 2026: only the window is computed.
    let daily = parse_rrule("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR").unwrap();
    let start = at("19900102T0930");
    let limits = ExpandLimits {
        // the weeks before November 2026 are skipped, not walked
        max_periods: 50,
        ..ExpandLimits::default()
    };
    let (list, truncated) = expand_rrule(
        &daily,
        &start,
        false,
        &at("20261116"),
        &at("20261123"),
        None,
        &limits,
    );
    assert!(!truncated);
    assert_eq!(
        format(&list, true),
        "20261116T0930,20261117T0930,20261118T0930,20261119T0930,20261120T0930"
    );
}

fn expand_all(
    rule: &str,
    start: &NaiveDateTime,
    from: &NaiveDateTime,
    to: &NaiveDateTime,
) -> Vec<NaiveDateTime> {
    let rule = parse_rrule(rule).unwrap();
    expand_rrule(
        &rule,
        start,
        false,
        from,
        to,
        None,
        &ExpandLimits::default(),
    )
    .0
}

#[test]
fn count_counts_from_start() {
    // COUNT=5 of a weekly series: a window after the fifth week shows nothing.
    let start = at("20261102T1800");
    assert_eq!(
        expand_all(
            "FREQ=WEEKLY;COUNT=5",
            &start,
            &at("20261201"),
            &at("20270101")
        )
        .len(),
        0
    );
    assert_eq!(
        format(
            &expand_all(
                "FREQ=WEEKLY;COUNT=5",
                &start,
                &at("20261125"),
                &at("20270101")
            ),
            true
        ),
        "20261130T1800"
    );
    // Hourly with BYHOUR at a fixed minute, and minutes of a day.
    let nine = at("19970902T0900");
    assert_eq!(
        expand_all(
            "FREQ=DAILY;BYHOUR=9,10,11,12,13,14,15,16;BYMINUTE=0,20,40",
            &nine,
            &nine,
            &at("19970903")
        )
        .len(),
        24
    );
    assert_eq!(
        format(
            &expand_all(
                "FREQ=MINUTELY;INTERVAL=15;COUNT=6",
                &nine,
                &nine,
                &at("19970903")
            ),
            true
        ),
        "19970902T0900,19970902T0915,19970902T0930,19970902T0945,19970902T1000,19970902T1015"
    );
    assert_eq!(
        format(
            &expand_all(
                "FREQ=MINUTELY;INTERVAL=90;COUNT=4",
                &nine,
                &nine,
                &at("19970903")
            ),
            true
        ),
        "19970902T0900,19970902T1030,19970902T1200,19970902T1330"
    );
    assert_eq!(
        format(
            &expand_all("FREQ=HOURLY;INTERVAL=3", &nine, &nine, &at("19970902T1700")),
            true
        ),
        "19970902T0900,19970902T1200,19970902T1500"
    );
}

#[test]
fn all_day_series() {
    // An all-day series ignores times; an hourly all-day rule is one a day.
    let rule = parse_rrule("FREQ=HOURLY;BYHOUR=8,12").unwrap();
    let start = NaiveDateTime::midnight(Date::new(2026, 11, 20).unwrap());
    let (list, _) = expand_rrule(
        &rule,
        &start,
        true,
        &start,
        &at("20261123"),
        None,
        &ExpandLimits::default(),
    );
    assert_eq!(
        format(&list, true),
        "20261120T0000,20261121T0000,20261122T0000"
    );
    // The last day of every month (BYMONTHDAY=-1), from a 31st.
    let last = parse_rrule("FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=4").unwrap();
    let jan31 = NaiveDateTime::midnight(Date::new(2026, 1, 31).unwrap());
    let (list, _) = expand_rrule(
        &last,
        &jan31,
        true,
        &jan31,
        &at("20270101"),
        None,
        &ExpandLimits::default(),
    );
    assert_eq!(format(&list, false), "20260131,20260228,20260331,20260430");
}

#[test]
fn a_week_start_of_the_year_one_and_the_end_of_9999_do_not_panic() {
    // The first week of BYWEEKNO in year 9999 looks at the next year's: no date of year 10000.
    let rule = parse_rrule("FREQ=YEARLY;BYWEEKNO=-1;BYDAY=MO").unwrap();
    let start = NaiveDateTime::midnight(Date::new(9998, 12, 20).unwrap());
    let _ = expand_rrule(
        &rule,
        &start,
        true,
        &start,
        &NaiveDateTime::midnight(Date::new(9999, 12, 31).unwrap()),
        None,
        &ExpandLimits::default(),
    );
    let early = parse_rrule("FREQ=WEEKLY;BYDAY=MO").unwrap();
    let first = NaiveDateTime::midnight(Date::new(1, 1, 1).unwrap());
    let (list, _) = expand_rrule(
        &early,
        &first,
        true,
        &first,
        &NaiveDateTime::midnight(Date::new(1, 3, 1).unwrap()),
        None,
        &ExpandLimits::default(),
    );
    assert!(!list.is_empty());
}

proptest! {
    /// Garbage never panics the parser, and what parses formats back to the same rule.
    #[test]
    fn parser_on_garbage(text in "\\PC{0,60}") {
        if let Ok(rule) = parse_rrule(&text) {
            prop_assert_eq!(parse_rrule(&format_rrule(&rule)), Ok(rule));
        }
    }

    #[test]
    fn parser_on_rule_like_text(text in "(FREQ=(DAILY|WEEKLY|MONTHLY|YEARLY|HOURLY);)?([A-Z]{3,10}=[-+0-9A-Z,]{0,12};?){0,5}") {
        if let Ok(rule) = parse_rrule(&text) {
            prop_assert_eq!(parse_rrule(&format_rrule(&rule)), Ok(rule));
        }
    }

    /// Whatever the rule, an expansion is sorted, inside its window and bounded.
    #[test]
    fn expansion_is_sorted_and_bounded(
        freq in prop::sample::select(vec!["DAILY", "WEEKLY", "MONTHLY", "YEARLY"]),
        interval in 1..5u32,
        by in prop::sample::select(vec!["", ";BYDAY=MO,FR", ";BYMONTHDAY=1,-1", ";BYMONTH=2,3", ";BYSETPOS=1;BYDAY=MO,TU"]),
    ) {
        let rule = parse_rrule(&format!("FREQ={freq};INTERVAL={interval}{by}")).unwrap();
        let start = at("20260101T0900");
        let from = at("20260301");
        let to = at("20280101");
        let (list, _) = expand_rrule(&rule, &start, false, &from, &to, None, &ExpandLimits::default());
        prop_assert!(list.len() <= 2000);
        prop_assert!(list.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(list.iter().all(|t| *t >= from && *t < to));
    }
}
