//! HTML of note blocks copied to the clipboard (`clipboardhtml.h`, `clipboardhtml.cpp`): its
//! `text/html` flavour next to the Markdown text (docs/UI.md "Selecting and copying").

use brulion_markdown::{VaultConfig, parse_note};
use jiff::tz::TimeZone;

use crate::htmlrender::{HtmlLinks, HtmlRenderer};

/// How [`clipboard_html`] resolves what the blocks point to (all optional).
pub struct ClipboardHtmlOptions<'a> {
    pub config: VaultConfig,
    /// URL of an attachment named by a note (target as written): a file URL, or "" when it is
    /// missing or has no file URL (the browser's data: URLs) — the picture is its name then.
    pub attachment_url: Option<Box<dyn Fn(&str) -> String + 'a>>,
    /// Text of a referenced block (`((id))`); "" when unknown.
    pub block_text: Option<Box<dyn Fn(&str) -> String + 'a>>,
}

impl Default for ClipboardHtmlOptions<'_> {
    fn default() -> Self {
        ClipboardHtmlOptions {
            config: VaultConfig::default(),
            attachment_url: None,
            block_text: None,
        }
    }
}

impl std::fmt::Debug for ClipboardHtmlOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipboardHtmlOptions")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// Marks HTML that [`clipboard_html`] made: a paste of it is this app's own copy, whose text
/// flavour is the Markdown (the HTML would lose block ids, properties, formulas) — also after a
/// restart.
pub const CLIPBOARD_HTML_MARKER: &str = "<meta name=\"generator\" content=\"Brulion\">";

/// `markdown` (blocks copied from a note) as an HTML fragment for mail and office apps: the HTML
/// exporters' semantic HTML (headings, nested lists, task checkboxes, code, tables, quotes,
/// callouts, emphasis, external links, date, recurrence and priority chips — of any block, a task
/// or not) with everything escaped — raw HTML in a note is text —; links to notes and tags as
/// their text, block references as their block's text, pictures and other files as links to them
/// (never data: URLs). Starts with `<meta charset="utf-8">` and [`CLIPBOARD_HTML_MARKER`]; "" for
/// empty Markdown.
pub fn clipboard_html(markdown: &str, options: &ClipboardHtmlOptions<'_>) -> String {
    if markdown
        .trim_matches(brulion_util::unicode::is_space)
        .is_empty()
    {
        return String::new();
    }
    let note = parse_note("", markdown, &options.config, &TimeZone::system());
    let mut links = HtmlLinks {
        media_as_links: true,
        diagrams_as_source: true,
        ..HtmlLinks::default()
    };
    // Notes and tags: their text (no link leads anywhere outside the notebook).
    links.attachment = Some(Box::new(|target: &str| -> Option<String> {
        let url = options
            .attachment_url
            .as_ref()
            .map(|f| f(target))
            .unwrap_or_default();
        let data = url
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:"));
        if url.is_empty() || data {
            None
        } else {
            Some(url)
        }
    }));
    links.block = Some(Box::new(|id: &str| -> Option<(String, String)> {
        let text = options
            .block_text
            .as_ref()
            .map(|f| f(id))
            .unwrap_or_default();
        if text.is_empty() {
            None
        } else {
            Some((String::new(), text))
        }
    }));
    let renderer = HtmlRenderer::new(links);
    format!(
        "<meta charset=\"utf-8\">{CLIPBOARD_HTML_MARKER}{}",
        renderer.render_note(&note)
    )
}
