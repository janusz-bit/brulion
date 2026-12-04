//! Internal helpers of the calc module (`calc/util_p.h`).

use std::borrow::Cow;

use brulion_util::unicode::{is_digit, is_letter, is_mark, nfc};

/// The NFC form of `s`. Text without characters from U+0300 up is already NFC (fast path).
pub(crate) fn to_nfc(s: &str) -> Cow<'_, str> {
    if s.chars().all(|c| (c as u32) < 0x300) {
        Cow::Borrowed(s)
    } else {
        nfc(s)
    }
}

/// A table cell's trimmed text is a formula: `=` and something after it.
pub(crate) fn is_table_formula(text: &str) -> bool {
    text.strip_prefix('=')
        .is_some_and(|rest| !rest.trim().is_empty())
}

/// The first character of an identifier: a Unicode letter or '_'.
pub(crate) fn is_ident_start(c: char) -> bool {
    c == '_' || is_letter(c)
}

/// The following characters: letters, combining marks, decimal digits, '_'.
pub(crate) fn is_ident_part(c: char) -> bool {
    is_ident_start(c) || is_mark(c) || is_digit(c)
}

/// A valid identifier: `[\p{L}_][\p{L}\p{M}\p{Nd}_]*` (after NFC normalisation).
pub fn is_identifier(name: &str) -> bool {
    let s = to_nfc(name);
    let mut chars = s.chars();
    chars.next().is_some_and(is_ident_start) && chars.all(is_ident_part)
}

/// An arbitrary key ("due-date", "cena netto", "2026") as an identifier ("due_date",
/// "cena_netto", "_2026"); "" when nothing usable remains.
pub fn sanitize_identifier(key: &str) -> String {
    let s = to_nfc(key);
    let mut out = String::new();
    let mut gap = false;
    for c in s.trim().chars() {
        if !is_ident_part(c) {
            gap = true;
            continue;
        }
        if std::mem::take(&mut gap) {
            out.push('_');
        }
        out.push(c);
    }
    let out = out.trim_matches('_');
    match out.chars().next() {
        None => String::new(),
        Some(c) if !is_ident_start(c) => format!("_{out}"),
        Some(_) => out.to_string(),
    }
}

/// Length in UTF-16 units (`QString::size`), for the limits the C++ counts in them.
pub(crate) use brulion_util::strings::{utf16_cmp, utf16_len};
