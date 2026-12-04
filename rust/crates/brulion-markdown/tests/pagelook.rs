// tests/core/markdown/tst_markdown_pagelook.cpp — the functions that need only pagelook / inline:
// icons, iconValues, covers, positions, positionValues, and renderedLinkIcons (the InlineRenderer,
// through the render-parity check `render_common`). Left for the agents porting parseNote and
// pageprops: propertyRoundTrips. looks is in tests/pagelook_parse.rs.
//
// page_look_from_properties and web_urls are not in the C++ test (page_look without parseNote;
// the hand-written check that stands in for QUrl).

mod render_common;

use std::rc::Rc;

use brulion_markdown::pagelook::is_web_url;
use brulion_markdown::{
    InlineRenderer, PageCover, PageCoverKind, PageIcon, PageIconKind, Palette, Properties,
    RenderContext, Value, cover_position_value, page_cover_value, page_icon_value, page_look,
    parse_cover_position, parse_page_cover, parse_page_icon,
};

#[test]
fn icons() {
    use PageIconKind::{App, Emoji, None};
    let too_long = "\u{2605}".repeat(20);
    let rows: &[(&str, &str, PageIconKind, &str)] = &[
        ("emoji", "🚀", Emoji, "🚀"),
        ("trimmed", "  📚 ", Emoji, "📚"),
        ("quoted", "\"🏠\"", Emoji, "🏠"),
        ("variation selector", "❤️", Emoji, "❤️"),
        ("zwj family", "👨‍👩‍👧", Emoji, "👨‍👩‍👧"),
        ("flag", "🇵🇱", Emoji, "🇵🇱"),
        ("keycap", "1️⃣", Emoji, "1️⃣"),
        ("two emoji", "🌱🌳", Emoji, "🌱🌳"),
        ("symbol", "★", Emoji, "★"),
        ("lucide", "LiBookOpen", App, "book-open"),
        ("lucide one word", "LiBell", App, "bell"),
        ("lucide digits", "LiHeading1", App, "heading-1"),
        ("lucide three words", "LiAlarmClock", App, "alarm-clock"),
        ("quoted lucide", "'LiCalendar'", App, "calendar"),
        // Nothing Brulion shows.
        ("empty", "", None, ""),
        ("three emoji", "🌱🌳🌲", None, ""),
        ("word", "dom", None, ""),
        ("polish letters", "żółw", None, ""),
        ("digit", "1", None, ""),
        ("ascii punctuation", "-", None, ""),
        ("emoji and word", "🚀 rakieta", None, ""),
        ("font awesome", "FasHome", None, ""),
        ("remix", "RiHomeLine", None, ""),
        ("li lower", "Libook", None, ""),
        ("li only", "Li", None, ""),
        ("li with dash", "LiBook-Open", None, ""),
        ("html", "<img src=x>", None, ""),
        ("link", "[[🚀]]", None, ""),
        ("line break", "🚀\n🚀", None, ""),
        // The C++ row "lone surrogate" (never an icon) cannot be written: a Rust string holds no
        // lone surrogate. U+FFFD (what a facade gives for one) is a symbol: an emoji, as the
        // C++ reads a real U+FFFD.
        ("replacement character", "\u{FFFD}", Emoji, "\u{FFFD}"),
        ("control", "🚀\u{0007}", None, ""),
        ("too long", &too_long, None, ""),
    ];
    for &(row, value, kind, name) in rows {
        let icon = parse_page_icon(value);
        assert_eq!(icon.kind, kind, "{row}");
        assert_eq!(icon.name, name, "{row}");
        // What Brulion writes reads back as the same icon.
        if !icon.is_none() {
            assert_eq!(parse_page_icon(&page_icon_value(&icon)), icon, "{row}");
        }
    }
}

#[test]
fn icon_values() {
    assert_eq!(page_icon_value(&PageIcon::app("book-open")), "LiBookOpen");
    assert_eq!(page_icon_value(&PageIcon::app("heading-1")), "LiHeading1");
    assert_eq!(page_icon_value(&PageIcon::emoji("🚀")), "🚀");
    assert_eq!(page_icon_value(&PageIcon::default()), "");
    assert_eq!(page_icon_value(&PageIcon::app("Zła nazwa")), "");
    assert_eq!(page_icon_value(&PageIcon::app("-x")), "");
    assert_eq!(page_icon_value(&PageIcon::emoji("tekst")), "");
}

fn s(v: &str) -> Value {
    Value::String(v.to_string())
}

fn list(v: &[&str]) -> Value {
    Value::StringList(v.iter().map(|s| s.to_string()).collect())
}

#[test]
fn covers() {
    use PageCoverKind::{File, None, Web};
    let rows: Vec<(&str, Value, PageCoverKind, &str)> = vec![
        (
            "embed",
            s("![[assets/okładka.jpg]]"),
            File,
            "assets/okładka.jpg",
        ),
        ("link", s("[[okładka.png]]"), File, "okładka.png"),
        ("alias", s("[[góry.png|Góry]]"), File, "góry.png"),
        ("path", s("assets/Mój kot.png"), File, "assets/Mój kot.png"),
        ("quoted", s("\"![[a.png]]\""), File, "a.png"),
        (
            "markdown picture",
            s("![kot](assets/M%C3%B3j%20kot.png)"),
            File,
            "assets/Mój kot.png",
        ),
        (
            "markdown angle",
            s("![](<assets/mój kot.png>)"),
            File,
            "assets/mój kot.png",
        ),
        ("unquoted yaml link", list(&["[[a.png]]"]), File, "a.png"),
        ("logseq list", list(&["a.png"]), File, "a.png"),
        (
            "url",
            s("https://example.com/góry.jpg"),
            Web,
            "https://example.com/góry.jpg",
        ),
        (
            "url in picture",
            s("![](https://example.com/a.jpg)"),
            Web,
            "https://example.com/a.jpg",
        ),
        (
            "http",
            s("http://example.com/a.jpg"),
            Web,
            "http://example.com/a.jpg",
        ),
        // Not covers.
        ("empty", s(""), None, ""),
        ("empty list", list(&[]), None, ""),
        ("number", Value::Int(12), None, ""),
        ("javascript", s("javascript:alert(1)"), None, ""),
        ("data", s("data:image/png;base64,AAAA"), None, ""),
        ("file url", s("file:///etc/passwd"), None, ""),
        ("no host", s("https:///a.png"), None, ""),
        ("line break", s("a.png\nb.png"), None, ""),
        ("empty link", s("[[]]"), None, ""),
        ("two links", s("[[a.png]] [[b.png]]"), None, ""),
        ("picture and text", s("![](a.png) i tekst"), None, ""),
        ("bang text", s("!a.png"), None, ""),
    ];
    for (row, value, kind, target) in rows {
        let cover = parse_page_cover(&value);
        assert_eq!(cover.kind, kind, "{row}");
        assert_eq!(cover.target, target, "{row}");
        if cover.kind != PageCoverKind::None {
            let again = parse_page_cover(&s(&page_cover_value(&cover)));
            assert_eq!(again, cover, "{row}");
        }
    }
}

#[test]
fn positions() {
    let rows: Vec<(&str, Value, f64)> = vec![
        ("number", Value::Double(0.25), 0.25),
        ("zero", Value::Int(0), 0.0),
        ("one", Value::Int(1), 1.0),
        ("text", s("0.7"), 0.7),
        ("decimal comma", s("0,3"), 0.3),
        ("missing", Value::Null, 0.5),
        ("too big", Value::Double(2.0), 0.5),
        ("negative", s("-0.1"), 0.5),
        ("percent", s("30%"), 0.5),
        ("nan", s("nan"), 0.5),
        ("word", s("środek"), 0.5),
    ];
    for (row, value, position) in rows {
        assert_eq!(parse_cover_position(&value), position, "{row}");
    }
}

#[test]
fn position_values() {
    assert_eq!(cover_position_value(0.5), "0.5");
    assert_eq!(cover_position_value(0.333), "0.33");
    assert_eq!(cover_position_value(0.0), "0");
    assert_eq!(cover_position_value(1.0), "1");
    assert_eq!(cover_position_value(7.0), "1");
    assert_eq!(cover_position_value(-1.0), "0");
    assert_eq!(cover_position_value(f64::NAN), "0.5");
}

#[test]
fn page_look_from_properties() {
    let props = |pairs: &[(&str, Value)]| -> Properties {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    };
    let look = page_look(&props(&[
        ("icon", s("🚀")),
        ("banner", s("![[assets/góry.jpg]]")),
        ("banner_y", Value::Double(0.2)),
    ]));
    assert_eq!(look.icon, PageIcon::emoji("🚀"));
    assert_eq!(
        look.cover,
        PageCover {
            kind: PageCoverKind::File,
            target: "assets/góry.jpg".into(),
            position: 0.2
        }
    );
    // An unusable icon falls back to banner_icon; a list icon is none.
    let look = page_look(&props(&[("icon", s("FasHome")), ("banner_icon", s("🌳"))]));
    assert_eq!(look.icon, PageIcon::emoji("🌳"));
    assert_eq!(look.cover, PageCover::default());
    let look = page_look(&props(&[("icon", list(&["a", "b"]))]));
    assert!(look.icon.is_none());
    // The position only with a cover.
    let look = page_look(&props(&[("banner_y", Value::Double(0.2))]));
    assert_eq!(look.cover.position, 0.5);
}

#[test]
fn web_urls() {
    // What QUrl (Qt 6.12, strict then tolerant mode) says, asked through the C++ is_web_url.
    let rows: &[(&str, bool)] = &[
        ("https://example.com/a.jpg", true),
        ("HTTP://EXAMPLE.COM", true),
        ("https://user:pw@example.com:8080/a?b#c", true),
        ("https://u p@a", true),
        ("https://a@b@c", false),
        ("https://u@", false),
        ("https://[::1]:80/a", true),
        ("https://[v1.x]", true),
        ("https://[zz]/", false),
        ("https://[::1]x", false),
        ("https://[::1", false),
        ("https://a:", true),
        ("https://a:65535", true),
        ("https://a:65536", false),
        ("https://example.com:8x/", false),
        ("https://a.pl:80:80", false),
        ("https://", false),
        ("https:///a.png", false),
        ("httpſ://example.com", false),
        ("ftp://example.com", false),
        // Paths, queries and fragments: anything (tolerant mode).
        ("https://góry.pl/a b.png", true),
        ("https://x.pl/a%zz", true),
        ("https://x.pl/<", true),
        // Host names: ASCII letters, digits, '-', '_'; labels of at most 63, no '-' at an end.
        ("https://exa mple.com/", false),
        ("https://a_b.pl/", true),
        ("https://x.pl'", false),
        ("https://x.pl!", false),
        ("https://a.pl\\x", false),
        ("https://-a.pl", false),
        ("https://a-.pl", false),
        ("https://a--b.pl", true),
        ("https://a..pl", false),
        ("https://.a.pl", false),
        ("https://a.pl.", true),
        ("https://.", false),
        ("https://xn--zz.pl", true),
        ("https://xn--", false),
        (
            "https://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.pl",
            true,
        ),
        (
            "https://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.pl",
            false,
        ),
        ("https://a%41b.pl", true),
        ("https://a%2Eb", true),
        ("https://a%zz.pl", false),
        ("https://a%2fb.pl", false),
        ("https://a%20b", false),
        ("https://%C5%BC", true),
        ("https://%C5", false),
        ("https://%E2%80%8D", false),
        // Other characters by UTS #46: mapped, dropped or refused; Punycode at most 63.
        ("https://Łódź.pl/a", true),
        ("https://a😀b.pl", true),
        ("https://a★b.pl", true),
        ("https://aＡb.pl", true),
        ("https://a。b.pl", true),
        ("https://a．b.pl", true),
        ("https://a。。", false),
        ("https://a\u{ad}b.pl", true),
        ("https://a\u{200b}b", true),
        ("https://\u{fe0f}a", true),
        ("https://a\u{200d}b.pl", false),
        ("https://a\u{200c}b", false),
        ("https://a\u{202e}b.pl", false),
        ("https://a\u{a0}b.pl", false),
        ("https://a\u{3000}b.pl", false),
        ("https://a\u{fffd}b.pl", false),
        ("https://a\u{e000}b", false),
        ("https://a\u{378}b", false),
        ("https://a！b", false),
        ("https://a／b", false),
        ("https://a℀b", false),
        ("https://a․b", false),
        ("https://a⒈b", false),
        ("https://aﬁb", true),
        ("https://\u{301}a.pl", false),
        ("https://－a", false),
        ("https://xn--ą", false),
        ("https://ąąąąąąąąąąąąąąąąąąąąąąąąąąąąąą", true),
        (
            "https://ąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąąą",
            false,
        ),
        (
            "https://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaą",
            false,
        ),
        // IPv4 as laxly as Qt reads it: blanks and '+' before a part, octal, hex.
        ("https://1.2.3.4", true),
        ("https:// 2026/as", true),
        ("https:// 1.2.3.4", true),
        ("https://1. 2.3.4", true),
        ("https:// 0x1f", true),
        ("https://+7", true),
        ("https:// 07", true),
        ("https:// 08", false),
        ("https:// 1a", false),
        ("https:// 4294967295", true),
        ("https:// 4294967296", false),
        ("https:// 1.2.3.256", false),
        ("https://1.2.3.256", true),
        ("https:// a.pl", false),
    ];
    for &(url, web) in rows {
        assert_eq!(is_web_url(url), web, "{url}");
    }
}

#[test]
fn emoji_graphemes_as_qt() {
    // QTextBoundaryFinder starts no flag at a regional indicator right after an
    // Extended_Pictographic character: "😀🇵🇱" is three clusters there, so no icon.
    let rows: &[(&str, bool)] = &[
        ("😀🇵🇱", false),
        ("🚀🇵🇱", false),
        ("🇵🇱😀", true),
        ("★🇵🇱", true),
        ("❤️🇵🇱", true),
        ("1️⃣🇵🇱", true),
        ("🇵🇱🇵🇱", true),
        ("😀🇵", true),
        ("🇵🇱🇵", true),
    ];
    for &(value, emoji) in rows {
        assert_eq!(
            parse_page_icon(value).kind == PageIconKind::Emoji,
            emoji,
            "{value}"
        );
    }
}

#[test]
fn rendered_link_icons() {
    let mut c = RenderContext {
        palette: Palette {
            link: "L".into(),
            unresolved: "U".into(),
            ..Palette::default()
        },
        ..RenderContext::default()
    };
    c.resolve_page = Some(Rc::new(|target: &str| {
        (target != "Brak").then(|| format!("{target}.md"))
    }));
    c.page_icon = Some(Rc::new(|target: &str| match target {
        "Dom" | "Brak" => PageIcon::emoji("🏠"),
        "Książki" => PageIcon {
            kind: PageIconKind::App,
            name: "book-open".into(),
        },
        _ => PageIcon::default(),
    }));
    let r = InlineRenderer::new(c);
    let render = |text: &str| render_common::render(&r, text);
    let dom = "<a href=\"page:Dom\" style=\"color:L;text-decoration:none\">";
    assert_eq!(render("[[Dom]]"), format!("{dom}🏠</a>&nbsp;{dom}Dom</a>"));
    assert_eq!(
        render("[[Dom|mój dom]]"),
        format!("{dom}🏠</a>&nbsp;{dom}mój dom</a>")
    );
    assert_eq!(render("[x](Dom)"), format!("{dom}🏠</a>&nbsp;{dom}x</a>"));
    let books = "page:Ksi%C4%85%C5%BCki";
    assert_eq!(
        render("[[Książki]]"),
        format!(
            "<a href=\"{books}\" name=\"brulion-icon:book-open\" style=\"color:L;text-decoration:none;background-color:transparent\">&nbsp;&nbsp;&nbsp;</a>&nbsp;<a href=\"{books}\" style=\"color:L;text-decoration:none\">Książki</a>"
        )
    );
    // No icon: a page without one, a missing page, a link to a site.
    assert_eq!(
        render("[[Inna]]"),
        "<a href=\"page:Inna\" style=\"color:L;text-decoration:none\">Inna</a>"
    );
    assert_eq!(
        render("[[Brak]]"),
        "<a href=\"page:Brak\" style=\"color:U;text-decoration:none\">Brak</a>"
    );
    assert!(!render("[x](https://example.com/Dom)").contains('🏠'));
    // The hover underline still finds the link's own anchor.
    assert!(
        InlineRenderer::with_hovered_link(&render("[[Książki]]"), books)
            .contains("underline\">Książki")
    );
}
