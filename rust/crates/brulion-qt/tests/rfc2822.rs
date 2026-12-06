//! `date_time_from_rfc2822`: "[ddd,] d MMM yyyy[ hh:mm[:ss]][ zone]".

use brulion_qt::{IsoZone, date_time_from_rfc2822};

fn fields(text: &str) -> Option<(i32, u8, u8, u8, u8, u8, IsoZone)> {
    date_time_from_rfc2822(text)
        .map(|d| (d.year, d.month, d.day, d.hour, d.minute, d.second, d.zone))
}

#[test]
fn reads_the_grammar() {
    let rows = [
        (
            "Thu, 19 Nov 2026 08:15:00 +0100",
            Some((2026, 11, 19, 8, 15, 0, IsoZone::Offset(3600))),
        ),
        (
            "Thu, 19 Nov 2026 08:15:00 GMT",
            Some((2026, 11, 19, 8, 15, 0, IsoZone::Utc)),
        ),
        (
            "19 Nov 2026 23:30 -0530",
            Some((2026, 11, 19, 23, 30, 0, IsoZone::Offset(-19_800))),
        ),
        (
            "  Fri,   1   lis   2026 ",
            None, // Polish month names are no RFC 2822
        ),
        (
            "Fri, 20 NOV 2026 18:30:59",
            Some((2026, 11, 20, 18, 30, 59, IsoZone::Local)),
        ),
        ("1 Jan 2026", Some((2026, 1, 1, 0, 0, 0, IsoZone::Local))),
        (
            "Sun, 29 Feb 2026 08:00 +0000",
            None, // 2026 is no leap year
        ),
        (
            "29 Feb 2028 08:00 +0000",
            Some((2028, 2, 29, 8, 0, 0, IsoZone::Utc)),
        ),
        ("19 Nov 2026 24:00", None),
        ("19 Nov 2026 08:60", None),
        ("19 Nov 2026 08:15:60", None),
        ("19 Nov 2026 08:15 +2460", None),
        ("19 Nov 2026 08:15 EST", None),
        ("19 Nov 26 08:15", None),
        ("19 Nov", None),
        ("", None),
        ("32 Nov 2026", None),
        ("0 Nov 2026", None),
        ("19 Nov 2026 08:15 +0100 (CET)", None),
    ];
    for (text, expected) in rows {
        assert_eq!(fields(text), expected, "{text:?}");
    }
}

#[test]
fn hex_as_qbytearray_reads_and_writes_it() {
    use brulion_qt::{from_hex, to_hex};
    assert_eq!(from_hex(b"4a4B"), [0x4a, 0x4b]);
    assert_eq!(from_hex(b"ABC"), [0x0a, 0xbc]);
    assert_eq!(from_hex(b"A?B"), [0xab]);
    assert_eq!(from_hex(b" f f "), [0xff]);
    assert_eq!(from_hex(b"zz"), Vec::<u8>::new());
    assert_eq!(from_hex(b""), Vec::<u8>::new());
    assert_eq!(to_hex(&[0, 0x0f, 0xff, 0xa5]), "000fffa5");
    assert_eq!(
        from_hex(to_hex(b"\xfe\xff\x01\x7c").as_bytes()),
        b"\xfe\xff\x01\x7c"
    );
}
