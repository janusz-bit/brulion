// Properties of the InlineRenderer (inlinerenderer.rs) on random text of the dialect's syntax,
// HTML and its special characters (`<>&"'`, entities), Polish letters, emoji, combining marks and
// every line break, with a context whose callbacks all answer (some with hostile text and
// colours) and with the default one: render and render_block of every BlockKind never panic; the
// output holds only the renderer's own tags with the attributes it writes (no `<script`, no
// attribute injection, no bare `>` or `&`); render parity holds (render_common); link_url_at never
// panics at any character boundary.

mod render_common;

use std::rc::Rc;

use brulion_dates::UiLocale;
use brulion_markdown::VaultConfig;
use brulion_markdown::{
    BlockKind, ChipColors, InlineQueryView, InlineRenderer, LinkPartTargetKind, MacroPiece,
    MacroPieceKind, MacroSpan, MacroView, MacroViewState, PageIcon, PageIconKind, Palette,
    RenderContext, TaskDependencyView, journal_link_title, link_path_parts,
};
use jiff::civil::date;
use proptest::prelude::*;

const ENCRYPTED: &str = "🔐γ AQNbYAWeS1Nspelbi7JOIG57XRSQf2Bct+v9VEmfhtn+Buq5WLJoArGo6rHtagI04U4wokv4RMgLg3kQ+B4yeweYu7mW7ntkhqP+yjYe1otitOmpU6U8NCBxhlZ+xTYWrVB6D7BBeRppNBFA43qY3p/77I+Rnrg5Jg== 🔐";

const PIECES: &[&str] = &[
    "zwykły",
    "Zażółć",
    "gęślą",
    "jaźń",
    "ĄĆĘŁŃÓŚŹŻ",
    "x",
    "2",
    "a",
    "i",
    "w",
    "z",
    "o",
    " ",
    " ",
    "  ",
    "\t",
    " w ",
    " i ",
    "**",
    "*",
    "_",
    "__",
    "~~",
    "~",
    "==",
    "=",
    "`",
    "``",
    "$",
    "$$",
    "\\",
    "\\*",
    "\\[",
    "\\\n",
    "[[",
    "]]",
    "[[Strona]]",
    "[[Brak]]",
    "[[Projekty/Dom#Plan|dom]]",
    "[[Strona#^abc]]",
    "[[#^dlugi]]",
    "[[Firma/Adam cośtam]]",
    "[[A/B/C]]",
    "[[2026-10-13]]",
    "[[Dom]]",
    "[[Zły]]",
    "![[Strona]]",
    "![[photo.png]]",
    "![[Strona#Nagłówek]]",
    "[tekst](https://example.com)",
    "[x](Dom.md)",
    "[**b** i *c*](Dom)",
    "![alt](img.png)",
    "[j](javascript:alert(1))",
    "[a](<Projekty/Dom.md#Plan>)",
    "[\"x\"](https://e.pl/\"><b>)",
    "((abc))",
    "((zly))",
    "!((abc))",
    "https://example.com/a?b=c.",
    "<https://x.org>",
    "<mail@example.com>",
    "javascript:alert(1)",
    "#tag",
    "#praca/raporty",
    "#[[dwa słowa]]",
    "#a\"b",
    "📅 2026-10-10",
    "📅 2026-10-20",
    "⏳ 2026-10-15",
    "🛫 2026-10-01",
    "➕ 2026-09-01",
    "✅ 2026-10-14",
    "❌ 2026-10-13",
    "🔁 every week",
    "🔁 co tydzień kupić",
    "⏰ 2026-10-15 09:00",
    "⏰! 2026-10-14 18:00",
    "(@2026-10-15 10:00)",
    "🔺",
    "⏫",
    "[#A]",
    "🆔 abc123",
    "⛔ a,b,x",
    "🏁 delete",
    "SCHEDULED: <2026-10-15 Thu>",
    "DEADLINE: <2026-10-10 Sat .+1w>",
    "%%komentarz%%",
    "%%",
    "<!-- c -->",
    "<!--",
    "-->",
    "<mark>",
    "</mark>",
    "<mark style=\"background: #FF5582A6;\">",
    "<mark style='background:red\" onmouseover=\"alert(1)'>",
    "<mark class=\"hltr-blue\">",
    "{{c1::odpowiedź::wskazówka}}",
    "{{cloze tekst}}",
    "{{",
    "}}",
    "{{ext:silownia/ok a}}",
    "{{ext:x/err <b>}}",
    "{{ext:x/pend}}",
    "{{ext:x/unap}}",
    "{{ext:x/off}}",
    "{{ext:x/unk}}",
    "{{ext:x/many}}",
    "`= 2 + 2`",
    "`= 1/0`",
    "`= x`",
    "`= err`",
    "`= nieznane`",
    "`kod <b>`",
    "$x^2$",
    "$$\\frac{a}{b}$$",
    "$a<b$",
    "$\\left<\\text{img src=x}\\right>$",
    "\\(",
    "[^1]",
    "[^note]: def",
    "\n",
    "\n",
    "\r\n",
    "\r",
    "\n\n",
    "\nid:: 123",
    "\ncollapsed:: true",
    "\nklucz:: wartość",
    "\n:LOGBOOK:\nCLOCK: x\n:END:\n",
    " ^blok-1",
    "<script>alert(1)</script>",
    "<img src=x onerror=alert(1)>",
    "&amp;",
    "&",
    "\"",
    "'",
    "<",
    ">",
    "&#65;",
    "&lt;b&gt;",
    "&nbsp;",
    "&#x1F600;",
    "<b onclick=x>",
    "😀",
    "👨\u{200d}👩\u{200d}👧",
    "e\u{301}",
    "🇵🇱",
    "𝐀",
    "\u{a0}",
    "«",
    "„",
    "(",
    ")",
    "[",
    "]",
    "!",
    ".",
    ",",
    "[ ] ",
    "[x] ",
    "TODO ",
    "DONE ",
    "> ",
    "> [!note] ",
    "- ",
    "# ",
    "```\n",
    "| a |",
    ENCRYPTED,
];

const KINDS: [BlockKind; 10] = [
    BlockKind::ListItem,
    BlockKind::Paragraph,
    BlockKind::Heading,
    BlockKind::Code,
    BlockKind::Table,
    BlockKind::Quote,
    BlockKind::Callout,
    BlockKind::Rule,
    BlockKind::Html,
    BlockKind::Frontmatter,
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES), 0..30).prop_map(|v| v.concat())
}

/// A context whose callbacks all answer — some with hostile text, names and colours.
fn full_context() -> RenderContext<'static> {
    let mut c = RenderContext {
        today: Some(date(2026, 10, 14)),
        locale: UiLocale::Polish,
        date_links: true,
        day_links: true,
        palette: Palette {
            link: "#ff0\"><script>x(1)</script>;".into(),
            tag: ChipColors::new("red;background:url(x)", "rgba(1, 2, 3, 0.5)"),
            ..Palette::default()
        },
        ..RenderContext::default()
    };
    c.resolve_page = Some(Rc::new(|t: &str| (t != "Brak").then(|| format!("{t}.md"))));
    c.block_text = Some(Rc::new(|id: &str| match id {
        "abc" => Some("Treść <b>bloku</b> \"><img src=x>".into()),
        "zly" => Some("[[Dom|<script>]] **x** &amp;".into()),
        _ => None,
    }));
    c.linked_block_text = Some(Rc::new(|_: &str, id: &str| {
        (id == "abc" || id == "dlugi").then(|| "Blok <i>\"x\"</i> ".repeat(8))
    }));
    c.task_dependency = Some(Rc::new(|id: &str| match id {
        "a" => Some(TaskDependencyView {
            text: "Zadanie <x> \"y\" ".repeat(5),
            open: true,
        }),
        "b" => Some(TaskDependencyView {
            text: "Zrobione".into(),
            open: false,
        }),
        _ => None,
    }));
    c.inline_calc = Some(Rc::new(|e: &str| match e {
        "2 + 2" => "4 <b>".into(),
        "1/0" => "#ERR".into(),
        _ => String::new(),
    }));
    c.inline_query = Some(Rc::new(|e: &str| match e {
        "x" => Some(InlineQueryView {
            markdown: "[[Dom]] <script> #tag ⏰ 2026-10-15 09:00".into(),
            text: "x".into(),
            error: String::new(),
        }),
        "err" => Some(InlineQueryView {
            error: "Nieznana <funkcja> \"".into(),
            ..Default::default()
        }),
        _ => None,
    }));
    c.macro_view = Some(Rc::new(|m: &MacroSpan| {
        let mut v = MacroView::default();
        match m.name.as_str() {
            "ok" => {
                v.pieces = vec![
                    MacroPiece {
                        kind: MacroPieceKind::Text,
                        text: "<script>\"".into(),
                        tone: "danger".into(),
                        bold: true,
                        ..Default::default()
                    },
                    MacroPiece {
                        kind: MacroPieceKind::Link,
                        text: "<b>".into(),
                        page: "\"><img>".into(),
                        ..Default::default()
                    },
                    MacroPiece {
                        kind: MacroPieceKind::Code,
                        text: "a<b".into(),
                        ..Default::default()
                    },
                ]
            }
            "pend" => v.state = MacroViewState::Pending,
            "unap" => v.state = MacroViewState::Unapproved,
            "off" => v.state = MacroViewState::Off,
            "err" => {
                v.state = MacroViewState::Error;
                v.message = format!("Błąd <b> {}", m.arguments);
            }
            "many" => {
                v.state = MacroViewState::TooMany;
                v.message = "5 <i>".into();
            }
            _ => v.state = MacroViewState::Unknown,
        }
        v
    }));
    c.link_title = Some(journal_link_title(
        &VaultConfig::default(),
        UiLocale::Polish,
        Some(date(2026, 10, 14)),
    ));
    c.page_icon = Some(Rc::new(|t: &str| match t {
        "Dom" => PageIcon::emoji("🏠"),
        "Zły" => PageIcon {
            kind: PageIconKind::App,
            name: "a\"><b onclick=x>".into(),
        },
        _ => PageIcon {
            kind: PageIconKind::App,
            name: "book-open".into(),
        },
    }));
    c.resolve_link_part = Some(Rc::new(|target: &str, part: usize| {
        let parts = link_path_parts(target);
        if part.is_multiple_of(2) || part >= parts.len() {
            LinkPartTargetKind::New
        } else {
            LinkPartTargetKind::Page
        }
    }));
    c
}

/// The schemes of the renderer's hrefs.
const SCHEMES: &[&str] = &[
    "page:",
    "part:",
    "tag:",
    "block:",
    "ext:",
    "task:toggle",
    "reminder:",
    "date:",
    "recur:",
    "prio:",
    "day:",
    "macro:",
    "encrypted:",
    "taskdep:",
];

/// An attribute value as the renderer writes one: no quote, no angle bracket.
fn check_value(name: &str, value: &str) -> Result<(), String> {
    if value.contains(['"', '<', '>']) {
        return Err(format!("{name}={value:?}"));
    }
    match name {
        "href" => {
            if !SCHEMES.iter().any(|s| value.starts_with(s)) {
                return Err(format!("href scheme {value:?}"));
            }
            if let Some(url) = value.strip_prefix("ext:") {
                let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
                if !["http", "https", "mailto", "brulion", "web+brulion"].contains(&scheme.as_str())
                {
                    return Err(format!("ext scheme {value:?}"));
                }
            }
        }
        "name" => {
            if !value.starts_with("brulion-icon:") {
                return Err(format!("name {value:?}"));
            }
        }
        // A style: the renderer's declarations, colours through its filter (no url(), no
        // other property).
        _ => {
            const PROPERTIES: &[&str] = &[
                "color",
                "background-color",
                "text-decoration",
                "font-family",
                "font-variant",
            ];
            for declaration in value.split(';').filter(|d| !d.is_empty()) {
                let Some((property, v)) = declaration.split_once(':') else {
                    return Err(format!("style {value:?}"));
                };
                let safe = v
                    .chars()
                    .all(|c| c.is_alphanumeric() || "#(),.%- ".contains(c));
                // (A function named url: a filtered colour such as "redbackgroundurl(x)" is one
                // unknown word, as the C++ writes it too.)
                let url = v.match_indices("url(").any(|(k, _)| {
                    !v[..k]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_alphanumeric)
                });
                if !PROPERTIES.contains(&property) || !safe || url {
                    return Err(format!("style {value:?}"));
                }
            }
        }
    }
    Ok(())
}

/// The first problem of `html` as the renderer's output ("" none): a tag outside the renderer's
/// set or with other attributes, a bare `>`, a `&` that starts no entity.
fn foreign_markup(html: &str) -> Option<String> {
    let mut i = 0;
    let b = html.as_bytes();
    while i < b.len() {
        match b[i] {
            b'<' => {
                let end = match html[i..].find('>') {
                    Some(e) => i + e,
                    None => return Some(format!("unclosed tag at {i}")),
                };
                let tag = &html[i + 1..end];
                const BARE: &[&str] = &[
                    "b", "/b", "i", "/i", "s", "/s", "/code", "sup", "/sup", "sub", "/sub", "br/",
                    "pre", "/pre", "hr/", "/span", "/a",
                ];
                if !BARE.contains(&tag) {
                    let (name, mut rest) = tag.split_once(' ').unwrap_or((tag, ""));
                    let allowed: &[&str] = match name {
                        "span" | "code" => &["style"],
                        "a" => &["href", "name", "style"],
                        _ => return Some(format!("foreign tag <{tag}>")),
                    };
                    let mut seen = Vec::new();
                    while !rest.is_empty() {
                        let Some((attr, after)) = rest.split_once("=\"") else {
                            return Some(format!("attribute syntax in <{tag}>"));
                        };
                        let Some((value, after)) = after.split_once('"') else {
                            return Some(format!("unquoted value in <{tag}>"));
                        };
                        if !allowed.contains(&attr) || seen.contains(&attr) {
                            return Some(format!("attribute {attr} in <{tag}>"));
                        }
                        seen.push(attr);
                        if let Err(e) = check_value(attr, value) {
                            return Some(format!("{e} in <{tag}>"));
                        }
                        rest = after.strip_prefix(' ').unwrap_or(after);
                    }
                }
                i = end + 1;
            }
            b'>' => return Some(format!("bare '>' at {i}")),
            b'&' => {
                let rest = &html[i..];
                let named = ["&amp;", "&lt;", "&gt;", "&quot;", "&nbsp;"]
                    .iter()
                    .any(|e| rest.starts_with(e));
                let numeric = rest.strip_prefix("&#").is_some_and(|r| {
                    let digits = r.bytes().take_while(u8::is_ascii_digit).count();
                    digits > 0 && r.as_bytes().get(digits) == Some(&b';')
                });
                if !named && !numeric {
                    return Some(format!("bare '&' at {i}"));
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn check(renderer: &InlineRenderer<'_>, text: &str) -> Result<(), TestCaseError> {
    let html = renderer.render(text);
    prop_assert_eq!(foreign_markup(&html), None, "render {:?}: {}", text, html);
    let problems = render_common::parity_problems(renderer, text, None, &html);
    prop_assert!(
        problems.is_empty(),
        "render {:?}: {}\n{:?}",
        text,
        html,
        problems
    );
    for kind in KINDS {
        let html = renderer.render_block(text, kind);
        prop_assert_eq!(
            foreign_markup(&html),
            None,
            "{:?} {:?}: {}",
            kind,
            text,
            html
        );
        let problems = render_common::parity_problems(renderer, text, Some(kind), &html);
        prop_assert!(
            problems.is_empty(),
            "{:?} {:?}: {}\n{:?}",
            kind,
            text,
            html,
            problems
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn renders_own_markup_with_parity(text in text()) {
        check(&InlineRenderer::new(full_context()), &text)?;
        check(&InlineRenderer::default(), &text)?;
    }

    #[test]
    fn link_url_at_any_boundary(text in text()) {
        let r = InlineRenderer::new(full_context());
        let plain = InlineRenderer::default();
        for p in (0..=text.len()).filter(|&p| text.is_char_boundary(p)) {
            let _ = r.link_url_at(&text, p);
            let _ = plain.link_url_at(&text, p);
        }
        prop_assert_eq!(r.link_url_at(&text, text.len() + 1), "");
    }

    #[test]
    fn hovered_and_found_stay_own_markup(text in text(), query in prop::sample::select(&["a", "ż", "&", "<", "x y", "#", " ", "😀"][..])) {
        let r = InlineRenderer::new(full_context());
        let html = r.render(&text);
        for href in ["page:Dom", "tag:tag", "ext:https://example.com", "task:toggle"] {
            let hovered = InlineRenderer::with_hovered_link(&html, href);
            prop_assert_eq!(foreign_markup(&hovered), None, "{}", hovered);
        }
        let found = InlineRenderer::with_find_highlight(&html, query, false, false, false, "#ff0\"><img>", "");
        prop_assert_eq!(foreign_markup(&found), None, "{}", found);
    }
}

#[test]
fn checker_finds_foreign_markup() {
    for bad in [
        "<script>",
        "<img src=x>",
        "<a href=\"javascript:x\">",
        "<a href=\"page:x\" onclick=\"y\">",
        "<span style=\"color:red\" style=\"x\">",
        "<span style=\"url(x)\">",
        "a > b",
        "a & b",
        "<a href=\"ext:javascript:x\">",
    ] {
        assert!(foreign_markup(bad).is_some(), "{bad}");
    }
    for good in [
        "<b>a</b> &amp; &#8260; <br/>",
        "<a href=\"page:Dom\" name=\"brulion-icon:home\" style=\"color:L;text-decoration:none\">x</a>",
        "<code style=\"background-color:#f3eee2\">a&lt;b</code>",
    ] {
        assert_eq!(foreign_markup(good), None, "{good}");
    }
}
