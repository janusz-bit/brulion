//! Small text helpers of the engine: what a question or a setting shows is cut to fit (docs/
//! EXTENSIONS.md "Sandbox and limits"). Lengths are UTF-16 units, as `QString` counts them.

use brulion_util::strings::{cut_length, utf16_len};

/// What the questions and the settings may show: a question's text is cut to fit — a megabyte of
/// prompt never reaches a dialog —, a list or a form that is too long is an error.
#[derive(Debug, Clone, Copy)]
pub struct QuestionLimits;

impl QuestionLimits {
    /// Characters of a prompt's first line (the dialog's title).
    pub const TITLE: usize = 300;
    /// Characters of the lines under it …
    pub const TEXT: usize = 10000;
    /// … and lines.
    pub const LINES: usize = 200;
    /// `brulion.choose`: options.
    pub const OPTIONS: usize = 500;
    /// Characters of one option.
    pub const OPTION: usize = 500;
    /// `brulion.form`: fields.
    pub const FIELDS: usize = 50;
    /// Characters of a field's label, a setting's label.
    pub const LABEL: usize = 200;
    /// Characters of a text field's value.
    pub const VALUE: usize = 10000;
    /// `brulion.timer`'s label.
    pub const TIMER_LABEL: usize = 100;
    /// `brulion.timer`'s message.
    pub const TIMER_MESSAGE: usize = 300;
    /// `brulion.notify`'s title.
    pub const NOTIFY_TITLE: usize = 80;
    /// `brulion.notify`'s text.
    pub const NOTIFY_TEXT: usize = 1000;
    /// `brulion.settings`: fields.
    pub const SETTINGS: usize = 32;
    /// Characters of a setting's text.
    pub const SETTING_TEXT: usize = 4000;
    /// `brulion.require` inside `brulion.require`.
    pub const REQUIRE_DEPTH: usize = 16;
}

/// `s` cut to at most `max` UTF-16 units — never inside a surrogate pair —, "…" where it was cut.
pub fn cut_text(s: &str, max: usize) -> String {
    if utf16_len(s) <= max {
        return s.to_string();
    }
    let mut out = s[..cut_length(s, max.saturating_sub(1))].to_string();
    out.push('…');
    out
}

/// A question's prompt as a dialog may show it: its first line (the title) and at most so many
/// characters and lines under it, "…" where it was cut.
pub fn question_text(prompt: &str) -> String {
    let newline = prompt.find('\n');
    let title = cut_text(
        newline.map_or(prompt, |n| &prompt[..n]),
        QuestionLimits::TITLE,
    );
    let Some(newline) = newline else {
        return title;
    };
    let mut body = prompt[newline + 1..].to_string();
    let mut at: Option<usize> = None;
    for _ in 0..QuestionLimits::LINES {
        let from = at.map_or(0, |a| a + 1);
        match body[from..].find('\n') {
            Some(i) => at = Some(from + i),
            None => {
                at = None;
                break;
            }
        }
    }
    let mut cut = false;
    if let Some(at) = at {
        body.truncate(at);
        cut = true;
    }
    if utf16_len(&body) > QuestionLimits::TEXT {
        body = cut_text(&body, QuestionLimits::TEXT);
        cut = false; // (cut_text marked it)
    }
    let mut out = title;
    out.push('\n');
    out.push_str(&body);
    if cut {
        out.push_str("\n…");
    }
    out
}

/// A tag as a script names it: "project", "#project" and " Project " are one tag.
pub fn tag_name(tag: &str) -> String {
    tag.trim().trim_start_matches('#').to_string()
}

/// A count a script gave as a number, within `[low, high]`; what is no number (0/0): `fallback`.
pub fn count_from(value: f64, low: i64, high: i64, fallback: i64) -> i64 {
    if value.is_nan() {
        fallback
    } else {
        value.clamp(low as f64, high as f64) as i64
    }
}

/// The date `s` names (`QDate::fromString(s, Qt::ISODate)`).
pub fn parse_day(s: &str) -> Option<brulion_dates::Date> {
    let (y, m, d) = brulion_qt::date_from_iso(s)?;
    brulion_dates::make_date(i64::from(y), i64::from(m), i64::from(d))
}

/// `QString::left(n)` in UTF-16 units.
pub fn left(s: &str, n: usize) -> &str {
    &s[..cut_length(s, n)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_whole_characters() {
        assert_eq!(cut_text("abc", 3), "abc");
        assert_eq!(cut_text("abcdef", 4), "abc…");
        assert_eq!(cut_text("ążółć", 3), "ąż…");
        // never inside a surrogate pair
        assert_eq!(cut_text("a🦕b🦕c", 3), "a…");
    }

    #[test]
    fn a_question_is_cut_to_what_a_dialog_shows() {
        assert_eq!(question_text("Nazwa strony?"), "Nazwa strony?");
        let long = format!("T\n{}", "ż".repeat(20000));
        let shown = question_text(&long);
        assert!(utf16_len(&shown) <= QuestionLimits::TITLE + QuestionLimits::TEXT + 3);
        assert!(shown.ends_with('…'));
        let many = format!("T\n{}", "x\n".repeat(500));
        let shown = question_text(&many);
        assert!(shown.ends_with("\n…"));
        assert_eq!(shown.matches('\n').count(), QuestionLimits::LINES + 1);
    }

    #[test]
    fn counts_and_tags() {
        assert_eq!(count_from(f64::NAN, 1, 200, 20), 20);
        assert_eq!(count_from(1e99, 1, 1000, 50), 1000);
        assert_eq!(count_from(-5.0, 0, 10, 0), 0);
        assert_eq!(tag_name(" ##Projekt "), "Projekt");
    }
}
