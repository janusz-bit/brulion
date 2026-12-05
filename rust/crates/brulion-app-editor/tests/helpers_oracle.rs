//! The differential test: every input of `qt_helpers.txt.gz` (written by `oracle/helpers.py` from
//! what the C++ editor helpers answered: input rules on generated typing, block moves on generated
//! outlines, `stopTaskClocksIn` on generated pages) gives the same answer here, byte for byte. The
//! C++ counts positions in UTF-16 units: the Rust's byte positions are converted to compare them,
//! and compared as bytes with the generator's own conversion too.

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

#[test]
fn the_cpp_helpers_answer_the_same() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/qt_helpers.txt.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let mut counts = [0usize; 3];
    let mut differ = Vec::new();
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
}
