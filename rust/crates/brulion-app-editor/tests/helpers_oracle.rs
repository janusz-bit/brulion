//! The differential test: every input of `qt_helpers.txt.gz` (written by `oracle/helpers.py` from
//! what the C++ editor helpers answered: input rules on generated typing, block moves on generated
//! outlines, `stopTaskClocksIn` on generated pages) gives the same answer here, byte for byte. The
//! C++ counts positions in UTF-16 units: the Rust's byte positions are converted to compare them,
//! and compared as bytes with the generator's own conversion too. [`WRONG_MOVES`] lists where the
//! C++ was wrong.

mod oracle_common;

use std::io::Read;

use brulion_app_editor::blockmove::{
    BlockPlace, MoveStep, PlaceTarget, apply_move_step, place_target, plan_block_move,
};
use brulion_app_editor::inputrules::{
    InputRule, InputRuleHit, input_rule_hit, input_rule_match, input_rule_protected,
    source_input_rule_protected,
};
use brulion_app_editor::taskhelpers::stop_task_clocks_in;
use brulion_markdown::BlockDocument;
use brulion_text_offsets::utf16_offset;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use oracle_common::{
    LEFT_OPEN, WrongAnswers, has_same_lines, is_listed, misread_items, outline, unindented,
};

const F: char = '\u{1f}';

fn unhex(text: &str) -> String {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect();
    String::from_utf8(bytes).expect("UTF-8")
}

fn hit16(text: &str, hit: &Option<InputRuleHit>) -> String {
    hit.as_ref().map_or("-".into(), |h| {
        format!(
            "{},{},{}",
            utf16_offset(text, h.from),
            utf16_offset(text, h.to),
            h.replace
        )
    })
}

fn hit8(hit: &Option<InputRuleHit>) -> String {
    hit.as_ref()
        .map_or("-".into(), |h| format!("{},{}", h.from, h.to))
}

/// `protected` at every UTF-16 position of `text` ("x" inside a surrogate pair).
fn positions(text: &str, protected: impl Fn(&str, usize) -> bool) -> String {
    let mut out = String::new();
    for (byte, c) in text.char_indices() {
        out.push(if protected(text, byte) { '1' } else { '0' });
        if c.len_utf16() == 2 {
            out.push('x');
        }
    }
    out.push(if protected(text, text.len()) {
        '1'
    } else {
        '0'
    });
    out
}

fn rules_answer(f: &[&str]) -> String {
    let text = f[0];
    let rules: Vec<InputRule> = f[3]
        .split('\u{1e}')
        .filter(|r| !r.is_empty())
        .map(|r| {
            let p: Vec<&str> = r.split('\u{1d}').collect();
            InputRule {
                r#match: p[0].into(),
                replace: p[1].into(),
                word: p[2] == "1",
            }
        })
        .collect();
    let cursor: usize = f[4].parse().unwrap();
    let typed: usize = f[5].parse().unwrap();
    let m = input_rule_match(text, cursor, typed, &rules);
    let h = input_rule_hit(text, cursor, typed, &rules);
    [
        hit16(text, &m),
        hit16(text, &h),
        positions(text, input_rule_protected),
        positions(text, source_input_rule_protected),
        hit8(&m),
        hit8(&h),
    ]
    .join("\u{1f}")
}

fn target_text(doc: &BlockDocument, t: Option<PlaceTarget>) -> String {
    let row = |uid: u64| -> String {
        if uid == 0 {
            "-1".into()
        } else {
            doc.index_of_uid(uid).map_or("-1".into(), |r| r.to_string())
        }
    };
    t.map_or("-".into(), |t| {
        format!("{},{}", row(t.parent), row(t.before))
    })
}

fn move_answer(f: &[&str]) -> String {
    let mut doc = BlockDocument::new(f[0]);
    let first: usize = f[1].parse().unwrap();
    let last: usize = f[2].parse().unwrap();
    let place = BlockPlace {
        gap: f[3].parse().unwrap(),
        depth: f[4].parse().unwrap(),
    };
    let without = target_text(&doc, place_target(&doc, place, None));
    let with = target_text(&doc, place_target(&doc, place, Some(first..last + 1)));
    let mut letters = "-".to_owned();
    let mut after = String::new();
    if let Some(steps) = plan_block_move(&doc, first, last, place) {
        letters.clear();
        let tops = doc.range_tops(first, last);
        let a = doc.at(tops[0]).uid;
        let b = doc.at(*tops.last().unwrap()).uid;
        for s in steps {
            letters.push(match s {
                MoveStep::Up => 'U',
                MoveStep::Down => 'D',
                MoveStep::Indent => 'I',
                MoveStep::Outdent => 'O',
            });
            if !apply_move_step(&mut doc, a, b, s).changed() {
                letters.push('!');
            }
        }
        after = doc.text();
    }
    [letters, after, without, with].join("\u{1f}")
}

fn stop_answer(f: &[&str]) -> String {
    let now: DateTime = f[1].replace(' ', "T").parse().unwrap();
    let keep: i64 = f[2].parse().unwrap();
    stop_task_clocks_in(f[0], now, &TimeZone::UTC, usize::try_from(keep).ok())
}

/// What was wrong in the C++'s answer to a move.
#[derive(Debug, Clone, Copy)]
enum Wrong {
    /// The note reads as another outline than the place says.
    Outline,
    /// "Cannot go there": a step on the way had done one of the things listed for `Outline`, and
    /// the plan ended elsewhere.
    Refused,
    /// The right outline, after a step that did nothing: the one before it, a move at the same
    /// level, had put the block under the item above already.
    IdleStep,
    /// The right outline, with an item where only the outline shows it so ([`misread_items`]).
    Place,
}

/// The moves (lines of the file) the C++ answered wrongly, each with what happened.
const WRONG_MOVES: &[(Wrong, &str, &[usize])] = &[
    (
        Wrong::Outline,
        "an item that passed a block outside the list, or a list it left, was read as the parent \
         or the child of the list on the other side, indented otherwise",
        &[
            3781, 3822, 3825, 4035, 4574, 5351, 7036, 7466, 7517, 7807, 7808, 7811,
        ],
    ),
    (
        Wrong::Outline,
        "siblings indented otherwise than the first one came out a level up or down",
        &[5449, 5535],
    ),
    (
        Wrong::Outline,
        "a heading that a list moved past was indented with it, as code",
        &[5795],
    ),
    (
        Wrong::Refused,
        "a step on the way did one of these",
        &[
            3275, 3440, 3443, 3795, 3895, 3945, 4328, 4420, 4796, 4800, 4805, 5164, 5241, 5348,
            5456, 5654, 5656, 6082, 6344, 6456, 7032, 7033, 7134, 7136, 7464, 7467, 7513, 7566,
            7809, 7810, 7836, 7837, 7838, 7840, 8243, 8269, 8347, 8350, 8421, 8624, 8636, 8646,
            8729,
        ],
    ),
    (
        Wrong::IdleStep,
        "a step on the way did one of these",
        &[3898, 4272, 4417, 5459, 6078, 8238],
    ),
    (
        Wrong::Place,
        "the first child of an item stood so far behind its text that it is code to others",
        &[
            3231, 3414, 4404, 4444, 4592, 4917, 5903, 6443, 6602, 6786, 6789, 7183, 7311, 7489,
            7879, 8837,
        ],
    ),
    (
        Wrong::Place,
        "the first child of an item stood before its text, where it is a sibling to others",
        &[3003, 5763, 6876, 7380, 7383, 8767],
    ),
    (
        Wrong::Place,
        "an item's lines without indentation became the text of the item it was put under",
        &[4865, 5260, 6171, 6996, 7593],
    ),
];

/// Whether a move's answer differs from the C++'s as [`WRONG_MOVES`] says of line `n`. (Where the
/// place is, before and without the moved blocks, must be the same.)
fn is_wrong_move(n: usize, cpp: &str, rust: &str) -> bool {
    let (cpp, rust): (Vec<&str>, Vec<&str>) = (cpp.split(F).collect(), rust.split(F).collect());
    let mut listed = WRONG_MOVES.iter().filter(|(_, _, at)| at.contains(&n));
    let Some((wrong, _, _)) = listed.next() else {
        return false;
    };
    let other_outline = outline(cpp[1]) != outline(rust[1]);
    let as_listed = match wrong {
        Wrong::Outline => cpp[0] != "-" && other_outline && has_same_lines(cpp[1], rust[1]),
        Wrong::Refused => cpp[0] == "-",
        Wrong::IdleStep => cpp[0].contains('!') && !other_outline,
        Wrong::Place => {
            let (cpp_note, rust_note) = (cpp[1], rust[1]);
            cpp[0] == rust[0]
                && !other_outline
                && unindented(cpp_note) == unindented(rust_note)
                && misread_items(rust_note) < misread_items(cpp_note)
        }
    };
    as_listed && rust[0] != "-" && !rust[0].contains('!') && cpp[2..] == rust[2..]
}

#[test]
fn the_cpp_helpers_answer_the_same() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/qt_helpers.txt.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let mut counts = [0usize; 3];
    let mut differ = Vec::new();
    let mut wrong = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let mut parts = line.split('\t');
        let mode = parts.next().unwrap();
        let input = unhex(parts.next().unwrap());
        let expected = unhex(parts.next().unwrap());
        let f: Vec<&str> = input.split(F).collect();
        let (got, k) = match mode {
            "rules" => (rules_answer(&f), 0),
            "move" => (move_answer(&f), 1),
            "stop" => (stop_answer(&f), 2),
            other => panic!("mode {other}"),
        };
        counts[k] += 1;
        if got != expected {
            if mode == "move" && is_wrong_move(n, &expected, &got) {
                wrong.push(n);
                continue;
            }
            differ.push(format!(
                "#{n} {mode} {input:?}\n  C++:  {expected:?}\n  Rust: {got:?}"
            ));
        }
    }
    assert!(counts[0] >= 2000 && counts[1] >= 2000, "{counts:?}");
    assert!(
        differ.is_empty(),
        "{} of {} differ:\n{}",
        differ.len(),
        text.lines().count(),
        differ[..differ.len().min(10)].join("\n")
    );
    for (_, why, at) in WRONG_MOVES {
        for n in *at {
            assert!(wrong.contains(n), "#{n} no longer differs ({why})");
        }
    }
}

/// A listed difference is only that one: a note that lost or changed more is a fault.
#[test]
fn a_listed_difference_hides_no_other() {
    let outlines = [(1, "another outline"), (2, LEFT_OPEN)].map(|(script, why)| {
        let at: &[(usize, usize)] = if script == 1 { &[(1, 0)] } else { &[(2, 0)] };
        WrongAnswers { why, at }
    });
    let places = [WrongAnswers {
        why: "a place",
        at: &[(3, 0)],
    }];
    let (cpp, open) = (
        "- TODO żółw\n\t\t- Ryba\n\n1. Pies\n",
        "- ```\n\t- Ryba\n- Kot\n",
    );
    for (script, cpp, rust, expected) in [
        (1, cpp, "- TODO żółw\n- Ryba\n\n2. Pies\n", true),
        (1, cpp, "", false),
        (1, cpp, "- TODO\n- Ryba\n\n1. Pies\n", false),
        (2, open, "- ```\n  ```\n\t- Ryba\n- Kot\n", true),
        (2, open, "- ```\n\t- Ryba\n  ```\n- Kot\n", false),
        (2, open, "```\n- ```\n\t- Ryba\n- Kot\n", false),
        (3, cpp, "- TODO żółw\n\t- Ryba\n\n1. Pies\n", true),
        (3, cpp, "7. TODO żółw\n\t- Ryba\n\n1. Pies\n", false),
        (3, cpp, "- TODO żółw\n\t- Ryba\n1. Pies\n", false),
        (3, cpp, "- TODO żółw\n\t- Ryba\n\n1. Pies", false),
    ] {
        let listed = is_listed(&outlines, &places, (script, 0), cpp, rust);
        assert_eq!(listed, expected, "{script}: {rust:?}");
    }
}
