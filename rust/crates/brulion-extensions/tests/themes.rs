//! Theme pages (`tst_extensions_themes.cpp`; `themepage`, docs/SYNTAX.md §13 "Theme pages"): which
//! pages are theme pages, the ```theme block's lines (tokens, modes, comments, quotes, sizes with
//! "px", fonts this device lacks), what is ignored and why, several blocks on a page, the export's
//! block read back to the same layer, and two modes folded into one layer.

use brulion_extensions::appapi::{MAX_THEME_TOKENS, ThemeLayer, ThemeTokenKind, theme_tokens};
use brulion_extensions::themepage::{
    ThemeIssueKind, folded_theme_layer, is_theme_page, parse_theme_block, parse_theme_page,
    theme_block_lines, theme_block_text, theme_description,
};
use brulion_extensions::{Variant, VariantMap, vtext};
use brulion_markdown::{VaultConfig, parse_note};
use jiff::tz::TimeZone;

const PAGE: &str = "---\n\
tags: [motyw]\n\
opis: Ciepły, papierowy — jak zeszyt z liceum.\n\
---\n\
Motyw „Sepia”: papier za dnia, morska zieleń zawsze.\n\
\n\
```theme\n\
// akcent w obu trybach\n\
accent: #1f8a80\n\
radius: 9px\n\
fontUi: Łato\n\
jasny:\n\
\x20 bg: #f4ecd8\n\
\x20 fg: #3b2f20\n\
dark:\n\
\x20 bg: #14110c\n\
```\n";

fn note(path: &str, content: &str) -> brulion_markdown::ParsedNote {
    parse_note(path, content, &VaultConfig::default(), &TimeZone::UTC)
}

fn lines(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn map(pairs: &[(&str, Variant)]) -> VariantMap {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

#[test]
fn theme_pages_are_tagged() {
    let rows = [
        (
            "frontmatter, Polish",
            "---\ntags: [motyw]\n---\ntekst\n",
            true,
        ),
        ("frontmatter, English", "---\ntags: theme\n---\n", true),
        ("property line", "tags:: motyw, kolory\n- coś\n", true),
        ("in a block only", "- ładny #motyw\n", false),
        ("another tag", "---\ntags: [motywacja]\n---\n", false),
        ("no tags", "```theme\nbg: #000\n```\n", false),
    ];
    for (name, content, theme) in rows {
        assert_eq!(is_theme_page(&note("Motyw.md", content)), theme, "{name}");
    }
}

#[test]
fn a_page_reads_whole() {
    let parsed = note("Motywy/Sepia.md", PAGE);
    assert!(is_theme_page(&parsed));
    assert_eq!(
        theme_description(&parsed),
        "Ciepły, papierowy — jak zeszyt z liceum."
    );
    let page = parse_theme_page(PAGE, None);
    assert_eq!(page.blocks, 1);
    assert_eq!(page.first_line, Some(6));
    assert!(page.issues.is_empty(), "{:?}", page.issues);
    assert_eq!(page.layer.both["accent"], vtext("#1f8a80"));
    assert_eq!(page.layer.both["radius"], Variant::Double(9.0));
    assert_eq!(page.layer.both["fontUi"], vtext("Łato"));
    assert_eq!(page.layer.light["bg"], vtext("#f4ecd8"));
    assert_eq!(page.layer.light["fg"], vtext("#3b2f20"));
    assert_eq!(page.layer.dark["bg"], vtext("#14110c"));
    assert_eq!(page.token_count(), 6);
    assert_eq!(page.layer.for_mode(true)["accent"], vtext("#1f8a80"));
}

#[test]
fn lines_are_read() {
    let rows: Vec<(&str, &str, &str, Variant)> = vec![
        ("colour", "bg: #0B0D10", "bg", vtext("#0b0d10")),
        ("short colour", "fg: #abc", "fg", vtext("#aabbcc")),
        (
            "alpha first",
            "scrim: #80000000",
            "scrim",
            vtext("#80000000"),
        ),
        ("no blank", "accent:#123456", "accent", vtext("#123456")),
        (
            "blanks",
            "  accent  :   #123456  ",
            "accent",
            vtext("#123456"),
        ),
        ("quoted", "accent: \"#123456\"", "accent", vtext("#123456")),
        ("single quotes", "link: '#2a62a6'", "link", vtext("#2a62a6")),
        (
            "comment after",
            "accent: #123456 // morski",
            "accent",
            vtext("#123456"),
        ),
        ("any case", "BG: #000000", "bg", vtext("#000000")),
        (
            "camel any case",
            "chipduebg: #112233",
            "chipDueBg",
            vtext("#112233"),
        ),
        ("number", "radiusLg: 14", "radiusLg", Variant::Double(14.0)),
        (
            "number px",
            "radiusXl: 20 PX",
            "radiusXl",
            Variant::Double(20.0),
        ),
        ("fraction", "radius: 9.5", "radius", Variant::Double(9.5)),
        ("spacing", "space: 5", "space", Variant::Double(5.0)),
        (
            "font",
            "fontSerif: Literata",
            "fontSerif",
            vtext("Literata"),
        ),
        (
            "font with blanks",
            "fontMono: JetBrains Mono",
            "fontMono",
            vtext("JetBrains Mono"),
        ),
        (
            "font quoted",
            "fontUi: \"Źdźbło // Sans\"",
            "fontUi",
            vtext("Źdźbło // Sans"),
        ),
        ("font default", "fontUi:", "fontUi", vtext("")),
        ("windows line end", "bg: #ffffff\r", "bg", vtext("#ffffff")),
    ];
    for (name, line, token, value) in rows {
        let page = parse_theme_block(&lines(&[line]), 3, None);
        assert!(page.issues.is_empty(), "{name}: {:?}", page.issues);
        assert_eq!(page.layer.both.len(), 1, "{name}");
        assert_eq!(page.layer.both[token], value, "{name}");
    }
}

#[test]
fn wrong_lines_are_ignored() {
    let long_font = format!("fontUi: {}", "ż".repeat(120));
    let rows: Vec<(&str, String, ThemeIssueKind, &str)> = vec![
        ("no colon", "bg #000".into(), ThemeIssueKind::Syntax, ""),
        ("only a colon", ": #000".into(), ThemeIssueKind::Syntax, ""),
        ("prose", "Ładny motyw".into(), ThemeIssueKind::Syntax, ""),
        (
            "misspelt",
            "bgg: #000".into(),
            ThemeIssueKind::UnknownToken,
            "bg",
        ),
        (
            "unknown far",
            "tapeta: #000".into(),
            ThemeIssueKind::UnknownToken,
            "",
        ),
        (
            "Polish token",
            "kolorTłaStrony: #000".into(),
            ThemeIssueKind::UnknownToken,
            "",
        ),
        (
            "colour name",
            "fg: czerwony".into(),
            ThemeIssueKind::BadColor,
            "",
        ),
        (
            "five digits",
            "fg: #12345".into(),
            ThemeIssueKind::BadColor,
            "",
        ),
        (
            "rgb()",
            "fg: rgb(1, 2, 3)".into(),
            ThemeIssueKind::BadColor,
            "",
        ),
        ("empty colour", "fg:".into(), ThemeIssueKind::BadColor, ""),
        (
            "url",
            "bg: url(http://x.pl/a.png)".into(),
            ThemeIssueKind::BadColor,
            "",
        ),
        (
            "radius too big",
            "radius: 1000".into(),
            ThemeIssueKind::BadNumber,
            "0 … 32",
        ),
        (
            "radius negative",
            "radius: -1".into(),
            ThemeIssueKind::BadNumber,
            "0 … 32",
        ),
        (
            "radius a word",
            "radius: duży".into(),
            ThemeIssueKind::BadNumber,
            "0 … 32",
        ),
        (
            "radius Polish comma",
            "radius: 9,5".into(),
            ThemeIssueKind::BadNumber,
            "0 … 32",
        ),
        (
            "spacing too small",
            "space: 1".into(),
            ThemeIssueKind::BadNumber,
            "3 … 6",
        ),
        (
            "infinity",
            "radius: inf".into(),
            ThemeIssueKind::BadNumber,
            "0 … 32",
        ),
        ("font too long", long_font, ThemeIssueKind::BadFont, ""),
        (
            "mode with a value",
            "dark: #000".into(),
            ThemeIssueKind::ModeValue,
            "",
        ),
    ];
    for (name, line, kind, detail) in rows {
        // The wrong line among good ones: they apply, it does not.
        let block = vec!["accent: #1f8a80".to_string(), line, "radius: 8".to_string()];
        let page = parse_theme_block(&block, 10, None);
        assert_eq!(page.issues.len(), 1, "{name}: {:?}", page.issues);
        assert_eq!(page.issues[0].kind, kind, "{name}");
        assert_eq!(page.issues[0].line, 11, "{name}");
        assert_eq!(page.issues[0].detail, detail, "{name}");
        assert!(
            brulion_util::strings::utf16_len(&page.issues[0].value) <= 60,
            "{name}"
        );
        assert_eq!(page.layer.both["accent"], vtext("#1f8a80"), "{name}");
        assert_eq!(page.layer.both["radius"], Variant::Double(8.0), "{name}");
        assert_eq!(page.token_count(), 2, "{name}");
    }
}

#[test]
fn modes() {
    let block = lines(&[
        "- motyw w liście:", // (a line of prose is an issue, nothing else)
        "light:",
        "    bg: #ffffff",
        "\tfg: #111111", // a tab is deeper than the header
        "",
        "    # a comment inside the mode",
        "    border: #dddddd",
        "accent: #222222", // back at the header's depth: both modes
        "  ciemny:",
        "    bg: #000000",
        "    light:",  // a mode in a mode
        "  radius: 4", // as deep as `ciemny:`: both modes again
        "dark:",
        "dark:", // an empty mode, then the same mode again
        "  bg: #010101",
        "  bg: #020202", // set twice: the last wins
    ]);
    let page = parse_theme_block(&block, 0, None);
    assert_eq!(page.issues.len(), 2, "{:?}", page.issues);
    assert_eq!(page.issues[0].kind, ThemeIssueKind::Syntax);
    assert_eq!(page.issues[0].line, 0);
    assert_eq!(page.issues[1].kind, ThemeIssueKind::ModeInMode);
    assert_eq!(page.issues[1].line, 10);
    assert_eq!(page.issues[1].detail, "dark");
    assert_eq!(
        page.layer.light,
        map(&[
            ("bg", vtext("#ffffff")),
            ("fg", vtext("#111111")),
            ("border", vtext("#dddddd"))
        ])
    );
    assert_eq!(
        page.layer.both,
        map(&[
            ("accent", vtext("#222222")),
            ("radius", Variant::Double(4.0))
        ])
    );
    assert_eq!(page.layer.dark, map(&[("bg", vtext("#020202"))]));
}

#[test]
fn missing_fonts() {
    let installed = |family: &str| family == "Inter";
    let block = lines(&["fontUi: Inter", "fontSerif: Zażółć Serif", "fontMono:"]);
    let page = parse_theme_block(&block, 0, Some(&installed));
    assert_eq!(page.issues.len(), 1);
    assert_eq!(page.issues[0].kind, ThemeIssueKind::MissingFont);
    assert_eq!(page.issues[0].value, "Zażółć Serif");
    assert_eq!(
        page.layer.both,
        map(&[("fontUi", vtext("Inter")), ("fontMono", vtext(""))])
    );
}

#[test]
fn too_many_tokens() {
    let mut block: Vec<String> = Vec::new();
    for mode in ["", "light:", "dark:"] {
        if !mode.is_empty() {
            block.push(mode.to_string());
        }
        for t in theme_tokens() {
            if t.kind == ThemeTokenKind::Color {
                let indent = if mode.is_empty() { "" } else { "  " };
                block.push(format!("{indent}{}: #123456", t.name));
            }
        }
    }
    let page = parse_theme_block(&block, 0, None);
    assert_eq!(page.token_count(), MAX_THEME_TOKENS);
    assert!(!page.issues.is_empty());
    assert!(
        page.issues
            .iter()
            .all(|i| i.kind == ThemeIssueKind::TooMany)
    );
}

#[test]
fn blocks_of_a_page() {
    let content = "---\n\
tags: [theme]\n\
---\n\
```theme\n\
accent: #111111\n\
bgg: #000000\n\
```\n\
```luau\n\
accent: #999999\n\
```\n\
- Ciemniej:\n\
\x20 ```{theme}\n\
\x20 accent: #222222\n\
\x20 dark:\n\
\x20   bg: #000000\n\
\x20 ```\n\
````markdown\n\
```theme\n\
accent: #333333\n\
```\n\
````\n";
    let page = parse_theme_page(content, None);
    assert_eq!(page.blocks, 2);
    assert_eq!(page.first_line, Some(3));
    assert_eq!(page.issues.len(), 1, "{:?}", page.issues);
    assert_eq!(page.issues[0].line, 5);
    assert_eq!(page.issues[0].detail, "bg");
    assert_eq!(page.layer.both["accent"], vtext("#222222")); // the later block wins
    assert_eq!(page.layer.dark["bg"], vtext("#000000"));
    assert_eq!(page.token_count(), 2);
}

#[test]
fn a_page_without_a_block() {
    let page = parse_theme_page("---\ntags: [motyw]\n---\nJeszcze nic.\n", None);
    assert_eq!(page.blocks, 0);
    assert_eq!(page.first_line, None);
    assert!(page.layer.is_empty());
    // An unclosed block runs to the page's end; the frontmatter is never one.
    let open = parse_theme_page("---\ntheme: x\n---\n```theme\nfg: #fff\n", None);
    assert_eq!(open.blocks, 1);
    assert_eq!(open.layer.both["fg"], vtext("#ffffff"));
}

#[test]
fn the_export_reads_back() {
    let layer = ThemeLayer {
        both: map(&[
            ("accent", vtext("#1f8a80")),
            ("radius", Variant::Double(9.0)),
            ("radiusLg", Variant::Double(14.5)),
            ("fontUi", vtext("Łato Sans")),
            ("fontMono", vtext("Mono // 2")),
            ("space", Variant::Double(5.0)),
        ]),
        light: map(&[("bg", vtext("#f4ecd8")), ("scrimModal", vtext("#9effffff"))]),
        dark: map(&[("bg", vtext("#14110c")), ("fg", vtext("#eeeeee"))]),
    };
    let block = theme_block_lines(&layer);
    assert_eq!(block[0], "accent: #1f8a80"); // theme_tokens()' order
    assert!(block.contains(&"radius: 9".to_string()));
    assert!(block.contains(&"radiusLg: 14.5".to_string()));
    assert!(block.contains(&"light:".to_string()));
    assert!(block.contains(&"  bg: #14110c".to_string()));
    assert_eq!(parse_theme_block(&block, 0, None).layer, layer);
    let text = theme_block_text(&layer);
    assert!(text.starts_with("```theme\n"));
    assert!(text.ends_with("\n```\n"));
    let page_text = format!("---\ntags: [motyw]\n---\n{text}");
    let page = parse_theme_page(&page_text, None);
    assert!(page.issues.is_empty(), "{:?}", page.issues);
    assert_eq!(page.layer, layer);
    assert!(theme_block_lines(&ThemeLayer::default()).is_empty());
}

#[test]
fn modes_fold() {
    let light = map(&[
        ("bg", vtext("#ffffff")),
        ("accent", vtext("#1f8a80")),
        ("radius", Variant::Double(9.0)),
    ]);
    let dark = map(&[
        ("bg", vtext("#000000")),
        ("accent", vtext("#1f8a80")),
        ("fg", vtext("#eeeeee")),
    ]);
    let layer = folded_theme_layer(&light, &dark);
    assert_eq!(layer.both, map(&[("accent", vtext("#1f8a80"))]));
    assert_eq!(
        layer.light,
        map(&[("bg", vtext("#ffffff")), ("radius", Variant::Double(9.0))])
    );
    assert_eq!(
        layer.dark,
        map(&[("bg", vtext("#000000")), ("fg", vtext("#eeeeee"))])
    );
    assert_eq!(layer.for_mode(false), light);
    assert_eq!(layer.for_mode(true), dark);
}
