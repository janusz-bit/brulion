//! Block-property and logbook edits read and write only the lines the parser reads as text:
//! fenced code (backtick and tilde fences) and `%%comments%%` stay byte for byte, and a new
//! property or drawer goes after the block's first line instead. Also `rename_links` never
//! writes a wiki target that would read as another link (`A#B`, `A|B`).

use brulion_dates::TimeZone;
use brulion_markdown::*;
use jiff::civil::{DateTime, datetime};
use proptest::prelude::*;

fn crlf(s: &str) -> String {
    s.replace('\n', "\r\n")
}

fn parsed_property(content: &str, line: usize, key: &str) -> (usize, Option<String>) {
    let note = parse_note("", content, &VaultConfig::default(), &TimeZone::UTC);
    let b = block_at_line(&note, line).expect("a block at the line");
    let block = &note.blocks[b];
    (
        block.own_end_line,
        block.properties.get(key).map(|v| v.to_qstring()),
    )
}

/// (name, content, key, value, expected) — the block at line 0, its own lines as parsed.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

const ROWS: &[Row] = &[
    (
        "backtick fence: set adds after line 0",
        "- item\n  ```\n  k:: old\n  ```\n",
        "k",
        "new",
        "- item\n  k:: new\n  ```\n  k:: old\n  ```\n",
    ),
    (
        "backtick fence: remove keeps the code line",
        "- item\n  ```\n  k:: old\n  ```\n",
        "k",
        "",
        "- item\n  ```\n  k:: old\n  ```\n",
    ),
    (
        "tilde fence: set",
        "- item\n  ~~~\n  k:: old\n  ~~~\n",
        "k",
        "new",
        "- item\n  k:: new\n  ~~~\n  k:: old\n  ~~~\n",
    ),
    (
        "tilde fence: remove",
        "- item\n  ~~~\n  k:: old\n  ~~~\n",
        "k",
        "",
        "- item\n  ~~~\n  k:: old\n  ~~~\n",
    ),
    (
        "inline comment: set",
        "- item\n  %% k:: old %%\n",
        "k",
        "new",
        "- item\n  k:: new\n  %% k:: old %%\n",
    ),
    (
        "inline comment: remove",
        "- item\n  %% k:: old %%\n",
        "k",
        "",
        "- item\n  %% k:: old %%\n",
    ),
    (
        "multi-line comment: set",
        "- item\n  %%\n  k:: old\n  %%\n",
        "k",
        "new",
        "- item\n  k:: new\n  %%\n  k:: old\n  %%\n",
    ),
    (
        "multi-line comment: remove",
        "- item\n  %%\n  k:: old\n  %%\n",
        "k",
        "",
        "- item\n  %%\n  k:: old\n  %%\n",
    ),
    (
        "a real property after the code is the one rewritten",
        "- item\n  ```\n  k:: old\n  ```\n  k:: real\n",
        "k",
        "new",
        "- item\n  ```\n  k:: old\n  ```\n  k:: new\n",
    ),
    (
        "a real property after the code is the one removed",
        "- item\n  ```\n  k:: old\n  ```\n  k:: real\n",
        "k",
        "",
        "- item\n  ```\n  k:: old\n  ```\n",
    ),
    (
        "a new key goes after the last real property, not into the code",
        "- item\n  x:: 1\n  ```\n  y:: 2\n  ```\n",
        "k",
        "v",
        "- item\n  x:: 1\n  k:: v\n  ```\n  y:: 2\n  ```\n",
    ),
    (
        "the indentation of a code line is not taken",
        "- item\n  ```\n      x:: 1\n  ```\n",
        "k",
        "v",
        "- item\n  k:: v\n  ```\n      x:: 1\n  ```\n",
    ),
    (
        "Polish key and value next to a commented duplicate",
        "- łąka\n  %% źródło:: stare %%\n  źródło:: łąka\n",
        "źródło",
        "ąćęłńóśźż",
        "- łąka\n  %% źródło:: stare %%\n  źródło:: ąćęłńóśźż\n",
    ),
];

#[test]
fn property_edits_skip_code_and_comments() {
    for &(name, content, key, value, expected) in ROWS {
        for (content, expected) in [
            (content.to_string(), expected.to_string()),
            (crlf(content), crlf(expected)),
        ] {
            let (own_end, _) = parsed_property(&content, 0, key);
            assert_eq!(
                set_block_property(&content, 0, own_end, key, value).as_deref(),
                Some(expected.as_str()),
                "{name} ({content:?})"
            );
        }
    }
}

#[test]
fn property_text_skips_code_and_comments() {
    let rows: &[(&str, Option<&str>)] = &[
        ("- item\n  ```\n  k:: old\n  ```\n", None),
        ("- item\n  ~~~\n  k:: old\n  ~~~\n", None),
        ("- item\n  %% k:: old %%\n", None),
        ("- item\n  %%\n  k:: old\n  %%\n", None),
        (
            "- item\n  ```\n  k:: old\n  ```\n  k:: real\n",
            Some("real"),
        ),
        ("- item\n  %% k:: old %%\n  K:: real\n", Some("real")),
    ];
    for &(content, expected) in rows {
        for content in [content.to_string(), crlf(content)] {
            let (own_end, parsed) = parsed_property(&content, 0, "k");
            assert_eq!(parsed.as_deref(), expected, "parser: {content:?}");
            assert_eq!(
                block_property_text(&content, 0, own_end, "k").as_deref(),
                expected,
                "{content:?}"
            );
        }
    }
}

#[test]
fn property_edge_cases() {
    // (content, key, value, expected) with own_end_line from the parser.
    let rows: &[(&str, &str, &str, &str)] = &[
        // the last line without a final break
        ("- a\n  k:: 1", "k", "", "- a"),
        ("- a\r\n  k:: 1", "k", "", "- a"),
        // before a lone "\r" ending
        ("- a\r  k:: 1\r", "k", "", "- a\r"),
        // duplicate keys: one value, then none
        ("- a\n  k:: 1\n  K:: 2\n", "k", "3", "- a\n  k:: 3\n"),
        ("- a\n  k:: 1\n  K:: 2\n", "k", "", "- a\n"),
        // a byte order mark before the first line
        ("\u{feff}- a\n", "k", "v", "\u{feff}- a\n  k:: v\n"),
        (
            "\u{feff}- a\n  ```\n  k:: 1\n  ```\n",
            "k",
            "v",
            "\u{feff}- a\n  k:: v\n  ```\n  k:: 1\n  ```\n",
        ),
        // tab indentation
        (
            "\t- a\n\t  ```\n\t  k:: 1\n\t  ```\n",
            "k",
            "v",
            "\t- a\n\t  k:: v\n\t  ```\n\t  k:: 1\n\t  ```\n",
        ),
        // Polish
        (
            "- a\n  źródło:: łąka\n",
            "źródło",
            "ąćęłńóśźż",
            "- a\n  źródło:: ąćęłńóśźż\n",
        ),
    ];
    for &(content, key, value, expected) in rows {
        let (own_end, _) = parsed_property(content, 0, key);
        assert_eq!(
            set_block_property(content, 0, own_end, key, value).as_deref(),
            Some(expected),
            "{content:?}"
        );
    }
}

fn at(h: i8, mi: i8) -> DateTime {
    datetime(2026, 11, 3, h, mi, 0, 0)
}

#[test]
fn logbook_edits_skip_code_and_comments() {
    let z = TimeZone::UTC;
    let drawer_after_first = "  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]\n  :END:\n";
    let rows: &[(&str, &str)] = &[
        ("- [ ] t\n", "  ```\n  :LOGBOOK:\n  :END:\n  ```\n"),
        ("- [ ] t\n", "  ~~~\n  :LOGBOOK:\n  :END:\n  ~~~\n"),
        ("- [ ] t\n", "  %%\n  :LOGBOOK:\n  :END:\n  %%\n"),
        ("- [ ] t\n", "  ```\n  k:: 1\n  ```\n"),
    ];
    for &(first, rest) in rows {
        let content = format!("{first}{rest}");
        let expected = format!("{first}{drawer_after_first}{rest}");
        for (content, expected) in [
            (content.clone(), expected.clone()),
            (crlf(&content), crlf(&expected)),
        ] {
            assert_eq!(
                start_task_clock(&content, 0, at(10, 0), &z),
                expected,
                "{content:?}"
            );
        }
    }
    // A running clock inside code is no clock of the task: nothing to stop, nothing read.
    let content =
        "- [ ] t\n  ```\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 09:00:00]\n  :END:\n  ```\n";
    for content in [content.to_string(), crlf(content)] {
        assert_eq!(stop_task_clock(&content, 0, at(10, 0), &z), content);
        assert!(task_logbook(&content, 0, &z).clocks.is_empty());
    }
    // A status change goes into a drawer of its own, not the one in the code.
    let content = "- [ ] t\n  ```\n  :LOGBOOK:\n  :END:\n  ```\n";
    let out = log_status_change(content, 0, TaskStatus::Todo, TaskStatus::Done, at(10, 0));
    assert!(
        out.ends_with("  ```\n  :LOGBOOK:\n  :END:\n  ```\n"),
        "{out:?}"
    );
    assert!(
        out.starts_with("- [ ] t\n  :LOGBOOK:\n  State \"DONE\""),
        "{out:?}"
    );
}

#[test]
fn rename_never_writes_a_target_that_reads_as_another_link() {
    for bad in ["A#B", "A|B", "A[[B", "A]]B"] {
        assert_eq!(
            rename_links("[[Stara]] i [[Stara|alias]]", "Stara", bad, "", ""),
            "[[Stara]] i [[Stara|alias]]",
            "{bad}"
        );
    }
    // Markdown links can hold such a name (encoded).
    assert_eq!(
        rename_links("[x](Stara.md)", "Stara", "A#B", "", ""),
        "[x](A%23B.md)"
    );
    assert_eq!(
        rename_links("[[Stara]]", "Stara", "Nowa łąka", "", ""),
        "[[Nowa łąka]]"
    );
}

// ---- randomized: block_property_text agrees with parse_note; protected lines survive ---------

#[derive(Debug, Clone)]
enum Piece {
    /// A text line (maybe a property).
    Text(&'static str),
    /// Lines that the parser never reads as text.
    Protected(Vec<String>),
}

fn text_line() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "k:: v",
        "K:: drugi",
        "x:: 1",
        "źródło:: łąka",
        "opis ąćęłńóśźż",
        "k:: ",
    ])
}

fn inner_line() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "k:: stare",
        "K:: kod",
        ":LOGBOOK:",
        ":END:",
        "tekst",
        "x:: 2",
    ])
}

fn piece() -> impl Strategy<Value = Piece> {
    prop_oneof![
        3 => text_line().prop_map(Piece::Text),
        1 => (prop::sample::select(vec!["```", "~~~", "%%"]), prop::collection::vec(inner_line(), 0..3))
            .prop_map(|(d, inner)| {
                let mut v = vec![d.to_string()];
                v.extend(inner.into_iter().map(str::to_string));
                v.push(d.to_string());
                Piece::Protected(v)
            }),
        1 => inner_line().prop_map(|l| Piece::Protected(vec![format!("%% {l} %%")])),
    ]
}

/// The note, and for each line whether it is protected.
fn build(pieces: &[Piece], eol: &str, final_eol: bool) -> (String, Vec<bool>) {
    let mut lines: Vec<(String, bool)> = vec![("- zadanie".to_string(), false)];
    for p in pieces {
        match p {
            Piece::Text(t) => lines.push((format!("  {t}"), false)),
            Piece::Protected(v) => lines.extend(v.iter().map(|l| (format!("  {l}"), true))),
        }
    }
    lines.push(("- następny".to_string(), false));
    let mut s = String::new();
    for (i, (l, _)) in lines.iter().enumerate() {
        s.push_str(l);
        if i + 1 < lines.len() || final_eol {
            s.push_str(eol);
        }
    }
    (s, lines.into_iter().map(|(_, p)| p).collect())
}

fn lines_with_eol(s: &str) -> Vec<&str> {
    s.split_inclusive('\n').collect()
}

proptest! {
    #[test]
    fn property_edits_agree_with_the_parser(
        pieces in prop::collection::vec(piece(), 0..6),
        crlf_eol in any::<bool>(),
        final_eol in any::<bool>(),
        value in prop::sample::select(vec!["", "nowa", "łąka ąćęłńóśźż"]),
    ) {
        let eol = if crlf_eol { "\r\n" } else { "\n" };
        let (content, protected) = build(&pieces, eol, final_eol);
        let (own_end, parsed) = parsed_property(&content, 0, "k");
        prop_assert_eq!(block_property_text(&content, 0, own_end, "k"), parsed);

        let out = set_block_property(&content, 0, own_end, "k", value).unwrap();
        let (_, after) = parsed_property(&out, 0, "k");
        prop_assert_eq!(after, (!value.is_empty()).then(|| value.to_string()));
        // Every protected line (code, comments) is still there, byte for byte, in order.
        let before = lines_with_eol(&content);
        let mut kept = lines_with_eol(&out).into_iter();
        for (i, l) in before.iter().enumerate() {
            if protected[i] {
                prop_assert!(kept.any(|o| o == *l), "line {} {:?} lost in {:?}", i, l, out);
            }
        }
        // Lines after the block stay as they were.
        let tail = format!("- następny{}", if final_eol { eol } else { "" });
        prop_assert!(out.ends_with(&tail), "{:?}", out);
    }
}
