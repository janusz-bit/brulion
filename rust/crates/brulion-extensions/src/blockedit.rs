//! Content edits of blocks for extensions (`blockedit.h`): pure functions, content in → content
//! out. (`plain_words` first, for the engine; the rest with the notebook host.)

use brulion_markdown::{LinkKind, extract_inline, find_tags};

/// The words of a line as a reader takes them: `[[links]]` as their labels (the alias, else the
/// target's last part without its heading), tags left out, white space single. Only the first
/// line of `text` counts.
pub fn plain_words(text: &str) -> String {
    let line = text.split('\n').next().unwrap_or("");
    struct Cut {
        from: usize,
        to: usize,
        with: String,
    }
    let mut cuts: Vec<Cut> = Vec::new();
    for tag in find_tags(line) {
        cuts.push(Cut {
            from: tag.from,
            to: tag.to,
            with: String::new(),
        });
    }
    let scan = extract_inline(line, 0, 0);
    for link in &scan.links {
        if link.kind != LinkKind::Wiki && link.kind != LinkKind::Embed {
            continue;
        }
        let mut label = link.display.trim().to_string();
        if label.is_empty() {
            label = link.target.clone();
            if let Some(hash) = label.find('#') {
                label.truncate(hash);
            }
            if let Some(slash) = label.rfind('/') {
                label = label[slash + 1..].to_string();
            }
            if brulion_qt::ends_with_ignoring_case(&label, ".md") {
                label.truncate(label.len() - 3);
            }
        }
        cuts.push(Cut {
            from: link.from,
            to: link.to,
            with: label,
        });
    }
    cuts.sort_by_key(|c| c.from);
    let mut out = String::new();
    let mut at = 0;
    for cut in &cuts {
        if cut.from < at || cut.to > line.len() {
            continue; // inside an earlier cut (the link of a #[[tag]])
        }
        out.push_str(&line[at..cut.from]);
        out.push(' ');
        out.push_str(&cut.with);
        out.push(' ');
        at = cut.to;
    }
    out.push_str(&line[at..]);
    brulion_qt::simplified(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_become_their_labels_and_tags_go() {
        assert_eq!(plain_words("Kupić [[Mleko|mleka]] #dom"), "Kupić mleka");
        assert_eq!(
            plain_words("[[Projekty/Remont#Plan]] teraz"),
            "Remont teraz"
        );
        assert_eq!(plain_words("a  b\nc"), "a b");
    }
}
