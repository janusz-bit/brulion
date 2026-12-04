//! Property tests of RenderedText: no HTML — fragments, entities, unclosed tags, Polish, emoji —
//! makes rendered_text_from_html panic or give a position off a character boundary (with any
//! anchors too), runs_to_html gives back exactly any HTML of the renderer's tag set, and the
//! source map maps verbatim text character by character.

use brulion_markdown::{HtmlSourceAnchor, rendered_text_from_html, runs_to_html};
use proptest::prelude::*;

const FRAGMENTS: &[&str] = &[
    "a",
    "ż",
    "Ł",
    "😀",
    "\u{301}",
    "\u{A0}",
    " ",
    "  ",
    "\t",
    "\n",
    "\r",
    "<",
    ">",
    "&",
    "\"",
    "'",
    ";",
    "<b>",
    "</b>",
    "<i>",
    "</i>",
    "<br/>",
    "<hr/>",
    "<pre>",
    "</pre>",
    "<a href=\"x\">",
    "</a>",
    "<span style=\"color:L\">",
    "</span>",
    "<img src=\"x\">",
    "<b",
    "=\"",
    "&amp;",
    "&lt;",
    "&nbsp;",
    "&#8195;",
    "&#x1F4C5;",
    "&#;",
    "&#xD800;",
    "&bogus;",
    "<mark>",
    "</mark>",
];

fn html_soup() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(FRAGMENTS), 0..40).prop_map(|v| v.concat())
}

/// Text inside elements, as the renderer writes it (escaped, `<br/>`, U+00A0, entities, runs of
/// white space it does not collapse itself).
const TEXT: &[&str] = &[
    "a",
    "Zażółć",
    "ąę",
    "😀",
    "📅",
    "\u{301}",
    "\u{A0}",
    " ",
    "  ",
    "\t",
    "\n",
    "&amp;",
    "&lt;",
    "&gt;",
    "&quot;",
    "&nbsp;",
    "&#8195;",
    "&#x1F4C5;",
    "'",
    "<br/>",
    "<hr/>",
];

const HREFS: &[&str] = &[
    "page:Dom",
    "tag:a/b",
    "ext:https://x.pl/?a=1&amp;b=2",
    "",
    "macro:1-2",
];
const STYLES: &[&str] = &[
    "color:L",
    "background-color:H",
    "background-color:TB;color:TF;text-decoration:none",
    "text-decoration:underline",
    "font-family:monospace",
    "font-variant:small-caps",
    "x",
    "",
];
const TAGS: &[&str] = &["b", "i", "s", "code", "sup", "sub", "span", "a", "pre"];

#[derive(Debug, Clone)]
enum Node {
    Text(String),
    Element {
        tag: &'static str,
        href: Option<&'static str>,
        name: Option<&'static str>,
        style: Option<&'static str>,
        children: Vec<Node>,
    },
}

fn text_node() -> impl Strategy<Value = Node> {
    proptest::collection::vec(proptest::sample::select(TEXT), 1..6)
        .prop_map(|v| Node::Text(v.concat()))
}

fn node() -> impl Strategy<Value = Node> {
    text_node().prop_recursive(4, 40, 5, |inner| {
        (
            proptest::sample::select(TAGS),
            proptest::option::of(proptest::sample::select(HREFS)),
            proptest::option::of(proptest::sample::select(&["brulion-icon:home", "n"][..])),
            proptest::option::of(proptest::sample::select(STYLES)),
            proptest::collection::vec(inner, 0..4),
        )
            .prop_map(|(tag, href, name, style, children)| {
                let anchor = tag == "a";
                Node::Element {
                    tag,
                    href: href.filter(|_| anchor),
                    name: name.filter(|_| anchor),
                    style,
                    children,
                }
            })
    })
}

fn write(node: &Node, out: &mut String) {
    match node {
        Node::Text(t) => out.push_str(t),
        Node::Element {
            tag,
            href,
            name,
            style,
            children,
        } => {
            out.push('<');
            out.push_str(tag);
            for (key, value) in [("href", href), ("name", name), ("style", style)] {
                if let Some(v) = value {
                    out.push_str(&format!(" {key}=\"{v}\""));
                }
            }
            out.push('>');
            for c in children {
                write(c, out);
            }
            out.push_str(&format!("</{tag}>"));
        }
    }
}

fn renderer_html() -> impl Strategy<Value = String> {
    proptest::collection::vec(node(), 0..5).prop_map(|nodes| {
        let mut out = String::new();
        for n in &nodes {
            write(n, &mut out);
        }
        out
    })
}

fn anchors(max: usize) -> impl Strategy<Value = Vec<HtmlSourceAnchor>> {
    proptest::collection::vec(
        (0..max + 3, 0..max + 3, 0usize..200, 0usize..200).prop_map(|(a, b, c, d)| {
            HtmlSourceAnchor {
                html_from: a.min(b),
                html_to: a.max(b),
                source_from: c.min(d),
                source_to: c.max(d),
            }
        }),
        0..8,
    )
}

proptest! {
    #[test]
    fn never_panics(html in html_soup(), raw in anchors(200)) {
        let t = rendered_text_from_html(&html, &raw);
        let boundary = |p: usize| t.text.is_char_boundary(p);
        for e in &t.elements {
            prop_assert!(e.from <= e.to && boundary(e.from) && boundary(e.to));
        }
        for r in &t.runs {
            prop_assert!(r.from < r.to && boundary(r.from) && boundary(r.to));
        }
        for o in &t.objects {
            prop_assert!(boundary(o.from) && boundary(o.to));
        }
        for s in &t.source {
            prop_assert!(boundary(s.display_from) && boundary(s.display_to));
        }
        for s in &t.spellings {
            prop_assert!(boundary(s.at) && boundary(s.at + s.length));
        }
        for p in 0..=t.text.len() {
            let _ = t.source_at(p);
            let _ = t.display_at(p);
            let _ = t.display_range(p, p + 1);
            let _ = t.run_at(p);
        }
        // Valid HTML comes back exactly.
        if t.valid {
            prop_assert_eq!(runs_to_html(&t), html);
        }
    }

    #[test]
    fn round_trip(html in renderer_html()) {
        let t = rendered_text_from_html(&html, &[]);
        prop_assert!(t.valid, "{}", html);
        prop_assert_eq!(runs_to_html(&t), html);
    }

    #[test]
    fn verbatim_text_maps_character_by_character(
        words in proptest::collection::vec(proptest::sample::select(&["Zażółć", "w", "i", "📅", "a&b", "x<y"][..]), 1..8)
    ) {
        // The renderer writes a source text escaped, a space after a one-letter word as U+00A0;
        // its anchors cover the text, such a U+00A0 apart.
        let source = words.join(" ");
        let mut html = String::new();
        let mut anchors = Vec::new();
        let mut stretch = (0, 0); // (html, source) where the current anchor starts
        let mut src = 0;
        for (k, w) in words.iter().enumerate() {
            if k > 0 {
                if words[k - 1].chars().count() == 1 && words[k - 1].is_ascii() {
                    anchors.push(HtmlSourceAnchor { html_from: stretch.0, html_to: html.len(), source_from: stretch.1, source_to: src });
                    anchors.push(HtmlSourceAnchor { html_from: html.len(), html_to: html.len() + 2, source_from: src, source_to: src + 1 });
                    html.push('\u{A0}');
                    src += 1;
                    stretch = (html.len(), src);
                } else {
                    html.push(' ');
                    src += 1;
                }
            }
            html.push_str(&w.replace('&', "&amp;").replace('<', "&lt;"));
            src += w.len();
        }
        anchors.push(HtmlSourceAnchor { html_from: stretch.0, html_to: html.len(), source_from: stretch.1, source_to: src });
        let t = rendered_text_from_html(&html, &anchors);
        prop_assert_eq!(runs_to_html(&t), html);
        for (k, _) in source.char_indices() {
            let display = t.display_at(k).unwrap();
            prop_assert!(t.text.is_char_boundary(display));
            prop_assert_eq!(t.source_at(display), Some(k));
        }
        prop_assert_eq!(t.display_at(source.len()), Some(t.text.len()));
    }
}
