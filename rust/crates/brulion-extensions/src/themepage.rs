//! Theme pages (`themepage.h`; docs/SYNTAX.md §13 "Theme pages", docs/UI.md "Look & feel"): a page
//! tagged `motyw` (`theme`) whose ```` ```theme ```` blocks declare tokens of the app's theme — the same
//! tokens as `brulion.app.theme` ([`crate::appapi::theme_tokens`]), as data: no code runs.
//! Settings → Appearance lists the notebook's theme pages and applies the one picked. A theme
//! travels as the page's file: copy it into another notebook and it is there. Pure functions over
//! a page's text.
//!
//! ````text
//! ```theme
//! // Sepia: paper surfaces in the light, a teal accent in both
//! accent: #1f8a80
//! radius: 9
//! fontUi: Inter
//! light:
//!   bg: #f4ecd8
//!   fg: #3b2f20
//! dark:
//!   bg: #14110c
//! ```
//! ````
//!
//! The block's lines: `token: value` (blank around the colon allowed; the value may be quoted
//! with `"` or `'`; ` // …` after it is a comment), `light:` / `dark:` (Polish `jasny:` /
//! `ciemny:`) alone start that mode's tokens — the lines after it indented deeper than it —, blank
//! lines and lines starting with `//` or `#` are skipped. Token names are read in any letter case
//! ("BG" is bg). A colour is "#rgb", "#rrggbb" or "#aarrggbb" (alpha first), a size a number (an
//! optional "px" after it) within the token's range, a font a family's name — one this device has,
//! when the caller says which it has. Of a token set twice in one mode the last wins. A wrong line
//! is an issue and ignored; the rest applies.

use brulion_markdown::ParsedNote;
use brulion_util::strings::utf16_len;

use crate::appapi::{
    MAX_THEME_TOKENS, ThemeLayer, ThemeToken, ThemeTokenKind, nearest_theme_token, theme_token,
    theme_token_value, theme_tokens,
};
use crate::host::{Variant, VariantExt, VariantMap, vtext};
use crate::pageextension::{fenced_blocks, page_tags};
use crate::text::left;

/// The tags that make a page a theme page (page-level: frontmatter `tags:` or a `tags::` line).
pub fn theme_tags() -> [&'static str; 2] {
    ["motyw", "theme"]
}

/// Is the page tagged as a theme at page level?
pub fn is_theme_page(note: &ParsedNote) -> bool {
    // note.tags has every tag of the page (blocks too): the cheap test first.
    if !theme_tags()
        .iter()
        .any(|t| note.tags.iter().any(|n| n == t))
    {
        return false;
    }
    let tags = page_tags(note);
    theme_tags().iter().any(|t| tags.iter().any(|n| n == t))
}

/// The page's `opis::` / `description::` property ("" without one), one line.
pub fn theme_description(note: &ParsedNote) -> String {
    for map in [&note.properties, &note.frontmatter] {
        for (key, value) in map {
            if brulion_qt::eq_ignoring_case(key, "opis")
                || brulion_qt::eq_ignoring_case(key, "description")
            {
                return left(&brulion_qt::simplified(&value.to_qstring()), 200).to_string();
            }
        }
    }
    String::new()
}

/// Why a line of a ```` ```theme ```` block was ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeIssueKind {
    /// Not `token: value`, nor `light:` / `dark:`.
    Syntax,
    /// `token` is no token of the theme (`detail`: the nearest name, "" none).
    UnknownToken,
    /// `value` is no colour.
    BadColor,
    /// `value` is no number within the range (`detail`: "min … max").
    BadNumber,
    /// `value` is no font family's name (two lines, too long).
    BadFont,
    /// The family `value` is not installed on this device (the default font shows).
    MissingFont,
    /// `light:` / `dark:` inside a mode.
    ModeInMode,
    /// `light:` / `dark:` with a value after it (`light: #fff`).
    ModeValue,
    /// Beyond [`MAX_THEME_TOKENS`].
    TooMany,
}

/// One ignored line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeIssue {
    /// The page's line, 0-based.
    pub line: usize,
    pub kind: ThemeIssueKind,
    /// As written.
    pub token: String,
    /// As written (at most 60 characters).
    pub value: String,
    pub detail: String,
}

/// What a theme page declares.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemePage {
    pub layer: ThemeLayer,
    pub issues: Vec<ThemeIssue>,
    /// Number of ```` ```theme ```` blocks found.
    pub blocks: usize,
    /// The first block's fence line (0-based); `None`: no block.
    pub first_line: Option<usize>,
}

impl ThemePage {
    /// Tokens that apply (both, light and dark together).
    pub fn token_count(&self) -> usize {
        self.layer.both.len() + self.layer.light.len() + self.layer.dark.len()
    }
}

/// Whether a font family is installed (the app asks `QFontDatabase`); none: every name passes.
pub type FontCheck<'a> = &'a dyn Fn(&str) -> bool;

fn indent_of(line: &str) -> usize {
    let mut n = 0;
    for c in line.chars() {
        match c {
            ' ' => n += 1,
            '\t' => n += 4,
            _ => break,
        }
    }
    n
}

/// "light" / "dark" of a mode's header word in either language, "" for anything else.
fn mode_of(word: &str) -> &'static str {
    match word.to_lowercase().as_str() {
        "light" | "jasny" => "light",
        "dark" | "ciemny" => "dark",
        _ => "",
    }
}

/// The token named `name` in any letter case.
fn token_named(name: &str) -> Option<ThemeToken> {
    theme_token(name).or_else(|| {
        theme_tokens()
            .into_iter()
            .find(|t| brulion_qt::eq_ignoring_case(t.name, name))
    })
}

/// A value as written: quotes taken off, a trailing ` // comment` dropped (outside the quotes).
fn value_of(raw: &str) -> String {
    let mut v = raw.trim();
    if v.chars().count() >= 2 && (v.starts_with('"') || v.starts_with('\'')) {
        let quote = &v[..1];
        if let Some(close) = v[1..].find(quote) {
            return v[1..1 + close].to_string();
        }
    }
    if let Some(comment) = v.find("//")
        && (comment == 0
            || v[..comment]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace))
    {
        v = v[..comment].trim();
    }
    v.to_string()
}

/// A size as written: "9", "9.5", "9px" (the "px" in any case); `None` otherwise.
fn number_of(text: &str) -> Option<f64> {
    let mut t = text.trim();
    if brulion_qt::ends_with_ignoring_case(t, "px") {
        t = &t[..t.len() - 2];
    }
    let d = brulion_qt::to_double(t.trim())?;
    d.is_finite().then_some(d)
}

fn cut(text: &str) -> String {
    if utf16_len(text) > 60 {
        format!("{}…", left(text, 59))
    } else {
        text.to_string()
    }
}

fn number_text(d: f64) -> String {
    if d == d.floor() {
        (d as i64).to_string()
    } else {
        brulion_qt::number_g(d, 6)
    }
}

fn value_text(token: &ThemeToken, value: &Variant) -> String {
    if token.kind == ThemeTokenKind::Number {
        return number_text(value.to_f64());
    }
    let text = value.to_qstring();
    // A family's name with characters a reader would take for the syntax keeps its quotes.
    if token.kind == ThemeTokenKind::Font
        && (text.contains("//") || text.starts_with('"') || text.starts_with('\''))
    {
        return format!("\"{text}\"");
    }
    text
}

fn append_tokens(out: &mut Vec<String>, tokens: &VariantMap, indent: &str) {
    for t in theme_tokens() {
        if let Some(value) = tokens.get(t.name) {
            out.push(format!("{indent}{}: {}", t.name, value_text(&t, value)));
        }
    }
}

fn issue(line: usize, kind: ThemeIssueKind, token: &str, value: &str, detail: &str) -> ThemeIssue {
    ThemeIssue {
        line,
        kind,
        token: token.to_string(),
        value: value.to_string(),
        detail: detail.to_string(),
    }
}

/// The lines of one block (without its fences); `first_line` is the page's line of `lines[0]`.
pub fn parse_theme_block(
    lines: &[String],
    first_line: usize,
    font_installed: Option<FontCheck<'_>>,
) -> ThemePage {
    let mut out = ThemePage::default();
    let mut mode = ""; // "" both, "light", "dark"
    let mut mode_indent = 0usize; // the header's indentation
    let mut count = 0usize; // tokens kept (a token set again counts once)
    for (i, raw) in lines.iter().enumerate() {
        let line = first_line + i;
        let text = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        let indent = indent_of(text);
        if !mode.is_empty() && indent <= mode_indent {
            mode = ""; // a line no deeper than the header ends its mode
        }
        let colon = match trimmed.find(':') {
            Some(c) if c > 0 => c,
            _ => {
                out.issues
                    .push(issue(line, ThemeIssueKind::Syntax, "", &cut(trimmed), ""));
                continue;
            }
        };
        let name = trimmed[..colon].trim();
        let raw_value = trimmed[colon + 1..].trim();
        // A name is one word of letters and digits: anything else is prose, not a token.
        if name.is_empty() || !name.chars().all(char::is_alphanumeric) {
            out.issues
                .push(issue(line, ThemeIssueKind::Syntax, "", &cut(trimmed), ""));
            continue;
        }
        let header = mode_of(name);
        if !header.is_empty() {
            if !mode.is_empty() {
                out.issues
                    .push(issue(line, ThemeIssueKind::ModeInMode, name, "", mode));
                continue;
            }
            if !value_of(raw_value).is_empty() {
                out.issues.push(issue(
                    line,
                    ThemeIssueKind::ModeValue,
                    name,
                    &cut(raw_value),
                    "",
                ));
                continue;
            }
            mode = header;
            mode_indent = indent;
            continue;
        }
        let Some(token) = token_named(name) else {
            out.issues.push(issue(
                line,
                ThemeIssueKind::UnknownToken,
                name,
                &cut(raw_value),
                &nearest_theme_token(name),
            ));
            continue;
        };
        let value = value_of(raw_value);
        let (normalized, kind) = match token.kind {
            ThemeTokenKind::Color => (
                theme_token_value(&token, &vtext(value.clone())).ok(),
                ThemeIssueKind::BadColor,
            ),
            ThemeTokenKind::Number => (
                number_of(&value).and_then(|d| theme_token_value(&token, &Variant::Double(d)).ok()),
                ThemeIssueKind::BadNumber,
            ),
            ThemeTokenKind::Font => {
                let normalized = theme_token_value(&token, &vtext(value.clone())).ok();
                if let Some(n) = &normalized {
                    let family = n.to_qstring();
                    if !family.is_empty() && font_installed.is_some_and(|check| !check(&family)) {
                        out.issues.push(issue(
                            line,
                            ThemeIssueKind::MissingFont,
                            token.name,
                            &cut(&value),
                            "",
                        ));
                        continue;
                    }
                }
                (normalized, ThemeIssueKind::BadFont)
            }
        };
        let Some(normalized) = normalized else {
            let detail = if token.kind == ThemeTokenKind::Number {
                format!("{} … {}", number_text(token.min), number_text(token.max))
            } else {
                String::new()
            };
            out.issues
                .push(issue(line, kind, token.name, &cut(&value), &detail));
            continue;
        };
        let into = match mode {
            "light" => &mut out.layer.light,
            "dark" => &mut out.layer.dark,
            _ => &mut out.layer.both,
        };
        if !into.contains_key(token.name) {
            if count >= MAX_THEME_TOKENS {
                out.issues.push(issue(
                    line,
                    ThemeIssueKind::TooMany,
                    token.name,
                    &cut(&value),
                    &MAX_THEME_TOKENS.to_string(),
                ));
                continue;
            }
            count += 1;
        }
        into.insert(token.name.to_string(), normalized);
    }
    out
}

/// Every ```` ```theme ```` block of a page (also ```` ```{theme} ````, ```` ```.theme ````, inside a list item; not in the
/// frontmatter, not inside another fence), in order: one layer.
pub fn parse_theme_page(content: &str, font_installed: Option<FontCheck<'_>>) -> ThemePage {
    let mut out = ThemePage::default();
    let mut count = 0usize;
    for block in fenced_blocks(content, "theme") {
        out.blocks += 1;
        if out.first_line.is_none() {
            out.first_line = Some(block.open);
        }
        let part = parse_theme_block(&block.lines, block.open + 1, font_installed);
        out.issues.extend(part.issues);
        // The blocks add up in order (a later one wins a token), within the page's limit.
        let parts = [
            (&part.layer.both, 0),
            (&part.layer.light, 1),
            (&part.layer.dark, 2),
        ];
        for (from, which) in parts {
            for (key, value) in from {
                let into = match which {
                    0 => &mut out.layer.both,
                    1 => &mut out.layer.light,
                    _ => &mut out.layer.dark,
                };
                if !into.contains_key(key) {
                    if count >= MAX_THEME_TOKENS {
                        out.issues.push(issue(
                            block.open + 1,
                            ThemeIssueKind::TooMany,
                            key,
                            "",
                            &MAX_THEME_TOKENS.to_string(),
                        ));
                        continue;
                    }
                    count += 1;
                }
                into.insert(key.clone(), value.clone());
            }
        }
    }
    out.issues.sort_by_key(|i| i.line);
    out
}

/// A layer as the lines of a ```` ```theme ```` block (without the fences): the tokens of both modes first,
/// then `light:` and `dark:` with theirs indented by two spaces, each part in [`theme_tokens`]'
/// order. `parse_theme_block(theme_block_lines(layer)).layer == layer`.
pub fn theme_block_lines(layer: &ThemeLayer) -> Vec<String> {
    let mut out = Vec::new();
    append_tokens(&mut out, &layer.both, "");
    for (header, tokens) in [("light", &layer.light), ("dark", &layer.dark)] {
        if tokens.is_empty() {
            continue;
        }
        out.push(format!("{header}:"));
        append_tokens(&mut out, tokens, "  ");
    }
    out
}

/// A layer as a whole ```` ```theme ```` block, its fences included, ending in "\n".
pub fn theme_block_text(layer: &ThemeLayer) -> String {
    let mut text = String::from("```theme\n");
    for line in theme_block_lines(layer) {
        text.push_str(&line);
        text.push('\n');
    }
    text.push_str("```\n");
    text
}

/// Two layers' tokens of both modes made one: what light and dark hold alike goes to `both`.
pub fn folded_theme_layer(light: &VariantMap, dark: &VariantMap) -> ThemeLayer {
    let mut out = ThemeLayer::default();
    for (key, value) in light {
        if dark.get(key) == Some(value) {
            out.both.insert(key.clone(), value.clone());
        } else {
            out.light.insert(key.clone(), value.clone());
        }
    }
    for (key, value) in dark {
        if !out.both.contains_key(key) {
            out.dark.insert(key.clone(), value.clone());
        }
    }
    out
}
