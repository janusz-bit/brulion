//! `tst_markdown_macros.cpp`: find (+ data), arguments (+ data), names, source, render (+ data),
//! placeholderRanges, unsetShowsSource, viewText, hostileInput, viewBlock (+ data), inNote,
//! markdownOfView. Every rendering goes through the render-parity check (`render_common`); the
//! `macro:<from>-<to>` ranges of the HTML stay UTF-16 units, as the C++ writes them.

mod render_common;

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

use brulion_dates::UiLocale;
use brulion_markdown::{
    ChipColors, InlineRenderer, MacroPiece, MacroPieceKind, MacroSpan, MacroView, MacroViewState,
    Palette, RenderContext, Value, find_macros, find_macros_in_note, is_macro_name,
    macro_arguments, macro_markdown, macro_source, macro_view_text, parse_view_block,
    replace_macros,
};
use brulion_text_offsets::utf16_offset;

/// The macros of a text as "ext/name(arguments)@from-to" words, positions in UTF-16 units (as
/// the C++ rows have them).
fn describe(text: &str) -> String {
    find_macros(text)
        .iter()
        .map(|m| {
            format!(
                "{}/{}({})@{}-{}",
                m.extension,
                m.name,
                m.arguments,
                utf16_offset(text, m.from),
                utf16_offset(text, m.to)
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn find() {
    let long_x = "x".repeat(2000);
    let enough_x = "x".repeat(1984);
    let too_long = format!("{{{{ext:a/b {long_x}}}}}");
    let just_long_enough = format!("{{{{ext:a/b {enough_x}}}}}");
    let just_long_enough_found = format!("a/b({enough_x})@0-1996");
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "one with an argument",
            "Rekord: {{ext:silownia/rekord Przysiad}}!",
            "silownia/rekord(Przysiad)@8-40",
        ),
        (
            "no arguments",
            "{{ext:licznik-slow/dzis}}",
            "licznik-slow/dzis()@0-25",
        ),
        (
            "polish arguments",
            "{{ext:nawyki/seria Czytanie książek, 30}}",
            "nawyki/seria(Czytanie książek, 30)@0-41",
        ),
        (
            "blanks inside the braces",
            "{{  ext:a/b   x y  }}",
            "a/b(x y)@0-21",
        ),
        (
            "prefix and id in any case",
            "{{EXT:Silownia/Rekord}}",
            "silownia/Rekord()@0-23",
        ),
        (
            "polish name",
            "{{ext:waga/średnia_tygodnia}}",
            "waga/średnia_tygodnia()@0-29",
        ),
        (
            "two on a line",
            "{{ext:a/b}} i {{ext:c/d 1}}",
            "a/b()@0-11 c/d(1)@14-27",
        ),
        ("third brace closes after", "{{ext:a/b}}}", "a/b()@0-11"),
        ("open brace before", "{{{ext:a/b}}", "a/b()@1-12"),
        (
            "inner macro, the outer is text",
            "{{ext:a/b {{ext:c/d}} }}",
            "c/d()@10-21",
        ),
        ("escaped", "\\{{ext:a/b}}", ""),
        ("logseq query", "{{query (and [[Dom]] (task TODO))}}", ""),
        ("logseq embed", "{{embed [[Dom]]}}", ""),
        ("logseq renderer", "{{renderer :todomaster}}", ""),
        ("logseq cloze", "{{cloze stolica}}", ""),
        ("template variable", "{{date:yyyy-MM-dd}} {{title}}", ""),
        ("template variable of an extension", "{{silownia/plan}}", ""),
        ("templater", "<% tp.date.now() %>", ""),
        ("no id", "{{ext:/rekord}}", ""),
        ("no name", "{{ext:silownia/}}", ""),
        ("no slash", "{{ext:silownia}}", ""),
        ("blank in the id", "{{ext:sil ownia/rekord}}", ""),
        ("character after the name", "{{ext:a/b!}}", ""),
        ("unclosed", "{{ext:a/b x", ""),
        ("across lines", "{{ext:a/b x\ny}}", ""),
        ("single brace", "{ext:a/b}", ""),
        ("too long", &too_long, ""),
        (
            "just long enough",
            &just_long_enough,
            &just_long_enough_found,
        ),
        ("empty", "", ""),
    ];
    for (row, text, macros) in rows {
        assert_eq!(describe(text), macros, "{row}");
    }
}

/// The limits count UTF-16 units: a macro of 2000 units fits ("{{ext:a/b " is 10, "}}" 2): 1988
/// 'ż' (two bytes each) fit as 1988 'x' would, 1989 do not; an emoji is two units.
#[test]
fn find_limits_in_utf16_units() {
    let fits = format!("{{{{ext:a/b {}}}}}", "ż".repeat(1988));
    assert_eq!(find_macros(&fits).len(), 1);
    assert_eq!(find_macros(&fits)[0].to, fits.len());
    let over = format!("{{{{ext:a/b {}}}}}", "ż".repeat(1989));
    assert!(find_macros(&over).is_empty());
    let fits = format!("{{{{ext:a/b {}}}}}", "📅".repeat(994));
    assert_eq!(find_macros(&fits).len(), 1);
    let over = format!("{{{{ext:a/b {}}}}}", "📅".repeat(995));
    assert!(find_macros(&over).is_empty());
}

#[test]
fn arguments() {
    let thirty_three = format!("{}y", "x,".repeat(33));
    let mut thirty_three_list: Vec<String> = vec!["x".to_string(); 31];
    thirty_three_list.push(format!("{}y", "x,".repeat(2)));
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        ("none", "", vec![]),
        ("blanks", "   ", vec![]),
        (
            "one with spaces",
            "Wyciskanie leżąc",
            vec!["Wyciskanie leżąc".into()],
        ),
        (
            "commas",
            "a, b ,c",
            vec!["a".into(), "b".into(), "c".into()],
        ),
        (
            "quoted comma",
            "a, \"b, c\"",
            vec!["a".into(), "b, c".into()],
        ),
        ("empty quoted", "\"\"", vec![String::new()]),
        (
            "empty between commas",
            "a,,b",
            vec!["a".into(), String::new(), "b".into()],
        ),
        ("unclosed quote", "\"a, b", vec!["\"a, b".into()]),
        ("thirty-three", &thirty_three, thirty_three_list),
    ];
    for (row, arguments, list) in rows {
        assert_eq!(macro_arguments(arguments), list, "{row}");
    }
    // An argument longer than 500 characters is cut.
    let cut = macro_arguments(&"ż".repeat(800));
    assert_eq!(cut[0].chars().count(), 500);
}

/// Known difference: a character across the 500-unit limit is left out whole.
#[test]
fn arguments_cut_never_halves_a_character() {
    let cut = macro_arguments(&format!("{}📅x", "a".repeat(499)));
    assert_eq!(cut[0], "a".repeat(499));
}

#[test]
fn names() {
    assert!(is_macro_name("rekord"));
    assert!(is_macro_name("seria-dni"));
    assert!(is_macro_name("średnia_1.5"));
    assert!(is_macro_name("7dni"));
    assert!(!is_macro_name(""));
    assert!(!is_macro_name("-x"));
    assert!(!is_macro_name("a b"));
    assert!(!is_macro_name("a/b"));
    assert!(!is_macro_name(&"a".repeat(65)));
    // As the C++'s QChars: a letter outside the BMP is no name character.
    assert!(!is_macro_name("𝐀"));
    assert!(is_macro_name(&"ż".repeat(64)));
}

#[test]
fn source() {
    assert_eq!(
        macro_source("silownia", "rekord", "Przysiad"),
        "{{ext:silownia/rekord Przysiad}}"
    );
    assert_eq!(macro_source("a", "b", ""), "{{ext:a/b}}");
    // What macro_source() writes is found again, the same.
    let found = find_macros(&macro_source("nawyki", "seria", "Czytanie, 7"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].arguments, "Czytanie, 7");
}

fn piece(kind: MacroPieceKind, text: &str, page: &str, tone: &str, bold: bool) -> MacroPiece {
    MacroPiece {
        kind,
        text: text.into(),
        page: page.into(),
        tone: tone.into(),
        bold,
    }
}

#[test]
fn view_text() {
    let mut v = MacroView {
        pieces: vec![
            piece(MacroPieceKind::Text, "3 dni ", "", "", false),
            piece(
                MacroPieceKind::Link,
                "Czytanie",
                "Nawyki/Czytanie",
                "",
                false,
            ),
            piece(MacroPieceKind::Code, "x", "", "", false),
        ],
        ..MacroView::default()
    };
    assert_eq!(macro_view_text(&v), "3 dni [[Nawyki/Czytanie|Czytanie]]`x`");
    v.state = MacroViewState::Error;
    v.message = "boom".into();
    assert_eq!(macro_view_text(&v), "error: boom");
}

#[test]
fn hostile_input() {
    // Thousands of openers, braces and half macros: linear, and only whole macros count.
    let text = format!(
        "{}{{{{ext:a/b}}}}{}{}",
        "{{ext:".repeat(20000),
        "{{".repeat(20000),
        "{{ext:a/b ".repeat(5000)
    );
    let start = Instant::now();
    assert_eq!(find_macros(&text).len(), 1);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    assert!(!render(&text, &context()).is_empty());
}

fn params(pairs: &[(&str, &str)]) -> BTreeMap<String, Value> {
    pairs
        .iter()
        .map(|&(k, v)| (k.to_string(), Value::String(v.to_string())))
        .collect()
}

#[test]
fn view_block() {
    let first_line = "the first line names the view, <extension>/<view>";
    let line1 = format!("line 1: {first_line}");
    // (row, source, extension, view, params, problem)
    type Row<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        BTreeMap<String, Value>,
        &'a str,
    );
    let rows: Vec<Row> = vec![
        (
            "a view",
            "silownia/dzis",
            "silownia",
            "dzis",
            params(&[]),
            "",
        ),
        (
            "params",
            "\n# komentarz\nSilownia/dzis\nćwiczenie: Wyciskanie leżąc\n// też\nseria:3\n",
            "silownia",
            "dzis",
            params(&[("ćwiczenie", "Wyciskanie leżąc"), ("seria", "3")]),
            "",
        ),
        (
            "view: prefix",
            "view: nawyki/miesiac",
            "nawyki",
            "miesiac",
            params(&[]),
            "",
        ),
        (
            "a key again",
            "a/b\nk: 1\nk: 2",
            "a",
            "b",
            params(&[("k", "2")]),
            "",
        ),
        (
            "a value with a colon",
            "a/b\nczas: 10:30",
            "a",
            "b",
            params(&[("czas", "10:30")]),
            "",
        ),
        (
            "a bad line",
            "a/b\nto nie jest para\nk: v",
            "a",
            "b",
            params(&[("k", "v")]),
            "line 2: not key: value",
        ),
        ("empty", "", "", "", params(&[]), first_line),
        ("no slash", "silownia", "", "", params(&[]), &line1),
        ("bad id", "sił ownia/dzis", "", "", params(&[]), &line1),
        ("bad view", "a/b c", "", "", params(&[]), &line1),
        (
            "windows line ends",
            "a/b\r\nk: v\r\n",
            "a",
            "b",
            params(&[("k", "v")]),
            "",
        ),
    ];
    for (row, source, extension, view, params, problem) in rows {
        let block = parse_view_block(source);
        assert_eq!(block.extension, extension, "{row}");
        assert_eq!(block.view, view, "{row}");
        assert_eq!(block.params, params, "{row}");
        assert_eq!(block.problem, problem, "{row}");
    }
}

#[test]
fn in_note() {
    // A whole note: macros in fenced code (a list item's too), code spans and comments are text.
    let note = "# Trening\r\n- Rekord: {{ext:a/rekord Przysiad}}\r\n- ```\r\n  {{ext:a/w-kodzie}}\r\n  ```\r\n`{{ext:a/span}}` %%{{ext:a/komentarz}}%% {{ext:a/b}}\r\n~~~~\r\n{{ext:a/x}}\r\n```\r\n~~~~\r\nPo {{ext:a/po}}";
    let names: Vec<String> = find_macros_in_note(note)
        .iter()
        .map(|m| format!("{}@{}", m.name, m.from))
        .collect();
    // (ASCII before every macro: the C++'s UTF-16 positions are the byte positions.)
    assert_eq!(names, ["rekord@21", "b@125", "po@171"]);
    assert_eq!(&note[21..21 + 25], "{{ext:a/rekord Przysiad}}");
    // Replaced where a value is given; everything else byte for byte (\r\n, the other macros).
    let replaced = replace_macros(note, |m| {
        (m.name == "rekord").then(|| "**120 kg**".to_string())
    });
    assert_eq!(
        replaced,
        note.replace("{{ext:a/rekord Przysiad}}", "**120 kg**")
    );
    assert_eq!(replace_macros(note, |_| None), note);
    assert!(find_macros_in_note("").is_empty());
}

/// Arguments read in a note: a code span inside them is blanked as the C++ blanks it (one space
/// per UTF-16 unit), whatever its bytes.
#[test]
fn in_note_masked_arguments() {
    let found = find_macros_in_note("{{ext:a/b x `ż` y}}");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].arguments, "x     y");
    assert_eq!(find_macros_in_note("é {{ext:a/b ą}}")[0].from, "é ".len());
}

#[test]
fn markdown_of_view() {
    let mut v = MacroView {
        pieces: vec![
            piece(MacroPieceKind::Text, "120 kg × 3 *", "", "", true),
            piece(MacroPieceKind::Text, " [x] #tag", "", "muted", false),
            piece(
                MacroPieceKind::Link,
                "Wyc|iskanie",
                "Ćwiczenia/Wyciskanie [leżąc]",
                "",
                true,
            ),
            piece(MacroPieceKind::Code, "a`b", "", "", false),
        ],
        ..MacroView::default()
    };
    assert_eq!(
        macro_markdown(&v),
        "**120 kg × 3 \\*** \\[x\\] \\#tag[[Ćwiczenia/Wyciskanie leżąc|Wyciskanie]]`a'b`"
    );
    v.state = MacroViewState::Pending;
    assert_eq!(macro_markdown(&v), "");
}

// --- how the InlineRenderer shows them ----------------------------------------------------------

fn context() -> RenderContext<'static> {
    let mut c = RenderContext {
        today: Some(jiff::civil::date(2026, 11, 20)),
        palette: Palette {
            link: "L".into(),
            unresolved: "U".into(),
            muted: "M".into(),
            code_background: "C".into(),
            overdue: ChipColors::new("OF", "OB"),
            reminder: ChipColors::new("RF", "RB"),
            recurrence: ChipColors::new("EF", "EB"),
            neutral: ChipColors::new("NF", "NB"),
            due: ChipColors::new("DF", "DB"),
            ..Palette::default()
        },
        ..RenderContext::default()
    };
    c.resolve_page = Some(Rc::new(|target: &str| {
        (target != "Brak").then(|| format!("{target}.md"))
    }));
    // The macros of the tests' notebook: silownia/rekord, a few placeholders, hostile output.
    c.macro_view = Some(Rc::new(|m: &MacroSpan| {
        let mut v = MacroView::default();
        if m.extension == "silownia" && m.name == "rekord" {
            v.pieces = vec![
                piece(MacroPieceKind::Text, "120 kg × 3", "", "", true),
                piece(MacroPieceKind::Text, " (", "", "muted", false),
                piece(MacroPieceKind::Link, &m.arguments, &m.arguments, "", false),
                piece(MacroPieceKind::Text, ")", "", "muted", false),
            ];
        } else if m.name == "zly" {
            v.pieces = vec![
                piece(
                    MacroPieceKind::Text,
                    "<script>alert(1)</script> & \"x\"",
                    "",
                    "danger",
                    false,
                ),
                piece(MacroPieceKind::Link, "<b>", "Brak", "", false),
                piece(MacroPieceKind::Code, "a<b", "", "", false),
            ];
        } else if m.name == "pusty" {
            // nothing to show
        } else if m.extension == "nowe" {
            v.state = MacroViewState::Unapproved;
        } else if m.extension == "wylaczone" {
            v.state = MacroViewState::Off;
        } else if m.name == "blad" {
            v.state = MacroViewState::Error;
            v.message = "blad:3: attempt to index nil with 'x'".into();
        } else if m.name == "liczy" {
            v.state = MacroViewState::Pending;
        } else if m.name == "duzo" {
            v.state = MacroViewState::TooMany;
            v.message = "200+".into();
        } else {
            v.state = MacroViewState::Unknown;
        }
        v
    }));
    c
}

fn render(text: &str, ctx: &RenderContext<'_>) -> String {
    render_common::render(&InlineRenderer::new(ctx.clone()), text)
}

#[test]
fn render_rows() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "pieces",
            "Rekord: {{ext:silownia/rekord Przysiad}}",
            "Rekord: <b>120 kg × 3</b><span style=\"color:M\"> (</span><a href=\"page:Przysiad\" style=\"color:L;text-decoration:none\">Przysiad</a><span style=\"color:M\">)</span>",
        ),
        (
            "escaped",
            "{{ext:x/zly}}",
            "<span style=\"color:OF\">&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;x&quot;</span><a href=\"page:Brak\" style=\"color:U;text-decoration:none\">&lt;b&gt;</a><code style=\"background-color:C\">a&lt;b</code>",
        ),
        (
            "nothing to show",
            "{{ext:x/pusty}}",
            "<span style=\"color:M\">—</span>",
        ),
        (
            "pending",
            "{{ext:x/liczy}}",
            "<span style=\"color:M\">…</span>",
        ),
        (
            "in code it is code",
            "`{{ext:silownia/rekord}}`",
            "<code style=\"background-color:C\">{{ext:silownia/rekord}}</code>",
        ),
        (
            "in a comment it is hidden",
            "a %%{{ext:silownia/rekord}}%% b",
            "a  b",
        ),
        (
            "escaped brace",
            "\\{{ext:silownia/rekord}}",
            "{{ext:silownia/rekord}}",
        ),
        (
            "in a link's label",
            "[{{ext:x/pusty}}](Dom.md)",
            "<a href=\"page:Dom.md\" style=\"color:L;text-decoration:none\"><span style=\"color:M\">—</span></a>",
        ),
        (
            "logseq macro stays text",
            "{{query (todo)}}",
            "{{query (todo)}}",
        ),
    ];
    for &(name, text, html) in rows {
        assert_eq!(render(text, &context()), html, "{name}");
    }
}

#[test]
fn placeholder_ranges() {
    // A placeholder is a macro: link naming the macro's range in the body (UTF-16 units).
    let text = "Zadanie {{ext:nowe/x}} i {{ext:wylaczone/y}} oraz {{ext:a/blad}}";
    let html = render(text, &context());
    assert!(html.contains("href=\"macro:8-22\""), "{html}");
    assert!(
        html.contains(&"🔒 nowe/x · uruchomić?".replace(' ', "&nbsp;"))
            || html.contains("uruchomić?")
    );
    assert!(html.contains("href=\"macro:25-44\""), "{html}");
    assert!(html.contains("wyłączone"));
    assert!(html.contains("href=\"macro:50-64\""), "{html}");
    assert!(html.contains("attempt"));
    assert!(html.contains("OB")); // the error in the overdue colours
    assert_eq!(&text[8..22], "{{ext:nowe/x}}");
    // English labels.
    let mut en = context();
    en.locale = UiLocale::English;
    assert!(render("{{ext:nowe/x}}", &en).contains("run?"));
    assert!(render("{{ext:nieznane/x}}", &en).contains("nieznane/\u{2060}x?"));
    assert!(render("{{ext:a/duzo}}", &en).contains("200+"));
    // In a task's text, after its checkbox and before its date chip, the ranges stay the body's.
    let task = "[ ] Trening {{ext:nowe/x}} 📅 2026-11-21";
    let html = render(task, &context());
    assert!(html.contains("href=\"macro:12-26\""), "{html}");
}

#[test]
fn unset_shows_source() {
    // Exports, the clipboard, brulion-cli: no macro callback, the macro as written.
    let mut plain = context();
    plain.macro_view = None;
    assert_eq!(
        render("x {{ext:silownia/rekord Przysiad}} y", &plain),
        "x {{ext:silownia/rekord Przysiad}} y"
    );
    assert_eq!(render("{{ext:a/b <i>}}", &plain), "{{ext:a/b &lt;i&gt;}}");
}
