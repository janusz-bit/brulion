//! The port of `tests/core/syntax/tst_syntax_luau.cpp`: spans of every kind, the state long
//! strings and comments carry from line to line, interpolated strings, Polish text, malformed and
//! hostile code.

use brulion_syntax::*;
use std::time::Instant;

/// The spans as "kind:text" words, in order: easy to read in a failure.
fn describe(text: &str, spans: &[LuauSpan]) -> String {
    spans
        .iter()
        .map(|s| {
            format!(
                "{}:{}",
                luau_token_name(s.kind),
                &text[s.from..s.from + s.length]
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

#[test]
fn line() {
    let rows: &[(&str, &str, &str)] = &[
        ("empty", "", ""),
        (
            "keywords",
            "local x = 1 if x then return end",
            "keyword:local | number:1 | keyword:if | keyword:then | keyword:return | keyword:end",
        ),
        (
            "constants",
            "x = nil or true and false",
            "constant:nil | keyword:or | constant:true | keyword:and | constant:false",
        ),
        (
            "brulion and its fields",
            "brulion.command(\"hi\", fn)",
            "builtin:brulion | api:command | string:\"hi\"",
        ),
        (
            "brulion.ui chain",
            "return brulion.ui.text(\"Żółw\")",
            "keyword:return | builtin:brulion | api:ui | api:text | string:\"Żółw\"",
        ),
        ("a field named b is no b", "t.b.command()", ""),
        (
            "brulion after concatenation",
            "x = a .. brulion.today()",
            "builtin:brulion | api:today",
        ),
        ("the old name b", "b.today()", "builtin:b | api:today"),
        (
            "library",
            "local n = string.len(s) + math.floor(2.5)",
            "keyword:local | builtin:string | builtin:math | number:2.5",
        ),
        (
            "library field is not coloured",
            "string.format(\"%d\", 3)",
            "builtin:string | string:\"%d\" | number:3",
        ),
        (
            "function name",
            "local function walk(blocks, depth)",
            "keyword:local | keyword:function | function:walk",
        ),
        (
            "method name",
            "function M.go:run() end",
            "keyword:function | function:M.go:run | keyword:end",
        ),
        (
            "anonymous function",
            "f = function(a) return a end",
            "keyword:function | keyword:return | keyword:end",
        ),
        (
            "numbers",
            "x = 0x1F + 0b1010 + 1_000 + 2.5e-3 + .5",
            "number:0x1F | number:0b1010 | number:1_000 | number:2.5e-3 | number:.5",
        ),
        (
            "range is no number dot",
            "for i = 1, 10 do end",
            "keyword:for | number:1 | number:10 | keyword:do | keyword:end",
        ),
        ("digit in a name", "local x2 = y3", "keyword:local"),
        (
            "strings with escapes",
            r#"s = "a \"q\" b" .. 'it\'s'"#,
            r#"string:"a \"q\" b" | string:'it\'s'"#,
        ),
        (
            "unclosed quote",
            "s = \"zażółć gęślą",
            "string:\"zażółć gęślą",
        ),
        (
            "long string on one line",
            "s = [==[ a ]] b ]==] .. x",
            "string:[==[ a ]] b ]==]",
        ),
        (
            "comment",
            "x = 1 -- to jest komentarz: local",
            "number:1 | comment:-- to jest komentarz: local",
        ),
        (
            "long comment on one line",
            "--[[ a ]] local y",
            "comment:--[[ a ]] | keyword:local",
        ),
        ("comment in a string", "s = \"-- no\"", "string:\"-- no\""),
        (
            "interpolation",
            "return `Dziś: {brulion.today()} ({n + 1})`",
            "keyword:return | string:`Dziś:  | interpolation:{ | builtin:brulion | api:today \
             | interpolation:} | string: ( | interpolation:{ | number:1 | interpolation:} \
             | string:)`",
        ),
        (
            "escaped brace in backticks",
            "s = `a \\{b} c`",
            "string:`a \\{b} c`",
        ),
        (
            "table in an interpolation",
            "s = `{#{1, 2}}`",
            "string:` | interpolation:{ | number:1 | number:2 | interpolation:} | string:`",
        ),
        (
            "nested backticks",
            "s = `a {`b {c}`} d`",
            "string:`a  | interpolation:{ | string:`b  | interpolation:{ | interpolation:} | \
             string:` | interpolation:} | string: d`",
        ),
        (
            "continue and compound",
            "for _, v in list do if v then continue end; n += 1 end",
            "keyword:for | keyword:in | keyword:do | keyword:if | keyword:then \
             | keyword:continue | keyword:end | number:1 | keyword:end",
        ),
        (
            "type annotations",
            "local n: number = 0",
            "keyword:local | number:0",
        ),
        (
            "polish identifier bytes are no names",
            "local ż = 1",
            "keyword:local | number:1",
        ),
        ("unbalanced brackets", ")))]]}}{{[[", "string:[["), // a long string opens
        ("lone backslash in backticks", "`\\", "string:`\\"),
    ];
    for &(name, code, spans) in rows {
        let mut state = LuauState::default();
        assert_eq!(
            describe(code, &lex_luau_line(code, &mut state)),
            spans,
            "{name}"
        );
    }
}

#[test]
fn multiline() {
    let rows: &[(&str, &[&str], &[&str], LuauStateKind)] = &[
        (
            "long string",
            &["s = [[", "local w środku", "]] .. 1"],
            &["string:[[", "string:local w środku", "string:]] | number:1"],
            LuauStateKind::Code,
        ),
        (
            "leveled long comment",
            &["--[=[ start", "]] still", "]=] return"],
            &[
                "comment:--[=[ start",
                "comment:]] still",
                "comment:]=] | keyword:return",
            ],
            LuauStateKind::Code,
        ),
        (
            "backtick continued",
            &["s = `jeden \\", "dwa {x}`"],
            &[
                "string:`jeden \\",
                "string:dwa  | interpolation:{ | interpolation:} | string:`",
            ],
            LuauStateKind::Code,
        ),
        (
            "unclosed long string",
            &["x = [==[", "a ]] b"],
            &["string:[==[", "string:a ]] b"],
            LuauStateKind::LongString,
        ),
        (
            "unclosed long comment",
            &["--[[ a"],
            &["comment:--[[ a"],
            LuauStateKind::LongComment,
        ),
    ];
    for &(name, lines, spans, end_kind) in rows {
        let mut state = LuauState::default();
        let got: Vec<String> = lines
            .iter()
            .map(|line| describe(line, &lex_luau_line(line, &mut state)))
            .collect();
        assert_eq!(got, spans, "{name}");
        assert_eq!(state.kind, end_kind, "{name}");

        // The whole text lexed at once gives the same spans, at the text's positions.
        let text = lines.join("\r\n");
        let joined: Vec<String> = lex_luau(&text)
            .iter()
            .map(|s| {
                format!(
                    "{}:{}",
                    luau_token_name(s.kind),
                    &text[s.from..s.from + s.length]
                )
            })
            .collect();
        let expected: Vec<&str> = spans
            .iter()
            .filter(|line| !line.is_empty())
            .flat_map(|line| line.split(" | "))
            .collect();
        assert_eq!(joined, expected, "{name}");
    }
}

#[test]
fn whole_text_line_breaks() {
    // \n, \r\n and a lone \r all end a line; a final break leaves an empty last line.
    let text = "--[[ a\rb ]] x\nlocal\r\n";
    let spans = lex_luau(text);
    assert_eq!(
        describe(text, &spans),
        "comment:--[[ a | comment:b ]] | keyword:local"
    );
    assert!(lex_luau("").is_empty());
}

#[test]
fn state_packing() {
    for kind in [
        LuauStateKind::Code,
        LuauStateKind::LongString,
        LuauStateKind::LongComment,
        LuauStateKind::Backtick,
        LuauStateKind::DoubleQuoted,
        LuauStateKind::SingleQuoted,
    ] {
        for level in [0, 1, 7, 255, 300, MAX_PACKED_LEVEL] {
            let s = LuauState::new(kind, level);
            assert_eq!(LuauState::unpack(s.pack()), s);
            assert!((0..=0xffff).contains(&s.pack()));
        }
    }
    // A `[` and 300 `=` signs keeps its level; packing keeps levels up to MAX_PACKED_LEVEL.
    let code = format!("x = [{}[", "=".repeat(300));
    let mut state = LuauState::default();
    lex_luau_line(&code, &mut state);
    assert_eq!(state.kind, LuauStateKind::LongString);
    assert_eq!(state.level, 300);
    let huge = LuauState::new(LuauStateKind::LongString, MAX_PACKED_LEVEL + 1);
    assert_eq!(LuauState::unpack(huge.pack()).level, MAX_PACKED_LEVEL);
}

fn check_in_order(code: &str) {
    let mut state = LuauState::default();
    let spans = lex_luau_line(code, &mut state);
    let mut end = 0;
    for s in &spans {
        assert!(s.from >= end, "{}", describe(code, &spans));
        assert!(s.length > 0);
        end = s.from + s.length;
        assert!(end <= code.len());
        // Every span starts and ends between characters.
        assert!(code.is_char_boundary(s.from) && code.is_char_boundary(end));
    }
}

#[test]
fn spans_in_order() {
    let deep = "`{".repeat(100);
    let rows: &[(&str, &str)] = &[
        ("mixed", "local t = { a = `x{b.y}`, [\"k\"] = 0x10 } -- c"),
        ("garbage", "`{`{`{`{\"'[[--[==[ ]] `}}}`"),
        ("deep interpolation", &deep),
        ("control characters", "\x001\x00local\x07 = \"\x00\""),
        // (A lone surrogate reaches Rust as U+FFFD: the facade's from_utf16_lossy.)
        ("surrogates", "s = \"😀\" -- 😀 \u{fffd}"),
    ];
    for &(_, code) in rows {
        check_in_order(code);
    }
}

#[test]
fn languages() {
    assert!(is_luau_language("luau"));
    assert!(is_luau_language("Lua"));
    assert!(is_luau_language("LUAU"));
    assert!(!is_luau_language("lu"));
    assert!(!is_luau_language("python"));
    assert!(!is_luau_language(""));
}

#[test]
fn long_lines() {
    // A line of 200 000 characters of every kind lexes in linear time (a note may hold anything).
    let line = format!(
        "{}{}{}",
        "local x = `a{b.c}` .. \"s\" -- ",
        "x = [[ ]] y ".repeat(15000),
        "`{".repeat(5000)
    );
    let mut samples = Vec::new();
    for _ in 0..3 {
        let started = Instant::now();
        let mut state = LuauState::default();
        assert!(!lex_luau_line(&line, &mut state).is_empty());
        samples.push(started.elapsed().as_millis());
    }
    samples.sort();
    assert!(samples[1] < 400, "{samples:?}");
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn spans_are_ordered_and_on_character_boundaries(code in "[ -~ąęłżó😀\t]{0,80}") {
            check_in_order(&code);
        }

        #[test]
        fn hostile_text_never_panics(code in "\\PC{0,80}") {
            check_in_order(&code);
            let _ = lex_luau(&code);
        }

        #[test]
        fn whole_text_matches_line_by_line(lines in proptest::collection::vec("[ -~ż]{0,30}", 1..5)) {
            let text = lines.join("\n");
            let mut state = LuauState::default();
            let mut expected = Vec::new();
            let mut offset = 0;
            for line in &lines {
                for mut s in lex_luau_line(line, &mut state) {
                    s.from += offset;
                    expected.push(s);
                }
                offset += line.len() + 1;
            }
            prop_assert_eq!(lex_luau(&text), expected);
        }
    }
}
