//! The scheduler following a change of the local time zone (a laptop that travels, a changed
//! system setting): reminders are local wall-clock times, so a note's `⏰ … 09:00` fires at 09:00
//! of the zone the user is in now — what was handled or missed in the old zone stays so.

mod common;

use std::sync::Arc;

use brulion_reminders::*;
use brulion_vault::{LocalStore, MemFs, VaultFs};
use common::*;
use jiff::ZonedDateTime;
use jiff::civil::date;
use jiff::tz::TimeZone;

fn london() -> TimeZone {
    TimeZone::get("Europe/London").expect("zone")
}

fn at(tz: &TimeZone, y: i16, m: i8, d: i8, h: i8, min: i8) -> ZonedDateTime {
    local(date(y, m, d).at(h, min, 0, 0), tz).expect("local time")
}

/// A scheduler, its index, an in-app sink and a store, all in `tz` until the test moves them.
struct Trip {
    index: brulion_index::VaultIndex,
    store: LocalStore,
    sink: FakeSink,
    clock: TestClock,
    events: Vec<SchedulerEvent>,
}

impl Trip {
    fn new(
        tz: &TimeZone,
        start: ZonedDateTime,
        notes: &[(&str, &str)],
    ) -> (Self, ReminderScheduler) {
        let fs: Arc<dyn VaultFs> = Arc::new(MemFs::new());
        let mut store = LocalStore::new(fs, "");
        store.set_flush_delay(0);
        let mut index = brulion_index::VaultIndex::new(brulion_markdown::VaultConfig::default());
        index.set_time_zone(tz.clone());
        fill(&mut index, &files(notes));
        let clock = TestClock::new(start);
        let s = ReminderScheduler::new(clock.clock(), tz.clone());
        (
            Trip {
                index,
                store,
                sink: FakeSink::new(false),
                clock,
                events: Vec::new(),
            },
            s,
        )
    }

    fn run<R>(
        &mut self,
        s: &mut ReminderScheduler,
        f: impl FnOnce(&mut ReminderScheduler, &mut SchedulerEnv<'_>) -> R,
    ) -> R {
        let r = f(
            s,
            &mut SchedulerEnv {
                index: Some(&self.index),
                sink: &mut self.sink,
                store: Some(&mut self.store),
            },
        );
        self.events.extend(s.take_events());
        r
    }

    /// The host noticing the new zone: the index first, then the scheduler.
    fn move_to(&mut self, s: &mut ReminderScheduler, tz: &TimeZone) -> bool {
        self.index.set_time_zone(tz.clone());
        let tz = tz.clone();
        self.run(s, move |s, e| s.set_time_zone(e, tz))
    }

    fn fired_titles(&self) -> Vec<String> {
        self.events
            .iter()
            .filter_map(|e| match e {
                SchedulerEvent::Fired(n) => Some(n.title.clone()),
                _ => None,
            })
            .collect()
    }
}

const POLISH_NOTE: (&str, &str) = (
    "Notatki/Żółw — łąka.md",
    "- [ ] Zadzwonić do Łukasza — ąćęłńóśźż ⏰ 2026-12-16 09:00",
);

#[test]
fn note_reminder_follows_a_move_from_warsaw_to_london() {
    let (mut trip, mut s) = Trip::new(&warsaw(), at(&warsaw(), 2026, 12, 16, 7, 0), &[POLISH_NOTE]);
    trip.run(&mut s, |s, e| s.start(e));
    let warsaw_nine = at(&warsaw(), 2026, 12, 16, 9, 0);
    assert_eq!(
        s.next_fire_time().map(|t| t.timestamp()),
        Some(warsaw_nine.timestamp())
    );
    assert_eq!(s.upcoming()[0].title, "Zadzwonić do Łukasza — ąćęłńóśźż");
    let sent_before = trip.sink.scheduled.len();

    assert!(trip.move_to(&mut s, &london()));
    assert_eq!(s.time_zone(), &london());

    // 09:00 in London now, an hour later than 09:00 in Warsaw.
    let london_nine = at(&london(), 2026, 12, 16, 9, 0);
    assert_eq!(
        s.next_fire_time().map(|t| t.timestamp()),
        Some(london_nine.timestamp())
    );
    assert_eq!(
        s.next_fire_time().map(|t| t.time()),
        Some(london_nine.time())
    );
    assert_eq!(s.upcoming().len(), 1);
    assert_eq!(s.upcoming()[0].at.timestamp(), london_nine.timestamp());
    assert_eq!(s.upcoming()[0].path, "Notatki/Żółw — łąka.md");
    // The new set went to the sink.
    assert_eq!(trip.sink.scheduled.len(), sent_before + 1);

    // At 08:00 London (09:00 Warsaw) nothing fires; at 09:00 London it does, once.
    trip.clock.set(at(&london(), 2026, 12, 16, 8, 0));
    trip.run(&mut s, |s, e| s.check_now(e));
    assert!(trip.fired_titles().is_empty());
    trip.clock.set(london_nine.clone());
    trip.run(&mut s, |s, e| s.check_now(e));
    trip.run(&mut s, |s, e| s.check_now(e));
    assert_eq!(
        trip.fired_titles(),
        vec!["Zadzwonić do Łukasza — ąćęłńóśźż".to_owned()]
    );
}

#[test]
fn same_zone_again_changes_nothing() {
    let (mut trip, mut s) = Trip::new(&warsaw(), at(&warsaw(), 2026, 12, 16, 7, 0), &[POLISH_NOTE]);
    trip.run(&mut s, |s, e| s.start(e));
    let sent = trip.sink.scheduled.len();
    assert!(!trip.move_to(&mut s, &warsaw()));
    assert_eq!(trip.sink.scheduled.len(), sent);
}

#[test]
fn daily_reminder_keeps_its_wall_clock_across_the_dst_fall_back_after_a_move() {
    // 2026-10-25 both Warsaw (03:00 → 02:00) and London (02:00 → 01:00) fall back.
    let note = (
        "Codzienne/Łyżwy.md",
        "- [ ] Ćwiczenia — źdźbło 🔁 every day ⏰ 2026-10-20 09:00",
    );
    let (mut trip, mut s) = Trip::new(&warsaw(), at(&warsaw(), 2026, 10, 24, 12, 0), &[note]);
    trip.run(&mut s, |s, e| s.start(e));
    // Warsaw: 25th 09:00 CET = 08:00 UTC.
    assert_eq!(
        s.upcoming()[0].at.timestamp(),
        at(&warsaw(), 2026, 10, 25, 9, 0).timestamp()
    );
    assert_eq!(
        s.upcoming()[0].at.timestamp().to_string(),
        "2026-10-25T08:00:00Z"
    );

    assert!(trip.move_to(&mut s, &london()));
    let times: Vec<String> = s
        .upcoming()
        .iter()
        .take(3)
        .map(|n| n.at.timestamp().to_string())
        .collect();
    // London: 24th 09:00 BST is past (10:00 UTC now); 25th and 26th 09:00 GMT = 09:00 UTC.
    assert_eq!(
        times,
        vec![
            "2026-10-25T09:00:00Z",
            "2026-10-26T09:00:00Z",
            "2026-10-27T09:00:00Z"
        ]
    );
    for n in s.upcoming() {
        assert_eq!(
            n.at.with_time_zone(london()).time(),
            date(2026, 1, 1).at(9, 0, 0, 0).time()
        );
        assert_eq!(n.title, "Ćwiczenia — źdźbło");
    }
}

#[test]
fn unnamed_posix_zone_change_with_equal_edge_offsets_drops_the_cached_occurrences() {
    // Two unnamed zones, both +01:00 at the edges of the kept days (2026-10-24 … 2026-11-17) but
    // +02:00 between day 300 and 310 (2026-10-27 … 2026-11-06) in the second one.
    let plain = TimeZone::posix("XST-1").expect("posix");
    let summer = TimeZone::posix("XST-1XDT,J300,J310").expect("posix");
    assert_eq!(plain.iana_name(), None);
    assert_eq!(summer.iana_name(), None);
    assert_ne!(plain, summer);
    let note = ("Łąki/Śródka.md", "- [ ] Żniwa — gęś ⏰ 2026-11-02 09:00");
    let (mut trip, mut s) = Trip::new(&plain, at(&plain, 2026, 11, 1, 12, 0), &[note]);
    trip.run(&mut s, |s, e| s.start(e));
    assert_eq!(
        s.upcoming()[0].at.timestamp().to_string(),
        "2026-11-02T08:00:00Z"
    );

    assert!(trip.move_to(&mut s, &summer));
    assert_eq!(
        s.upcoming()[0].at.timestamp().to_string(),
        "2026-11-02T07:00:00Z"
    );
    assert_eq!(
        s.next_fire_time().map(|t| t.timestamp().to_string()),
        Some("2026-11-02T07:00:00Z".to_owned())
    );

    // A fixed offset (another unnamed zone) is a change too.
    let fixed = TimeZone::fixed(jiff::tz::offset(3));
    assert!(trip.move_to(&mut s, &fixed));
    assert_eq!(
        s.upcoming()[0].at.timestamp().to_string(),
        "2026-11-02T06:00:00Z"
    );
}

#[test]
fn handled_and_missed_reminders_stay_so_after_a_move_west() {
    let notes = [
        POLISH_NOTE,
        (
            "Notatki/Wczoraj — źrebię.md",
            "- [ ] Spóźnione — ćma ⏰ 2026-12-16 00:30",
        ),
    ];
    // 07:00 in Warsaw, the app last ran at 22:00: the 00:30 reminder is over six hours late.
    let (mut trip, mut s) = Trip::new(&warsaw(), at(&warsaw(), 2026, 12, 16, 7, 0), &notes);
    trip.store.set(
        "reminders/lastSeen",
        brulion_qtjson::Value::from(format_stamp(&at(&warsaw(), 2026, 12, 15, 22, 0))),
    );
    trip.run(&mut s, |s, e| s.start(e));
    // 09:00 Warsaw: the call fires.
    trip.clock.set(at(&warsaw(), 2026, 12, 16, 9, 0));
    trip.run(&mut s, |s, e| s.check_now(e));
    assert_eq!(
        trip.fired_titles(),
        vec!["Zadzwonić do Łukasza — ąćęłńóśźż"]
    );
    let missed_ids: Vec<String> = s.missed().iter().map(|n| n.id.clone()).collect();
    assert_eq!(missed_ids.len(), 1, "the 00:30 reminder was missed");
    assert_eq!(s.missed()[0].title, "Spóźnione — ćma");

    // 08:30 in London (09:30 in Warsaw): 09:00 London is the same wall-clock reminder, handled.
    trip.clock.set(at(&london(), 2026, 12, 16, 8, 30));
    assert!(trip.move_to(&mut s, &london()));
    assert_eq!(s.next_fire_time(), None);
    trip.clock.set(at(&london(), 2026, 12, 16, 9, 0));
    trip.run(&mut s, |s, e| s.check_now(e));
    trip.run(&mut s, |s, e| s.refresh(e));
    assert_eq!(
        trip.fired_titles().len(),
        1,
        "no second ring of a handled reminder"
    );
    let after: Vec<String> = s.missed().iter().map(|n| n.id.clone()).collect();
    assert_eq!(after, missed_ids);
    // The missed note reminder is shown at its wall-clock time, now in London.
    assert_eq!(s.missed()[0].at.time_zone(), &london());
    assert_eq!(
        s.missed()[0].at.datetime(),
        date(2026, 12, 16).at(0, 30, 0, 0)
    );

    // A restart in London reads the persisted state: still nothing to fire again.
    trip.run(&mut s, |s, e| s.stop(e));
    let mut s2 = ReminderScheduler::new(trip.clock.clock(), london());
    trip.run(&mut s2, |s, e| s.start(e));
    trip.run(&mut s2, |s, e| s.check_now(e));
    assert_eq!(trip.fired_titles().len(), 1);
    let restarted: Vec<String> = s2.missed().iter().map(|n| n.id.clone()).collect();
    assert_eq!(
        restarted, missed_ids,
        "the missed entry survives a restart in London"
    );
}

#[test]
fn wall_clock_times_skipped_by_a_move_east_fire_once() {
    let note = (
        "Podróże/Wschód — żuraw.md",
        "- [ ] Odprawa — ńą ⏰ 2026-12-16 08:45",
    );
    let (mut trip, mut s) = Trip::new(&london(), at(&london(), 2026, 12, 16, 8, 29), &[note]);
    trip.run(&mut s, |s, e| s.start(e));
    assert!(trip.fired_titles().is_empty());

    // A minute later the laptop is in Warsaw: 08:30 London is 09:30 Warsaw, 08:45 was skipped.
    trip.clock.set(at(&london(), 2026, 12, 16, 8, 30));
    assert!(trip.move_to(&mut s, &warsaw()));
    assert_eq!(trip.fired_titles(), vec!["Odprawa — ńą"]);
    trip.run(&mut s, |s, e| s.refresh(e));
    trip.run(&mut s, |s, e| s.check_now(e));
    assert_eq!(trip.fired_titles().len(), 1);
    assert!(s.missed().is_empty());
}
