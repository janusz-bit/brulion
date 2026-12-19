//! Styles of blocks by tag (`tagstyle.h`; an extension's `brulion.app.tagStyle`,
//! docs/EXTENSIONS.md "Styles of blocks by tag"): which style a block gets from its tags — one
//! decision for the editor's rows and the exports.
//!
//! ```
//! use std::collections::HashMap;
//! use brulion_markdown::{BlockKind, TagStyle, tag_style_of};
//! let styles = HashMap::from([("projekt".to_string(), TagStyle::new("#12ab34", false, true))]);
//! assert_eq!(
//!     tag_style_of(BlockKind::ListItem, "Remont #projekt/kuchnia", &styles),
//!     Some(TagStyle::new("#12ab34", false, true))
//! );
//! ```

use brulion_util::unicode::to_lower;

use crate::inlines::find_tags;
use crate::types::BlockKind;

/// How blocks carrying a tag are drawn: a tint of the theme ("accent", "success", "danger",
/// "warning", "info", "neutral") or a colour "#rrggbb", as a background and / or a bar at the
/// block's left edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagStyle {
    pub tint: String,
    pub fill: bool,
    pub bar: bool,
}

impl TagStyle {
    pub fn new(tint: impl Into<String>, fill: bool, bar: bool) -> Self {
        TagStyle {
            tint: tint.into(),
            fill,
            bar,
        }
    }
}

impl Default for TagStyle {
    fn default() -> Self {
        TagStyle::new(String::new(), true, true)
    }
}

/// The styles by tag: the tag in lower case (NFC, without '#').
#[expect(
    clippy::disallowed_types,
    reason = "public hash-only lookup table passed by brulion-app-editor and brulion-app-workspace; tag_style_of only performs key lookups and never iterates it"
)]
pub type TagStyles = std::collections::HashMap<String, TagStyle>;

/// The style of a block of `kind` with the text `text`: that of its first tag that has one — the
/// tag itself, else its nearest parent that has one (`#projekt/dom` by `projekt`), in any case;
/// `None` for none, and always for code, the frontmatter, HTML and a rule.
pub fn tag_style_of(kind: BlockKind, text: &str, styles: &TagStyles) -> Option<TagStyle> {
    if styles.is_empty()
        || matches!(
            kind,
            BlockKind::Code | BlockKind::Frontmatter | BlockKind::Html | BlockKind::Rule
        )
    {
        return None;
    }
    for tag in find_tags(text) {
        // The tag itself, else its parents (`#projekt/dom` by the style of `projekt`).
        let name = to_lower(&tag.name);
        let mut key = name.as_str();
        while !key.is_empty() {
            if let Some(style) = styles.get(key) {
                return Some(style.clone());
            }
            match key.rfind('/') {
                Some(slash) => key = &key[..slash],
                None => break,
            }
        }
    }
    None
}
