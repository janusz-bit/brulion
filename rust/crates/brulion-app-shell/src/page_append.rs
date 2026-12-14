//! Pure text operations behind `page.append` and `page.unappend` (and the compare-and-swap of
//! `page.write`): content in, content out, every byte not appended or taken out kept as it was.

/// The note's own line ending: that of its first line break ("\n" when it has none).
fn note_eol(content: &str) -> &'static str {
    match content.find('\n') {
        Some(i) if i > 0 && content.as_bytes()[i - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

/// A line that is only a list marker ("- ", "*", "+"), as a journal template often ends with.
fn is_empty_bullet(line: &str) -> bool {
    matches!(line.trim(), "-" | "*" | "+")
}

/// One append: the note's new text, what was added at its end and what was taken off it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appended {
    pub content: String,
    pub appended: String,
    pub replaced: String,
}

/// `content` with `text` appended as its last block, in the note's own line ending. Trailing
/// whitespace and blank lines go; with `blank_line` a blank line separates the text from the
/// note, otherwise one line break does and an empty last bullet is filled instead of left above
/// the text. An empty note gets the text alone.
pub fn append_text(content: &str, text: &str, blank_line: bool) -> Appended {
    let eol = note_eol(content);
    let mut keep = content.trim_end();
    if !blank_line {
        let last_start = keep.rfind('\n').map_or(0, |i| i + 1);
        if is_empty_bullet(&keep[last_start..]) {
            keep = keep[..last_start].trim_end();
        }
    }
    let body = text
        .replace("\r\n", "\n")
        .trim_end_matches(['\n', '\r'])
        .replace('\n', eol);
    let mut appended = String::new();
    if !keep.is_empty() {
        appended.push_str(eol);
        if blank_line {
            appended.push_str(eol);
        }
    }
    appended.push_str(&body);
    appended.push_str(eol);
    Appended {
        content: format!("{keep}{appended}"),
        replaced: content[keep.len()..].to_owned(),
        appended,
    }
}

/// `current` with the last `appended` taken out and `replaced` put back where it was; `None`
/// when `current` no longer holds `appended` (it was changed or deleted since). Text typed below
/// the appended text since stays, after the separator the append used (blank lines typed between
/// the two go with the appended text).
pub fn remove_appended(current: &str, appended: &str, replaced: &str) -> Option<String> {
    if appended.is_empty() {
        return None;
    }
    let (at, len, replaced) = match current.rfind(appended) {
        Some(i) => (i, appended.len(), replaced.to_owned()),
        None => {
            // The note's line endings were changed since (a sync, another editor): look for the
            // text in the note's own line ending.
            let eol = note_eol(current);
            let convert = |s: &str| s.replace("\r\n", "\n").replace('\n', eol);
            let converted = convert(appended);
            let i = current.rfind(&converted)?;
            (i, converted.len(), convert(replaced))
        }
    };
    let removed = &current[at..at + len];
    let before = &current[..at];
    let after = &current[at + len..];
    let mut out = String::with_capacity(current.len());
    out.push_str(before);
    if after.is_empty() {
        out.push_str(&replaced);
    } else {
        let separator_len = removed.len() - removed.trim_start_matches(['\r', '\n']).len();
        out.push_str(&removed[..separator_len]);
        out.push_str(after.trim_start_matches(['\r', '\n']));
    }
    Some(out)
}

/// The two texts are the same note, line endings aside.
pub fn same_note_text(a: &str, b: &str) -> bool {
    a == b || a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_a_paragraph_after_a_blank_line_and_undoes_it_exactly() {
        let note = "# Zakupy\n\n- jabłka\n\n\n";
        let a = append_text(note, "Łódź: zażółć gęślą jaźń", true);
        assert_eq!(
            a.content,
            "# Zakupy\n\n- jabłka\n\nŁódź: zażółć gęślą jaźń\n"
        );
        assert_eq!(a.appended, "\n\nŁódź: zażółć gęślą jaźń\n");
        assert_eq!(a.replaced, "\n\n\n");
        assert_eq!(
            remove_appended(&a.content, &a.appended, &a.replaced).as_deref(),
            Some(note)
        );
    }

    #[test]
    fn appends_a_bullet_filling_an_empty_template_bullet() {
        let note = "## Dziennik\n- ";
        let a = append_text(note, "- notatka", false);
        assert_eq!(a.content, "## Dziennik\n- notatka\n");
        assert_eq!(
            remove_appended(&a.content, &a.appended, &a.replaced).as_deref(),
            Some(note)
        );
    }

    #[test]
    fn keeps_crlf_line_endings() {
        let note = "- pierwszy\r\n- drugi\r\n";
        let a = append_text(note, "- trzeci\n  ciąg dalszy", false);
        assert_eq!(
            a.content,
            "- pierwszy\r\n- drugi\r\n- trzeci\r\n  ciąg dalszy\r\n"
        );
        assert_eq!(
            remove_appended(&a.content, &a.appended, &a.replaced).as_deref(),
            Some(note)
        );
    }

    #[test]
    fn an_empty_note_gets_the_text_alone() {
        let a = append_text("", "tekst", true);
        assert_eq!(a.content, "tekst\n");
        assert_eq!(
            remove_appended(&a.content, &a.appended, &a.replaced).as_deref(),
            Some("")
        );
    }

    #[test]
    fn undo_keeps_what_was_typed_before_and_after_the_appended_text() {
        let a = append_text("- rano\n", "- udostępnione", false);
        let edited = format!("- nowy na górze\n{}- wpisane później\n", a.content);
        assert_eq!(
            remove_appended(&edited, &a.appended, &a.replaced).as_deref(),
            Some("- nowy na górze\n- rano\n- wpisane później\n")
        );
    }

    #[test]
    fn undo_keeps_a_paragraph_typed_below_after_the_blank_line() {
        let a = append_text("Akapit\n", "Udostępnione", true);
        let edited = format!("{}Dopisane\n", a.content);
        assert_eq!(
            remove_appended(&edited, &a.appended, &a.replaced).as_deref(),
            Some("Akapit\n\nDopisane\n")
        );
    }

    #[test]
    fn undo_refuses_when_the_appended_text_was_changed() {
        let a = append_text("- rano\n", "- udostępnione", false);
        let changed = a.content.replace("udostępnione", "zmienione");
        assert_eq!(remove_appended(&changed, &a.appended, &a.replaced), None);
        assert_eq!(remove_appended("", &a.appended, &a.replaced), None);
    }

    #[test]
    fn undo_finds_the_text_after_the_note_switched_line_endings() {
        let a = append_text("- rano\n", "- udostępnione", false);
        let crlf = a.content.replace('\n', "\r\n");
        assert_eq!(
            remove_appended(&crlf, &a.appended, &a.replaced).as_deref(),
            Some("- rano\r\n")
        );
    }

    #[test]
    fn same_note_text_ignores_only_line_endings() {
        assert!(same_note_text("a\r\nb\r\n", "a\nb\n"));
        assert!(!same_note_text("a\nb\n", "a\nb \n"));
    }
}
