//! The InlineRenderer's known differences from the C++ (`src/inlinerenderer.rs`'s module docs),
//! pinned; and the cut of text at Qt's grapheme boundaries, which the Rust follows.

mod render_common;

use std::rc::Rc;

use brulion_markdown::{
    BlockKind, InlineRenderer, RenderContext, RenderedSourceSegment, VaultConfig,
    journal_link_title,
};
use jiff::civil::date;

fn segment(df: usize, dt: usize, sf: usize, st: usize) -> RenderedSourceSegment {
    RenderedSourceSegment {
        display_from: df,
        display_to: dt,
        source_from: sf,
        source_to: st,
    }
}

/// A hidden line (in a Logseq drawer) and a link spanning that whole line are atoms of one range:
/// the one found first, the hidden line, wins. (With more than 16 atoms the C++'s unstable sort
/// shows the link: `]<br/><a href="page:Projekty" …>Projekty</a>` with libstdc++.)
#[test]
fn atoms_of_one_range_keep_their_order() {
    let today = date(2026, 10, 14);
    let ctx = RenderContext {
        today: Some(today),
        link_title: Some(journal_link_title(
            &VaultConfig::default(),
            brulion_dates::UiLocale::Polish,
            Some(today),
        )),
        ..RenderContext::default()
    };
    let r = InlineRenderer::new(ctx);
    let text = "]\n:LOGBOOK:\n#a[[/]]((i))📅2026-10-10\n[[ą]][](d)[](D)[[Z]]DEADLINE:<2026-10-20>$b$[[C]]⏬\n[[Projekty]]";
    assert_eq!(render_common::render(&r, text), "]");
    // Fewer atoms: the same in both.
    assert_eq!(render_common::render(&r, "a\n:LOGBOOK:\n[[Projekty]]"), "a");
}

/// A U+00A0 written for a space has an anchor of its own: the text around it maps character by
/// character (the C++: one segment "w domu").
#[test]
fn a_joined_space_is_a_segment_of_its_own() {
    let r = InlineRenderer::default();
    let t = r.render_runs("w domu");
    assert_eq!(t.text, "w\u{a0}domu");
    assert_eq!(
        t.source,
        vec![
            segment(0, 1, 0, 1),
            segment(1, 3, 1, 2),
            segment(3, 7, 2, 6)
        ]
    );
    assert_eq!(t.source_at(3), Some(2));
    assert_eq!(t.display_at(2), Some(3));
}

/// A bullet "•" maps to its marker, the space to the blank after it; a marker ending its line:
/// "• " maps to the marker alone.
#[test]
fn bullets_map_to_their_markers() {
    let r = InlineRenderer::default();
    let body = "> - ab\n> *";
    assert_eq!(
        render_common::render_block(&r, body, BlockKind::Quote),
        "• ab<br/>• "
    );
    let t = r.render_block_runs(body, BlockKind::Quote);
    assert_eq!(t.text, "• ab\n• ");
    let star = body.rfind('*').unwrap();
    assert_eq!(
        t.source,
        vec![
            segment(0, 3, 2, 3),            // "•" ↔ "-"
            segment(3, 4, 3, 4),            // " " ↔ " "
            segment(4, 6, 4, 6),            // "ab"
            segment(6, 7, 6, 7),            // the line break
            segment(7, 11, star, star + 1), // "• " ↔ "*"
        ]
    );
}

/// A callout's title made of its type maps to the type as written, as a whole (the C++: onto the
/// text after the header).
#[test]
fn a_title_made_of_the_type_maps_to_the_type() {
    let r = InlineRenderer::default();
    let body = "> [!WARNING]- \r\n>#ąę";
    assert_eq!(
        render_common::render_block(&r, body, BlockKind::Callout),
        "<b>Warning</b><br/><a href=\"tag:%C4%85%C4%99\" style=\"color:#2b5f8f;background-color:#299fc3e6;text-decoration:none\">&nbsp;#ąę&nbsp;</a>"
    );
    let t = r.render_block_runs(body, BlockKind::Callout);
    let kind = body.find("WARNING").unwrap();
    assert_eq!(t.source[0], segment(0, 7, kind, kind + "WARNING".len()));
}

/// Text is cut at a grapheme boundary as `QTextBoundaryFinder` finds them: regional indicators
/// right after a pictograph pair from the second one ("😀🇵…", not "😀…").
#[test]
fn text_is_cut_at_qt_grapheme_boundaries() {
    let ctx = RenderContext {
        linked_block_text: Some(Rc::new(|_: &str, id: &str| match id {
            "flaga2" => Some("c".repeat(55) + "😀🇵🇱🇩🇪 i dalej"),
            "flaga" => Some("c".repeat(56) + "😀🇵🇱🇩🇪 i dalej"),
            _ => None,
        })),
        ..RenderContext::default()
    };
    let r = InlineRenderer::new(ctx);
    let label = |id: &str| {
        let html = render_common::render(&r, &format!("[[S#^{id}]]"));
        let from = html.find('>').unwrap() + 1;
        html[from..html.len() - 4].to_string()
    };
    assert_eq!(label("flaga2"), format!("S › {}😀🇵…", "c".repeat(55)));
    assert_eq!(label("flaga"), format!("S › {}😀…", "c".repeat(56)));
}
