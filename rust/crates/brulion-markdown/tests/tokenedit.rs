//! Port of `tests/core/markdown/tst_markdown_tokenedit.cpp`: token edits of the token menus on a
//! chip's range and TokenRefs across copies of a block. Carries actions (+ _data),
//! blockRuleAndPriority (+ _data), journalFormats, tokenAtRanges, refs (+ _data), refDefaultTime,
//! removeTokenRange (+ _data), editBlockTokenInFiles (+ _data), setBlockTokenInFiles (+ _data);
//! `shifted_spec_edges` and `ranges_inside_a_character` (Rust only) pin the known differences.

use std::collections::BTreeMap;

use brulion_dates::{Date, DateSpec, Time};
use brulion_markdown::{
    Priority, TokenEditContext, TokenKind, TokenRef, Value, apply_token_action, block_priority,
    block_recurrence, edit_block_token, find_token_ref, journal_link_at, priority_name,
    replace_token_range, set_block_token, set_token_date, shifted_spec, token_at, token_ref_at,
};

/// The range of the first occurrence of `token` in `body` (the chip's range in the tests).
fn range_of(body: &str, token: &str) -> (usize, usize) {
    let at = body
        .find(token)
        .unwrap_or_else(|| panic!("{token} in {body}"));
    (at, at + token.len())
}

fn date(y: i16, m: i8, d: i8) -> Date {
    Date::new(y, m, d).unwrap()
}

fn context() -> TokenEditContext {
    let mut c = TokenEditContext::new(date(2026, 10, 27));
    c.default_reminder_time = Time::constant(9, 0, 0, 0);
    c
}

fn map(pairs: &[(&str, Value)]) -> Value {
    Value::Map(
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect::<BTreeMap<_, _>>(),
    )
}

fn s(text: &str) -> Value {
    Value::from(text)
}

#[test]
fn actions() {
    let null = Value::Null;
    let task = "[ ] Zapłacić za żłobek 📅 2026-10-20 ⏰ 2026-10-19 09:00";
    let recurring = "[ ] Podlać kwiaty 🔁 co tydzień w poniedziałek 📅 2026-10-20";
    let rows: Vec<(&str, &str, &str, &str, Value, Value, &str)> = vec![
        (
            "set due",
            task,
            "📅 2026-10-20",
            "set",
            s("2026-10-22"),
            null.clone(),
            "[ ] Zapłacić za żłobek 📅 2026-10-22 ⏰ 2026-10-19 09:00",
        ),
        (
            "set due with time",
            task,
            "📅 2026-10-20",
            "set",
            s("2026-10-22 18:30"),
            null.clone(),
            "[ ] Zapłacić za żłobek 📅 2026-10-22 18:30 ⏰ 2026-10-19 09:00",
        ),
        (
            "set empty removes",
            task,
            "📅 2026-10-20",
            "set",
            s(""),
            null.clone(),
            "[ ] Zapłacić za żłobek ⏰ 2026-10-19 09:00",
        ),
        (
            "set garbage",
            task,
            "📅 2026-10-20",
            "set",
            s("jutro?"),
            null.clone(),
            task,
        ),
        (
            "move",
            task,
            "📅 2026-10-20",
            "move",
            Value::Int(1),
            null.clone(),
            "[ ] Zapłacić za żłobek 📅 2026-10-28 ⏰ 2026-10-19 09:00",
        ),
        (
            "shift week",
            task,
            "📅 2026-10-20",
            "shift",
            Value::Int(7),
            Value::Int(0),
            "[ ] Zapłacić za żłobek 📅 2026-10-27 ⏰ 2026-10-19 09:00",
        ),
        (
            "reminder hour later",
            task,
            "⏰ 2026-10-19 09:00",
            "shift",
            Value::Int(0),
            Value::Int(60),
            "[ ] Zapłacić za żłobek 📅 2026-10-20 ⏰ 2026-10-19 10:00",
        ),
        (
            "reminder without time hour later",
            "Zadzwonić ⏰ 2026-10-19",
            "⏰ 2026-10-19",
            "shift",
            Value::Int(0),
            Value::Int(60),
            "Zadzwonić ⏰ 2026-10-19 10:00",
        ),
        (
            "alarm on",
            task,
            "⏰ 2026-10-19 09:00",
            "alarm",
            Value::Bool(true),
            null.clone(),
            "[ ] Zapłacić za żłobek 📅 2026-10-20 ⏰! 2026-10-19 09:00",
        ),
        (
            "alarm on a date does nothing",
            task,
            "📅 2026-10-20",
            "alarm",
            Value::Bool(true),
            null.clone(),
            task,
        ),
        (
            "reminder dialog",
            "Leki ⏰ 2026-10-19 09:00 🔁 every day",
            "⏰ 2026-10-19 09:00",
            "reminder",
            s("2026-10-20 08:15"),
            map(&[
                ("alarm", Value::Bool(true)),
                ("recurrence", s("co tydzień")),
            ]),
            "Leki ⏰! 2026-10-20 08:15 🔁 every week",
        ),
        // Only the time changed: the rule stays as written (Polish, words after it).
        (
            "reminder dialog, same rule",
            "Leki 🔁 co tydzień ⏰ 2026-10-20 09:00",
            "⏰ 2026-10-20 09:00",
            "reminder",
            s("2026-10-20 10:00"),
            map(&[
                ("alarm", Value::Bool(false)),
                ("recurrence", s("every week")),
            ]),
            "Leki 🔁 co tydzień ⏰ 2026-10-20 10:00",
        ),
        (
            "reminder dialog keeps rule",
            "Leki (@2026-10-19 09:00)",
            "(@2026-10-19 09:00)",
            "reminder",
            s("2026-10-20 08:15"),
            map(&[("alarm", Value::Bool(false))]),
            "Leki ⏰ 2026-10-20 08:15",
        ),
        // The date dialog switched to "Reminder" / "Alarm": the date token becomes the reminder,
        // the block's rule and the other tokens stay.
        (
            "due becomes a reminder",
            task,
            "📅 2026-10-20",
            "reminder",
            s("2026-10-21 07:45"),
            map(&[("alarm", Value::Bool(false))]),
            "[ ] Zapłacić za żłobek ⏰ 2026-10-21 07:45 ⏰ 2026-10-19 09:00",
        ),
        (
            "scheduled becomes an alarm",
            "[ ] Podlać kwiaty ⏳ 2026-10-20 🔁 co tydzień ^k1",
            "⏳ 2026-10-20",
            "reminder",
            s("2026-10-20 18:00"),
            map(&[("alarm", Value::Bool(true))]),
            "[ ] Podlać kwiaty ⏰! 2026-10-20 18:00 🔁 co tydzień ^k1",
        ),
        (
            "due to a reminder without a valid time",
            task,
            "📅 2026-10-20",
            "reminder",
            s("pojutrze?"),
            map(&[("alarm", Value::Bool(true))]),
            task,
        ),
        // The date dialog's "+": a separate reminder after the token, which stays.
        (
            "add a reminder after the due date",
            task,
            "📅 2026-10-20",
            "addReminder",
            s("2026-10-20 07:30"),
            map(&[("alarm", Value::Bool(false))]),
            "[ ] Zapłacić za żłobek 📅 2026-10-20 ⏰ 2026-10-20 07:30 ⏰ 2026-10-19 09:00",
        ),
        (
            "add an alarm, words and an id after the date",
            "[ ] Podlać kwiaty ⏳ 2026-10-20 przed wyjazdem ^k1",
            "⏳ 2026-10-20",
            "addReminder",
            s("2026-10-19 20:00"),
            map(&[("alarm", Value::Bool(true))]),
            "[ ] Podlać kwiaty ⏳ 2026-10-20 ⏰! 2026-10-19 20:00 przed wyjazdem ^k1",
        ),
        (
            "add a reminder after a date with a time, at the end",
            "Wizyta u dentysty 📅 2026-10-20 16:00",
            "📅 2026-10-20 16:00",
            "addReminder",
            s("2026-10-20 14:00"),
            null.clone(),
            "Wizyta u dentysty 📅 2026-10-20 16:00 ⏰ 2026-10-20 14:00",
        ),
        (
            "add a second reminder after a reminder",
            "Leki ⏰ 2026-10-19 09:00",
            "⏰ 2026-10-19 09:00",
            "addReminder",
            s("2026-10-19 21:00"),
            map(&[("alarm", Value::Bool(false))]),
            "Leki ⏰ 2026-10-19 09:00 ⏰ 2026-10-19 21:00",
        ),
        (
            "add a reminder without a valid time",
            task,
            "📅 2026-10-20",
            "addReminder",
            s("pojutrze?"),
            map(&[("alarm", Value::Bool(true))]),
            task,
        ),
        (
            "add a reminder to a rule does nothing",
            "[ ] Podlać kwiaty 🔁 co tydzień",
            "🔁 co tydzień",
            "addReminder",
            s("2026-10-20 09:00"),
            null.clone(),
            "[ ] Podlać kwiaty 🔁 co tydzień",
        ),
        (
            "remove reminder",
            task,
            "⏰ 2026-10-19 09:00",
            "remove",
            null.clone(),
            null.clone(),
            "[ ] Zapłacić za żłobek 📅 2026-10-20",
        ),
        (
            "rule",
            recurring,
            "🔁 co tydzień w poniedziałek",
            "recurrence",
            s("co miesiąc"),
            null.clone(),
            "[ ] Podlać kwiaty 🔁 every month 📅 2026-10-20",
        ),
        (
            "rule when done",
            recurring,
            "🔁 co tydzień w poniedziałek",
            "recurrence",
            s("every week on Monday when done"),
            null.clone(),
            "[ ] Podlać kwiaty 🔁 every week on Monday when done 📅 2026-10-20",
        ),
        (
            "rule removed",
            recurring,
            "🔁 co tydzień w poniedziałek",
            "recurrence",
            s(""),
            null.clone(),
            "[ ] Podlać kwiaty 📅 2026-10-20",
        ),
        (
            "rule prefix only",
            "🔁 co tydzień kupić mleko",
            "🔁 co tydzień",
            "recurrence",
            s("every day"),
            null.clone(),
            "🔁 every day kupić mleko",
        ),
        (
            "rule prefix removed",
            "Zakupy 🔁 co tydzień kupić mleko",
            "🔁 co tydzień",
            "remove",
            null.clone(),
            null.clone(),
            "Zakupy kupić mleko",
        ),
        (
            "priority",
            "[ ] Pilne ⏫ zadanie",
            "⏫",
            "priority",
            s("lowest"),
            null.clone(),
            "[ ] Pilne ⏬ zadanie",
        ),
        (
            "priority variation selector",
            "[ ] Pilne 🔼\u{fe0f} zadanie",
            "🔼\u{fe0f}",
            "priority",
            s("highest"),
            null.clone(),
            "[ ] Pilne 🔺 zadanie",
        ),
        (
            "priority removed",
            "[ ] Pilne ⏫ zadanie",
            "⏫",
            "priority",
            s(""),
            null.clone(),
            "[ ] Pilne zadanie",
        ),
        (
            "logseq priority",
            "TODO [#B] zażółć gęślą jaźń",
            "[#B]",
            "priority",
            s("highest"),
            null.clone(),
            "TODO [#A] zażółć gęślą jaźń",
        ),
        (
            "logseq low",
            "TODO [#B] zadanie",
            "[#B]",
            "priority",
            s("lowest"),
            null.clone(),
            "TODO [#C] zadanie",
        ),
        (
            "block recurrence added",
            "[ ] Leki ⏰ 2026-10-19 09:00 ^abc",
            "⏰ 2026-10-19 09:00",
            "blockRecurrence",
            s("codziennie"),
            null.clone(),
            "[ ] Leki ⏰ 2026-10-19 09:00 🔁 every day ^abc",
        ),
        (
            "block recurrence changed",
            "Leki ⏰ 2026-10-19 09:00 🔁 every day",
            "⏰ 2026-10-19 09:00",
            "blockRecurrence",
            s("every weekday"),
            null.clone(),
            "Leki ⏰ 2026-10-19 09:00 🔁 every weekday",
        ),
        (
            "block recurrence, words after the rule",
            "Zadzwonić ⏰ 2026-10-20 09:00 🔁 co tydzień do mamy",
            "⏰ 2026-10-20 09:00",
            "blockRecurrence",
            s("codziennie"),
            null.clone(),
            "Zadzwonić ⏰ 2026-10-20 09:00 🔁 every day do mamy",
        ),
        (
            "block recurrence, the same rule",
            "Zadzwonić ⏰ 2026-10-20 09:00 🔁 co tydzień do mamy",
            "⏰ 2026-10-20 09:00",
            "blockRecurrence",
            s("every week"),
            null.clone(),
            "Zadzwonić ⏰ 2026-10-20 09:00 🔁 co tydzień do mamy",
        ),
        (
            "block recurrence removed",
            "Leki ⏰ 2026-10-19 09:00 🔁 every day",
            "⏰ 2026-10-19 09:00",
            "blockRecurrence",
            s(""),
            null.clone(),
            "Leki ⏰ 2026-10-19 09:00",
        ),
        (
            "block priority added",
            "[ ] Leki ⏰ 2026-10-19 09:00",
            "⏰ 2026-10-19 09:00",
            "blockPriority",
            s("high"),
            null.clone(),
            "[ ] Leki ⏰ 2026-10-19 09:00 ⏫",
        ),
        (
            "block priority logseq",
            "TODO [#C] Leki ⏰ 2026-10-19 09:00",
            "⏰ 2026-10-19 09:00",
            "blockPriority",
            s("medium"),
            null.clone(),
            "TODO [#B] Leki ⏰ 2026-10-19 09:00",
        ),
        (
            "block priority removed",
            "[ ] Leki 🔽 ⏰ 2026-10-19 09:00",
            "⏰ 2026-10-19 09:00",
            "blockPriority",
            s(""),
            null.clone(),
            "[ ] Leki ⏰ 2026-10-19 09:00",
        ),
        (
            "day link move",
            "Spotkanie [[2026-10-20]] w sali",
            "[[2026-10-20]]",
            "move",
            Value::Int(1),
            null.clone(),
            "Spotkanie [[2026-10-28]] w sali",
        ),
        (
            "day link shift keeps alias",
            "Zob. ![[2026-10-20|wtorek]]",
            "![[2026-10-20|wtorek]]",
            "shift",
            Value::Int(7),
            Value::Int(0),
            "Zob. ![[2026-10-27|wtorek]]",
        ),
        (
            "day link set",
            "[[journals/2026-10-20.md]]",
            "[[journals/2026-10-20.md]]",
            "set",
            s("2026-12-31"),
            null.clone(),
            "[[journals/2026-12-31.md]]",
        ),
        (
            "no day link",
            "[[Strona]]",
            "[[Strona]]",
            "move",
            Value::Int(1),
            null.clone(),
            "[[Strona]]",
        ),
        (
            "token gone",
            "tekst bez znaczników",
            "tekst",
            "set",
            s("2026-10-22"),
            null.clone(),
            "tekst bez znaczników",
        ),
        (
            "unknown action",
            task,
            "📅 2026-10-20",
            "explode",
            null.clone(),
            null.clone(),
            task,
        ),
    ];
    let c = context();
    for (name, body, chip, action, a, b, expected) in rows {
        let (from, to) = range_of(body, chip);
        assert_eq!(
            apply_token_action(body, from, to, action, &a, &b, &c),
            expected,
            "row {name}"
        );
    }
}

#[test]
fn block_rule_and_priority() {
    let rows: &[(&str, &str, &str, &str, bool)] = &[
        ("none", "Zażółć gęślą jaźń", "", "", false),
        (
            "rule with words after it",
            "Zakupy 🔁 co tydzień kupić mleko ⏫",
            "every week",
            "high",
            false,
        ),
        (
            "no rule, as written",
            "Coś 🔁 kiedyś tam",
            "kiedyś tam",
            "",
            false,
        ),
        (
            "logseq",
            "TODO [#C] Raport 🔁 every month",
            "every month",
            "low",
            true,
        ),
        (
            "second line is not the block's",
            "Raport\n🔁 every day 🔺",
            "",
            "",
            false,
        ),
        ("in code", "`🔁 every day ⏫` tekst", "", "", false),
    ];
    for &(name, body, rule, priority, logseq) in rows {
        assert_eq!(block_recurrence(body), rule, "row {name}");
        let (p, is_logseq) = block_priority(body);
        assert_eq!(priority_name(p), priority, "row {name}");
        assert_eq!(is_logseq, logseq, "row {name}");
    }
}

#[test]
fn journal_formats() {
    let mut c = context();
    c.config.journal_file_format = "dd.MM.yyyy".into();
    let body = "Wizyta [[20.10.2026]] i [[2026-10-21]]";
    let (from, to) = range_of(body, "[[20.10.2026]]");
    assert_eq!(
        apply_token_action(body, from, to, "shift", &Value::Int(1), &Value::Int(0), &c),
        "Wizyta [[21.10.2026]] i [[2026-10-21]]"
    );
    // The common ISO form stays ISO.
    let (from, to) = range_of(body, "[[2026-10-21]]");
    assert_eq!(
        apply_token_action(body, from, to, "shift", &Value::Int(-1), &Value::Int(0), &c),
        "Wizyta [[20.10.2026]] i [[2026-10-20]]"
    );
    let link = journal_link_at(body, from, to, &c.config).expect("a journal link");
    assert_eq!(link.date, date(2026, 10, 21));
    assert_eq!(link.target, "2026-10-21");
}

#[test]
fn token_at_ranges() {
    let body = "[ ] a 🔁 co tydzień kupić 📅 2026-10-20 `⏫` 🔽";
    let (from, to) = range_of(body, "🔁 co tydzień");
    let t = token_at(body, from, to).expect("a rule");
    assert_eq!(t.kind, TokenKind::Recurrence);
    assert_eq!(t.canonical, "every week");
    assert_eq!(t.from, from);
    assert_eq!(t.to, to);
    let (from, to) = range_of(body, "🔽");
    let t = token_at(body, from, to).expect("a priority");
    assert_eq!(t.priority, Priority::Low);
    // The C++'s (-1, 3): no offset below 0 here; (2, 999) and "[ ]" hold no token.
    assert!(token_at(body, 2, 999).is_none());
    assert!(token_at(body, 0, 3).is_none()); // "[ ]": no token
}

#[test]
fn refs() {
    // (name, source: the block as the query result had it, chip, which occurrence of chip in
    // source, now: the block as the file has it now, found: what the ref names in now ("" =
    // nothing), its occurrence in now)
    let rows: &[(&str, &str, &str, usize, &str, &str, usize)] = &[
        (
            "same",
            "Zadanie 📅 2026-10-20",
            "📅 2026-10-20",
            0,
            "Zadanie 📅 2026-10-20",
            "📅 2026-10-20",
            0,
        ),
        (
            "moved",
            "Zadanie 📅 2026-10-20",
            "📅 2026-10-20",
            0,
            "Zadanie z dłuższym opisem ⏫ 📅 2026-10-20",
            "📅 2026-10-20",
            0,
        ),
        (
            "second of two equal reminders",
            "Leki ⏰ 2026-10-19 09:00 i ⏰ 2026-10-19 09:00",
            "⏰ 2026-10-19 09:00",
            1,
            "Leki! ⏰ 2026-10-19 09:00 i ⏰ 2026-10-19 09:00",
            "⏰ 2026-10-19 09:00",
            1,
        ),
        (
            "alarm is the same reminder",
            "Leki ⏰ 2026-10-19 09:00",
            "⏰ 2026-10-19 09:00",
            0,
            "Leki ⏰! 2026-10-19 09:00",
            "⏰! 2026-10-19 09:00",
            0,
        ),
        (
            "value changed",
            "Zadanie 📅 2026-10-20",
            "📅 2026-10-20",
            0,
            "Zadanie 📅 2026-10-21",
            "",
            0,
        ),
        (
            "gone",
            "Zadanie 🔁 every day",
            "🔁 every day",
            0,
            "Zadanie",
            "",
            0,
        ),
        (
            "rule",
            "Zadanie 🔁 every day kupić",
            "🔁 every day",
            0,
            "Inne 🔁 every day kupić",
            "🔁 every day",
            0,
        ),
        (
            "logseq and emoji priority",
            "TODO [#A] x",
            "[#A]",
            0,
            "TODO [#A] x",
            "[#A]",
            0,
        ),
        (
            "in code is no token",
            "Zadanie 📅 2026-10-20",
            "📅 2026-10-20",
            0,
            "Zadanie `📅 2026-10-20`",
            "",
            0,
        ),
    ];
    let nth = |text: &str, needle: &str, n: usize| -> usize {
        text.match_indices(needle)
            .nth(n)
            .map(|(at, _)| at)
            .unwrap_or_else(|| panic!("{needle} #{n} in {text}"))
    };
    for &(name, source, chip, occurrence, now, found, found_at) in rows {
        let at = nth(source, chip, occurrence);
        let r = token_ref_at(source, at, at + chip.len()).unwrap_or_else(|| panic!("row {name}"));
        assert_eq!(r.ordinal, occurrence, "row {name}");
        let range = find_token_ref(now, &r);
        if found.is_empty() {
            assert!(range.is_none(), "row {name}");
            continue;
        }
        let expected = nth(now, found, found_at);
        assert_eq!(
            range,
            Some((expected, expected + found.len())),
            "row {name}"
        );
    }
}

#[test]
fn ref_default_time() {
    // The index's reminder has the default time filled in.
    let mut r = TokenRef {
        kind: TokenKind::Reminder,
        value: "2026-10-19 09:00".into(),
        ordinal: 0,
        default_time: Some(Time::constant(9, 0, 0, 0)),
    };
    assert!(find_token_ref("Leki ⏰ 2026-10-19", &r).is_some());
    r.default_time = None;
    assert!(find_token_ref("Leki ⏰ 2026-10-19", &r).is_none());
    let priority = TokenRef {
        kind: TokenKind::Priority,
        value: "high".into(),
        ordinal: 0,
        default_time: None,
    };
    assert!(find_token_ref("TODO [#A] x", &priority).is_some());
    assert!(find_token_ref("[ ] x ⏫", &priority).is_some());
}

#[test]
fn remove_token_range() {
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "with the space before it",
            "[ ] kupić mleko 📅 2026-10-20",
            "📅 2026-10-20",
            "[ ] kupić mleko",
        ),
        (
            "with the space after it",
            "📅 2026-10-20 kupić",
            "📅 2026-10-20",
            "kupić",
        ),
        (
            "alone on a line below the first",
            "[ ] zażółć\n📅 2026-10-20\ndalej",
            "📅 2026-10-20",
            "[ ] zażółć\ndalej",
        ),
        (
            "alone on the last line",
            "[ ] gęś\n ⏰ 2026-10-19 09:00",
            "⏰ 2026-10-19 09:00",
            "[ ] gęś",
        ),
        (
            "alone on the first line: the line stays",
            "📅 2026-10-20\ndalej",
            "📅 2026-10-20",
            "\ndalej",
        ),
        (
            "beside text on its line",
            "a\nnotatka 📅 2026-10-20",
            "📅 2026-10-20",
            "a\nnotatka",
        ),
    ];
    for &(name, body, token, expected) in rows {
        let (from, to) = range_of(body, token);
        assert_eq!(
            replace_token_range(body, from, to, ""),
            expected,
            "row {name}"
        );
    }
}

/// (Rust only) Known difference: a shift or move to a day outside the years 1…9999 gives no spec
/// and leaves the body unchanged (the C++ writes `QDate`'s "+10000-01-01", "-0001-12-31").
#[test]
fn shifted_spec_edges() {
    let nine = Time::constant(9, 0, 0, 0);
    let spec = DateSpec::new(date(2026, 10, 19), Some(Time::constant(23, 30, 0, 0)));
    // Across midnight, both ways; a day without a time gets the default time.
    assert_eq!(
        shifted_spec(&spec, 0, 45, nine),
        Some(DateSpec::new(
            date(2026, 10, 20),
            Some(Time::constant(0, 15, 0, 0))
        ))
    );
    assert_eq!(
        shifted_spec(&spec, 1, -24 * 60, nine),
        Some(spec),
        "a day later, a day earlier"
    );
    assert_eq!(
        shifted_spec(&DateSpec::day(date(2026, 10, 19)), 0, -10, nine),
        Some(DateSpec::new(
            date(2026, 10, 19),
            Some(Time::constant(8, 50, 0, 0))
        ))
    );
    assert_eq!(
        shifted_spec(&DateSpec::day(date(2026, 10, 19)), 2, 0, nine),
        Some(DateSpec::day(date(2026, 10, 21)))
    );
    assert_eq!(
        shifted_spec(&DateSpec::day(date(9999, 12, 31)), 1, 0, nine),
        None
    );
    assert_eq!(
        shifted_spec(&DateSpec::day(date(1, 1, 1)), -1, 0, nine),
        None,
        "no year 0"
    );
    let c = context();
    for (body, chip, action, a) in [
        (
            "Koniec 📅 9999-12-31",
            "📅 9999-12-31",
            "shift",
            Value::Int(1),
        ),
        (
            "Początek ⏰ 0001-01-01",
            "⏰ 0001-01-01",
            "shift",
            Value::Int(-90),
        ),
        (
            "Za długo 📅 2026-10-20",
            "📅 2026-10-20",
            "move",
            Value::Int(99_999_999),
        ),
        (
            "Spotkanie [[2026-10-20]]",
            "[[2026-10-20]]",
            "move",
            Value::Int(3_000_000_000),
        ),
    ] {
        let (from, to) = range_of(body, chip);
        assert_eq!(
            apply_token_action(body, from, to, action, &a, &Value::Int(0), &c),
            body,
            "{body}"
        );
    }
}

/// (Rust only) Known difference: a range whose ends fall inside a character holds no token.
#[test]
fn ranges_inside_a_character() {
    let body = "Zażółć 📅 2026-10-20";
    let (from, to) = range_of(body, "📅 2026-10-20");
    assert!(token_at(body, from + 1, to).is_none());
    assert_eq!(
        set_token_date(body, from + 1, to, &DateSpec::day(date(2026, 10, 21))),
        body
    );
    assert_eq!(replace_token_range(body, 3, to, ""), body);
    assert_eq!(
        apply_token_action(
            body,
            3,
            to,
            "remove",
            &Value::Null,
            &Value::Null,
            &context()
        ),
        body
    );
}

/// (Rust only) A rule's text read from masked text (code, a comment inside it) has the C++'s
/// spaces: one per UTF-16 unit of each masked character, not one per byte as the Rust masks.
#[test]
fn masked_rule_text() {
    let body = "Coś 🔁 kiedyś `żółw` tam %%ą%%";
    let expected = format!("kiedyś {} tam", " ".repeat(6));
    assert_eq!(block_recurrence(body), expected);
    let body = "Coś 🔁 co tydzień `żółw` tam";
    let (from, to) = range_of(body, "🔁 co tydzień");
    let r = token_ref_at(body, from, to).expect("a rule");
    assert_eq!(r.value, format!("co tydzień {} tam", " ".repeat(6)));
    assert_eq!(find_token_ref(body, &r), Some((from, to)));
}

#[test]
fn edit_block_token_in_files() {
    let page = "---\r\ntytuł: Plan\r\n---\r\n# Plan\r\n\r\n- [ ] Zapłacić za żłobek 📅 2026-10-20\r\n    ⏰ 2026-10-19 09:00\r\n  - [ ] Dziecko: ⏫ zabrać kurtkę\r\n";
    let code = "```\n- [ ] w kodzie 📅 2026-10-20\n```\n- [ ] na zewnątrz 📅 2026-10-20\n";
    // (name, content, line, kind, value, action, a, expected)
    type Row<'a> = (
        &'a str,
        &'a str,
        usize,
        TokenKind,
        &'a str,
        &'a str,
        Value,
        String,
    );
    let rows: Vec<Row> = vec![
        (
            "crlf due",
            page,
            5,
            TokenKind::Due,
            "2026-10-20",
            "move",
            Value::Int(1),
            page.replace("📅 2026-10-20", "📅 2026-10-28"),
        ),
        (
            "continuation line, odd indentation",
            page,
            5,
            TokenKind::Reminder,
            "2026-10-19 09:00",
            "alarm",
            Value::Bool(true),
            page.replace("⏰ 2026-10-19", "⏰! 2026-10-19"),
        ),
        // A token alone on its line goes with the line (no blank line left in the block).
        (
            "line inside the block",
            page,
            6,
            TokenKind::Reminder,
            "2026-10-19 09:00",
            "remove",
            Value::Null,
            page.replace("    ⏰ 2026-10-19 09:00\r\n", ""),
        ),
        (
            "alone on a line, the next item stays tight",
            "- [ ] a\n  📅 2026-10-20\n- b\n",
            0,
            TokenKind::Due,
            "2026-10-20",
            "remove",
            Value::Null,
            "- [ ] a\n- b\n".into(),
        ),
        (
            "alone on a line, text below it",
            "- [ ] zażółć\n  📅 2026-10-20\n  dalszy tekst\n",
            0,
            TokenKind::Due,
            "2026-10-20",
            "remove",
            Value::Null,
            "- [ ] zażółć\n  dalszy tekst\n".into(),
        ),
        (
            "alone on the file's last line, no line ending",
            "- [ ] gęś\r\n  ⏰ 2026-10-19 09:00",
            1,
            TokenKind::Reminder,
            "2026-10-19 09:00",
            "remove",
            Value::Null,
            "- [ ] gęś".into(),
        ),
        (
            "beside text on its line: only the token",
            "- [ ] a\n  notatka 📅 2026-10-20\n",
            0,
            TokenKind::Due,
            "2026-10-20",
            "remove",
            Value::Null,
            "- [ ] a\n  notatka\n".into(),
        ),
        (
            "on the first line: the item stays",
            "- 📅 2026-10-20\n- b\n",
            0,
            TokenKind::Due,
            "2026-10-20",
            "remove",
            Value::Null,
            "- \n- b\n".into(),
        ),
        (
            "child",
            page,
            7,
            TokenKind::Priority,
            "high",
            "priority",
            Value::from("low"),
            page.replace("⏫", "🔽"),
        ),
        (
            "token gone",
            page,
            7,
            TokenKind::Due,
            "2026-10-20",
            "move",
            Value::Int(1),
            page.into(),
        ),
        (
            "frontmatter line",
            page,
            1,
            TokenKind::Due,
            "2026-10-20",
            "move",
            Value::Int(1),
            page.into(),
        ),
        (
            "out of range",
            page,
            99,
            TokenKind::Due,
            "2026-10-20",
            "move",
            Value::Int(1),
            page.into(),
        ),
        (
            "code fence",
            code,
            1,
            TokenKind::Due,
            "2026-10-20",
            "move",
            Value::Int(1),
            code.into(),
        ),
        (
            "after the fence",
            code,
            3,
            TokenKind::Due,
            "2026-10-20",
            "move",
            Value::Int(1),
            "```\n- [ ] w kodzie 📅 2026-10-20\n```\n- [ ] na zewnątrz 📅 2026-10-28\n".into(),
        ),
        (
            "quote without final newline",
            "> cytat 🔁 co tydzień",
            0,
            TokenKind::Recurrence,
            "every week",
            "recurrence",
            Value::from("every day"),
            "> cytat 🔁 every day".into(),
        ),
        (
            "bom",
            "\u{FEFF}- [ ] zadanie 📅 2026-10-20\n",
            0,
            TokenKind::Due,
            "2026-10-20",
            "set",
            Value::from("2026-11-01"),
            "\u{FEFF}- [ ] zadanie 📅 2026-11-01\n".into(),
        ),
    ];
    for (name, content, line, kind, value, action, a, expected) in rows {
        let r = TokenRef {
            kind,
            value: value.to_string(),
            ordinal: 0,
            default_time: None,
        };
        assert_eq!(
            edit_block_token(content, line, &r, action, &a, &Value::Null, &context()),
            expected,
            "row {name}"
        );
    }
}

#[test]
fn set_block_token_in_files() {
    let page = "---\r\ntytuł: Zakupy\r\n---\r\n- [ ] Kupić żółty ser ^ser01\r\n    notatka: w Biedronce\r\n\t- [/] Zadzwonić do pani Łucji\r\n";
    let rows: Vec<(&str, &str, usize, TokenKind, &str, String)> = vec![
        (
            "added before the block id, CRLF kept",
            page,
            3,
            TokenKind::Due,
            "📅 2026-11-11",
            page.replace("ser ^ser01", "ser 📅 2026-11-11 ^ser01"),
        ),
        (
            "child with a tab",
            page,
            5,
            TokenKind::Scheduled,
            "⏳ 2026-11-12",
            page.replace("Łucji", "Łucji ⏳ 2026-11-12"),
        ),
        (
            "replaced",
            "- [ ] gęś 📅 2026-10-20 #dom\n- b\n",
            0,
            TokenKind::Due,
            "📅 2026-11-11",
            "- [ ] gęś 📅 2026-11-11 #dom\n- b\n".into(),
        ),
        (
            "removed",
            "- [ ] gęś 📅 2026-10-20\n",
            0,
            TokenKind::Due,
            "",
            "- [ ] gęś\n".into(),
        ),
        (
            "in inline code: not a token, one added",
            "- [ ] `📅 2026-10-20`",
            0,
            TokenKind::Due,
            "📅 2026-11-11",
            "- [ ] `📅 2026-10-20` 📅 2026-11-11".into(),
        ),
        (
            "continuation line: the block's first line",
            page,
            4,
            TokenKind::Due,
            "📅 2026-11-11",
            page.replace("ser ^ser01", "ser 📅 2026-11-11 ^ser01"),
        ),
        (
            "frontmatter line",
            page,
            1,
            TokenKind::Due,
            "📅 2026-11-11",
            page.into(),
        ),
        (
            "code block",
            "```\nkod\n```\n",
            1,
            TokenKind::Due,
            "📅 2026-11-11",
            "```\nkod\n```\n".into(),
        ),
        (
            "past the end",
            page,
            40,
            TokenKind::Due,
            "📅 2026-11-11",
            page.into(),
        ),
        (
            "same token: unchanged",
            "- [ ] a 📅 2026-11-11\n",
            0,
            TokenKind::Due,
            "📅 2026-11-11",
            "- [ ] a 📅 2026-11-11\n".into(),
        ),
    ];
    for (name, content, line, kind, token, expected) in rows {
        assert_eq!(
            set_block_token(content, line, kind, token, false),
            expected,
            "row {name}"
        );
    }
}
