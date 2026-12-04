//! What the math tests share: the check that `render_math`'s output holds only its own markup.

/// Every tag `render_math` builds (attributes included); anything else starting with `<` is
/// foreign.
const OWN_TAGS: &[&str] = &[
    "<i>",
    "</i>",
    "<b>",
    "</b>",
    "<sup>",
    "</sup>",
    "<sub>",
    "</sub>",
    "<br/>",
    "<span style=\"text-decoration:overline\">",
    "<span style=\"text-decoration:underline\">",
    "<span style=\"font-family:monospace\">",
    "<span style=\"font-family:sans-serif\">",
    "<span style=\"font-variant:small-caps\">",
    "</span>",
];

fn excerpt(s: &str, from: usize, len: usize) -> &str {
    let mut from = from.min(s.len());
    while !s.is_char_boundary(from) {
        from -= 1;
    }
    let mut to = (from + len).min(s.len());
    while !s.is_char_boundary(to) {
        to -= 1;
    }
    &s[from..to]
}

/// The first problem of `html` as `render_math` output, `None` when there is none: a `<` that
/// does not start one of the renderer's own tags, a bare `>`, a `&` that does not start an
/// entity, or tags that do not nest.
pub fn foreign_markup(html: &str) -> Option<String> {
    let b = html.as_bytes();
    let mut open: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'<' {
            let Some(tag) = OWN_TAGS.iter().find(|t| html[i..].starts_with(**t)) else {
                return Some(format!("foreign '<' at {i}: {}", excerpt(html, i, 60)));
            };
            if let Some(name) = tag.strip_prefix("</") {
                let name = &name[..name.len() - 1];
                if open.last() != Some(&name) {
                    return Some(format!("{tag} at {i} closes nothing"));
                }
                open.pop();
            } else if *tag != "<br/>" {
                let name = tag[1..].split(' ').next().unwrap().trim_end_matches('>');
                open.push(name);
            }
            i += tag.len();
            continue;
        }
        if c == b'>' {
            return Some(format!(
                "bare '>' at {i}: {}",
                excerpt(html, i.saturating_sub(40), 60)
            ));
        }
        if c == b'&' {
            let rest = &html[i..];
            let mut entity = ["&lt;", "&gt;", "&amp;", "&quot;", "&nbsp;"]
                .iter()
                .any(|e| rest.starts_with(e));
            if !entity && rest.starts_with("&#") {
                let digits = rest[2..].bytes().take_while(u8::is_ascii_digit).count();
                entity = digits > 0 && rest.as_bytes().get(2 + digits) == Some(&b';');
            }
            if !entity {
                return Some(format!("bare '&' at {i}: {}", excerpt(html, i, 40)));
            }
        }
        i += 1;
    }
    if !open.is_empty() {
        return Some(format!("unclosed {}", open.join(",")));
    }
    None
}
