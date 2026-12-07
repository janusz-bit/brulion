//! Free/busy (RFC 4791 §7.10, RFC 6638 §5): the REPORT's body, the busy periods of a VFREEBUSY,
//! the organizer's request and the schedule response (`tst_caldav_freebusy`).

use brulion_caldav::freebusy::{
    AttendeeBusy, BusyKind, BusyPeriod, free_busy_query_body, free_busy_request, merged_busy,
    parse_free_busy, parse_schedule_response,
};
use jiff::SignedDuration;
use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use proptest::prelude::*;

fn utc(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> Timestamp {
    date(y, mo, d)
        .at(h, mi, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn plus(t: Timestamp, secs: i64) -> Timestamp {
    t.checked_add(SignedDuration::from_secs(secs)).unwrap()
}

fn calendar(lines: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//PL\r\nBEGIN:VFREEBUSY\r\n\
         DTSTART:20261130T000000Z\r\nDTEND:20261201T000000Z\r\n{lines}END:VFREEBUSY\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn period(start: Timestamp, end: Timestamp, kind: BusyKind) -> BusyPeriod {
    BusyPeriod { start, end, kind }
}

#[test]
fn query_body() {
    // Local times go out in UTC (RFC 4791 §9.9).
    let from = date(2026, 11, 30)
        .at(9, 0, 0, 0)
        .to_zoned_datetime(TimeZone::get("Europe/Warsaw").unwrap())
        .unwrap()
        .timestamp();
    let body = String::from_utf8(free_busy_query_body(from, plus(from, 8 * 3600))).unwrap();
    assert!(
        body.contains("<C:free-busy-query xmlns:C=\"urn:ietf:params:xml:ns:caldav\">"),
        "{body}"
    );
    assert!(
        body.contains("<C:time-range start=\"20261130T080000Z\" end=\"20261130T160000Z\"/>"),
        "{body}"
    );
    assert!(body.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>"));
}

#[test]
fn periods() {
    let rows: Vec<(&str, &str, Vec<BusyPeriod>)> = vec![
        (
            "start and end",
            "FREEBUSY:20261130T080000Z/20261130T090000Z\r\n",
            vec![period(
                utc(2026, 11, 30, 8, 0),
                utc(2026, 11, 30, 9, 0),
                BusyKind::Busy,
            )],
        ),
        (
            "a duration, a type",
            "FREEBUSY;FBTYPE=BUSY-TENTATIVE:20261130T100000Z/PT1H30M\r\n",
            vec![period(
                utc(2026, 11, 30, 10, 0),
                utc(2026, 11, 30, 11, 30),
                BusyKind::Tentative,
            )],
        ),
        (
            "several in a line, sorted",
            "FREEBUSY;FBTYPE=BUSY-UNAVAILABLE:20261130T150000Z/PT1H,20261130T070000Z/PT30M\r\n",
            vec![
                period(
                    utc(2026, 11, 30, 7, 0),
                    utc(2026, 11, 30, 7, 30),
                    BusyKind::Unavailable,
                ),
                period(
                    utc(2026, 11, 30, 15, 0),
                    utc(2026, 11, 30, 16, 0),
                    BusyKind::Unavailable,
                ),
            ],
        ),
        (
            "free is left out",
            "FREEBUSY;FBTYPE=FREE:20261130T080000Z/PT1H\r\n",
            vec![],
        ),
        (
            "folded",
            "FREEBUSY:20261130T080000Z/2026\r\n 1130T090000Z\r\n",
            vec![period(
                utc(2026, 11, 30, 8, 0),
                utc(2026, 11, 30, 9, 0),
                BusyKind::Busy,
            )],
        ),
        (
            "lower-case type",
            "FREEBUSY;FBTYPE=busy-tentative:20261130T080000Z/PT1H\r\n",
            vec![period(
                utc(2026, 11, 30, 8, 0),
                utc(2026, 11, 30, 9, 0),
                BusyKind::Tentative,
            )],
        ),
        (
            "an unknown type is busy",
            "FREEBUSY;FBTYPE=X-POZA-BIUREM:20261130T080000Z/PT1H\r\n",
            vec![period(
                utc(2026, 11, 30, 8, 0),
                utc(2026, 11, 30, 9, 0),
                BusyKind::Busy,
            )],
        ),
        (
            "malformed ones skipped",
            "FREEBUSY:20261130T080000/PT1H,nic,20261130T090000Z/20261130T080000Z,20261130T090000Z/P,\
             20261130T100000Z/PT0S,20261199T100000Z/PT1H,20261130T120000Z/PT1H\r\n",
            vec![period(
                utc(2026, 11, 30, 12, 0),
                utc(2026, 11, 30, 13, 0),
                BusyKind::Busy,
            )],
        ),
        (
            "seconds",
            "FREEBUSY:20261130T080030Z/20261130T090045Z\r\n",
            vec![period(
                plus(utc(2026, 11, 30, 8, 0), 30),
                plus(utc(2026, 11, 30, 9, 0), 45),
                BusyKind::Busy,
            )],
        ),
        (
            "an hour that is none",
            "FREEBUSY:20261130T250000Z/PT1H,20261130T080000Z/20261130T086000Z\r\n",
            vec![],
        ),
        ("none", "", vec![]),
    ];
    for (name, lines, expected) in rows {
        assert_eq!(
            parse_free_busy(&calendar(lines), 10_000),
            expected,
            "{name}"
        );
    }
}

#[test]
fn bounded_and_hostile() {
    let mut many = "FREEBUSY:".to_owned();
    for i in 0..50 {
        many.push_str(&format!("20261130T{}0000Z/PT1M,", 10 + i % 10));
    }
    many.push_str("\r\n");
    assert_eq!(parse_free_busy(&calendar(&many), 7).len(), 7);
    assert!(parse_free_busy(b"to nie jest kalendarz", 10_000).is_empty());
    assert!(parse_free_busy(&vec![b'x'; 100_000], 10_000).is_empty());
    // Every VFREEBUSY of the answer.
    let mut two = calendar("FREEBUSY:20261130T080000Z/PT1H\r\n");
    two.extend(calendar("FREEBUSY:20261130T060000Z/PT1H\r\n"));
    let parsed = parse_free_busy(&two, 10_000);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].start, utc(2026, 11, 30, 6, 0));
}

/// RFC 6638 §5: the organizer asks the outbox for the attendees' free/busy.
#[test]
fn attendees_request() {
    let ics = free_busy_request(
        "jan@example.pl",
        &[
            "ala@example.pl".to_owned(),
            "mailto:Ola@Example.pl".to_owned(),
        ],
        utc(2026, 11, 30, 8, 0),
        utc(2026, 11, 30, 16, 0),
        "fb-1",
        utc(2026, 11, 28, 12, 0),
    );
    let text = String::from_utf8(ics).unwrap();
    assert!(text.starts_with("BEGIN:VCALENDAR\r\n"), "{text}");
    for line in [
        "METHOD:REQUEST",
        "BEGIN:VFREEBUSY",
        "UID:fb-1",
        "DTSTAMP:20261128T120000Z",
        "DTSTART:20261130T080000Z",
        "DTEND:20261130T160000Z",
        "ORGANIZER:mailto:jan@example.pl",
        "ATTENDEE:mailto:ala@example.pl",
        "ATTENDEE:mailto:Ola@Example.pl",
        "END:VFREEBUSY",
    ] {
        assert!(text.contains(&format!("{line}\r\n")), "{line}");
    }
}

#[test]
fn schedule_response() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<C:schedule-response xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
 <C:response>
  <C:recipient><D:href>mailto:ala@example.pl</D:href></C:recipient>
  <C:request-status>2.0;Success</C:request-status>
  <C:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
METHOD:REPLY
BEGIN:VFREEBUSY
FREEBUSY:20261130T090000Z/PT1H
END:VFREEBUSY
END:VCALENDAR
</C:calendar-data>
 </C:response>
 <C:response>
  <C:recipient><D:href>MAILTO:nikt@example.pl</D:href></C:recipient>
  <C:request-status>3.7;Invalid calendar user</C:request-status>
 </C:response>
 <x:response xmlns:x="urn:ietf:params:xml:ns:caldav"><x:recipient><D:href>mailto:żółw@example.pl</D:href></x:recipient><x:request-status>2.0</x:request-status><x:calendar-data/></x:response>
</C:schedule-response>"#;
    let got: Vec<AttendeeBusy> = parse_schedule_response(xml.as_bytes(), 200);
    assert_eq!(got.len(), 3);
    assert_eq!(got[0].address, "ala@example.pl");
    assert!(got[0].known);
    assert_eq!(
        got[0].periods,
        vec![period(
            utc(2026, 11, 30, 9, 0),
            utc(2026, 11, 30, 10, 0),
            BusyKind::Busy
        )]
    );
    assert_eq!(got[1].address, "nikt@example.pl");
    assert!(!got[1].known);
    assert_eq!(got[1].status, "3.7;Invalid calendar user");
    assert!(got[1].periods.is_empty());
    assert_eq!(got[2].address, "żółw@example.pl");
    assert!(got[2].known);
    assert!(parse_schedule_response(b"<nie-xml", 200).is_empty());
    assert!(parse_schedule_response(b"", 200).is_empty());
}

#[test]
fn merged() {
    let m = merged_busy(vec![
        period(
            utc(2026, 11, 30, 10, 0),
            utc(2026, 11, 30, 11, 0),
            BusyKind::Busy,
        ),
        period(
            utc(2026, 11, 30, 8, 0),
            utc(2026, 11, 30, 9, 0),
            BusyKind::Tentative,
        ),
        period(
            utc(2026, 11, 30, 9, 0),
            utc(2026, 11, 30, 9, 30),
            BusyKind::Busy,
        ),
        period(
            utc(2026, 11, 30, 10, 30),
            utc(2026, 11, 30, 10, 45),
            BusyKind::Busy,
        ),
    ]);
    assert_eq!(m.len(), 2);
    assert_eq!(m[0].start, utc(2026, 11, 30, 8, 0));
    assert_eq!(m[0].end, utc(2026, 11, 30, 9, 30));
    assert_eq!(m[1].start, utc(2026, 11, 30, 10, 0));
    assert_eq!(m[1].end, utc(2026, 11, 30, 11, 0));
    assert!(merged_busy(Vec::new()).is_empty());
}

proptest! {
    /// Whatever the server says, the periods are bounded, sorted and each one non-empty.
    #[test]
    fn answers_of_any_text_are_survived(text in "\\PC{0,200}", max in 0usize..20) {
        let list = parse_free_busy(format!("BEGIN:VFREEBUSY\r\nFREEBUSY:{text}\r\nEND:VFREEBUSY\r\n").as_bytes(), max);
        prop_assert!(list.len() <= max);
        prop_assert!(list.windows(2).all(|w| w[0].start <= w[1].start));
        prop_assert!(list.iter().all(|p| p.end > p.start));
        let _ = parse_schedule_response(text.as_bytes(), 5);
    }
}
