//! Properties of the Luau lexer over Luau-ish text: escapes, quotes, long brackets, comments,
//! interpolations and every kind of line break, mixed with Polish letters and emoji.

use brulion_syntax::*;
use proptest::prelude::*;

/// Pieces Luau-ish text is made of, the tricky ones over-represented.
const PIECES: &[&str] = &[
    "local",
    "function",
    "M:go",
    "brulion.ui.text",
    "x",
    "=",
    " ",
    "\t",
    "(",
    ")",
    ".",
    "..",
    ":",
    "ą",
    "ć",
    "ę",
    "ł",
    "ń",
    "ó",
    "ś",
    "ź",
    "ż",
    "🤖",
    "\\",
    "\\z",
    "'",
    "\"",
    "`",
    "{",
    "}",
    "[",
    "]",
    "[[",
    "]]",
    "[==[",
    "]==]",
    "[=[",
    "]=]",
    "--",
    "--[[",
    "--[==[",
    "0x1F_FF",
    "1e+5",
    ".5",
    "1..2",
    "\r\n",
    "\r",
    "\n",
];

fn luauish() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..60).prop_map(|v| v.concat())
}

/// The lines of a text and the byte offset each starts at, split independently of the lexer:
/// `\r\n`, `\r` and `\n` each end a line.
fn split_lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\n' || c == '\r' {
            out.push((start, &text[start..i]));
            let mut next = i + 1;
            if c == '\r' && chars.peek().map(|&(_, c)| c) == Some('\n') {
                chars.next();
                next += 1;
            }
            start = next;
        }
    }
    out.push((start, &text[start..]));
    out
}

/// Spans are sorted, never overlap, never empty, lie on character boundaries inside `line`.
fn check_line_spans(line: &str, spans: &[LuauSpan]) -> Result<(), TestCaseError> {
    let mut end = 0;
    for s in spans {
        prop_assert!(s.length > 0, "empty span {:?} in {:?}", s, line);
        prop_assert!(
            s.from >= end,
            "overlap or disorder at {:?} in {:?}",
            s,
            line
        );
        end = s.from + s.length;
        prop_assert!(end <= line.len(), "{:?} past the end of {:?}", s, line);
        prop_assert!(line.is_char_boundary(s.from), "{:?} in {:?}", s, line);
        prop_assert!(line.is_char_boundary(end), "{:?} in {:?}", s, line);
        prop_assert!(line.get(s.from..end).is_some());
    }
    Ok(())
}

fn any_state() -> impl Strategy<Value = LuauState> {
    (0..6i32, prop_oneof![0..4u32, 250..260u32, Just(300u32)])
        .prop_map(|(kind, level)| LuauState::new(LuauState::unpack(kind).kind, level))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn whole_text_spans_stay_inside_their_lines(text in luauish()) {
        let spans = lex_luau(&text);
        let lines = split_lines(&text);
        let mut end = 0;
        for s in &spans {
            prop_assert!(s.length > 0);
            prop_assert!(s.from >= end, "{:?} in {:?}", s, text);
            end = s.from + s.length;
            prop_assert!(text.is_char_boundary(s.from) && text.is_char_boundary(end));
            // Within one line's bounds: no span holds or crosses a line break.
            let inside = lines
                .iter()
                .any(|&(start, line)| start <= s.from && end <= start + line.len());
            prop_assert!(inside, "{:?} crosses a line in {:?}", s, text);
        }
    }

    #[test]
    fn whole_text_equals_lines_with_their_state_carried(text in luauish()) {
        let mut state = LuauState::default();
        let mut expected = Vec::new();
        for (start, line) in split_lines(&text) {
            for mut s in lex_luau_line(line, &mut state) {
                s.from += start;
                expected.push(s);
            }
        }
        prop_assert_eq!(lex_luau(&text), expected);
    }

    #[test]
    fn whole_text_equals_lines_through_the_packed_state(text in luauish()) {
        // The highlighter keeps only the packed number between lines: nothing is lost.
        let mut packed = LuauState::default().pack();
        let mut expected = Vec::new();
        for (start, line) in split_lines(&text) {
            let mut state = LuauState::unpack(packed);
            for mut s in lex_luau_line(line, &mut state) {
                s.from += start;
                expected.push(s);
            }
            packed = state.pack();
            prop_assert!(u16::try_from(packed).is_ok());
        }
        prop_assert_eq!(lex_luau(&text), expected);
    }

    #[test]
    fn a_line_from_any_state(line in luauish(), state in any_state()) {
        // (`lex_luau_line` takes a line without breaks; the pieces' breaks are dropped.)
        let line = line.replace(['\r', '\n'], " ");
        let mut state = state;
        let spans = lex_luau_line(&line, &mut state);
        check_line_spans(&line, &spans)?;
        prop_assert_eq!(LuauState::unpack(state.pack()), state);
    }

    #[test]
    fn same_text_with_any_line_break(lines in proptest::collection::vec(luauish(), 1..5)) {
        // The same lines joined by \n, \r\n or \r give the same spans, line by line.
        let lines: Vec<String> = lines.iter().map(|l| l.replace(['\r', '\n'], " ")).collect();
        let per_line = |br: &str| -> Vec<Vec<(usize, usize, LuauToken)>> {
            let text = lines.join(br);
            let spans = lex_luau(&text);
            split_lines(&text)
                .iter()
                .map(|&(start, line)| {
                    spans
                        .iter()
                        .filter(|s| start <= s.from && s.from + s.length <= start + line.len())
                        .map(|s| (s.from - start, s.length, s.kind))
                        .collect()
                })
                .collect()
        };
        let lf = per_line("\n");
        prop_assert_eq!(&lf, &per_line("\r\n"));
        prop_assert_eq!(&lf, &per_line("\r"));
    }

    #[test]
    fn hostile_unicode_never_panics(text in "\\PC{0,120}", state in any_state()) {
        let _ = lex_luau(&text);
        for (_, line) in split_lines(&text) {
            let mut state = state;
            let spans = lex_luau_line(line, &mut state);
            check_line_spans(line, &spans)?;
        }
    }

    #[test]
    fn packing_round_trips(kind in 0..8i32, level in 0..=MAX_PACKED_LEVEL) {
        let state = LuauState::new(LuauState::unpack(kind).kind, level);
        prop_assert_eq!(LuauState::unpack(state.pack()), state);
        prop_assert!(u16::try_from(state.pack()).is_ok());
    }

    #[test]
    fn quoted_continuations_carry_the_string_to_the_next_line(
        quote in prop_oneof![Just('"'), Just('\'')],
        z in any::<bool>(),
        blank_lines in 0..3usize,
        first in safe_text(),
        second in safe_text(),
        br in prop_oneof![Just("\n"), Just("\r\n"), Just("\r")],
    ) {
        // `s = "<first>\` (or `\z`), blank lines only a `\z` skips, then `<second>" local`:
        // everything up to the closing quote is one string per line, `local` is a keyword.
        let escape = if z { "\\z" } else { "\\" };
        let blanks = if z { blank_lines } else { 0 };
        let mut code = format!("s = {quote}{first}{escape}{br}");
        for _ in 0..blanks {
            code += "  ";
            code += br;
        }
        code += &format!("{second}{quote} local");
        let spans = lex_luau(&code);
        let lines = split_lines(&code);
        prop_assert_eq!(lines.len(), blanks + 2);
        let string_of = |(start, line): (usize, &str)| -> Vec<(usize, usize, LuauToken)> {
            spans
                .iter()
                .filter(|s| start <= s.from && s.from + s.length <= start + line.len())
                .map(|s| (s.from - start, s.length, s.kind))
                .collect()
        };
        let (_, first_line) = lines[0];
        prop_assert_eq!(string_of(lines[0]), vec![(4, first_line.len() - 4, LuauToken::String)]);
        for &blank in &lines[1..=blanks] {
            prop_assert_eq!(string_of(blank), vec![(0, 2, LuauToken::String)]);
        }
        let (_, last) = lines[blanks + 1];
        let close = last.len() - " local".len();
        prop_assert_eq!(
            string_of(lines[blanks + 1]),
            vec![(0, close, LuauToken::String), (close + 1, 5, LuauToken::Keyword)]
        );
        // The same through the packed state, line by line.
        let mut packed = LuauState::default().pack();
        let mut expected = Vec::new();
        for (start, line) in split_lines(&code) {
            let mut state = LuauState::unpack(packed);
            for mut s in lex_luau_line(line, &mut state) {
                s.from += start;
                expected.push(s);
            }
            packed = state.pack();
            prop_assert!(u16::try_from(packed).is_ok());
        }
        prop_assert_eq!(packed, LuauState::default().pack());
        prop_assert_eq!(spans, expected);
    }
}

/// Text with no quote, backslash or line break: Polish letters, emoji, code-ish words.
fn safe_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        proptest::sample::select(
            &[
                "zażółć",
                " ",
                "gęślą",
                "jaźń",
                "ąćęłńóśźż",
                "🤖",
                "local",
                "--",
                "[[",
                "]]",
                "`",
                "{",
                "}",
                "x",
                "1",
            ][..],
        ),
        1..8,
    )
    .prop_map(|v| v.concat())
}
