//! tst_sync_merge: three-way merge of notes (diff3 + union of concurrent insertions), of JSON
//! objects and of the personal dictionary.

#![allow(clippy::useless_vec)]

mod common;

use brulion_qtjson::{JsonFormat, Value, parse, to_json};
use brulion_sync::*;
use common::Mt19937;

fn compact(json: &str) -> String {
    to_json(&parse(json.as_bytes()).expect("json"), JsonFormat::Compact)
}

#[test]
fn split_join_round_trip() {
    for text in [
        "",
        "a",
        "a\n",
        "a\nb",
        "a\r\nb\r\n",
        "\n",
        "a\n\n",
        "ząb\r\nżółw",
        "\r\n",
        "x\ry",
    ] {
        let t = split_text(text);
        let eol = if t.eol.is_empty() { "\n" } else { t.eol };
        assert_eq!(join_lines(&t.lines, eol, t.final_newline), text, "{text:?}");
    }
}

#[test]
fn dominant_line_ending() {
    assert_eq!(split_text("a\r\nb\r\nc\n").eol, "\r\n");
    assert_eq!(split_text("a\nb\nc\r\n").eol, "\n");
    assert_eq!(split_text("a\r\nb\n").eol, "\r\n");
    assert!(split_text("abc").eol.is_empty());
    assert!(split_text("").lines.is_empty());
    assert_eq!(split_text("\n").lines, v![""]);
    assert!(split_text("\n").final_newline);
}

const CLEAN: &[(&str, &str, &str, &str, &str)] = &[
    (
        "one-sided changes",
        "# Lista\n- mleko\n- chleb\n- masło\n",
        "# Lista zakupów\n- mleko\n- chleb\n- masło\n",
        "# Lista\n- mleko\n- chleb\n- masło\n- jajka\n",
        "# Lista zakupów\n- mleko\n- chleb\n- masło\n- jajka\n",
    ),
    ("remote only", "a\n", "a\n", "b\n", "b\n"),
    ("local only", "a\n", "b\n", "a\n", "b\n"),
    ("same change", "a\n", "c\n", "c\n", "c\n"),
    (
        "journal appends (union)",
        "- 08:00 kawa\n",
        "- 08:00 kawa\n- 09:00 spotkanie z Łucją\n",
        "- 08:00 kawa\n- 12:30 obiad — żurek\n",
        "- 08:00 kawa\n- 09:00 spotkanie z Łucją\n- 12:30 obiad — żurek\n",
    ),
    (
        "union drops remote duplicates",
        "# Dziennik\n",
        "# Dziennik\n- [ ] kupić mleko\n- zadzwonić do mamy\n",
        "# Dziennik\n- [ ] kupić mleko\n- podlać kwiaty\n",
        "# Dziennik\n- [ ] kupić mleko\n- zadzwonić do mamy\n- podlać kwiaty\n",
    ),
    (
        "same lines in another order",
        "x\n",
        "x\n- b\n- c\n",
        "x\n- c\n- b\n",
        "x\n- b\n- c\n",
    ),
    (
        "independent edits",
        "a\nb\nc\nd\ne\nf\n",
        "A\nb\nc\nd\ne\nf\n",
        "a\nb\nc\nd\ne\nF\n",
        "A\nb\nc\nd\ne\nF\n",
    ),
    (
        "false conflict",
        "a\nb\nc\n",
        "a\nB\nc\n",
        "a\nB\nc\n",
        "a\nB\nc\n",
    ),
    (
        "false conflict plus local edit",
        "a\nb\nc\nd\n",
        "a\nB\nc\nD\n",
        "a\nB\nc\nd\n",
        "a\nB\nc\nD\n",
    ),
    (
        "empty base: union",
        "",
        "# Dziennik\n- rano\n",
        "# Dziennik\n- wieczorem\n",
        "# Dziennik\n- rano\n- wieczorem\n",
    ),
    (
        "empty base: superset",
        "",
        "a\nb\n",
        "a\nb\nc\n",
        "a\nb\nc\n",
    ),
    (
        "CRLF vs LF, local style kept",
        "a\r\nb\r\nc\r\n",
        "a\r\nb\r\nc\r\nd\r\n",
        "A\nb\nc\n",
        "A\r\nb\r\nc\r\nd\r\n",
    ),
    (
        "local removed final newline",
        "a\nb\n",
        "a\nb",
        "A\nb\n",
        "A\nb",
    ),
    (
        "remote added final newline",
        "a\nb",
        "a\nb\nc",
        "a\nb\n",
        "a\nb\nc\n",
    ),
    ("no final newlines", "a", "a\nb", "z\na", "z\na\nb"),
    ("empty local", "", "", "x\n", "x\n"),
    ("empty remote", "", "x\n", "", "x\n"),
    (
        "Polish lines",
        "Zażółć\ngęślą\njaźń\n",
        "Zażółć!\ngęślą\njaźń\n",
        "Zażółć\ngęślą\njaźń\nŹdźbło\n",
        "Zażółć!\ngęślą\njaźń\nŹdźbło\n",
    ),
    (
        "prepend and append",
        "środek\n",
        "początek\nśrodek\n",
        "środek\nkoniec\n",
        "początek\nśrodek\nkoniec\n",
    ),
    (
        "last line edited, remote appended after it",
        "- kawa\n- zadzwonić do hydraulika\n",
        "- kawa\n- zadzwonić do hydraulika — pilne\n",
        "- kawa\n- zadzwonić do hydraulika\n- Agent: kupić uszczelki 15 mm\n",
        "- kawa\n- zadzwonić do hydraulika — pilne\n- Agent: kupić uszczelki 15 mm\n",
    ),
    (
        "local appended, remote edited the last line",
        "- kawa\n- żółw\n",
        "- kawa\n- żółw\n- jeż\n",
        "- kawa\n- żółw błotny\n",
        "- kawa\n- żółw błotny\n- jeż\n",
    ),
    (
        "only line edited, remote appended",
        "- a\n",
        "- a, b\n",
        "- a\n- c\n- d\n",
        "- a, b\n- c\n- d\n",
    ),
    (
        "first line edited, remote prepended",
        "- a\n- b\n",
        "- A\n- b\n",
        "- z\n- a\n- b\n",
        "- z\n- A\n- b\n",
    ),
    (
        "edited and appended, remote appended",
        "- a\n- b\n",
        "- a\n- b!\n- c\n",
        "- a\n- b\n- d\n",
        "- a\n- b!\n- c\n- d\n",
    ),
    (
        "appended line already there once",
        "- a\n- b\n",
        "- a\n- b!\n- c\n",
        "- a\n- b\n- c\n",
        "- a\n- b!\n- c\n",
    ),
    (
        "no final newline, last line edited, remote appended",
        "- a\n- b",
        "- a\n- b!",
        "- a\n- b\n- c",
        "- a\n- b!\n- c",
    ),
    (
        "remote added before and after the edited line",
        "- a\n- b\n- c\n",
        "- a\n- B\n- c\n",
        "- a\n- x\n- b\n- y\n- c\n",
        "- a\n- x\n- B\n- y\n- c\n",
    ),
    (
        "local added before and after the line remote edited",
        "- a\n- b\n- c\n",
        "- a\n- x\n- b\n- y\n- c\n",
        "- a\n- B\n- c\n",
        "- a\n- x\n- B\n- y\n- c\n",
    ),
    (
        "remote added around two edited lines",
        "- a\n- b\n- c\n- d\n",
        "- a\n- B\n- C\n- d\n",
        "- a\n- x\n- b\n- c\n- y\n- d\n",
        "- a\n- x\n- B\n- C\n- y\n- d\n",
    ),
    (
        "both appended after the edited line, partly the same",
        "- a\n- b\n",
        "- a\n- b!\n- c\n",
        "- a\n- b\n- c\n- d\n",
        "- a\n- b!\n- c\n- d\n",
    ),
    (
        "edited and appended two, remote appended the first of them",
        "- a\n- b\n",
        "- a\n- b!\n- c\n- e\n",
        "- a\n- b\n- c\n",
        "- a\n- b!\n- c\n- e\n",
    ),
    (
        "remote edited and appended, local appended the same line",
        "- a\n- b\n",
        "- a\n- b\n- c\n",
        "- a\n- b!\n- c\n- e\n",
        "- a\n- b!\n- c\n- e\n",
    ),
    (
        "both prepended before the edited first line",
        "- a\n- b\n",
        "- x\n- A\n- b\n",
        "- y\n- a\n- b\n",
        "- y\n- x\n- A\n- b\n",
    ),
    (
        "both prepended the same line before the edited one",
        "- a\n",
        "- z\n- A\n",
        "- z\n- a\n",
        "- z\n- A\n",
    ),
    (
        "remote prepended before two lines edited with a line between them",
        "- a\n- b\n- c\n",
        "- a\n- B\n- nowy\n- C\n",
        "- a\n- x\n- b\n- c\n",
        "- a\n- x\n- B\n- nowy\n- C\n",
    ),
    (
        "remote appended after two lines edited with a line between them",
        "- a\n- b\n- c\n",
        "- a\n- B\n- nowy\n- C\n",
        "- a\n- b\n- c\n- y\n",
        "- a\n- B\n- nowy\n- C\n- y\n",
    ),
    (
        "edited one line and deleted the next, remote appended",
        "- a\n- b\n- c\n",
        "- a\n- B\n",
        "- a\n- b\n- c\n- d\n",
        "- a\n- B\n- d\n",
    ),
    (
        "CRLF without final newline, last line edited, remote appended",
        "- a\r\n- b",
        "- a\r\n- b!",
        "- a\r\n- b\r\n- c",
        "- a\r\n- b!\r\n- c",
    ),
    (
        "CRLF edited, remote appended with LF",
        "- a\r\n- b\r\n",
        "- a\r\n- b!\r\n",
        "- a\n- b\n- c\n",
        "- a\r\n- b!\r\n- c\r\n",
    ),
    (
        "remote appended a line with its newline to a file without one",
        "- a\n- b",
        "- a\n- b!",
        "- a\n- b\n- c\n",
        "- a\n- b!\n- c\n",
    ),
    (
        "local appended without a final newline, remote edited",
        "- a\n- b",
        "- a\n- b\n- c",
        "- a\n- B",
        "- a\n- B\n- c",
    ),
];

#[test]
fn merge3_clean() {
    for &(name, base, local, remote, expected) in CLEAN {
        let r = merge3(base, local, remote);
        assert!(r.clean, "{name}");
        assert_eq!(r.text, expected, "{name}");
        assert!(
            r.hunks.iter().all(|h| matches!(h, MergeHunk::Ok(_))),
            "{name}"
        );
    }
}

#[test]
fn union_hunks_are_joined() {
    let r = merge3(
        "- 08:00 kawa\n",
        "- 08:00 kawa\n- 09:00 spotkanie z Łucją\n",
        "- 08:00 kawa\n- 12:30 obiad — żurek\n",
    );
    assert_eq!(
        r.hunks,
        vec![MergeHunk::Ok(v![
            "- 08:00 kawa",
            "- 09:00 spotkanie z Łucją",
            "- 12:30 obiad — żurek"
        ])]
    );
}

#[test]
fn real_conflict_keeps_local_side() {
    let local = "tytuł\nZadanie: kupić bułki\nkoniec\n";
    let r = merge3(
        "tytuł\nZadanie: kupić chleb\nkoniec\n",
        local,
        "tytuł\nZadanie: kupić rogale\nkoniec\n",
    );
    assert!(!r.clean);
    assert_eq!(r.text, local);
    assert_eq!(
        r.hunks,
        vec![
            MergeHunk::Ok(v!["tytuł"]),
            MergeHunk::Conflict {
                base: v!["Zadanie: kupić chleb"],
                local: v!["Zadanie: kupić bułki"],
                remote: v!["Zadanie: kupić rogale"],
            },
            MergeHunk::Ok(v!["koniec"]),
        ]
    );
}

#[test]
fn delete_versus_modify_conflicts() {
    let r = merge3("a\nb\nc\n", "a\nc\n", "a\nB\nc\n");
    assert!(!r.clean);
    assert_eq!(r.text, "a\nc\n");
}

#[test]
fn emptied_local_versus_remote_edit_conflicts() {
    assert!(!merge3("a\n", "", "a\nb\n").clean);
}

#[test]
fn adjacent_changes_that_are_not_only_additions_conflict() {
    assert!(!merge3("- a\n- b\n", "- a\n", "- a\n- b\n- c\n").clean);
    let r = merge3("- a\n- b\n", "- a\n- b1\n", "- a\n- b2\n- c\n");
    assert!(!r.clean);
    assert_eq!(r.text, "- a\n- b1\n");
}

#[test]
fn additions_that_cannot_be_placed_conflict() {
    let rows = [
        ("- a\n- b\n- c\n", "- A\n- B\n- c\n", "- a\n- x\n- b\n- c\n"),
        ("- a\n- b\n- c\n", "- a\n- x\n- b\n- c\n", "- A\n- B\n- c\n"),
        (
            "- a\n- b\n- c\n",
            "- a\n- B\n- y\n- c\n",
            "- a\n- x\n- b\n- z\n- c\n",
        ),
        ("- a\n- b\n", "- b\n", "- x\n- a\n- b\n"),
        ("- a\n", "", "- a\n- b\n"),
        ("- a\n", "- a\n- b\n", ""),
    ];
    for (base, local, remote) in rows {
        let r = merge3(base, local, remote);
        assert!(!r.clean, "{base:?} {local:?} {remote:?}");
        let merged = split_text(&r.text).lines;
        for line in split_text(local).lines {
            assert!(merged.contains(&line), "{line}");
        }
    }
}

/// Random notes: one side edits lines in place (and maybe adds lines), the other only adds
/// lines; the merge applies both — never a line dropped, doubled or moved past another — or
/// reports a conflict where an addition cannot be placed for sure. (The C++ draws its rounds
/// from QRandomGenerator; here from mt19937: other rounds, the same property.)
#[test]
fn edits_and_additions_merge_exactly() {
    for (eol, final_newline) in [("\n", true), ("\n", false), ("\r\n", true), ("\r\n", false)] {
        let mut rng = Mt19937::new(20_261_023);
        let text = |lines: &[String]| join_lines(lines, eol, final_newline);
        let (mut clean, mut rounds) = (0, 0);
        for round in 0..600 {
            let n = 1 + rng.below(7);
            let editor_adds = round % 2 == 1;
            let mut base = Vec::new();
            let mut edited = Vec::new();
            for i in 0..n {
                base.push(format!("- wiersz {i} żółw"));
                edited.push(rng.below(100) < 40);
            }
            let mut editor_added = vec![Vec::<String>::new(); n + 1];
            let mut adder_added = vec![Vec::<String>::new(); n + 1];
            let mut serial = 0;
            for p in 0..=n {
                if editor_adds && rng.below(100) < 20 {
                    for _ in 0..1 + rng.below(2) {
                        serial += 1;
                        editor_added[p].push(format!("- dopisany przy edycji {serial}"));
                    }
                }
                if rng.below(100) < 35 {
                    for _ in 0..1 + rng.below(2) {
                        serial += 1;
                        adder_added[p].push(format!("- dopisany gdzie indziej {serial} ąę"));
                    }
                }
            }
            let changed = |p: usize| {
                if edited[p] {
                    format!("{} (zmiana)", base[p])
                } else {
                    base[p].clone()
                }
            };
            let (mut editor, mut adder) = (Vec::new(), Vec::new());
            let mut must_be_clean = !editor_adds;
            for p in 0..=n {
                editor.extend_from_slice(&editor_added[p]);
                adder.extend_from_slice(&adder_added[p]);
                if p < n {
                    editor.push(changed(p));
                    adder.push(base[p].clone());
                }
                if p > 0 && p < n && edited[p - 1] && edited[p] && !adder_added[p].is_empty() {
                    must_be_clean = false;
                }
            }
            for editor_is_local in [true, false] {
                rounds += 1;
                let mut expected = Vec::new();
                for p in 0..=n {
                    let after_edit = p > 0 && edited[p - 1];
                    let before_edit = p < n && edited[p];
                    let editor_first = if after_edit {
                        true
                    } else if before_edit {
                        false
                    } else {
                        editor_is_local
                    };
                    if editor_first {
                        expected.extend_from_slice(&editor_added[p]);
                        expected.extend_from_slice(&adder_added[p]);
                    } else {
                        expected.extend_from_slice(&adder_added[p]);
                        expected.extend_from_slice(&editor_added[p]);
                    }
                    if p < n {
                        expected.push(changed(p));
                    }
                }
                let (local, remote) = if editor_is_local {
                    (text(&editor), text(&adder))
                } else {
                    (text(&adder), text(&editor))
                };
                let r = merge3(&text(&base), &local, &remote);
                if r.clean {
                    clean += 1;
                    assert_eq!(r.text, text(&expected), "local {local:?} remote {remote:?}");
                } else {
                    assert!(!must_be_clean, "local {local:?} remote {remote:?}");
                }
            }
        }
        assert!(clean * 10 > rounds * 7, "{clean} of {rounds}");
    }
}

#[test]
fn conflicting_insertions_inside_text_are_unioned() {
    let r = merge3("a\nz\n", "a\nL1\nL2\nz\n", "a\nR1\nz\n");
    assert!(r.clean);
    assert_eq!(r.text, "a\nL1\nL2\nR1\nz\n");
}

#[test]
fn union_lines_cases() {
    assert_eq!(union_lines(&v!["a", "b"], &v!["a", "c"]), v!["a", "b", "c"]);
    assert_eq!(union_lines(&v![], &v!["x"]), v!["x"]);
    assert_eq!(union_lines(&v!["x"], &v![]), v!["x"]);
    assert!(union_lines(&v![], &v![]).is_empty());
}

#[test]
fn union_lines_treats_duplicates_as_multiset() {
    assert_eq!(union_lines(&v!["- a"], &v!["- a", "- a"]), v!["- a", "- a"]);
}

#[test]
fn merge_word_set3_rows() {
    let a101 = "ą".repeat(101);
    let e100 = "ę".repeat(100);
    let rows: Vec<(&str, String, String, String, String)> = vec![
        (
            "both add",
            "kot\n".into(),
            "kot\nżółw\n".into(),
            "Kraków\nkot\n".into(),
            "Kraków\nkot\nżółw\n".into(),
        ),
        (
            "one removes",
            "kot\npies\n".into(),
            "kot\n".into(),
            "kot\npies\n".into(),
            "kot\n".into(),
        ),
        (
            "removes and adds",
            "kot\npies\n".into(),
            "pies\n".into(),
            "kot\npies\nźdźbło\n".into(),
            "pies\nźdźbło\n".into(),
        ),
        (
            "both remove the same",
            "a\nb\n".into(),
            "b\n".into(),
            "b\n".into(),
            "b\n".into(),
        ),
        (
            "no base: a union",
            "".into(),
            "Łódź\nkot\n".into(),
            "kot\nPoznań\n".into(),
            "Poznań\nkot\nŁódź\n".into(),
        ),
        (
            "removed, added back elsewhere",
            "kot\n".into(),
            "".into(),
            "kot\n".into(),
            "".into(),
        ),
        (
            "CRLF, blanks, spaces, duplicates",
            "kot\r\n".into(),
            "kot\r\n\r\n  żółw \r\nżółw\r\n".into(),
            "kot\n".into(),
            "kot\nżółw\n".into(),
        ),
        (
            "a line over 100 characters is no word",
            "".into(),
            format!("{a101}\nkot\n"),
            e100.clone(),
            format!("kot\n{e100}\n"),
        ),
        (
            "letter case is a word of its own",
            "".into(),
            "Kraków\n".into(),
            "kraków\n".into(),
            "Kraków\nkraków\n".into(),
        ),
    ];
    for (name, base, local, remote, merged) in rows {
        assert_eq!(merge_word_set3(&base, &local, &remote), merged, "{name}");
        assert_eq!(
            merge_word_set3(&base, &remote, &local),
            merged,
            "{name} (swapped)"
        );
    }
}

#[test]
fn json_keys_changed_on_different_sides() {
    let out = merge_json3(
        r#"{"journalsFolder":"journals","weekStartsOn":1}"#,
        r#"{"journalsFolder":"dziennik","weekStartsOn":1}"#,
        r#"{"journalsFolder":"journals","weekStartsOn":0,"extra":"ź"}"#,
    )
    .expect("merged");
    assert_eq!(
        compact(&out),
        compact(r#"{"journalsFolder":"dziennik","weekStartsOn":0,"extra":"ź"}"#)
    );
}

#[test]
fn json_local_wins_and_deletions_propagate() {
    let out = merge_json3(
        r#"{"a":1,"b":2,"c":3}"#,
        r#"{"a":10,"b":2,"c":3}"#,
        r#"{"a":20,"c":3}"#,
    );
    assert_eq!(compact(&out.unwrap()), r#"{"a":10,"c":3}"#);
    let deleted = merge_json3(r#"{"a":1,"b":2}"#, r#"{"a":1}"#, r#"{"a":1,"b":2}"#);
    assert_eq!(compact(&deleted.unwrap()), r#"{"a":1}"#);
    let nested = merge_json3(
        r#"{"o":{"x":[1,2]}}"#,
        r#"{"o":{"x":[1,2]}}"#,
        r#"{"o":{"x":[1,2,3]}}"#,
    );
    assert_eq!(compact(&nested.unwrap()), r#"{"o":{"x":[1,2,3]}}"#);
}

#[test]
fn json_rejects_invalid_sides() {
    assert!(merge_json3("{}", "{oops", "{}").is_none());
    assert!(merge_json3("{}", "{}", "[1]").is_none());
}

#[test]
fn json_invalid_base_counts_as_empty() {
    assert_eq!(
        merge_json3("garbage", r#"{"a":1}"#, r#"{"b":2}"#).unwrap(),
        "{\n    \"a\": 1,\n    \"b\": 2\n}\n"
    );
}

#[test]
fn json_empty_text_and_bom() {
    let out = merge_json3("", "", "\u{feff}{\"ą\":\"ę\"}").unwrap();
    assert_eq!(compact(&out), r#"{"ą":"ę"}"#);
    assert!(out.ends_with('\n'));
    assert!(matches!(parse(out.as_bytes()), Ok(Value::Object(_))));
}

#[test]
fn json_special_keys_are_data() {
    let out = merge_json3("{}", r#"{"__proto__":{"x":1}}"#, "{}").unwrap();
    assert!(out.contains("\"__proto__\""));
}

#[test]
fn long_note_with_many_blank_lines_merges_quickly() {
    let lines: Vec<String> = (0..4000)
        .map(|i| {
            if i % 2 == 1 {
                String::new()
            } else {
                format!("akapit numer {i} — zażółć")
            }
        })
        .collect();
    let base = lines.join("\n") + "\n";
    let start = std::time::Instant::now();
    let r = merge3(
        &base,
        &format!("nowy początek\n{base}"),
        &format!("{base}nowy koniec\n"),
    );
    assert!(start.elapsed().as_millis() < 20_000);
    assert!(r.clean);
    assert_eq!(r.text, format!("nowy początek\n{base}nowy koniec\n"));
}

#[test]
fn huge_notes_do_not_overflow_the_stack() {
    let lines: Vec<String> = (0..200_000).map(|i| format!("w{i}")).collect();
    let base = lines.join("\n");
    let r = merge3(&base, &format!("L\n{base}"), &format!("{base}\nR"));
    assert!(r.clean);
    assert!(r.text.starts_with("L\nw0\n"));
    assert!(r.text.ends_with("w199999\nR"));
    let u = merge3("", &base, &format!("{base}\nnowa"));
    assert!(u.clean);
    assert_eq!(u.text, format!("{base}\nnowa"));
}
