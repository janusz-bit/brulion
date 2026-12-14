//! The `tr!` calls of a Rust source, read from its text: what the catalog's tests compare its rows
//! with, in whichever workspace the source lives (`tests/catalog.rs` here, and beside a covered
//! source outside this workspace, where a change of its texts is checked by its own tests).

use crate::{CatalogLanguage, catalog_text};

/// The key of one `tr!` call: what a row of the catalog must match byte for byte.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceKey {
    /// The call's context.
    pub context: String,
    /// The English text.
    pub text: String,
    /// The call's disambiguation; "" for none.
    pub disambiguation: String,
}

impl SourceKey {
    /// The catalog's translation of this call's text into `language`, if it has the row.
    pub fn translation(&self, language: CatalogLanguage) -> Option<&'static str> {
        catalog_text(language, &self.context, &self.text, &self.disambiguation)
    }
}

/// Every `tr!(context, text[, disambiguation = …])` of `source`, in the source's order, with the
/// literals' values as the compiler reads them (escapes, line continuations and raw strings).
///
/// A `tr!(` that is not followed by two string literals is no call the macro accepts (a doc
/// comment's `tr!(context, text)`) and is left out; a call inside a comment is read as a call.
pub fn source_keys(source: &str) -> Vec<SourceKey> {
    let mut keys = Vec::new();
    for (at, call) in source.match_indices("tr!(") {
        // `str!(` and its like are other macros.
        let part_of_a_longer_name = source[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if part_of_a_longer_name {
            continue;
        }
        let Some((context, rest)) = literal(&source[at + call.len()..]) else {
            continue;
        };
        let Some((text, rest)) = rest.trim_start().strip_prefix(',').and_then(literal) else {
            continue;
        };
        let disambiguation = rest
            .trim_start()
            .strip_prefix(',')
            .map(str::trim_start)
            .and_then(|r| r.strip_prefix("disambiguation"))
            .and_then(|r| r.trim_start().strip_prefix('='))
            .and_then(literal)
            .map(|(d, _)| d)
            .unwrap_or_default();
        keys.push(SourceKey {
            context,
            text,
            disambiguation,
        });
    }
    keys
}

/// Reads the Rust string literal at the start of `s` (after whitespace): its value and what
/// follows it. `None` when `s` does not start with a whole string literal.
fn literal(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    if s.starts_with('r') {
        return raw_literal(s);
    }
    let body = s.strip_prefix('"')?;
    let mut chars = body.char_indices();
    let mut out = String::new();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &body[i + 1..])),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '0' => out.push('\0'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                'x' => {
                    let hex: String = [chars.next()?.1, chars.next()?.1].iter().collect();
                    out.push(char::from(u8::from_str_radix(&hex, 16).ok()?));
                }
                'u' => {
                    if chars.next()?.1 != '{' {
                        return None;
                    }
                    let mut hex = String::new();
                    loop {
                        match chars.next()?.1 {
                            '}' => break,
                            '_' => {}
                            digit => hex.push(digit),
                        }
                    }
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                // A line continuation: the newline and the next lines' leading whitespace go.
                '\n' | '\r' => {
                    let rest = chars.as_str();
                    let kept = rest.trim_start();
                    let skipped = rest[..rest.len() - kept.len()].chars().count();
                    for _ in 0..skipped {
                        chars.next();
                    }
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

/// Reads a raw string literal (`r"…"`, `r#"…"#`) at the start of `s`.
fn raw_literal(s: &str) -> Option<(String, &str)> {
    let after_r = s.strip_prefix('r')?;
    let body = after_r.trim_start_matches('#');
    let hashes = after_r.len() - body.len();
    let body = body.strip_prefix('"')?;
    let close = format!("\"{}", "#".repeat(hashes));
    let end = body.find(&close)?;
    Some((body[..end].to_owned(), &body[end + close.len()..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(context: &str, text: &str, disambiguation: &str) -> SourceKey {
        SourceKey {
            context: context.into(),
            text: text.into(),
            disambiguation: disambiguation.into(),
        }
    }

    #[test]
    fn calls_are_read_as_the_macro_reads_them() {
        let source = r##"
            tr!("CloudMessages", "Plain %1.", core.service());
            brulion_tr::tr!(
                "CloudMessages",
                "Two \"quoted\" \
                 lines"
            );
            tr!("brulion::ui", "Normal", disambiguation = "text width");
            tr!("brulion::ui", "Zażółć\tgęślą \u{17a}d\x7Ab\u{1F600}", name);
            tr!(r"brulion::raw", r#"A "raw" \n text"#, disambiguation = r"kept\t");
            tr!("brulion::ui" , "Spaced",disambiguation="tight");
        "##;
        assert_eq!(
            source_keys(source),
            vec![
                key("CloudMessages", "Plain %1.", ""),
                key("CloudMessages", "Two \"quoted\" lines", ""),
                key("brulion::ui", "Normal", "text width"),
                key("brulion::ui", "Zażółć\tgęślą źdzb😀", ""),
                key("brulion::raw", "A \"raw\" \\n text", "kept\\t"),
                key("brulion::ui", "Spaced", "tight"),
            ]
        );
    }

    #[test]
    fn what_is_no_call_is_left_out() {
        let source = r#"
            //! `tr!(context, text)` in a doc comment is no call.
            let a = str!("not", "ours");
            let b = my_tr!("not", "ours");
            let c = tr!("only a context");
            let d = tr!("brulion::ui", SOME_CONST);
            let e = tr!("brulion::ui", "bad \q escape");
            let f = tr!("brulion::ui", "bad \u{110000} character");
            tr!(
        "#;
        assert_eq!(source_keys(source), vec![]);
        assert_eq!(source_keys("tr!(\"brulion::ui\", \"unterminated"), vec![]);
        assert_eq!(
            source_keys("tr!(\"brulion::ui\", r#\"unterminated\""),
            vec![]
        );
        assert_eq!(source_keys(""), vec![]);
        assert_eq!(source_keys("tr!("), vec![]);
        assert_eq!(source_keys("tr!(\"ą\", \"ę\""), vec![key("ą", "ę", "")]);
        // A line continuation of a file with CRLF line endings.
        assert_eq!(
            source_keys("tr!(\"a\", \"one \\\r\n    line\")"),
            vec![key("a", "one line", "")]
        );
    }

    #[test]
    fn a_key_finds_its_row() {
        let known = key("CloudMessages", "Todoist's completed tasks", "");
        assert_eq!(
            known.translation(CatalogLanguage::Polish),
            Some("Ukończone zadania z Todoist")
        );
        assert_eq!(
            known.translation(CatalogLanguage::German),
            Some("Erledigte Aufgaben aus Todoist")
        );
        let unknown = key("CloudMessages", "Todoist's completed tasks", "label");
        assert_eq!(unknown.translation(CatalogLanguage::Polish), None);
    }
}
