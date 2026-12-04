//! What changed between two versions of a text (`src/atrament/base/textdiff.h`): the range of
//! `before` that `after` replaced (a common prefix and suffix around it, never overlapping) and
//! its new text — for a platform that learns of an edit as a whole new text (an accessibility
//! client's, a hidden textarea's). Byte offsets on character boundaries (R5).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextDifference<'a> {
    /// In `before`.
    pub from: usize,
    /// In `before`, `from <= to`.
    pub to: usize,
    /// A slice of `after`.
    pub inserted: &'a str,
}

impl TextDifference<'_> {
    pub fn is_empty(&self) -> bool {
        self.from == self.to && self.inserted.is_empty()
    }
}

pub fn text_difference<'a>(before: &str, after: &'a str) -> TextDifference<'a> {
    let (b, a) = (before.as_bytes(), after.as_bytes());
    let mut prefix = 0;
    while prefix < b.len() && prefix < a.len() && b[prefix] == a[prefix] {
        prefix += 1;
    }
    // Back to a character boundary of both (equal bytes so far: a boundary of one is of the other).
    while !before.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = 0;
    while suffix < b.len() - prefix
        && suffix < a.len() - prefix
        && b[b.len() - 1 - suffix] == a[a.len() - 1 - suffix]
    {
        suffix += 1;
    }
    while !before.is_char_boundary(b.len() - suffix) {
        suffix -= 1;
    }
    TextDifference {
        from: prefix,
        to: b.len() - suffix,
        inserted: &after[prefix..a.len() - suffix],
    }
}
