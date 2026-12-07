//! `tst_markdown_renderedtext.cpp`: text (+ data), runs, nestingOrderKept, notWellFormed (the
//! renderer's HTML of its first part written out, the rest as is), notDrawable, otherRenderings,
//! sourceMap, sourceMapOfBlocks (+ data), hostileInputStaysLinear. Every rendering goes through
//! the render-parity check (`render_common`). Display positions are bytes (the C++'s UTF-16
//! units): a no-break space is two bytes, so the tag's pill starts two bytes before its '#' and the
//! app icon's three no-break spaces are six bytes. `source_map_of_hand_made_anchors` below checks
//! the source map's functions with hand-made anchors.

mod render_common;

use std::rc::Rc;
use std::time::Instant;

use brulion_dates::UiLocale;
use brulion_markdown::{
    BlockKind, ChipColors, HtmlSourceAnchor, InlineRenderer, PageIcon, PageIconKind, Palette,
    RenderContext, RenderedBackground, RenderedObjectKind, RenderedRole, RenderedRun,
    RenderedSourceSegment, RenderedTag, TracedHtml, rendered_text_from_html, runs_to_html,
    task_chips_html,
};
use jiff::civil::date;

fn shown(text: &str) -> String {
    text.replace('\u{A0}', "~")
}

#[test]
fn text() {
    let rows: &[(&str, &str, &str)] = &[
        ("plain", "Zażółć gęślą jaźń", "Zażółć gęślą jaźń"),
        (
            "entities",
            "a &amp; b &lt;c&gt; &quot;d&quot;",
            "a & b <c> \"d\"",
        ),
        (
            "nbsp entity and literal",
            "w&nbsp;domu i\u{A0}dalej",
            "w~domu i~dalej",
        ),
        ("line break", "a<br/>b", "a\nb"),
        ("spaces collapse", "a   b", "a b"),
        ("leading spaces dropped", "  a", "a"),
        ("trailing space kept", "a  ", "a "),
        ("after a line break", "a<br/>  b", "a\nb"),
        ("across tags", "a <b> b</b>", "a b"),
        ("em space collapses", "a&#8195; b", "a b"),
        ("tab and newline", "a\tb\nc", "a b c"),
        ("emoji", "📅 jutro", "📅 jutro"),
        ("numeric entity", "&#8260;&#x1F4C5;", "⁄📅"),
        (
            "chip",
            "<span style=\"background-color:B;color:F\">&nbsp;⏰&nbsp;jutro&nbsp;</span>",
            "~⏰~jutro~",
        ),
    ];
    for &(row, html, text) in rows {
        let t = rendered_text_from_html(html, &[]);
        assert_eq!(shown(&t.text), text, "{row}");
        assert!(t.valid, "{row}");
        assert_eq!(runs_to_html(&t), html, "{row}");
    }
}

/// Qt's `toUInt` reads a numeric entity's number: blanks around it, a `+`, a `0x` in hex.
#[test]
fn numeric_entities_as_qt_reads_them() {
    let rows: &[(&str, &str)] = &[
        ("&#65;&#x41;&#X41;", "AAA"),
        ("&# 65 ;&#+65;&#x0x41;", "AAA"),
        (
            "&#0;&#-1;&#xD800;&#x110000;&#;&#x;",
            "&#0;&#-1;&#xD800;&#x110000;&#;&#x;",
        ),
        ("&#4294967361;", "&#4294967361;"),
        ("&unknown;&amp", "&unknown;&amp"),
    ];
    for &(html, text) in rows {
        let t = rendered_text_from_html(html, &[]);
        assert_eq!(t.text, text, "{html}");
        assert_eq!(runs_to_html(&t), html, "{html}");
    }
}

#[test]
fn nesting_order_kept() {
    // ***a***: <i><b>…</b></i>, and the order of empty elements.
    for html in [
        "<i><b>a</b></i>",
        "<b><i>a</i></b>",
        "<b></b><i></i>x",
        "<b><i></i></b>x",
        "a<b>b<i>c</i></b><s>d</s>",
    ] {
        let t = rendered_text_from_html(html, &[]);
        assert!(t.valid, "{html}");
        assert_eq!(runs_to_html(&t), html);
    }
    let t = rendered_text_from_html("<i><b>a</b></i>", &[]);
    assert_eq!(t.runs.len(), 1);
    assert_eq!(t.runs[0].style, RenderedRun::BOLD | RenderedRun::ITALIC);
}

#[test]
fn not_well_formed() {
    // A <mark> pair across emphasis: the renderer writes crossing tags (its HTML for
    // "<mark>a **b</mark> c**").
    let html = "<span style=\"background-color:H\">a <b>b</span> c</b>";
    let t = rendered_text_from_html(html, &[]);
    assert!(!t.valid);
    assert!(!t.drawable);
    assert_eq!(t.text, "a b c");
    // Unknown tags and attributes, a bare '<'.
    assert!(!rendered_text_from_html("<img src=\"x\">", &[]).valid);
    assert!(!rendered_text_from_html("<a onclick=\"x\">a</a>", &[]).valid);
    assert!(!rendered_text_from_html("a < b", &[]).valid);
    assert!(!rendered_text_from_html("<b>a", &[]).valid);
    assert!(!rendered_text_from_html("a</b>", &[]).valid);
}

#[test]
fn hostile_input_stays_linear() {
    // Thousands of elements: reading and writing back stay fast.
    let html = "<b>a<i>b</i></b> ".repeat(3000);
    let start = Instant::now();
    let t = rendered_text_from_html(&html, &[]);
    assert_eq!(runs_to_html(&t), html);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

/// The looks of runs: a chip, a tag, a link, code, a highlight, an app icon, muted text.
#[test]
fn run_looks() {
    let html = concat!(
        "<b>gruby</b> ",
        "<span style=\"background-color:C;font-family:monospace\">kod</span> ",
        "<a href=\"tag:tag\" style=\"background-color:TB;color:TF;text-decoration:none\">#tag</a> ",
        "<a href=\"page:Dom\" style=\"color:L;text-decoration:none\"><a name=\"brulion-icon:home\" style=\"color:L\">\u{A0}\u{A0}\u{A0}</a>Dom</a> ",
        "<span style=\"background-color:H\">żółty</span> ",
        "<span style=\"background-color:RB;color:RF\">\u{A0}⏰ jutro\u{A0}</span> ",
        "<span style=\"color:M\">szary</span>"
    );
    let t = rendered_text_from_html(html, &[]);
    assert!(t.valid);
    assert_eq!(runs_to_html(&t), html);
    let at = |word: &str| t.run_at(t.text.find(word).unwrap()).unwrap();
    assert_eq!(at("gruby").style, RenderedRun::BOLD);
    assert_eq!(at("gruby").role, RenderedRole::Text);
    assert_eq!(at("kod").role, RenderedRole::Code);
    assert_eq!(at("kod").background, RenderedBackground::Box);
    assert_eq!(at("#tag").role, RenderedRole::Tag);
    assert_eq!(at("#tag").background, RenderedBackground::Pill);
    assert_eq!(at("Dom").role, RenderedRole::Link);
    assert_eq!(at("Dom").href, "page:Dom");
    assert_eq!(at("żółty").role, RenderedRole::Highlight);
    assert_eq!(at("żółty").background_color, "H");
    assert_eq!(at("⏰").role, RenderedRole::Chip);
    assert_eq!(at("szary").role, RenderedRole::Muted);
    // The monospace font is not drawn by a view.
    assert!(!t.drawable);
    assert_eq!(t.objects.len(), 1);
    let icon = &t.objects[0];
    assert_eq!(icon.kind, RenderedObjectKind::Icon);
    assert_eq!(icon.name, "home");
    assert_eq!(icon.color, "L");
    assert_eq!(&t.text[icon.from..icon.to], "\u{A0}\u{A0}\u{A0}");
    assert_eq!(t.run_at(icon.from).unwrap().icon, "home");
    assert_eq!(t.run_at(icon.from).unwrap().role, RenderedRole::Icon);
    // One chip is one shape: its runs name the same tinted element.
    let chip = t.text.find('⏰').unwrap();
    assert!(t.run_at(chip).unwrap().tint_element.is_some());
    assert!(t.run_at(t.text.len()).is_none());
    // Every run starts and ends on a character boundary, and they tile the text.
    let mut end = 0;
    for r in &t.runs {
        assert_eq!(r.from, end);
        assert!(t.text.is_char_boundary(r.from) && t.text.is_char_boundary(r.to));
        end = r.to;
    }
    assert_eq!(end, t.text.len());
}

#[test]
fn elements_and_attributes() {
    let html = "<a href=\"\">x</a><a href=\"a&amp;b\" name=\"n\">y</a><pre>a\nb</pre><hr/>";
    let t = rendered_text_from_html(html, &[]);
    assert!(t.valid);
    assert!(!t.drawable); // <pre>, <hr/>
    assert_eq!(t.text, "xya\nb");
    assert_eq!(t.elements[0].tag, RenderedTag::Anchor);
    assert_eq!(t.elements[0].href, "");
    assert_eq!(t.attributes[0], 1);
    assert_eq!(t.elements[1].href, "a&b");
    assert_eq!(t.elements[1].name, "n");
    assert_eq!(t.elements[2].tag, RenderedTag::Pre);
    assert_eq!(t.objects[0].kind, RenderedObjectKind::Rule);
    assert_eq!(runs_to_html(&t), html);
    // Attributes in another order, twice, or not escaped: not well formed.
    assert!(!rendered_text_from_html("<a name=\"n\" href=\"h\">x</a>", &[]).valid);
    assert!(!rendered_text_from_html("<a href=\"<\">x</a>", &[]).valid);
    assert!(!rendered_text_from_html("<b href=\"x\">x</b>", &[]).valid);
    assert!(!rendered_text_from_html("<b style=\"x\"title=\"y\">x</b>", &[]).valid);
}

/// The anchors InlineRenderer's traced rendering gives for tst_markdown_renderedtext.cpp's
/// sourceMap text, written out, and that test's checks.
#[test]
fn source_map_of_hand_made_anchors() {
    let text = "Ala **ma** [[Kot|kota]] & psa";
    let html = "Ala <b>ma</b> <a href=\"page:Kot\" style=\"color:L;text-decoration:none\">kota</a> &amp; psa";
    let link = html.find("<a ").unwrap();
    let link_end = html.find("</a>").unwrap() + 4;
    let anchor = |hf: usize, ht: usize, sf: usize, st: usize| HtmlSourceAnchor {
        html_from: hf,
        html_to: ht,
        source_from: sf,
        source_to: st,
    };
    let anchors = [
        anchor(0, 4, 0, 4),                   // "Ala "
        anchor(7, 9, 6, 8),                   // "ma"
        anchor(13, 14, 10, 11),               // " "
        anchor(link, link_end, 11, 23),       // the link
        anchor(link_end, html.len(), 23, 29), // " &amp; psa"
    ];
    let t = rendered_text_from_html(html, &anchors);
    assert_eq!(t.text, "Ala ma kota & psa");
    assert_eq!(runs_to_html(&t), html);
    let find = |s: &str, w: &str| s.find(w).unwrap();
    // Verbatim text character by character.
    assert_eq!(t.source_at(0), Some(0));
    assert_eq!(t.source_at(2), Some(2));
    assert_eq!(t.source_at(find(&t.text, "ma")), Some(find(text, "ma")));
    assert_eq!(
        t.source_at(find(&t.text, "psa") + 1),
        Some(find(text, "psa") + 1)
    );
    assert_eq!(t.source_at(find(&t.text, "&")), Some(find(text, "&")));
    // A link as a whole: its start.
    assert_eq!(
        t.source_at(find(&t.text, "kota") + 2),
        Some(find(text, "[["))
    );
    assert_eq!(t.source_at(t.text.len()), Some(text.len()));
    assert_eq!(t.display_at(find(text, "psa")), Some(find(&t.text, "psa")));
    assert_eq!(t.display_at(find(text, "Kot")), Some(find(&t.text, "kota")));
    // The display range of a source range: the bold word, the whole link.
    let ma = find(text, "ma");
    assert_eq!(
        t.display_range(ma, ma + 2),
        Some((find(&t.text, "ma"), find(&t.text, "ma") + 2))
    );
    let l = find(text, "[[");
    assert_eq!(
        t.display_range(l + 3, l + 4),
        Some((find(&t.text, "kota"), find(&t.text, "kota") + 4))
    );
    // A caret (empty range) inside the link: the link.
    assert_eq!(
        t.display_range(l + 3, l + 3),
        Some((find(&t.text, "kota"), find(&t.text, "kota") + 4))
    );
    // No source map: none.
    let plain = rendered_text_from_html(html, &[]);
    assert_eq!(plain.source_at(0), None);
    assert_eq!(plain.display_at(0), None);
    assert_eq!(plain.display_range(0, 1), None);
}

/// Byte offsets: Polish letters map character by character, and a space the renderer shows as a
/// no-break space (after a one-letter word: one byte in the source, two shown) too.
#[test]
fn source_map_in_bytes() {
    let text = "Zażółć w domu";
    let html = "Zażółć w\u{A0}domu";
    // (The renderer's anchors: the U+00A0 it wrote for a space apart.)
    let nbsp = html.find('\u{A0}').unwrap();
    let anchor = |hf: usize, ht: usize, sf: usize, st: usize| HtmlSourceAnchor {
        html_from: hf,
        html_to: ht,
        source_from: sf,
        source_to: st,
    };
    let t = rendered_text_from_html(
        html,
        &[
            anchor(0, nbsp, 0, nbsp),
            anchor(nbsp, nbsp + 2, nbsp, nbsp + 1),
            anchor(nbsp + 2, html.len(), nbsp + 1, text.len()),
        ],
    );
    assert_eq!(t.text, html);
    assert_eq!(
        t.source,
        vec![
            RenderedSourceSegment {
                display_from: 0,
                display_to: nbsp,
                source_from: 0,
                source_to: nbsp,
            },
            RenderedSourceSegment {
                display_from: nbsp,
                display_to: nbsp + 2,
                source_from: nbsp,
                source_to: nbsp + 1,
            },
            RenderedSourceSegment {
                display_from: nbsp + 2,
                display_to: t.text.len(),
                source_from: nbsp + 1,
                source_to: text.len(),
            },
        ]
    );
    for (k, _) in text.char_indices() {
        let display = t.display_at(k).unwrap();
        assert!(t.text.is_char_boundary(display));
        assert_eq!(t.source_at(display), Some(k), "{k}");
    }
    assert_eq!(
        t.display_at(text.find("domu").unwrap()),
        t.text.find("domu")
    );
    assert_eq!(t.source_at(t.text.len()), Some(text.len()));
    // An anchor maps as a whole, never split (here: one with a no-break space of its own).
    let html = "w\u{A0}a\u{A0}b";
    let t = rendered_text_from_html(
        html,
        &[HtmlSourceAnchor {
            html_from: 0,
            html_to: html.len(),
            source_from: 0,
            source_to: "w a\u{A0}b".len(),
        }],
    );
    assert_eq!(t.source.len(), 1);
}

/// Anchors inside a tag or an entity, out of range or empty, are no segments.
#[test]
fn anchors_out_of_place() {
    let html = "<b>a&amp;b</b>";
    let anchor = |hf: usize, ht: usize| HtmlSourceAnchor {
        html_from: hf,
        html_to: ht,
        source_from: 0,
        source_to: 1,
    };
    let t = rendered_text_from_html(
        html,
        &[
            anchor(0, 2),
            anchor(5, 7),
            anchor(3, 3),
            anchor(10, 99),
            anchor(3, 4),
        ],
    );
    assert_eq!(t.source.len(), 1);
    assert_eq!(t.source[0].display_from, 0);
    assert_eq!(t.source[0].display_to, 1);
}

#[test]
fn traced_html_append() {
    let mut a = TracedHtml {
        html: "ab".into(),
        anchors: vec![HtmlSourceAnchor {
            html_from: 0,
            html_to: 2,
            source_from: 0,
            source_to: 2,
        }],
    };
    a.append_markup(" | ");
    let b = TracedHtml {
        html: "żc".into(),
        anchors: vec![HtmlSourceAnchor {
            html_from: 0,
            html_to: 3,
            source_from: 1,
            source_to: 4,
        }],
    };
    a.append(&b, 10);
    assert_eq!(a.html, "ab | żc");
    assert_eq!(
        a.anchors[1],
        HtmlSourceAnchor {
            html_from: 5,
            html_to: 8,
            source_from: 11,
            source_to: 14,
        }
    );
}

// --- the renderer's renderings (runs, notDrawable, otherRenderings, sourceMap, sourceMapOfBlocks)

fn renderer_context() -> RenderContext<'static> {
    RenderContext {
        today: Some(date(2026, 10, 14)),
        palette: Palette {
            link: "L".into(),
            unresolved: "U".into(),
            muted: "M".into(),
            code_background: "C".into(),
            highlight_background: "H".into(),
            tag: ChipColors::new("TF", "TB"),
            due: ChipColors::new("DF", "DB"),
            overdue: ChipColors::new("OF", "OB"),
            reminder: ChipColors::new("RF", "RB"),
            neutral: ChipColors::new("NF", "NB"),
            done: ChipColors::new("XF", "XB"),
            ..Palette::default()
        },
        page_icon: Some(Rc::new(|target: &str| {
            if target == "Dom" {
                PageIcon {
                    kind: PageIconKind::App,
                    name: "home".into(),
                }
            } else {
                PageIcon::default()
            }
        })),
        ..RenderContext::default()
    }
}

#[test]
fn runs() {
    let r = InlineRenderer::new(renderer_context());
    let text = "**gruby** i `kod` #tag [[Dom]] ==żółty==";
    let html = render_common::render(&r, text);
    let t = r.render_runs(text);
    assert_eq!(runs_to_html(&t), html);
    assert!(t.valid);
    assert!(t.drawable);
    assert_eq!(shown(&t.text), "gruby i~kod ~#tag~ ~~~~Dom żółty");
    let at = |piece: &str| {
        t.run_at(t.text.find(piece).unwrap())
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(at("gruby").style, RenderedRun::BOLD);
    assert_eq!(at("gruby").role, RenderedRole::Text);
    let code = at("kod");
    assert_eq!(code.style, RenderedRun::CODE);
    assert_eq!(code.background, RenderedBackground::Box);
    assert_eq!(code.background_color, "C");
    assert_eq!(code.role, RenderedRole::Code);
    let tag = at("#tag");
    assert_eq!(tag.background, RenderedBackground::Pill);
    assert_eq!(tag.foreground, "TF");
    assert_eq!(tag.href, "tag:tag");
    assert_eq!(tag.role, RenderedRole::Tag);
    // The tag's pill is one run with its padding (a U+00A0, two bytes, on each side).
    assert_eq!(tag.from, t.text.find("#tag").unwrap() - 2);
    assert_eq!(tag.to, t.text.find("#tag").unwrap() + 4 + 2);
    let link = at("Dom");
    assert_eq!(link.href, "page:Dom");
    assert_eq!(link.foreground, "L");
    assert_eq!(link.role, RenderedRole::Link);
    assert_eq!(link.background, RenderedBackground::None);
    let mark = at("żółty");
    assert_eq!(mark.background, RenderedBackground::Box);
    assert_eq!(mark.role, RenderedRole::Highlight);
    // The page's app icon: three no-break spaces (six bytes) in front of the link.
    assert_eq!(t.objects.len(), 1);
    assert_eq!(t.objects[0].kind, RenderedObjectKind::Icon);
    assert_eq!(t.objects[0].name, "home");
    assert_eq!(t.objects[0].color, "L");
    assert_eq!(t.objects[0].to - t.objects[0].from, 6);
    assert_eq!(t.run_at(t.objects[0].from).unwrap().icon, "home");
    assert_eq!(
        t.run_at(t.objects[0].from).unwrap().role,
        RenderedRole::Icon
    );
}

#[test]
fn not_drawable() {
    let r = InlineRenderer::new(renderer_context());
    render_common::render_block(&r, "---", BlockKind::Rule);
    assert!(!r.render_block_runs("---", BlockKind::Rule).drawable);
    render_common::render_block(&r, "```\nkod\n```", BlockKind::Code);
    assert!(
        !r.render_block_runs("```\nkod\n```", BlockKind::Code)
            .drawable
    );
    // A formula with fonts of its own; a plain one is drawable.
    render_common::render(&r, "$\\mathtt{x}$");
    assert!(!r.render_runs("$\\mathtt{x}$").drawable);
    render_common::render(&r, "$x^2$");
    assert!(r.render_runs("$x^2$").drawable);
    // Exactly the HTML back, also for those.
    assert_eq!(
        runs_to_html(&r.render_block_runs("```\nkod <a>\n```", BlockKind::Code)),
        render_common::render_block(&r, "```\nkod <a>\n```", BlockKind::Code)
    );
}

#[test]
fn other_renderings() {
    // The task chips, the hovered link, the find bar's highlights round-trip too.
    let r = InlineRenderer::new(renderer_context());
    let chips = task_chips_html(
        2,
        5,
        3900,
        None,
        &renderer_context().palette,
        UiLocale::Polish,
    );
    assert_eq!(runs_to_html(&rendered_text_from_html(&chips, &[])), chips);
    let html = render_common::render(&r, "[[Dom]] i [[Inna|inna strona]] #a/b");
    let hovered = InlineRenderer::with_hovered_link(&html, "page:Dom");
    let h = rendered_text_from_html(&hovered, &[]);
    assert!(h.valid);
    assert_eq!(runs_to_html(&h), hovered);
    assert!(h.run_at(h.text.find("Dom").unwrap()).unwrap().style & RenderedRun::UNDERLINE != 0);
    let found =
        InlineRenderer::with_find_highlight(&html, "strona", false, false, false, "#ff0", "");
    let f = rendered_text_from_html(&found, &[]);
    assert_eq!(runs_to_html(&f), found);
    let run = f.run_at(f.text.find("strona").unwrap()).unwrap();
    assert_eq!(run.background_color, "#ff0");
    assert_eq!(run.background, RenderedBackground::Pill); // in a link
}

#[test]
fn source_map() {
    let r = InlineRenderer::new(renderer_context());
    let text = "Ala **ma** [[Kot|kota]] & psa";
    render_common::render(&r, text);
    let t = r.render_runs(text);
    assert_eq!(t.text, "Ala ma kota & psa");
    let find = |s: &str, w: &str| s.find(w).unwrap();
    // Verbatim text character by character.
    assert_eq!(t.source_at(0), Some(0));
    assert_eq!(t.source_at(2), Some(2));
    assert_eq!(t.source_at(find(&t.text, "ma")), Some(find(text, "ma")));
    assert_eq!(
        t.source_at(find(&t.text, "psa") + 1),
        Some(find(text, "psa") + 1)
    );
    assert_eq!(t.source_at(find(&t.text, "&")), Some(find(text, "&")));
    // A link as a whole: its start.
    assert_eq!(
        t.source_at(find(&t.text, "kota") + 2),
        Some(find(text, "[["))
    );
    assert_eq!(t.source_at(t.text.len()), Some(text.len()));
    assert_eq!(t.display_at(find(text, "psa")), Some(find(&t.text, "psa")));
    assert_eq!(t.display_at(find(text, "Kot")), Some(find(&t.text, "kota")));
    // The display range of a source range: the bold word, the whole link.
    let ma = find(text, "ma");
    assert_eq!(
        t.display_range(ma, ma + 2),
        Some((find(&t.text, "ma"), find(&t.text, "ma") + 2))
    );
    let link = find(text, "[[");
    assert_eq!(
        t.display_range(link + 3, link + 4),
        Some((find(&t.text, "kota"), find(&t.text, "kota") + 4))
    );
}

#[test]
fn source_map_of_blocks() {
    // (name, body, kind, a word shown verbatim)
    let rows: &[(&str, &str, BlockKind, &str)] = &[
        (
            "heading",
            "## Tytuł rozdziału",
            BlockKind::Heading,
            "rozdziału",
        ),
        ("setext", "Tytuł\nnowy\n===", BlockKind::Heading, "nowy"),
        (
            "quote",
            "> pierwsza\n> druga linia",
            BlockKind::Quote,
            "linia",
        ),
        (
            "quote list",
            "> - punkt pierwszy",
            BlockKind::Quote,
            "pierwszy",
        ),
        (
            "callout",
            "> [!note] Uwaga\n> treść notatki",
            BlockKind::Callout,
            "notatki",
        ),
        (
            "callout title",
            "> [!note] Ważna uwaga\n> treść",
            BlockKind::Callout,
            "uwaga",
        ),
        ("task", "[ ] zadanie na jutro", BlockKind::ListItem, "jutro"),
        ("crlf", "pierwsza\r\ndruga", BlockKind::Paragraph, "druga"),
        ("html", "<div>\nx & y</div>", BlockKind::Html, "y</div>"),
    ];
    let r = InlineRenderer::new(renderer_context());
    for &(name, body, kind, word) in rows {
        let t = r.render_block_runs(body, kind);
        assert_eq!(
            runs_to_html(&t),
            render_common::render_block(&r, body, kind),
            "{name}"
        );
        let display = t
            .text
            .find(word)
            .unwrap_or_else(|| panic!("{name}: {}", t.text));
        let source = body.find(word).unwrap();
        for (k, _) in word.char_indices() {
            assert_eq!(t.source_at(display + k), Some(source + k), "{name} {k}");
        }
        assert_eq!(t.display_at(source), Some(display), "{name}");
    }
}
