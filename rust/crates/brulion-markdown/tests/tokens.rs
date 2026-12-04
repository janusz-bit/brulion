//! Port of `tests/core/markdown/tst_markdown_tokens.cpp`: metadata tokens, task markers, masking
//! and line helpers. Carries: constants, everyDateSignifier, optionalTime, emojiVariants,
//! invalidDatesAndTimes, valueRange, reminders, compatReminders, recurrenceText,
//! recurrencePolishAndRaw, recurrenceStops, priorities, obsidianTasksIds, planning,
//! plainTextIsFast, logseqTimestamp, blockIds, removeRanges, stripTokens (+ _data),
//! reminderChipLabel (+ _data), formatReminder, hostileInputDoesNotHang, taskStatuses,
//! replacementMarkers, matchMarkers, maskCodeSpans, maskLeavesUnmatched, maskComments,
//! maskPairsRuns, maskIsLinear, fences, docComments (+ _data), indentation, safeDecode.
//!
//! Left for the properties port (`properties.h`): topLevelCommas, refNames, propertyValues,
//! propertyLines, frontmatterConversion, namesFromValues.
//!
//! Masking writes one space per byte (the C++: per UTF-16 unit): rows with masked non-ASCII
//! characters expect the byte count of spaces.

use std::time::{Duration, Instant};

use brulion_dates::{DateSpec, UiLocale, parse_date_spec};
use brulion_markdown::lines::{
    MaskOptions, blank_out, chars_for_columns, columns_of, doc_comment_ranges, fence_open,
    indent_of, is_blank, is_fence_close, mask_inline, mask_inline_code, mask_ranges, safe_decode,
};
use brulion_markdown::tokens::{self, remove_ranges};
use brulion_markdown::{
    Priority, TaskMarkerKind, TaskStatus, Token, TokenKind, block_id_at_end, checkbox_char_for,
    find_tokens, format_reminder_token, is_valid_block_id, keyword_for, match_task_marker,
    parse_logseq_timestamp, recurrence_of, reminder_chip_label, standalone_block_id, status_char,
    status_from_checkbox, status_from_keyword, strip_tokens,
};
use brulion_text::split_lines;
use brulion_text_offsets::utf8_offset;
use jiff::civil::{Date, Time, date, time};

fn kind_name(k: TokenKind) -> &'static str {
    match k {
        TokenKind::Due => "due",
        TokenKind::Scheduled => "scheduled",
        TokenKind::Start => "start",
        TokenKind::Created => "created",
        TokenKind::Done => "done",
        TokenKind::Cancelled => "cancelled",
        TokenKind::Recurrence => "recurrence",
        TokenKind::Priority => "priority",
        TokenKind::Reminder => "reminder",
        TokenKind::ReminderCompat => "reminderCompat",
        TokenKind::TaskId => "taskId",
        TokenKind::DependsOn => "dependsOn",
        TokenKind::OnCompletion => "onCompletion",
        TokenKind::LogseqPriority => "logseqPriority",
        TokenKind::Planning => "planning",
    }
}

fn kinds(s: &str) -> Vec<&'static str> {
    find_tokens(s).iter().map(|t| kind_name(t.kind)).collect()
}

fn iso(d: Option<Date>) -> String {
    d.map(brulion_dates::iso_date).unwrap_or_default()
}

fn priority_name(p: Priority) -> &'static str {
    match p {
        Priority::None => "none",
        Priority::Lowest => "lowest",
        Priority::Low => "low",
        Priority::Medium => "medium",
        Priority::High => "high",
        Priority::Highest => "highest",
    }
}

fn hm(h: i8, m: i8) -> Option<Time> {
    Some(time(h, m, 0, 0))
}

fn slice(s: &str, from: Option<usize>, to: Option<usize>) -> &str {
    &s[from.unwrap()..to.unwrap()]
}

fn first(s: &str) -> Token {
    find_tokens(s).into_iter().next().expect(s)
}

#[test]
fn constants() {
    assert_eq!(tokens::DUE, "📅");
    assert_eq!(tokens::SCHEDULED, "⏳");
    assert_eq!(tokens::START, "🛫");
    assert_eq!(tokens::CREATED, "➕");
    assert_eq!(tokens::DONE, "✅");
    assert_eq!(tokens::CANCELLED, "❌");
    assert_eq!(tokens::RECURRENCE, "🔁");
    assert_eq!(tokens::REMINDER, "⏰");
    assert_eq!(tokens::ALARM, "⏰!");
    assert_eq!(tokens::priority_emoji(Priority::Highest), "🔺");
    assert_eq!(tokens::priority_emoji(Priority::High), "⏫");
    assert_eq!(tokens::priority_emoji(Priority::Medium), "🔼");
    assert_eq!(tokens::priority_emoji(Priority::Low), "🔽");
    assert_eq!(tokens::priority_emoji(Priority::Lowest), "⏬");
    assert!(tokens::priority_emoji(Priority::None).is_empty());
}

#[test]
fn every_date_signifier() {
    let got: Vec<String> = find_tokens(
        "x 📅 2026-10-15 ⏳ 2026-10-14 🛫 2026-10-13 ➕ 2026-10-01 ✅ 2026-10-16 ❌ 2026-10-17",
    )
    .iter()
    .map(|t| format!("{}={}", kind_name(t.kind), iso(t.date)))
    .collect();
    assert_eq!(
        got,
        [
            "due=2026-10-15",
            "scheduled=2026-10-14",
            "start=2026-10-13",
            "created=2026-10-01",
            "done=2026-10-16",
            "cancelled=2026-10-17"
        ]
    );
}

#[test]
fn optional_time() {
    let toks = find_tokens("📅 2026-10-15 10:00 ⏳ 2026-10-15T07:05 🛫 2026-10-15 9:30");
    assert_eq!(toks.len(), 3);
    assert_eq!(toks[0].kind, TokenKind::Due);
    assert_eq!(toks[0].time, hm(10, 0));
    assert_eq!(toks[1].kind, TokenKind::Scheduled);
    assert_eq!(toks[1].time, hm(7, 5));
    assert_eq!(toks[2].time, hm(9, 30));
    assert_eq!(toks[0].spec().unwrap().to_string(), "2026-10-15 10:00");
}

#[test]
fn emoji_variants() {
    assert_eq!(
        kinds("📆 2026-01-01 🗓️ 2026-01-02 ⌛2026-01-03 ⏳️ 2026-01-04"),
        ["due", "due", "scheduled", "scheduled"]
    );
}

#[test]
fn invalid_dates_and_times() {
    assert!(find_tokens("📅 2026-02-30").is_empty());
    assert!(find_tokens("📅 2026-13-45").is_empty());
    assert!(find_tokens("📅 2026-10-155").is_empty());
    let s = "📅 2026-10-15 25:00 rest";
    let toks = find_tokens(s);
    assert_eq!(toks.len(), 1);
    assert_eq!(toks[0].from, 0);
    assert_eq!(iso(toks[0].date), "2026-10-15");
    assert!(toks[0].time.is_none());
    assert_eq!(&s[toks[0].to..], " 25:00 rest");
    // A time followed by more digits is not a time.
    let t2 = find_tokens("📅 2026-10-15 10:000");
    assert_eq!(t2.len(), 1);
    assert!(t2[0].time.is_none());
}

#[test]
fn value_range() {
    let s = "a 📅 2026-10-15 10:00 b";
    let toks = find_tokens(s);
    assert_eq!(toks.len(), 1);
    assert_eq!(
        slice(s, toks[0].value_from, toks[0].value_to),
        "2026-10-15 10:00"
    );
    assert_eq!(&s[toks[0].from..toks[0].to], "📅 2026-10-15 10:00");
}

#[test]
fn reminders() {
    let toks = find_tokens("⏰ 2026-10-15 09:00 ⏰! 2026-10-15 06:30 ⏰ 2026-10-16");
    assert_eq!(toks.len(), 3);
    assert_eq!(toks[0].kind, TokenKind::Reminder);
    assert_eq!(toks[0].time, hm(9, 0));
    assert!(!toks[0].alarm);
    assert!(toks[1].alarm);
    assert_eq!(toks[1].time, hm(6, 30));
    assert_eq!(iso(toks[2].date), "2026-10-16");
    assert!(toks[2].time.is_none());
    // Variation selector before the alarm mark.
    let vs = find_tokens("⏰️! 2026-10-15 06:30");
    assert_eq!(vs.len(), 1);
    assert!(vs[0].alarm);
}

#[test]
fn compat_reminders() {
    let s = "call (@2026-10-15 09:00) and (@2026-10-16)";
    let toks = find_tokens(s);
    assert_eq!(toks.len(), 2);
    assert_eq!(toks[0].kind, TokenKind::ReminderCompat);
    assert_eq!(toks[0].time, hm(9, 0));
    assert_eq!(&s[toks[0].from..toks[0].to], "(@2026-10-15 09:00)");
    assert_eq!(
        slice(s, toks[0].value_from, toks[0].value_to),
        "2026-10-15 09:00"
    );
    assert_eq!(iso(toks[1].date), "2026-10-16");
    assert!(find_tokens("(@2026-10-15 99:00)").is_empty());
    assert!(find_tokens("(@2026-10-15 09:00").is_empty());
}

#[test]
fn recurrence_text() {
    let toks = find_tokens("task 🔁 every week on Monday 📅 2026-10-19");
    assert_eq!(toks.len(), 2);
    assert_eq!(toks[0].kind, TokenKind::Recurrence);
    assert_eq!(toks[0].value, "every week on Monday");
    assert_eq!(toks[0].canonical, "every week on Monday");
    assert_eq!(toks[1].kind, TokenKind::Due);
}

#[test]
fn recurrence_polish_and_raw() {
    assert_eq!(
        recurrence_of(&first("🔁 co tydzień w poniedziałek, piątek")),
        "every week on Monday, Friday"
    );
    assert_eq!(
        recurrence_of(&first("🔁 co 2 tygodnie po wykonaniu")),
        "every 2 weeks when done"
    );
    let raw = first("🔁 every blue moon");
    assert!(raw.canonical.is_empty());
    assert_eq!(recurrence_of(&raw), "every blue moon");
    assert!(recurrence_of(&first("🔁")).is_empty());
}

#[test]
fn recurrence_stops() {
    assert_eq!(first("🔁 every day #praca").value, "every day");
    assert_eq!(first("🔁 every day ^abc123").value, "every day");
    assert_eq!(first("🔁 every day\nnext line").value, "every day");
    assert_eq!(first("🔁 every day %%c%%").value, "every day");
    assert_eq!(first("🔁 every day (@2026-10-15)").value, "every day");
    assert_eq!(
        first("🔁 codziennie ⏰ 2026-10-15 08:00").value,
        "codziennie"
    );
    // A '#' inside a word or followed by a space does not stop the rule.
    assert_eq!(first("🔁 every C# day").value, "every C# day");
}

#[test]
fn priorities() {
    let got: Vec<&str> = find_tokens("🔺 ⏫ 🔼 🔽 ⏬")
        .iter()
        .map(|t| priority_name(t.priority))
        .collect();
    assert_eq!(got, ["highest", "high", "medium", "low", "lowest"]);
    let logseq = find_tokens("TODO [#A] x [#C] [#D]");
    assert_eq!(logseq.len(), 2);
    assert_eq!(logseq[0].kind, TokenKind::LogseqPriority);
    assert_eq!(logseq[0].priority, Priority::High);
    assert_eq!(logseq[1].priority, Priority::Low);
}

#[test]
fn obsidian_tasks_ids() {
    assert_eq!(
        kinds("🆔 abc123 ⛔ x1,y2 🏁 delete"),
        ["taskId", "dependsOn", "onCompletion"]
    );
    assert_eq!(first("⛔ a1 , b2, c3 tail").value, "a1 , b2, c3");
    assert!(find_tokens("🆔 ").is_empty());
}

#[test]
fn planning() {
    let toks = find_tokens("SCHEDULED: <2026-10-15 Thu 10:00 .+1w> DEADLINE: <2026-10-20 Tue>");
    assert_eq!(toks.len(), 2);
    assert_eq!(toks[0].kind, TokenKind::Planning);
    assert_eq!(toks[0].field, TokenKind::Scheduled);
    assert_eq!(iso(toks[0].date), "2026-10-15");
    assert_eq!(toks[0].time, hm(10, 0));
    assert_eq!(toks[0].repeater, ".+1w");
    assert_eq!(toks[1].field, TokenKind::Due);
    assert_eq!(iso(toks[1].date), "2026-10-20");
    assert!(toks[1].repeater.is_empty());
    assert!(find_tokens("SCHEDULED: <nonsense>").is_empty());
}

#[test]
fn plain_text_is_fast() {
    assert!(find_tokens("zwykły tekst bez tokenów zażółć gęślą jaźń").is_empty());
}

#[test]
fn logseq_timestamp() {
    let ts = parse_logseq_timestamp("2026-10-15 Thu").unwrap();
    assert_eq!(ts.date, date(2026, 10, 15));
    assert!(ts.time.is_none());
    assert!(ts.repeater.is_empty());
    let ts = parse_logseq_timestamp("2026-10-15 czw 9:00-10:00 ++2d").unwrap();
    assert_eq!(ts.time, hm(9, 0));
    assert_eq!(ts.repeater, "++2d");
    assert!(parse_logseq_timestamp("nonsense").is_none());
    assert!(parse_logseq_timestamp("2026-13-01").is_none());
}

#[test]
fn block_ids() {
    let id = block_id_at_end("text ^abc-123").unwrap();
    assert_eq!(id.id, "abc-123");
    assert_eq!(id.from, 4);
    assert_eq!(id.to, 13);
    let id = block_id_at_end("^solo").unwrap();
    assert_eq!(id.from, 0);
    assert_eq!(id.to, 5);
    let line = "żółw ^id1  ";
    let id = block_id_at_end(line).unwrap();
    assert_eq!(id.id, "id1");
    assert_eq!(id.to, utf8_offset(line, 11));
    assert!(block_id_at_end("x^2").is_none());
    assert!(block_id_at_end("text ^id more").is_none());
    assert!(block_id_at_end("text ^").is_none());
    assert_eq!(standalone_block_id("  ^tbl1  "), "tbl1");
    assert!(standalone_block_id("a ^tbl1").is_empty());
    assert!(is_valid_block_id("abc-123"));
    assert!(!is_valid_block_id("abc_123"));
    assert!(!is_valid_block_id(""));
}

#[test]
fn remove_ranges_rows() {
    assert_eq!(remove_ranges("a XX b", vec![(2, 4)]), "a b");
    assert_eq!(remove_ranges("XX b", vec![(0, 2)]), "b");
    assert_eq!(remove_ranges("a XX", vec![(2, 4)]), "a");
    assert_eq!(remove_ranges("a XX YY b", vec![(5, 7), (2, 4)]), "a b");
    assert_eq!(remove_ranges("abc", vec![]), "abc");
    assert_eq!(remove_ranges("a\n  XX b", vec![(4, 6)]), "a\nb");
}

#[test]
fn remove_ranges_inside_a_character() {
    // Known difference: a range end inside a character moves to its boundary (start down, end
    // up); the C++ would cut a surrogate pair.
    assert_eq!(remove_ranges("a 😀 b", vec![(3, 4)]), "a b");
    // "ż" removed whole; at the line start the blank after it goes too.
    assert_eq!(remove_ranges("ż x", vec![(1, 2)]), "x");
}

#[test]
fn strip_tokens_rows() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "all",
            "Kup **mleko** 📅 2026-10-15 ⏫ 🔁 every week ⏰ 2026-10-15 09:00 ^abc",
            "Kup **mleko**",
        ),
        (
            "logseq",
            "TODO [#A] x SCHEDULED: <2026-10-15 Thu>",
            "TODO x",
        ),
        (
            "compat",
            "(@2026-10-15 09:00) zadzwoń do mamy",
            "zadzwoń do mamy",
        ),
        (
            "code",
            "use `📅 2026-10-15` syntax 📅 2026-10-16",
            "use `📅 2026-10-15` syntax",
        ),
        ("multiline", "a ✅ 2026-01-01\r\nb ^id", "a\r\nb"),
        (
            "polish",
            "Zapłacić za prąd ⏰! 2026-10-20 08:00 🔁 co miesiąc",
            "Zapłacić za prąd",
        ),
        ("empty", "", ""),
    ];
    for &(name, input, expected) in rows {
        assert_eq!(strip_tokens(input), expected, "{name}");
    }
}

/// (name, spec, alarm, English, today, expected)
type ChipRow = (
    &'static str,
    &'static str,
    bool,
    bool,
    Option<Date>,
    &'static str,
);

/// A reminder chip's words (rendered text, the edited block's chip): relative to today in the UI
/// language, the local wall-clock time as written, 🔔 for an alarm.
#[test]
fn reminder_chip_label_rows() {
    let monday = Some(date(2026, 11, 23));
    let rows: &[ChipRow] = &[
        (
            "dziś",
            "2026-11-23 18:00",
            false,
            false,
            monday,
            "⏰ dziś 18:00",
        ),
        (
            "jutro",
            "2026-11-24 18:00",
            false,
            false,
            monday,
            "⏰ jutro 18:00",
        ),
        (
            "wczoraj bez godziny",
            "2026-11-22",
            false,
            false,
            monday,
            "⏰ wczoraj",
        ),
        (
            "budzik w piątek",
            "2026-11-27 06:30",
            true,
            false,
            monday,
            "🔔 pt 27 lis 06:30",
        ),
        (
            "o północy",
            "2026-11-24 00:00",
            false,
            false,
            monday,
            "⏰ jutro 00:00",
        ),
        (
            "inny rok",
            "2027-01-05 09:00",
            false,
            false,
            monday,
            "⏰ 5 sty 2027 09:00",
        ),
        (
            "today",
            "2026-11-23 18:00",
            false,
            true,
            monday,
            "⏰ today 18:00",
        ),
        (
            "tomorrow alarm",
            "2026-11-24 07:15",
            true,
            true,
            monday,
            "🔔 tomorrow 07:15",
        ),
        (
            "Friday",
            "2026-11-27",
            false,
            true,
            monday,
            "⏰ Fri, Nov 27",
        ),
        // A year's last day seen from its eve, then the next year's first day from the last one.
        (
            "sylwester",
            "2026-12-31 23:59",
            false,
            false,
            Some(date(2026, 12, 30)),
            "⏰ jutro 23:59",
        ),
        (
            "nowy rok",
            "2027-01-01 00:30",
            false,
            false,
            Some(date(2026, 12, 31)),
            "⏰ jutro 00:30",
        ),
        (
            "no today",
            "2026-11-24 18:00",
            false,
            true,
            None,
            "⏰ Nov 24, 2026 18:00",
        ),
        ("invalid", "", false, false, monday, "⏰"),
    ];
    for &(name, spec, alarm, english, today, expected) in rows {
        let at: Option<DateSpec> = parse_date_spec(spec);
        let locale = if english {
            UiLocale::English
        } else {
            UiLocale::Polish
        };
        assert_eq!(
            reminder_chip_label(at.as_ref(), alarm, locale, today),
            expected,
            "{name}"
        );
    }
}

#[test]
fn format_reminder() {
    let spec = |d: Date, t: Option<Time>| DateSpec { date: d, time: t };
    assert_eq!(
        format_reminder_token(&spec(date(2026, 10, 15), hm(9, 0)), false),
        "⏰ 2026-10-15 09:00"
    );
    assert_eq!(
        format_reminder_token(&spec(date(2026, 10, 15), hm(6, 30)), true),
        "⏰! 2026-10-15 06:30"
    );
    assert_eq!(
        format_reminder_token(&spec(date(2026, 10, 15), None), false),
        "⏰ 2026-10-15"
    );
    let toks = find_tokens(&format_reminder_token(
        &spec(date(2026, 12, 24), hm(18, 45)),
        true,
    ));
    assert_eq!(toks.len(), 1);
    assert_eq!(toks[0].kind, TokenKind::Reminder);
    assert_eq!(toks[0].time, hm(18, 45));
    assert!(toks[0].alarm);
}

#[test]
fn hostile_input_does_not_hang() {
    let s = "🔁 📅 (@ [# SCHEDULED: <".repeat(20000);
    let t = Instant::now();
    find_tokens(&s);
    strip_tokens(&s);
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
}

// --- task markers ---------------------------------------------------------------------------

#[test]
fn task_statuses() {
    assert_eq!(status_from_checkbox(' '), TaskStatus::Todo);
    assert_eq!(status_from_checkbox('X'), TaskStatus::Done);
    assert_eq!(status_from_checkbox('x'), TaskStatus::Done);
    assert_eq!(status_from_checkbox('?'), TaskStatus::Todo);
    assert_eq!(status_from_checkbox('/'), TaskStatus::Doing);
    assert_eq!(status_from_checkbox('-'), TaskStatus::Cancelled);
    assert_eq!(status_from_checkbox('>'), TaskStatus::Deferred);
    assert_eq!(status_from_keyword("IN-PROGRESS"), Some(TaskStatus::Doing));
    assert_eq!(status_from_keyword("WAIT"), Some(TaskStatus::Deferred));
    assert_eq!(
        status_from_keyword("CANCELLED"),
        Some(TaskStatus::Cancelled)
    );
    assert!(status_from_keyword("UNKNOWN").is_none());
    assert_eq!(status_char(TaskStatus::Cancelled), '-');
}

#[test]
fn replacement_markers() {
    assert_eq!(checkbox_char_for(TaskStatus::Done, Some('X')), 'X');
    assert_eq!(checkbox_char_for(TaskStatus::Done, Some(' ')), 'x');
    assert_eq!(keyword_for(TaskStatus::Cancelled, "CANCELLED"), "CANCELLED");
    assert_eq!(keyword_for(TaskStatus::Deferred, "WAIT"), "WAIT");
    assert_eq!(keyword_for(TaskStatus::Todo, ""), "TODO");
    assert_eq!(keyword_for(TaskStatus::Doing, "LATER"), "NOW");
    assert_eq!(keyword_for(TaskStatus::Todo, "NOW"), "LATER");
}

#[test]
fn match_markers() {
    let m = match_task_marker("- [x] a", 2).unwrap();
    assert_eq!(m.kind, TaskMarkerKind::Checkbox);
    assert_eq!(m.status, TaskStatus::Done);
    assert_eq!(m.marker, "x");
    assert_eq!(m.from, 2);
    assert_eq!(m.to, 5);
    assert_eq!(m.content_start, 6);
    let m = match_task_marker("- TODO", 2).unwrap();
    assert_eq!(m.kind, TaskMarkerKind::Keyword);
    assert_eq!(m.status, TaskStatus::Todo);
    assert_eq!(m.content_start, 6);
    let m = match_task_marker("- WAITING na kuriera", 2).unwrap();
    assert_eq!(m.marker, "WAITING");
    assert!(match_task_marker("- TODOs", 2).is_none());
    assert!(match_task_marker("- [x](url)", 2).is_none());
    assert!(match_task_marker("- []", 2).is_none());
    assert!(match_task_marker("- [ab] c", 2).is_none());
}

// --- masking --------------------------------------------------------------------------------

fn sp(n: usize) -> String {
    " ".repeat(n)
}

fn mask(s: &str) -> String {
    mask_inline(s, MaskOptions::default())
}

#[test]
fn mask_code_spans() {
    let s = "a `#x` b ``c ` d`` e";
    let m = mask(s);
    assert_eq!(m.len(), s.len());
    assert_eq!(m, format!("a {} b {} e", sp(4), sp(9)));
}

#[test]
fn mask_leaves_unmatched() {
    assert_eq!(mask("a ` b #tag"), "a ` b #tag");
    assert_eq!(mask("50%% off #sale"), "50%% off #sale");
    assert_eq!(mask("<!-- open"), "<!-- open");
}

#[test]
fn mask_comments() {
    assert_eq!(mask("x %%[[hidden]]%% y"), format!("x {} y", sp(14)));
    assert_eq!(mask("a <!-- #c --> b"), format!("a {} b", sp(11)));
    assert_eq!(
        mask("a %%one\ntwo%% b"),
        format!("a {}\n{} b", sp(5), sp(5))
    );
    assert_eq!(
        mask_inline(
            "x %%c%% `y`",
            MaskOptions {
                comments: false,
                html_comments: true
            }
        ),
        format!("x %%c%% {}", sp(3))
    );
    assert_eq!(
        mask("\\`not code\\` `code`"),
        format!("\\`not code\\` {}", sp(6))
    );
    assert_eq!(mask("`%%` real %%c%%"), format!("{} real {}", sp(4), sp(5)));
    // The C++ gives "ą     ł" (one space per UTF-16 unit); here one per byte: "`ę`" is 4 bytes.
    assert_eq!(mask_inline_code("ą `ę` ł"), format!("ą {} ł", sp(4)));
}

#[test]
fn mask_pairs_runs() {
    assert_eq!(
        mask("`a` ``b`` `c`` d`"),
        format!("{} {} {}", sp(3), sp(5), sp(7))
    );
    assert_eq!(mask("``x` y``"), sp(8));
}

#[test]
fn mask_is_linear() {
    let s = format!("`{}``{}", " x ".repeat(20000), " y".repeat(20000));
    let runs = (0..1500)
        .map(|k| "`".repeat(k + 1))
        .collect::<Vec<_>>()
        .join(" x ");
    let t = Instant::now();
    mask(&s);
    let m = mask(&runs);
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
    assert_eq!(m, runs); // no run has a partner of the same length
}

#[test]
fn fences() {
    let f = fence_open("```ts title").unwrap();
    assert_eq!(f.ch, b'`');
    assert_eq!(f.length, 3);
    assert_eq!(f.info, "ts title");
    let f = fence_open("  ~~~~").unwrap();
    assert_eq!(f.length, 4);
    assert!(f.info.is_empty());
    assert!(fence_open("``not").is_none());
    assert!(fence_open("``` a`b").is_none());
    let open = fence_open("````").unwrap();
    assert!(!is_fence_close("```", &open));
    assert!(is_fence_close("`````", &open));
    assert!(!is_fence_close("~~~~", &open));
    assert!(!is_fence_close("```` x", &open));
}

#[test]
fn doc_comments() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "multi-line",
            "a\n%%\n- [ ] hidden\n%%\nb",
            "a\n  \n            \n  \nb",
        ),
        (
            "in code",
            "```\n%%\n```\n`%%` text",
            "```\n%%\n```\n`%%` text",
        ),
        (
            "unclosed",
            "start %% never closed\n- [ ] task",
            "start %% never closed\n- [ ] task",
        ),
        ("crlf", "x %%a\r\nb%% y", "x    \r\n    y"),
        (
            "fence in list item",
            "- ```mermaid\n  %% diagram comment\n  graph TD\n  ```\n- [ ] visible %%c%%",
            "- ```mermaid\n  %% diagram comment\n  graph TD\n  ```\n- [ ] visible      ",
        ),
        (
            "fence in callout",
            "> [!note]\n> ```mermaid\n> %% c\n> ```\n\n- [ ] task\n%%x%%",
            "> [!note]\n> ```mermaid\n> %% c\n> ```\n\n- [ ] task\n     ",
        ),
        (
            "nested quotes",
            "> > 1. ~~~\n> >    %% x\n> >    ~~~\nafter %%y%%",
            "> > 1. ~~~\n> >    %% x\n> >    ~~~\nafter      ",
        ),
    ];
    for &(name, input, expected) in rows {
        let lines = split_lines(input);
        let m = mask_ranges(input, &doc_comment_ranges(input, &lines));
        assert_eq!(m.len(), input.len(), "{name}");
        assert_eq!(m, expected, "{name}");
    }
}

// --- line helpers ---------------------------------------------------------------------------

#[test]
fn indentation() {
    assert_eq!(indent_of("abc").col, 0);
    assert_eq!(indent_of("  - x").col, 2);
    assert_eq!(indent_of("  - x").chars, 2);
    assert_eq!(indent_of("\t- x").col, 4);
    assert_eq!(indent_of("\t- x").chars, 1);
    assert_eq!(indent_of("  \t- x").col, 4);
    assert_eq!(indent_of("  \t- x").chars, 3);
    assert_eq!(indent_of("\t\tx").col, 8);
    assert_eq!(chars_for_columns("    text", 2), 2);
    assert_eq!(chars_for_columns("\ttext", 2), 1);
    assert_eq!(chars_for_columns("\t  text", 6), 3);
    assert_eq!(chars_for_columns("\ttext", 4), 1);
    assert_eq!(chars_for_columns(" text", 4), 1);
    assert_eq!(columns_of("\t  "), 6);
    assert!(is_blank(""));
    assert!(is_blank(" \t "));
    assert!(!is_blank(" x"));
    // The C++ gives "   \n " (😀 is two UTF-16 units); here one space per byte.
    assert_eq!(blank_out("a😀\nb"), format!("{}\n ", sp(5)));
}

#[test]
fn safe_decode_rows() {
    assert_eq!(safe_decode("Za%C5%BC%C3%B3%C5%82%C4%87"), "Zażółć");
    assert_eq!(safe_decode("100%25%zz.md"), "100%%zz.md");
    assert_eq!(safe_decode("bad%C5 end"), "bad%C5 end");
    assert_eq!(safe_decode("no escapes"), "no escapes");
}
