//! Clipboard HTML rendering and HTML-to-Markdown paste conversion (`workspaceclipboard.cpp`).

use brulion_io::clipboardhtml::{ClipboardHtmlOptions, clipboard_html};
use brulion_io::htmlmarkdown::{HtmlToMarkdownOptions, html_to_markdown};
use brulion_io::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN};
use brulion_notebook::dialect_config;
use brulion_util::paths;

use crate::pictures::file_url_from_local_path;
use crate::workspace::Workspace;

impl Workspace {
    /// Render copied Markdown blocks as a `text/html` clipboard fragment (`Workspace::renderHtml`).
    ///
    /// Resolves attachments to local `file://` URLs (omitted in browser `data:`-URL mode),
    /// expands `((block-id))` references, and runs extension macro text expansion.
    pub fn render_html(&self, markdown: &str, from_path: &str) -> String {
        let from = paths::normalize(from_path);
        let expanded = self.subsystems.extensions.with_macro_texts(markdown, &from);
        let config = self
            .vault
            .as_ref()
            .map(|v| dialect_config(v.config()))
            .unwrap_or_default();

        let from_clone = from.clone();
        let options = ClipboardHtmlOptions {
            config,
            attachment_url: Some(Box::new(move |target: &str| {
                let (Some(vault), Some(index)) = (self.vault.as_ref(), self.index.as_ref()) else {
                    return String::new();
                };
                if self.data_url_assets {
                    return String::new();
                }
                let Some(path) = index.resolve_link(target, &from_clone) else {
                    return String::new();
                };
                if !vault.files().iter().any(|f| f.path == path.as_ref()) {
                    return String::new();
                }
                file_url_from_local_path(&vault.absolute_path(path.as_ref()))
            })),
            block_text: Some(Box::new(|id: &str| self.block_text(id))),
        };
        clipboard_html(&expanded, &options)
    }

    /// Convert pasted HTML into Brulion Markdown (`Workspace::htmlToMarkdown`).
    ///
    /// Strips internal importer formula markers before conversion so pasted private-use
    /// characters cannot smuggle unescaped math delimiters.
    pub fn html_to_markdown(&self, html: &str) -> String {
        let cleaned: String = html
            .chars()
            .filter(|&c| c != FORMULA_OPEN && c != FORMULA_CLOSE)
            .collect();
        html_to_markdown(&cleaned, &HtmlToMarkdownOptions::default()).markdown
    }
}
