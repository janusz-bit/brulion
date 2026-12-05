//! The Qt behaviours the crate takes from `brulion-qt` instead of its own copies (2026-12-04), pinned
//! where the copies had drifted from Qt (docs/RUST.md, `brulion-markdown`'s row).

use brulion_markdown::*;

#[test]
fn part_urls_decode_as_qurl() {
    // `QUrl::fromPercentEncoding`: every bad UTF-8 byte is one U+FFFD (the copy wrote one for a cut
    // sequence), a leading byte order mark goes.
    let url = parse_link_part_url("part:1:A%E2%82/b").unwrap();
    assert_eq!(url.target, "A\u{fffd}\u{fffd}/b");
    let bom = parse_link_part_url("part:1:%EF%BB%BFA/b").unwrap();
    assert_eq!(bom.target, "A/b");
}

#[test]
fn cover_links_decode_as_qurl() {
    // A `%` with two bytes that are no hex digits is still a byte (Qt: "GIGO", each counts as
    // −1): "%zz" is 0xFF, an invalid UTF-8 byte (the copy kept "%zz" as written).
    let cover = parse_page_cover(&Value::String("![](okładka%zz.jpg)".into()));
    assert_eq!(cover.target, "okładka\u{fffd}.jpg");
    let plain = parse_page_cover(&Value::String("![](ok%C5%82adka%20nowa.jpg)".into()));
    assert_eq!(plain.target, "okładka nowa.jpg");
}

#[test]
fn flags_after_an_emoji_as_qt_pairs_them() {
    // `QTextBoundaryFinder`'s graphemes (brulion_qt::graphemes): after a pictograph the regional
    // indicators pair from their second one, so "😀🇵🇱" is no page icon of two characters.
    assert_eq!(brulion_qt::graphemes("😀🇵🇱").count(), 3);
    assert_eq!(brulion_qt::graphemes("🇵🇱").count(), 1);
}
