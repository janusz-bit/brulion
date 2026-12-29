//! What the exporters' renderers share (`rendercommon_p.h`). The C++ has no test file of its own for
//! it (the HTML, Pandoc and paper exporters' tests cover it); these tests pin the behaviour the
//! renderers stand on.

use brulion_io::rendercommon::{
    InlineAtom, MAX_LIST_LEVELS, MediaKind, code_and_comment_atoms, has_scheme, is_ascii_punct,
    is_attachment_target, is_math_fence, is_ordered_item, is_web_picture_target, item_fence,
    listed_items, media_kind, render_atoms, safe_external, table_cells,
};
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::{ParsedNote, VaultConfig, parse_note};
use jiff::tz::TimeZone;

fn marks(ch: char, count: i32) -> (String, String) {
    match (ch, count) {
        ('*' | '_', 1) => ("<em>".to_owned(), "</em>".to_owned()),
        ('*' | '_', _) => ("<strong>".to_owned(), "</strong>".to_owned()),
        ('~', _) => ("<del>".to_owned(), "</del>".to_owned()),
        _ => ("<mark>".to_owned(), "</mark>".to_owned()),
    }
}

fn render(text: &str, atoms: Vec<InlineAtom>) -> String {
    render_atoms(text, atoms, &marks, &|t| t.to_owned())
}

fn note(content: &str) -> ParsedNote {
    parse_note("a.md", content, &VaultConfig::default(), &TimeZone::UTC)
}

#[test]
fn emphasis() {
    let rows = [
        ("none", "zwykły tekst", "zwykły tekst"),
        ("emphasis", "a *b* c", "a <em>b</em> c"),
        ("underscore", "a _b_ c", "a <em>b</em> c"),
        ("strong", "**mocny**", "<strong>mocny</strong>"),
        ("strike", "~~x~~", "<del>x</del>"),
        ("highlight", "==x==", "<mark>x</mark>"),
        ("lone delimiters", "a * b", "a * b"),
        ("single tilde", "~x~", "~x~"),
        ("inside a word", "snake_case_name", "snake_case_name"),
        ("intraword stars", "a*b*c", "a<em>b</em>c"),
        ("nested", "***x***", "<em><strong>x</strong></em>"),
        (
            "polish",
            "*Zażółć* **gęślą**",
            "<em>Zażółć</em> <strong>gęślą</strong>",
        ),
        ("unclosed", "*a", "*a"),
    ];
    for (name, text, expected) in rows {
        assert_eq!(render(text, Vec::new()), expected, "{name}");
    }
}

#[test]
fn atoms_replace_spans_and_hide() {
    assert_eq!(
        render("see [[A]] now", vec![InlineAtom::new(4, 9, "<a>A</a>")]),
        "see <a>A</a> now"
    );
    assert_eq!(render("a %%x%% b", vec![InlineAtom::new(2, 7, "")]), "a  b");
    // Overlapping atoms: the earliest and longest wins; any order.
    assert_eq!(
        render(
            "0123456789",
            vec![
                InlineAtom::new(2, 4, "Y"),
                InlineAtom::new(0, 5, "X"),
                InlineAtom::new(0, 3, "Z")
            ]
        ),
        "X56789"
    );
    // An empty span is no atom.
    assert_eq!(render("abc", vec![InlineAtom::new(1, 1, "X")]), "abc");
    // A hidden atom is like a space next to a delimiter run (this `*` cannot open: a space follows
    // it, `rendercommon.cpp`); a shown one like a letter.
    assert_eq!(render("*%%x%%a*", vec![InlineAtom::new(1, 6, "")]), "*a*");
    assert_eq!(
        render("*a%%x%%b*", vec![InlineAtom::new(2, 7, "")]),
        "<em>ab</em>"
    );
    assert_eq!(
        render("*[x]*", vec![InlineAtom::new(1, 4, "[X]")]),
        "<em>[X]</em>"
    );
    // A mark tag whose partner is gone is text.
    let pair = |from, to, out: &str| InlineAtom {
        from,
        to,
        out: out.to_owned(),
        pair: 0,
    };
    assert_eq!(
        render("<a>x<b>", vec![pair(0, 3, "<mark>"), pair(4, 7, "</mark>")]),
        "<mark>x</mark>"
    );
    assert_eq!(render("<a>x<b>", vec![pair(0, 3, "<mark>")]), "<a>x<b>");
}

#[test]
fn code_spans_and_comments() {
    let text = "a `x < y` b %%skryte%% c <!-- uwaga --> d `` a ` b `` e";
    let masked = mask_inline_code(text);
    let mut atoms = Vec::new();
    code_and_comment_atoms(text, &masked, &mut atoms, &|c| format!("<code>{c}</code>"));
    assert_eq!(
        render(text, atoms),
        "a <code>x < y</code> b  c  d <code>a ` b</code> e"
    );
    // An unclosed backtick run is text; a line break in code is a space (not tested here).
    let text = "`a b` ``c";
    let masked = mask_inline_code(text);
    let mut atoms = Vec::new();
    code_and_comment_atoms(text, &masked, &mut atoms, &|c| format!("<code>{c}</code>"));
    assert_eq!(render(text, atoms), "<code>a b</code> ``c");
}

#[test]
fn small_tests() {
    assert!(has_scheme("https://x.org"));
    assert!(has_scheme("mailto:a@b.pl"));
    assert!(!has_scheme("C:\\x"));
    assert!(!has_scheme("a/b:c"));
    assert!(safe_external("https://x.org"));
    assert!(safe_external("MAILTO:a@b.pl"));
    assert!(!safe_external("javascript:alert(1)"));
    assert!(!safe_external("x.org"));
    assert!(is_web_picture_target(" https://x.org/a.png "));
    assert!(is_web_picture_target("HTTP://x.org/a.png"));
    assert!(!is_web_picture_target("ftp://x.org/a.png"));
    assert!(!is_web_picture_target("https:///a.png"));
    assert!(!is_web_picture_target("a.png"));
    assert!(!is_web_picture_target("https://vimeo.com/123456789"));
    assert!(!is_web_picture_target(
        "https://player.vimeo.com/video/123456789"
    ));
    assert!(!is_web_picture_target(
        "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT"
    ));
    assert!(!is_web_picture_target(
        "https://soundcloud.com/jan-kowalski/moj-utwor"
    ));
    assert!(!is_web_picture_target(
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fjan-kowalski%2Fmoj-utwor"
    ));
    assert!(!is_web_picture_target(
        "https://www.loom.com/share/e5b8c04bca094dd8a5507925ab887002"
    ));
    assert!(is_web_picture_target("https://vimeo.com/logo.png"));
    assert!(!is_web_picture_target(
        "https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l"
    ));
    assert!(!is_web_picture_target(
        "https://www.reddit.com/r/rust/comments/1abc2de/rust_2024/"
    ));
    assert!(!is_web_picture_target(
        "https://old.reddit.com/r/rust/comments/1abc2de/"
    ));
    assert!(!is_web_picture_target("https://codepen.io/jan/pen/PoZgQWE"));
    assert!(!is_web_picture_target(
        "https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/Nocny-2"
    ));
    assert!(!is_web_picture_target(
        "https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?embed-host=share"
    ));
    assert!(is_web_picture_target("https://bsky.app/logo.png"));
    assert!(is_web_picture_target("https://www.figma.com/logo.png"));
    assert_eq!(media_kind("a/b.PNG"), MediaKind::Image);
    assert_eq!(media_kind("a.mp3"), MediaKind::Audio);
    assert_eq!(media_kind("a.mp4"), MediaKind::Video);
    assert_eq!(media_kind("a.docx"), MediaKind::Other);
    assert!(is_attachment_target("plik.pdf"));
    assert!(!is_attachment_target("Notatka.md"));
    assert!(!is_attachment_target("Notatka"));
    assert!(is_ascii_punct('['));
    assert!(!is_ascii_punct('ż'));
    assert!(is_math_fence("latex") && !is_math_fence("js"));
}

#[test]
fn table_rows() {
    assert_eq!(table_cells("| a | b \\| c |  d |"), ["a", "b | c", "d"]);
    assert_eq!(table_cells("a|b"), ["a", "b"]);
    assert_eq!(table_cells("| Żółć |"), ["Żółć"]);
    assert_eq!(table_cells("||"), [""]);
}

#[test]
fn fenced_items() {
    assert_eq!(
        item_fence("```js\nlet a;\n```"),
        Some(("js".to_owned(), "let a;".to_owned()))
    );
    assert_eq!(
        item_fence("  ~~~ Python x\na\nb\n~~~~"),
        Some(("python".to_owned(), "a\nb".to_owned()))
    );
    assert_eq!(
        item_fence("```rust\nfn x() {}"),
        Some(("rust".to_owned(), "fn x() {}".to_owned()))
    );
    assert_eq!(
        item_fence("```{r}\nx\n```"),
        Some((String::new(), "x".to_owned()))
    );
    assert_eq!(item_fence("```"), None);
    assert_eq!(item_fence("zwykły tekst"), None);
    assert_eq!(item_fence("``` a`b\nx\n```"), None);
    assert_eq!(item_fence("```\n```"), Some((String::new(), String::new())));
}

#[test]
fn ordered_items_and_listed_levels() {
    let n = note("1. jeden\n- x\n");
    let ordered: Vec<bool> = n.blocks.iter().map(is_ordered_item).collect();
    assert_eq!(ordered, [true, false]);

    let n = note("- a\n  - b\n    - c\n- d\n");
    assert_eq!(n.blocks.len(), 4);
    assert_eq!(listed_items(&n, &[0, 3], 0), [0, 3]);
    // On the deepest level each item is followed by its descendants, in document order.
    assert_eq!(listed_items(&n, &[0, 3], MAX_LIST_LEVELS - 1), [0, 1, 2, 3]);
}
