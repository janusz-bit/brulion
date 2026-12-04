//! Property tests of the token edits (`tokenedit`): no body — tokens, Polish, emoji, combining
//! marks, `\r\n` / `\r`, inline code, journal links — and no range or argument makes them panic;
//! an edit changes only the bytes of its token (a removal also one adjacent space, or the token's
//! whitespace-only line with the line break before it); edits of the block's rule or priority
//! leave every line below the first as it was.

use brulion_dates::{Date, DateSpec};
use brulion_markdown::*;
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "📅",
    "📅 2026-10-20",
    "⏳ 2026-10-20 09:00",
    "🛫 2026-02-30",
    "➕ 2026-1-5",
    "✅ 2026-10-15",
    "❌ 2026-10-15",
    "🔁",
    "🔁 co tydzień",
    "🔁 every day",
    " kupić mleko",
    "⏰",
    "⏰ 2026-10-19 09:00",
    "⏰! 2026-10-19",
    "⏰\u{fe0f}! 2026-10-19 25:00",
    "(@2026-10-19 09:00)",
    "(@",
    "🔺",
    "⏫",
    "🔼\u{fe0f}",
    "🔽",
    "⏬",
    "[#A]",
    "[#B]",
    "[#C]",
    "[[2026-10-20]]",
    "![[2026-10-20|wtorek]]",
    "[[journals/2026-10-20.md]]",
    "[[20.10.2026]]",
    "[[Strona]]",
    "[[",
    "]]",
    "^abc-1",
    " ^k1",
    "#tag",
    "%%",
    "`",
    "2026-10-15",
    "10:00",
    ",",
    "żółw",
    "Zażółć gęślą jaźń",
    "😀",
    "👍🏽",
    "e\u{301}",
    "\u{301}",
    "\n",
    "\n",
    "\r\n",
    "\r",
    "\t",
    " ",
    " ",
    "  ",
    "\u{a0}",
    "\u{3000}",
    "- ",
    "[ ] ",
    "TODO ",
];

fn body() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..20).prop_map(|v| v.concat())
}

fn wild_body() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => body(),
        1 => (body(), any::<String>(), body()).prop_map(|(a, b, c)| a + &b + &c),
    ]
}

const ACTIONS: &[&str] = &[
    "set",
    "move",
    "shift",
    "alarm",
    "reminder",
    "addReminder",
    "remove",
    "recurrence",
    "priority",
    "blockRecurrence",
    "blockPriority",
    "explode",
    "",
];

fn arg() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        (-800i64..800).prop_map(Value::Int),
        any::<i64>().prop_map(Value::Int),
        any::<f64>().prop_map(Value::Double),
        any::<bool>().prop_map(Value::Bool),
        proptest::sample::select(
            &[
                "",
                "2026-10-22",
                "2026-10-22 18:30",
                " 2026-12-31 ",
                "9999-12-31 23:59",
                "jutro?",
                "co miesiąc",
                "every week on Monday when done",
                "kiedyś",
                "high",
                "lowest",
                "7",
                "true",
            ][..]
        )
        .prop_map(Value::from),
        (
            any::<bool>(),
            proptest::option::of(proptest::sample::select(
                &["", "codziennie", "every week", "nic"][..]
            ))
        )
            .prop_map(|(alarm, rule)| {
                let mut m = VariantMap::new();
                m.insert("alarm".into(), Value::Bool(alarm));
                if let Some(rule) = rule {
                    m.insert("recurrence".into(), Value::from(rule));
                }
                Value::Map(m)
            }),
    ]
}

fn context() -> TokenEditContext {
    TokenEditContext::new(Date::new(2026, 10, 27).unwrap())
}

/// `out` is `body` with only `[from, to)` replaced.
fn only_range_changed(body: &str, out: &str, from: usize, to: usize) -> bool {
    out.len() >= from + (body.len() - to)
        && out.starts_with(&body[..from])
        && out.ends_with(&body[to..])
}

/// `out` is `body` with one run removed that holds `[from, to)` and otherwise only white space.
fn only_range_removed(body: &str, out: &str, from: usize, to: usize) -> bool {
    if out.len() >= body.len() {
        return false;
    }
    let removed = body.len() - out.len();
    let prefix = body
        .bytes()
        .zip(out.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let x = prefix.min(from);
    let y = x + removed;
    y >= to
        && y <= body.len()
        && body.is_char_boundary(x)
        && body.is_char_boundary(y)
        && out.as_bytes()[..x] == body.as_bytes()[..x]
        && out.as_bytes()[x..] == body.as_bytes()[y..]
        && body[x..from].chars().all(char::is_whitespace)
        && body[to..y].chars().all(char::is_whitespace)
}

/// Every line below the first is kept.
fn lines_below_first_kept(body: &str, out: &str) -> bool {
    match body.find('\n') {
        Some(nl) => {
            out.ends_with(&body[nl..]) && out[..out.len() - (body.len() - nl)].find('\n').is_none()
        }
        None => !out.contains('\n'),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Any range, any action, any argument: no panic.
    #[test]
    fn never_panics(body in wild_body(), a in 0usize..200, b in 0usize..200,
                    action in proptest::sample::select(ACTIONS), x in arg(), y in arg()) {
        let (from, to) = (a.min(body.len()), b.min(body.len()));
        let c = context();
        let _ = apply_token_action(&body, from, to, action, &x, &y, &c);
        let _ = replace_token_range(&body, from, to, "");
        let _ = replace_token_range(&body, from, to, "📅 2026-01-01");
        let _ = token_at(&body, from, to);
        let _ = journal_link_at(&body, from, to, &c.config);
        let _ = token_ref_at(&body, from, to);
        let _ = set_journal_link_date(&body, from, to, Date::new(2026, 1, 1).unwrap(), &c.config);
        let _ = block_recurrence(&body);
        let _ = block_priority(&body);
        for kind in [TokenKind::Due, TokenKind::Reminder, TokenKind::Recurrence, TokenKind::Priority] {
            let _ = set_first_line_token(&body, kind, "⏰ 2026-10-19 09:00", false);
            let _ = set_first_line_token(&body, kind, "", true);
        }
    }

    /// A replacement keeps everything outside the range; one on character boundaries is exact.
    #[test]
    fn replacement_is_exact(body in wild_body(), a in 0usize..200, b in 0usize..200) {
        let (from, to) = (a.min(body.len()), b.min(body.len()));
        let out = replace_token_range(&body, from, to, "⏫");
        if from <= to && body.is_char_boundary(from) && body.is_char_boundary(to) {
            prop_assert_eq!(out, format!("{}⏫{}", &body[..from], &body[to..]));
        } else {
            prop_assert_eq!(out, body);
        }
    }

    /// Each edit on a token's chip changes only that token's bytes (a removal: with one adjacent
    /// space or its whitespace-only line); line endings elsewhere stay byte for byte.
    #[test]
    fn edits_are_local(body in body(), x in arg(), y in arg()) {
        let c = context();
        let masked = mask_inline_code(&body);
        for t in find_tokens(&masked) {
            // The chip's range as the renderer draws it: a rule's ends with the rule.
            let end = if t.kind == TokenKind::Recurrence {
                match recurrence_prefix(&masked, &t) {
                    Some((_, end)) => end,
                    None => continue,
                }
            } else {
                t.to
            };
            let Some(chip) = token_at(&body, t.from, end) else { continue };
            let (from, to) = (chip.from, chip.to);
            for action in ACTIONS {
                let out = apply_token_action(&body, from, to, action, &x, &y, &c);
                if out == body {
                    continue;
                }
                let local = match *action {
                    "blockRecurrence" | "blockPriority" => lines_below_first_kept(&body, &out),
                    // The reminder dialog may also set the block's rule (elsewhere on line one).
                    "reminder" if matches!(&y, Value::Map(m) if m.contains_key("recurrence")) => true,
                    _ => only_range_changed(&body, &out, from, to)
                        || only_range_removed(&body, &out, from, to),
                };
                prop_assert!(local, "{action} on {from}..{to} of {body:?} gave {out:?}");
            }
            // A date's new value replaces exactly the old one.
            if chip.has_date() {
                let spec = DateSpec::new(Date::new(2027, 3, 4).unwrap(), None);
                let out = set_token_date(&body, from, to, &spec);
                let (vf, vt) = (chip.value_from.unwrap(), chip.value_to.unwrap());
                prop_assert_eq!(out, format!("{}2027-03-04{}", &body[..vf], &body[vt..]));
            }
            // What names the token finds its chip again.
            if let Some(r) = token_ref_at(&body, t.from, end) {
                prop_assert_eq!(find_token_ref(&body, &r), Some((t.from, end)), "{:?}", r);
            }
        }
    }

    /// Setting a first-line token keeps every line below the first.
    #[test]
    fn first_line_edits_keep_other_lines(body in body(), append in any::<bool>(),
                                         token in proptest::sample::select(&["", "📅 2026-11-11", "🔁 every day", "⏫"][..])) {
        for kind in [TokenKind::Due, TokenKind::Recurrence, TokenKind::Priority] {
            let out = set_first_line_token(&body, kind, token, append);
            prop_assert!(lines_below_first_kept(&body, &out), "{body:?} → {out:?}");
        }
        for rule in ["", "co tydzień", "kiedyś tam"] {
            let out = set_block_recurrence(&body, rule);
            prop_assert!(lines_below_first_kept(&body, &out), "{body:?} → {out:?}");
        }
        for p in [Priority::None, Priority::Highest, Priority::Low] {
            let out = set_block_priority(&body, p);
            prop_assert!(lines_below_first_kept(&body, &out), "{body:?} → {out:?}");
        }
    }
}
