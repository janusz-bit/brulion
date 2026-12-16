//! Edge cases of the Luau lexer: escapes before multi-byte characters, line continuations of
//! quoted and backtick strings, long brackets of any level, line endings, interpolation depth,
//! numbers, field chains and methods — with Polish text and emoji.

use brulion_syntax::*;

/// The spans as "kind:text" words, in order (positions in `text`).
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

/// One line lexed from the default state.
fn line(code: &str) -> String {
    let mut state = LuauState::default();
    describe(code, &lex_luau_line(code, &mut state))
}

/// Lines lexed one after another, carrying the state: each line's description and the end state.
fn lines(code: &[&str]) -> (Vec<String>, LuauState) {
    let mut state = LuauState::default();
    let got = code
        .iter()
        .map(|l| describe(l, &lex_luau_line(l, &mut state)))
        .collect();
    (got, state)
}

/// A whole text lexed at once.
fn text(code: &str) -> String {
    describe(code, &lex_luau(code))
}

fn check_rows(rows: &[(&str, &str, &str)]) {
    for &(name, code, spans) in rows {
        assert_eq!(line(code), spans, "{name}");
    }
}

#[test]
fn escapes_before_multibyte_characters() {
    check_rows(&[
        ("escaped ż", r#"s = "a\ż" .. x"#, r#"string:"a\ż""#),
        (
            "escaped ą in apostrophes",
            r"s = '\ą' or 1",
            r"string:'\ą' | keyword:or | number:1",
        ),
        (
            "escaped emoji",
            r#"s = "\🤖" -- 🤖"#,
            r#"string:"\🤖" | comment:-- 🤖"#,
        ),
        (
            "escaped emoji then the quote",
            r#"x = "\🤖\"" y = 2"#,
            r#"string:"\🤖\"" | number:2"#,
        ),
        (
            "escaped emoji in backticks",
            r"s = `\🤖{n}\ż` .. 1",
            r"string:`\🤖 | interpolation:{ | interpolation:} | string:\ż` | number:1",
        ),
        (
            "escaped quote is no end",
            r#"s = "zażółć \" gęślą" local"#,
            r#"string:"zażółć \" gęślą" | keyword:local"#,
        ),
        (
            "escaped backslash then the quote ends it",
            r#"s = "a\\" local"#,
            r#"string:"a\\" | keyword:local"#,
        ),
        (
            "escaped backtick and brace in an interpolated string",
            r"s = `a \` b {x} \{c} \}` .. 1",
            r"string:`a \` b  | interpolation:{ | interpolation:} | string: \{c} \}` | number:1",
        ),
        (
            "a string with a closing brace inside an interpolation",
            r#"s = `{"}"}` .. 1"#,
            r#"string:` | interpolation:{ | string:"}" | interpolation:} | string:` | number:1"#,
        ),
        (
            "an apostrophe string with braces inside an interpolation",
            r"s = `{f('{', '}')}!`",
            r"string:` | interpolation:{ | string:'{' | string:'}' | interpolation:} | string:!`",
        ),
    ]);
}

#[test]
fn trailing_backslash_at_the_end_of_the_text() {
    // A backslash as the very last byte: the string runs to the end, nothing panics.
    assert!(lex_luau("\\").is_empty()); // a backslash in code is punctuation
    for code in ["s = \"abc\\", "s = 'ż\\", "s = `🤖\\", "\"\\", "`{\"\\"] {
        let spans = lex_luau(code);
        let last = spans.last().expect("a span");
        assert_eq!(last.from + last.length, code.len(), "{code:?}");
        assert_eq!(last.kind, LuauToken::String, "{code:?}");
    }
}

#[test]
fn quoted_string_continues_after_a_backslash_at_the_end_of_its_line() {
    // Luau continues a quoted string after a `\` that ends its line (the line break is part of
    // the string) — in both quotes. (The C++ highlighter ended it with its line; the oracle row of
    // `brulion-codefiles` pins this lexer's answer now, a deliberate improvement.)
    let (got, state) = lines(&["s = \"jeden \\", "dwa\" .. x", "local y"]);
    assert_eq!(got, ["string:\"jeden \\", "string:dwa\"", "keyword:local"]);
    assert_eq!(state, LuauState::default());
    let (got, state) = lines(&["s = 'zażółć \\", "gęślą' local", "jaźń"]);
    assert_eq!(
        got,
        ["string:'zażółć \\", "string:gęślą' | keyword:local", ""]
    );
    assert_eq!(state, LuauState::default());
    // Over several lines, Polish letters and emoji; the other quote inside is text.
    let (got, state) = lines(&["s = \"🤖 '\\", "ąćęłńóśźż \\", "jaźń 🤖\" .. 1"]);
    assert_eq!(
        got,
        [
            "string:\"🤖 '\\",
            "string:ąćęłńóśźż \\",
            "string:jaźń 🤖\" | number:1"
        ]
    );
    assert_eq!(state, LuauState::default());
    // A continued line without a closing quote or another `\` ends the string (as in Luau, an
    // unfinished string): an empty line too.
    let (got, state) = lines(&["s = '\\", "", "local"]);
    assert_eq!(got, ["string:'\\", "", "keyword:local"]);
    assert_eq!(state, LuauState::default());
    let (got, _) = lines(&["s = \"a\\", "b local", "local"]);
    assert_eq!(got, ["string:\"a\\", "string:b local", "keyword:local"]);
    // A continued line may start with the closing quote, and an escape there is an escape.
    let (got, _) = lines(&["s = \"a\\", "\" local"]);
    assert_eq!(got, ["string:\"a\\", "string:\" | keyword:local"]);
    let (got, _) = lines(&["s = \"a\\", "\\\" b\" 1"]);
    assert_eq!(got, ["string:\"a\\", "string:\\\" b\" | number:1"]);

    // An escaped backslash at the end: the string is unclosed and ends there.
    let (got, state) = lines(&["s = \"a\\\\", "local"]);
    assert_eq!(got, ["string:\"a\\\\", "keyword:local"]);
    assert_eq!(state, LuauState::default());
    // An odd run of backslashes ends in a continuation, an even one does not.
    let (got, _) = lines(&["s = 'a\\\\\\", "b' 1"]);
    assert_eq!(got, ["string:'a\\\\\\", "string:b' | number:1"]);
    // A backslash before trailing blanks is no continuation either.
    let (got, _) = lines(&["s = 'a\\ ", "local"]);
    assert_eq!(got, ["string:'a\\ ", "keyword:local"]);
    // Inside an interpolation nothing is carried (as for a backtick string there).
    let (got, state) = lines(&["s = `{\"a\\", "local"]);
    assert_eq!(
        got,
        ["string:` | interpolation:{ | string:\"a\\", "keyword:local"]
    );
    assert_eq!(state, LuauState::default());
}

#[test]
fn quoted_string_continues_after_a_z_escape_over_blank_lines() {
    // `\z` skips the white space after it, line breaks too: the string goes on at the next text.
    let (got, state) = lines(&["s = \"a\\z  ", "   b\" local"]);
    assert_eq!(got, ["string:\"a\\z  ", "string:   b\" | keyword:local"]);
    assert_eq!(state, LuauState::default());
    let (got, state) = lines(&["s = 'zażółć\\z", "", "  \t ", "  gęślą jaźń' 1", "local"]);
    assert_eq!(
        got,
        [
            "string:'zażółć\\z",
            "",
            "string:  \t ",
            "string:  gęślą jaźń' | number:1",
            "keyword:local"
        ]
    );
    assert_eq!(state, LuauState::default());
    // After the skipped blanks the line is an ordinary continued line: it ends the string unless
    // it ends with another continuation.
    let (got, _) = lines(&["s = \"🤖\\z", "  x", "local"]);
    assert_eq!(got, ["string:\"🤖\\z", "string:  x", "keyword:local"]);
    let (got, _) = lines(&["s = \"\\z", "x\\z ", "y\\", "z\" 1"]);
    assert_eq!(
        got,
        [
            "string:\"\\z",
            "string:x\\z ",
            "string:y\\",
            "string:z\" | number:1"
        ]
    );
    // The states the lines leave, and they survive the highlighter's 16-bit packing.
    for (code, kind, level) in [
        ("s = \"zażółć \\", LuauStateKind::DoubleQuoted, 0),
        ("s = 'gęślą \\", LuauStateKind::SingleQuoted, 0),
        ("s = \"jaźń\\z", LuauStateKind::DoubleQuoted, 1),
        ("s = '🤖\\z \t", LuauStateKind::SingleQuoted, 1),
    ] {
        let mut state = LuauState::default();
        lex_luau_line(code, &mut state);
        assert_eq!(state, LuauState::new(kind, level), "{code:?}");
        let packed = state.pack();
        assert!(u16::try_from(packed).is_ok(), "{code:?}");
        let mut state = LuauState::unpack(packed);
        let next = "  ż' .. \"ó\" local";
        let spans = describe(next, &lex_luau_line(next, &mut state));
        let quote = if kind == LuauStateKind::DoubleQuoted {
            "\""
        } else {
            "'"
        };
        let first = if quote == "'" {
            "string:  ż'"
        } else {
            "string:  ż' .. \""
        };
        assert!(spans.starts_with(first), "{code:?}: {spans}");
    }
    // A blank line keeps a `\z` skipping; it ends a plain `\` continuation.
    let mut state = LuauState::new(LuauStateKind::SingleQuoted, 1);
    lex_luau_line("   ", &mut state);
    assert_eq!(state, LuauState::new(LuauStateKind::SingleQuoted, 1));
    let mut state = LuauState::new(LuauStateKind::SingleQuoted, 0);
    lex_luau_line("   ", &mut state);
    assert_eq!(state, LuauState::default());

    // A `\z` with text after it on its line is an ordinary escape.
    assert_eq!(line(r#"s = "a\z b" 1"#), r#"string:"a\z b" | number:1"#);
    let (got, _) = lines(&["s = \"a\\z b", "local"]);
    assert_eq!(got, ["string:\"a\\z b", "keyword:local"]);
    // An escaped backslash before the `z` is no `\z`.
    let (got, _) = lines(&["s = \"a\\\\z", "local"]);
    assert_eq!(got, ["string:\"a\\\\z", "keyword:local"]);
}

#[test]
fn quoted_continuations_over_any_line_break() {
    for br in ["\n", "\r\n", "\r"] {
        let code = format!(
            "s = \"zażółć \\{br}gęślą jaźń\" 1{br}t = 'a\\z{br}{br}  🤖' local{br}u = \"x\\\\{br}local"
        );
        assert_eq!(
            text(&code),
            "string:\"zażółć \\ | string:gęślą jaźń\" | number:1 | string:'a\\z \
             | string:  🤖' | keyword:local | string:\"x\\\\ | keyword:local",
            "{br:?}"
        );
    }
}

#[test]
fn backtick_continued_by_a_backslash_in_a_whole_text() {
    // A backtick string does go on after a `\` at the end of its line, over any line break.
    for br in ["\n", "\r\n", "\r"] {
        let code = format!("t = `zażółć \\{br}b {{x}}` 1{br}s = \"q\\{br}local\" 2");
        assert_eq!(
            text(&code),
            "string:`zażółć \\ | string:b  | interpolation:{ | interpolation:} | string:` \
             | number:1 | string:\"q\\ | string:local\" | number:2",
            "{br:?}"
        );
    }
    // An escaped backslash at the end of a backtick line is no continuation either.
    let (got, state) = lines(&["s = `a\\\\", "local"]);
    assert_eq!(got, ["string:`a\\\\", "keyword:local"]);
    assert_eq!(state, LuauState::default());
    // `\z` is not one (only a `\` that ends the line is): pinned like the quoted strings'.
    let (got, _) = lines(&["s = `a\\z", "  b`"]);
    assert_eq!(got, ["string:`a\\z", "builtin:b | string:`"]);
}

#[test]
fn long_brackets_of_high_levels() {
    for level in [0usize, 1, 2, 255, 256, 300, 1000] {
        let eq = "=".repeat(level);
        // On one line: it opens and closes, and the code after it is code.
        // (`]]` inside closes only level 0, `]=]` only level 1.)
        let inner = if level == 0 { "]=]" } else { "]]" };
        let code = format!("x = [{eq}[ ż {inner} ]{eq}] .. 1");
        assert_eq!(
            line(&code),
            format!("string:[{eq}[ ż {inner} ]{eq}] | number:1"),
            "level {level} on one line"
        );
        // A closing bracket of one level less or more does not close it.
        if level > 0 {
            let short = "=".repeat(level - 1);
            let code = format!("x = [{eq}[ a ]{short}] b");
            assert_eq!(
                line(&code),
                format!("string:{}", &code[4..]),
                "{level}: shorter"
            );
        }
        let long = "=".repeat(level + 1);
        let code = format!("x = [{eq}[ a ]{long}] b");
        assert_eq!(
            line(&code),
            format!("string:{}", &code[4..]),
            "{level}: longer"
        );

        // Over lines: the state carries the level, and the right closing bracket ends it.
        let open = format!("s = [{eq}[ jeden");
        let wrong = format!("]{long}] dwa");
        let close = format!("trzy ]{eq}] local");
        let (got, state) = lines(&[&open, &wrong, &close]);
        assert_eq!(
            got,
            [
                format!("string:[{eq}[ jeden"),
                format!("string:{wrong}"),
                format!("string:trzy ]{eq}] | keyword:local"),
            ],
            "level {level} over lines"
        );
        assert_eq!(state, LuauState::default());

        // A long comment too, and its state survives packing.
        let mut state = LuauState::default();
        lex_luau_line(&format!("--[{eq}[ a"), &mut state);
        assert_eq!(state.kind, LuauStateKind::LongComment, "{level}");
        assert_eq!(state.level as usize, level, "{level}");
        let mut state = LuauState::unpack(state.pack());
        let close = format!("b ]{eq}] 1");
        assert_eq!(
            describe(&close, &lex_luau_line(&close, &mut state)),
            format!("comment:b ]{eq}] | number:1"),
            "{level} after packing"
        );
    }
}

#[test]
fn state_packing_round_trips() {
    for kind in [
        LuauStateKind::Code,
        LuauStateKind::LongString,
        LuauStateKind::LongComment,
        LuauStateKind::Backtick,
        LuauStateKind::DoubleQuoted,
        LuauStateKind::SingleQuoted,
    ] {
        for level in [0, 1, 255, 256, 300, 1000] {
            let s = LuauState::new(kind, level);
            assert_eq!(LuauState::unpack(s.pack()), s, "{kind:?} {level}");
            // The highlighter keeps it in 16 bits.
            assert!(u16::try_from(s.pack()).is_ok(), "{kind:?} {level}");
        }
    }
    // Garbage unpacks to some state, never a panic.
    for packed in [-1, i32::MIN, i32::MAX, 0xffff, 7] {
        let _ = LuauState::unpack(packed);
    }
}

#[test]
fn line_endings() {
    for br in ["\n", "\r\n", "\r"] {
        let code = format!(
            "s = [==[ a{br}ż ]] b{br}]==] .. 1{br}--[[ 🤖{br}]] x = \"q{br}local -- k{br}`a{br}2"
        );
        assert_eq!(
            text(&code),
            "string:[==[ a | string:ż ]] b | string:]==] | number:1 | comment:--[[ 🤖 \
             | comment:]] | string:\"q | keyword:local | comment:-- k | string:`a | number:2",
            "{br:?}"
        );
        // No span holds a line break.
        for s in lex_luau(&code) {
            let t = &code[s.from..s.from + s.length];
            assert!(!t.contains(['\r', '\n']), "{br:?}: {t:?}");
        }
    }
    // Mixed breaks, an empty line between (`\r\n` is one break, `\n\r` two).
    let code = "--[[\r\n\n\r]] 1\n\r2";
    assert_eq!(
        text(code),
        "comment:--[[ | comment:]] | number:1 | number:2"
    );
    // A break as the very first and last byte.
    assert_eq!(text("\r\nlocal\r"), "keyword:local");
}

/// `n` backtick strings nested, each holding one interpolation of the next: `` `{`{x}`}` ``.
fn nested(n: usize) -> String {
    format!("{}x{}", "`{".repeat(n), "}`".repeat(n))
}

#[test]
fn interpolation_depth() {
    for (n, braces) in [(1, 1), (31, 31), (32, 32), (33, 32), (40, 32)] {
        let code = nested(n);
        let mut state = LuauState::default();
        let spans = lex_luau_line(&code, &mut state);
        let opened = spans
            .iter()
            .filter(|s| s.kind == LuauToken::Interpolation && &code[s.from..s.from + 1] == "{")
            .count();
        let closed = spans
            .iter()
            .filter(|s| s.kind == LuauToken::Interpolation && &code[s.from..s.from + 1] == "}")
            .count();
        assert_eq!((opened, closed), (braces, braces), "{n}");
        assert_eq!(state, LuauState::default(), "{n}");
        let last = spans.last().unwrap();
        assert_eq!(
            last.from + last.length,
            code.len(),
            "{n}: ends with the outer string"
        );
        assert_eq!(last.kind, LuauToken::String, "{n}");
    }
    // 32 deep: the innermost `{x}` is code; 33 deep: the innermost is text of a string.
    let deep = nested(33);
    let middle = deep.find('x').unwrap();
    let spans = lex_luau(&deep);
    let around = spans
        .iter()
        .find(|s| s.from <= middle && middle < s.from + s.length)
        .expect("x is in a span");
    assert_eq!(around.kind, LuauToken::String);
    assert_eq!(&deep[around.from..around.from + around.length], "`{x}`");
}

#[test]
fn polish_text_in_templates() {
    check_rows(&[
        (
            "polish around an interpolation",
            "print(`Zażółć {gęś} jaźń 🤖 {brulion.today()}`)",
            "builtin:print | string:`Zażółć  | interpolation:{ | interpolation:} | string: jaźń 🤖  \
             | interpolation:{ | builtin:brulion | api:today | interpolation:} | string:`",
        ),
        (
            "polish string inside an interpolation",
            "s = `{\"żółw\" .. 'ćma'}`",
            "string:` | interpolation:{ | string:\"żółw\" | string:'ćma' | interpolation:} | string:`",
        ),
        (
            "unclosed template with polish text",
            "s = `zażółć {x",
            "string:`zażółć  | interpolation:{",
        ),
    ]);
}

#[test]
fn numbers() {
    check_rows(&[
        ("hex with underscores", "x = 0x1F_FF", "number:0x1F_FF"),
        (
            "binary with underscores",
            "x = 0b1010_0101",
            "number:0b1010_0101",
        ),
        (
            "upper-case prefixes",
            "x = 0XfF + 0B11",
            "number:0XfF | number:0B11",
        ),
        ("leading dot", "x = .5", "number:.5"),
        ("range", "for i = 1..2", "keyword:for | number:1 | number:2"),
        ("no fraction after a concatenation", "x = a...5", "number:5"),
        ("exponent with plus", "x = 1e+5", "number:1e+5"),
        ("exponent with minus", "x = 2.5E-10", "number:2.5E-10"),
        ("exponent without digits", "x = 1e", "number:1"),
        ("exponent sign without digits", "x = 1e-", "number:1"),
        ("bare hex prefix", "x = 0x", "number:0x"),
        ("hex prefix then a non-digit", "x = 0xZZ", "number:0x"),
        // (Two numbers side by side are one span: adjacent spans of one kind merge.)
        ("two dots", "x = 1.2.3", "number:1.2.3"),
        ("trailing dot", "x = 3. + 1", "number:3. | number:1"),
        ("digits glued to a name", "x = 12abc", "number:12"),
        ("polish after a number", "x = 5ż", "number:5"),
        ("underscore-only tail", "x = 1___", "number:1___"),
    ]);
}

#[test]
fn field_chains_and_methods() {
    check_rows(&[
        (
            "brulion.ui.text",
            "brulion.ui.text(\"Cześć\")",
            "builtin:brulion | api:ui | api:text | string:\"Cześć\"",
        ),
        (
            "method definition",
            "function M:go(x) return x end",
            "keyword:function | function:M:go | keyword:return | keyword:end",
        ),
        ("method call is no definition", "obj:go(1)", "number:1"),
        (
            "brulion method",
            "brulion:notify(\"ż\")",
            "builtin:brulion | api:notify | string:\"ż\"",
        ),
        (
            "chain broken by a call",
            "brulion.ui(1).text",
            "builtin:brulion | api:ui | number:1",
        ),
        (
            "chain with blanks",
            "brulion . ui . text",
            "builtin:brulion | api:ui | api:text",
        ),
        (
            "real snippet with polish",
            "local function pokaż(t) -- pokaż tytuł: żółw 🤖",
            "keyword:local | keyword:function | function:poka | comment:-- pokaż tytuł: żółw 🤖",
        ),
    ]);
}

#[test]
fn real_snippet() {
    let code = "-- Rozszerzenie: dzisiejsze zadania 🤖\r\n\
                local M = {}\r\n\
                function M:go(dzień)\r\n\
                \tlocal tytuł = `Dziś {dzień}: {#brulion.tasks()} zadań`\r\n\
                \treturn brulion.ui.text(tytuł .. [[\r\n\
                żółw]])\r\n\
                end";
    assert_eq!(
        text(code),
        "comment:-- Rozszerzenie: dzisiejsze zadania 🤖 | keyword:local \
         | keyword:function | function:M:go \
         | keyword:local | string:`Dziś  | interpolation:{ | interpolation:} | string::  \
         | interpolation:{ | builtin:brulion | api:tasks | interpolation:} | string: zadań` \
         | keyword:return | builtin:brulion | api:ui | api:text | string:[[ | string:żółw]] \
         | keyword:end"
    );
}
