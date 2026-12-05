//! `QTextBoundaryFinder(QTextBoundaryFinder::Grapheme, …)` (Qt 6.12's `qunicodetools.cpp`): the
//! user-perceived characters of a text — UAX #29's extended grapheme clusters
//! (`unicode-segmentation`), with Qt's quirk: a run of regional indicators right after an
//! Extended_Pictographic character pairs from its second one, as Qt's state machine leaves
//! GB12/13 out there ("😀🇵🇱🇩🇪" is 😀, 🇵, 🇱🇩, 🇪).
//!
//! Not modelled (a Qt bug a `&str` cannot show): in a text with a Devanagari consonant Qt's finder
//! also breaks inside surrogate pairs and between CR and LF ("😀क": boundaries 1, 2, 3 in UTF-16
//! units); here such a text has UAX #29's clusters.

use unicode_segmentation::UnicodeSegmentation;

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// Extended_Pictographic (UAX #29), read off the grapheme rules: only such a character joins
/// itself across a ZWJ (GB11) without being one that joins what precedes it (Extend,
/// SpacingMark).
fn is_extended_pictographic(c: char) -> bool {
    let mut buf = [0u8; 4];
    let c = c.encode_utf8(&mut buf);
    format!("{c}\u{200D}{c}").graphemes(true).count() == 1
        && format!("a{c}").graphemes(true).count() == 2
}

/// The grapheme boundaries of `text` as `QTextBoundaryFinder` finds them, after its start: byte
/// offsets in increasing order, the end included ("" has none).
pub fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut out: Vec<usize> = text
        .grapheme_indices(true)
        .map(|(i, g)| i + g.len())
        .collect();
    if !text.chars().any(is_regional_indicator) {
        return out;
    }
    // The runs of regional indicators after a pictograph: [start, end).
    let mut runs = Vec::new();
    let mut prev: Option<char> = None;
    let mut run: Option<(usize, bool)> = None;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), '\0')))
    {
        if is_regional_indicator(c) {
            if run.is_none() {
                run = Some((i, prev.is_some_and(is_extended_pictographic)));
            }
        } else if let Some((start, after_pictograph)) = run.take()
            && after_pictograph
        {
            runs.push((start, i));
        }
        prev = Some(c);
    }
    for &(start, end) in &runs {
        // (A regional indicator is four bytes.)
        out.retain(|&b| b <= start || b >= end);
        out.extend((start + 4..end).step_by(8));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The grapheme clusters of `text` as `QTextBoundaryFinder` finds them.
pub fn graphemes(text: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    grapheme_boundaries(text).into_iter().map(move |end| {
        let g = &text[start..end];
        start = end;
        g
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_qt() {
        assert_eq!(grapheme_boundaries(""), Vec::<usize>::new());
        assert_eq!(
            graphemes("ża\u{0328}👍🏽\r\n").collect::<Vec<_>>(),
            ["ż", "a\u{0328}", "👍🏽", "\r\n"]
        );
        assert_eq!(graphemes("🇵🇱🇩🇪").collect::<Vec<_>>(), ["🇵🇱", "🇩🇪"]);
        // Qt's quirk: after a pictograph the flags pair from their second indicator.
        assert_eq!(
            graphemes("😀🇵🇱🇩🇪").collect::<Vec<_>>(),
            ["😀", "🇵", "🇱🇩", "🇪"]
        );
        assert_eq!(graphemes("☕🇵🇱").collect::<Vec<_>>(), ["☕", "🇵", "🇱"]);
        assert_eq!(graphemes("a🇵🇱").collect::<Vec<_>>(), ["a", "🇵🇱"]);
    }
}
