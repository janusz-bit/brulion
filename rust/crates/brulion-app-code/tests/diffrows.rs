//! `tst_gitdiffrows` (tests/app/gitpanel): the changes panel's pure rows — a diff's hunks with
//! their headers and the lines each changes (the same rule as `gitcli::Hunk`, so a hunk shown is
//! the hunk staged), unified and split rows, word changes, whitespace ignored, the whole file,
//! "skip" rows; found rows and a line's rich text (escaped); the file list as a tree; review
//! comments for the chat. Polish text, CRLF, empty texts.

use brulion_app_code::diffrows::{
    Change, DiffOptions, DiffRow, RowKind, Seg, TreeKind, diff_rows, find_rows, language_of,
    line_html, longest_line, review_comment, tree_rows,
};
use std::collections::HashMap;

fn numbered(count: usize) -> String {
    (1..=count).map(|i| format!("{i}\n")).collect()
}

fn kinds(rows: &[DiffRow]) -> Vec<&'static str> {
    rows.iter().map(|r| r.kind.name()).collect()
}

fn count(rows: &[DiffRow], kind: &str) -> usize {
    kinds(rows).iter().filter(|k| **k == kind).count()
}

fn change(path: &str) -> Change {
    let slash = path.rfind('/');
    Change {
        path: path.to_string(),
        status: "modified".to_string(),
        name: slash.map_or(path, |i| &path[i + 1..]).to_string(),
        dir: slash.map_or("", |i| &path[..i]).to_string(),
        ..Change::default()
    }
}

fn seg(text: &str, changed: bool) -> Seg {
    Seg {
        text: text.to_string(),
        changed,
    }
}

fn plain() -> DiffOptions {
    DiffOptions::default()
}

fn split() -> DiffOptions {
    DiffOptions {
        split: true,
        ..DiffOptions::default()
    }
}

#[test]
fn unified_hunks() {
    let changed = numbered(30)
        .replace("\n3\n", "\ntrzy\n")
        .replace("\n25\n", "\n25\nnowa po 25\n");
    let rows = diff_rows(&numbered(30), &changed, &plain());
    assert_eq!(count(&rows, "hunk"), 2);
    // hunk 1: lines 1–6 (3 replaced); a skip; hunk 2: 23–28 with one insertion; a skip at the end.
    assert_eq!(rows[0].kind, RowKind::Hunk);
    assert_eq!(rows[0].line, "@@ -1,6 +1,6 @@");
    assert_eq!(
        (
            rows[0].old_first,
            rows[0].old_last,
            rows[0].new_first,
            rows[0].new_last
        ),
        (3, 3, 3, 3)
    );
    assert_eq!(rows[3].kind, RowKind::Delete);
    assert_eq!(rows[3].old_no, 3);
    assert_eq!(rows[3].line, "3");
    assert_eq!(rows[4].kind, RowKind::Insert);
    assert_eq!(rows[4].new_no, 3);
    assert_eq!(rows[4].line, "trzy");
    let skip = rows.iter().position(|r| r.kind == RowKind::Skip).unwrap();
    assert_eq!(rows[skip].hidden_lines, 16); // 7 … 22
    let second = rows.iter().rposition(|r| r.kind == RowKind::Hunk).unwrap();
    assert_eq!(rows[second].line, "@@ -23,6 +23,7 @@");
    assert_eq!(rows[second].new_first, 26);
    assert_eq!(rows[second].new_last, 26);
    assert_eq!(rows[second].old_first, 26);
    assert_eq!(rows[second].hunk, 1);
    assert_eq!(rows.last().unwrap().kind, RowKind::Skip);
    assert_eq!(rows.last().unwrap().hidden_lines, 2); // 29, 30
    assert_eq!(rows[skip].hunk, -1);
}

#[test]
fn split_rows() {
    let rows = diff_rows("a\nb\nc\nd\n", "a\nB\nc\nx\ny\n", &split());
    assert_eq!(
        kinds(&rows),
        ["hunk", "equal", "change", "equal", "change", "insert"]
    );
    assert_eq!(rows[2].left_line, "b");
    assert_eq!(rows[2].right_line, "B");
    assert_eq!(rows[2].old_no, 2);
    assert_eq!(rows[2].new_no, 2);
    assert_eq!(rows[5].old_no, 0);
    assert_eq!(rows[5].new_no, 5);
    assert_eq!(rows[5].right_line, "y");
    assert_eq!(rows[1].line, "");
    assert_eq!(rows[1].left_line, "a");
    assert_eq!(rows[0].line, "@@ -1,4 +1,5 @@");
}

#[test]
fn word_changes() {
    let rows = diff_rows("zażółć gęślą jaźń\n", "zażółć GĘŚLĄ jaźń\n", &plain());
    assert_eq!(
        rows[1].segs,
        [
            seg("zażółć ", false),
            seg("gęślą", true),
            seg(" jaźń", false)
        ]
    );
    assert_eq!(rows[2].segs[1], seg("GĘŚLĄ", true));
    // Nothing in common: no highlight (the whole line is new).
    let other = diff_rows("abc\n", "xyz\n", &plain());
    assert!(other[1].segs.is_empty());
    // A word changed in its middle is marked whole.
    let mid = diff_rows("funkcja(stary)\n", "funkcja(nowy)\n", &plain());
    assert_eq!(mid[1].segs[1].text, "stary");
}

#[test]
fn ignore_whitespace() {
    let before = "if (x) {\n    return 1;\n}\n";
    let after = "if (x)  {\n\treturn 1;\n}\nnowa\n";
    assert_eq!(count(&diff_rows(before, after, &plain()), "delete"), 2);
    let options = DiffOptions {
        ignore_whitespace: true,
        ..plain()
    };
    let rows = diff_rows(before, after, &options);
    assert_eq!(count(&rows, "delete"), 0);
    assert_eq!(count(&rows, "insert"), 1);
    // The equal lines show the new text.
    assert_eq!(rows[1].line, "if (x)  {");
    assert!(diff_rows("a b\n", "a  b\n", &options).is_empty());
}

#[test]
fn whole_file() {
    let changed = numbered(30).replace("\n15\n", "\npiętnaście\n");
    let options = DiffOptions {
        context: -1,
        ..plain()
    };
    let rows = diff_rows(&numbered(30), &changed, &options);
    assert_eq!(count(&rows, "skip"), 0);
    assert_eq!(count(&rows, "hunk"), 1);
    assert_eq!(rows.len(), 1 + 29 + 2);
    assert_eq!(rows[0].line, "@@ -1,30 +1,30 @@");
    assert!(diff_rows(&numbered(5), &numbered(5), &options).is_empty());
}

#[test]
fn identical_and_empty() {
    assert!(diff_rows("same\n", "same\n", &plain()).is_empty());
    assert!(diff_rows("", "", &plain()).is_empty());
    // A new file: all inserted, the old side starting at 0.
    let added = diff_rows("", "a\nb\n", &plain());
    assert_eq!(kinds(&added), ["hunk", "insert", "insert"]);
    assert_eq!(added[0].line, "@@ -0,0 +1,2 @@");
    assert_eq!(added[0].new_first, 1);
    assert_eq!(added[0].new_last, 2);
    let deleted = diff_rows("a\nb\n", "", &plain());
    assert_eq!(deleted[0].line, "@@ -1,2 +0,0 @@");
    assert_eq!(deleted[0].old_last, 2);
    // A last line without a newline is a line.
    assert_eq!(count(&diff_rows("a", "b", &plain()), "insert"), 1);
}

#[test]
fn crlf() {
    let rows = diff_rows("a\r\nb\r\n", "a\nB\n", &plain());
    assert_eq!(kinds(&rows), ["hunk", "equal", "delete", "insert"]);
    assert_eq!(rows[2].line, "b");
}

#[test]
fn find() {
    let rows = diff_rows(
        "Żółw\nkot\npies\n",
        "Żółw\nKOT\npies\nżółw mały\n",
        &plain(),
    );
    // ("hunk" rows never; case-insensitive, Polish letters too.)
    assert_eq!(find_rows(&rows, "żółw"), [1, 5]);
    assert_eq!(find_rows(&rows, "kot"), [2, 3]);
    assert!(find_rows(&rows, "").is_empty());
    assert!(find_rows(&rows, "@@").is_empty());
    assert_eq!(longest_line(&rows), 9);
    assert_eq!(longest_line(&diff_rows("", "\tx\n", &plain())), 5);
}

fn palette(entries: &[(&str, &str)]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn html() {
    let segs = [seg("a ", false), seg("<b>", true)];
    let none = HashMap::new();
    assert_eq!(
        line_html("a <b>", &segs, "#ff0000", "", "#00ff00", true, "", &none),
        "<span style=\"white-space:pre-wrap\">a <span style=\"background-color:#ff0000\">&lt;b&gt;</span></span>"
    );
    assert_eq!(
        line_html("Kot i kot", &[], "#f00", "KOT", "#0f0", false, "", &none),
        "<span style=\"white-space:pre\"><span style=\"background-color:#0f0\">Kot</span> i <span style=\"background-color:#0f0\">kot</span></span>"
    );
    // Nothing to mark: plain text.
    assert_eq!(
        line_html("a <b>", &[], "#f00", "x", "#0f0", true, "", &none),
        ""
    );
    assert_eq!(line_html("", &[], "#f00", "", "#0f0", true, "", &none), "");

    // The syntax colours of the file's language.
    let colours = palette(&[
        ("keyword", "#c3a6ff"),
        ("string", "#9bd8a9"),
        ("number", "#f2b33d"),
        ("comment", "#777777"),
    ]);
    assert_eq!(
        line_html(
            "x = \"żółw\"  # 1",
            &[],
            "#f00",
            "",
            "#0f0",
            false,
            "python",
            &colours
        ),
        "<span style=\"white-space:pre\">x = <span style=\"color:#9bd8a9\">&quot;żółw&quot;</span>  <span style=\"color:#777777;font-style:italic\"># 1</span></span>"
    );
    // … with a changed word and a found one over them: both kept, the text escaped.
    let changed = [seg("if ", true), seg("a<2:", false)];
    assert_eq!(
        line_html(
            "if a<2:", &changed, "#f00", "a", "#0f0", false, "python", &colours
        ),
        "<span style=\"white-space:pre\"><span style=\"background-color:#f00;color:#c3a6ff\">if</span><span style=\"background-color:#f00\"> </span><span style=\"background-color:#0f0\">a</span>&lt;<span style=\"color:#f2b33d\">2</span>:</span>"
    );
    // No colours: an unknown language, no palette, a colour that is no colour (a quote in it).
    assert_eq!(
        line_html("x = 1", &[], "#f00", "", "#0f0", false, "klingon", &colours),
        ""
    );
    assert_eq!(
        line_html("x = 1", &[], "#f00", "", "#0f0", false, "python", &none),
        ""
    );
    let quote = palette(&[("number", "red\" onload=\"x")]);
    assert_eq!(
        line_html("x = 1", &[], "#f00", "", "#0f0", false, "python", &quote),
        ""
    );
}

#[test]
fn tree() {
    let changes = [
        change("src/app/ui/a.cpp"),
        change("src/app/ui/b.h"),
        change("src/core/c.cpp"),
        change("README.md"),
        change("docs/żółw.md"),
    ];
    let rows = tree_rows(&changes, &[]);
    let shown: Vec<String> = rows
        .iter()
        .map(|r| {
            format!(
                "{}{}{}",
                " ".repeat(r.depth as usize * 2),
                r.change.name,
                if r.kind == TreeKind::Folder { "/" } else { "" }
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            "docs/",
            "  żółw.md",
            "src/",
            "  app/ui/",
            "    a.cpp",
            "    b.h",
            "  core/",
            "    c.cpp",
            "README.md"
        ]
    );
    assert_eq!(rows[2].file_count, 3);
    assert_eq!(rows[3].change.path, "src/app/ui");
    // Folded: its files and folders left out.
    let folded = tree_rows(&changes, &["src".to_string()]);
    assert_eq!(folded.len(), 4);
    assert!(folded[2].collapsed);
    assert_eq!(folded[3].change.name, "README.md");
    assert!(tree_rows(&[], &[]).is_empty());
}

#[test]
fn comment() {
    let changed = numbered(10).replace("\n5\n", "\npięć\n");
    let rows = diff_rows(&numbered(10), &changed, &plain());
    // An inserted line alone: the new side's line, in the file's language.
    let insert = rows.iter().position(|r| r.kind == RowKind::Insert).unwrap() as i32;
    assert_eq!(
        review_comment("src/plik.cpp", &rows, insert, insert, "  Dlaczego?  "),
        "`src/plik.cpp` line 5:\n```cpp\npięć\n```\nDlaczego?\n"
    );
    // Across a change: as a diff.
    assert_eq!(
        review_comment("notatka.md", &rows, insert - 2, insert + 1, ""),
        "`notatka.md` lines 4–6:\n```diff\n 4\n-5\n+pięć\n 6\n```\n"
    );
    // Only a deleted line: the old line's number.
    let removed = diff_rows("a\nb\n", "a\n", &plain());
    assert_eq!(
        review_comment("x", &removed, 2, 2, "Po co?"),
        "`x` old line 2:\n```diff\n-b\n```\nPo co?\n"
    );
    // Backticks in the lines: a longer fence.
    let ticks = diff_rows("", "```kod```\n", &plain());
    assert!(review_comment("a.md", &ticks, 1, 1, "").contains("````markdown\n```kod```\n````"));
    // Split rows too.
    let split_rows = diff_rows("a\nb\n", "a\nB\n", &split());
    assert_eq!(
        review_comment("s.py", &split_rows, 2, 2, ""),
        "`s.py` line 2:\n```diff\n-b\n+B\n```\n"
    );
}

#[test]
fn languages() {
    let rows = [
        ("src/a.cpp", "cpp"),
        ("a.h", "cpp"),
        ("qml/X.qml", "qml"),
        ("README.MD", "markdown"),
        ("tests/CMakeLists.txt", "cmake"),
        ("flake.nix", "nix"),
        ("plik.xyz", ""),
        ("LICENSE", ""),
    ];
    for (path, language) in rows {
        assert_eq!(language_of(path), language, "{path}");
    }
}
