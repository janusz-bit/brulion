//! Markdown line block splitting, rendered-text caching, and link extraction
//! (`extensionpageview.cpp:692-754`, `renderedspans.cpp:132-145`, and
//! `ExtensionViewModel::markdownBlocks`).
//!
//! All byte ranges follow R5 (UTF-8 byte offsets into [`RenderedText::text`]).

use std::collections::BTreeMap;

use brulion_extensions::viewtree::TextSize;
use brulion_markdown::{
    BlockDocument, BlockEntry, BlockKind, InlineRenderer, RenderContext, RenderedText, fenced_code,
    rendered_text_from_html,
};

use crate::host::{MarkdownBlock, MarkdownBlockKind};
use crate::look::ExtensionPageLook;

/// Maximum number of cached `html -> RenderedText` entries (`extensionpageview.cpp:728`).
pub const MAX_RENDERED_CACHE: usize = 256;

/// A merged link span inside a [`RenderedText`] (UTF-8 byte offsets `[from, to)`, R5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedLink {
    pub from: usize,
    pub to: usize,
    pub href: String,
}

/// Merges adjacent runs sharing a non-empty `href` (`editor::atr::renderedLinks`).
pub fn rendered_links(text: &RenderedText) -> Vec<RenderedLink> {
    let mut links = Vec::new();
    let runs = &text.runs;
    let mut i = 0;
    while i < runs.len() {
        let mut j = i + 1;
        while j < runs.len() && runs[j].href == runs[i].href && runs[j].from == runs[j - 1].to {
            j += 1;
        }
        if !runs[i].href.is_empty() {
            links.push(RenderedLink {
                from: runs[i].from,
                to: runs[j - 1].to,
                href: runs[i].href.clone(),
            });
        }
        i = j;
    }
    links
}

/// Interactive links of a Markdown line in an extension view: all [`rendered_links`] except
/// `"task:"` checkbox links (`extensionpageview.cpp:709-711`).
pub fn view_markdown_links(text: &RenderedText) -> Vec<RenderedLink> {
    rendered_links(text)
        .into_iter()
        .filter(|l| !l.href.starts_with("task:"))
        .collect()
}

/// Bounded cache of parsed `RenderedText` values (`ExtensionPageView::m_rendered`).
#[derive(Debug, Clone, Default)]
pub struct RenderedTextCache {
    entries: BTreeMap<String, RenderedText>,
}

impl RenderedTextCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns cached [`RenderedText`] for `html`, parsing and inserting it on miss (clearing the
    /// cache once it reaches [`MAX_RENDERED_CACHE`] entries).
    pub fn get_or_parse(&mut self, html: &str) -> &RenderedText {
        if !self.entries.contains_key(html) {
            if self.entries.len() >= MAX_RENDERED_CACHE {
                self.entries.clear();
            }
            self.entries
                .insert(html.to_owned(), rendered_text_from_html(html, &[]));
        }
        self.entries
            .get(html)
            .expect("entry was just verified or inserted")
    }
}

/// Font size for a `brulion.ui.markdown` line (`extensionpageview.cpp:738-740`).
pub const fn markdown_font_size(size: TextSize, look: &ExtensionPageLook) -> f32 {
    match size {
        TextSize::Large => look.heading_size,
        TextSize::Small => look.small_size,
        TextSize::Normal => look.text_size,
    }
}

/// Extracts an ordered list prefix (`^\s*(\d{1,9}[.)])`) from a block's prefix.
fn ordered_marker(prefix: &str) -> Option<&str> {
    let trimmed = prefix.trim_start();
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) && matches!(trimmed.as_bytes().get(digits), Some(b'.' | b')')) {
        Some(&trimmed[..=digits])
    } else {
        None
    }
}

/// Renders one Markdown block entry into a [`MarkdownBlock`] (`ExtensionViewModel::markdownBlock`).
pub fn markdown_block(b: &BlockEntry, renderer: &InlineRenderer<'_>) -> Option<MarkdownBlock> {
    let indent = (b.depth as i32) * 18;
    let below = if b.trailing.contains('\n') {
        10
    } else if b.kind == BlockKind::ListItem {
        2
    } else {
        6
    };
    if matches!(
        b.kind,
        BlockKind::Code | BlockKind::Table | BlockKind::Html | BlockKind::Frontmatter
    ) {
        let text = if b.kind == BlockKind::Code {
            fenced_code(&b.body)
        } else {
            b.body.clone()
        };
        return Some(MarkdownBlock {
            kind: MarkdownBlockKind::Preformatted,
            html: text,
            indent,
            below,
        });
    }
    if b.kind == BlockKind::Rule {
        return Some(MarkdownBlock {
            kind: MarkdownBlockKind::Rule,
            html: String::new(),
            indent: 0,
            below: 0,
        });
    }
    let mut html = renderer.render_block(&b.body, b.kind);
    if b.kind == BlockKind::Heading {
        html = format!("<b>{html}</b>");
    }
    if b.kind == BlockKind::ListItem && b.task_status.is_none() {
        let bullet = match ordered_marker(&b.prefix) {
            Some(marker) => format!("{marker}&nbsp;"),
            None => "•&nbsp;".into(),
        };
        html = format!("{bullet}{html}");
    }
    if html.is_empty() {
        return None;
    }
    Some(MarkdownBlock {
        kind: MarkdownBlockKind::Words,
        html,
        indent,
        below,
    })
}

/// Splits and renders a `brulion.ui.markdown` line into blocks (`ExtensionViewModel::markdownBlocks`).
pub fn markdown_blocks(markdown: &str, context: RenderContext<'_>) -> Vec<MarkdownBlock> {
    let doc = BlockDocument::new(markdown);
    let renderer = InlineRenderer::new(context);
    let mut out = Vec::new();
    for i in 0..doc.count() {
        if let Some(block) = markdown_block(doc.at(i), &renderer) {
            out.push(block);
        }
    }
    if let Some(last) = out.last_mut() {
        last.below = 0;
    }
    out
}

/// Combines [`MarkdownBlock`]s into a single Qt rich-text HTML string
/// (`ExtensionViewModel::markdownHtml`).
pub fn markdown_html(blocks: &[MarkdownBlock]) -> String {
    let mut out = String::new();
    for b in blocks {
        match b.kind {
            MarkdownBlockKind::Preformatted => {
                out.push_str(&format!(
                    "<pre style=\"white-space:pre-wrap; margin-top:0px; margin-bottom:{}px; margin-left:{}px;\">{}</pre>",
                    b.below,
                    b.indent,
                    brulion_qt::to_html_escaped(&b.html)
                ));
            }
            MarkdownBlockKind::Rule => out.push_str("<hr/>"),
            MarkdownBlockKind::Words => {
                out.push_str(&format!(
                    "<p style=\"margin-top:0px; margin-bottom:{}px; margin-left:{}px;\">{}</p>",
                    b.below, b.indent, b.html
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_blocks_and_links_with_polish_diacritics() {
        let blocks = markdown_blocks(
            "**Następne:** [[Książki]]\n\n- jeden\n- dwa",
            RenderContext::default(),
        );
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].kind, MarkdownBlockKind::Words);
        assert!(blocks[1].html.starts_with('•'));
        assert_eq!(blocks[2].below, 0);

        let mut cache = RenderedTextCache::new();
        let rt = cache.get_or_parse(&blocks[0].html);
        assert!(rt.text.contains("Książki"));
        let links = view_markdown_links(rt);
        assert_eq!(links.len(), 1);
        assert_eq!(&rt.text[links[0].from..links[0].to], "Książki");
        assert!(links[0].href.contains("Ksi"));
    }

    #[test]
    fn task_links_are_excluded_from_view_links() {
        let rt =
            rendered_text_from_html("<a href=\"task:1\">☐</a> <a href=\"page:Dom\">Dom</a>", &[]);
        assert_eq!(rendered_links(&rt).len(), 2);
        let view_links = view_markdown_links(&rt);
        assert_eq!(view_links.len(), 1);
        assert_eq!(view_links[0].href, "page:Dom");
    }
}
