//! `QTime::fromString(text, u"HH:mm")`: the rows Qt 6.12 answered (a probe linked with QtCore,
//! 2026-12-04).

use brulion_qt::time_from_hh_mm;

#[test]
fn hh_mm_as_qt_reads_it() {
    let rows: &[(&str, Option<(u8, u8)>)] = &[
        ("08:30", Some((8, 30))),
        ("23:59", Some((23, 59))),
        ("00:00", Some((0, 0))),
        ("8:30", None),
        ("8:5", None),
        ("08:5", None),
        (" 08:30", None),
        ("08:30 ", None),
        ("24:00", None),
        ("12:60", None),
        ("123:00", None),
        ("08-30", None),
        ("0830", None),
        ("08:30:00", None),
        ("", None),
        (":", None),
        ("08:", None),
        (":30", None),
        ("+8:30", None),
        ("-8:30", None),
        ("08 :30", None),
        ("08: 30", None),
        ("٠٨:٣٠", None),
        ("08：30", None),
        ("1:2", None),
        ("07:3x", None),
        ("7", None),
        ("x", None),
    ];
    for &(text, expected) in rows {
        assert_eq!(time_from_hh_mm(text), expected, "{text:?}");
    }
}
