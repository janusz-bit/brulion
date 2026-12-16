//! `VaultIndex::set_time_zone` on an index that already holds notes: task clocks measured across a
//! daylight-saving change follow the new zone at once, with every note's `seq`, links, tags and
//! tasks kept; the same zone again parses nothing.

use brulion_index::access;
use brulion_index::*;
use jiff::tz::{Offset, TimeZone};

const NOTE: &str = "Zażółć.md";

/// A Polish note with a link, a tag and a task clocked over the night of the change.
fn note(day: &str, weekday: &str) -> String {
    format!(
        "Gęślą jaźń [[Źródło]] #łąka\n\n\
         - DONE Żółć ąćęłńóśźż\n  :LOGBOOK:\n  \
         CLOCK: [{day} {weekday} 01:30:00]--[{day} {weekday} 03:30:00]\n  :END:\n"
    )
}

fn plus_one() -> TimeZone {
    TimeZone::fixed(Offset::from_hours(1).unwrap())
}

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").unwrap()
}

/// The clocked seconds of the note's one task.
fn clocked(index: &VaultIndex) -> i64 {
    let tasks = index.tasks();
    let mine: Vec<_> = tasks.iter().filter(|t| &*t.path == NOTE).collect();
    assert_eq!(mine.len(), 1, "one task in {NOTE}");
    mine[0].task.clocked_seconds
}

/// Everything but the clocks that the index derives from the notes.
fn snapshot(index: &VaultIndex) -> String {
    let mut out = String::new();
    for e in access::sorted_entries(index).iter() {
        out += &format!("{} seq={}\n", e.path, e.seq);
    }
    out += &format!("links {:?}\n", index.outgoing_links(NOTE));
    out += &format!("backlinks {:?}\n", index.backlinks("Źródło.md"));
    out += &format!("tags {:?}\n", index.tags());
    let tasks: Vec<_> = index
        .tasks()
        .iter()
        .map(|t| (t.path.to_string(), t.task.text.clone()))
        .collect();
    out += &format!("tasks {tasks:?}\n");
    out
}

fn filled(zone: TimeZone, day: &str, weekday: &str) -> VaultIndex {
    let mut index = VaultIndex::default();
    index.set_time_zone(zone);
    index.update(
        "Źródło.md",
        "- [ ] Inne zadanie bez zegara\n- Gdzie [[Zażółć]]?\n",
    );
    index.update(NOTE, &note(day, weekday));
    index.update("załącznik.png", "");
    index.update("Pusta.md", "");
    index
}

#[test]
fn fall_back_follows_the_new_zone_at_once() {
    let mut index = filled(plus_one(), "2026-10-25", "Sun");
    assert_eq!(clocked(&index), 2 * 3600);
    let before = snapshot(&index);
    let version = index.version();

    index.set_time_zone(warsaw());
    assert_eq!(clocked(&index), 3 * 3600, "01:30 CEST – 03:30 CET is 3 h");
    assert_eq!(snapshot(&index), before);
    assert!(
        index.version() > version,
        "listeners hear of the new clocks"
    );
    assert_eq!(index.time_zone(), &warsaw());

    index.set_time_zone(plus_one());
    assert_eq!(clocked(&index), 2 * 3600);
    assert_eq!(snapshot(&index), before);
}

#[test]
fn spring_forward_follows_the_new_zone_and_back() {
    let mut index = filled(warsaw(), "2026-03-29", "Sun");
    assert_eq!(clocked(&index), 3600, "01:30 CET – 03:30 CEST is 1 h");
    let before = snapshot(&index);

    index.set_time_zone(plus_one());
    assert_eq!(clocked(&index), 2 * 3600);
    assert_eq!(snapshot(&index), before);

    index.set_time_zone(warsaw());
    assert_eq!(clocked(&index), 3600);
    assert_eq!(snapshot(&index), before);
}

#[test]
fn the_same_zone_again_parses_nothing() {
    let mut index = filled(warsaw(), "2026-10-25", "Sun");
    assert_eq!(clocked(&index), 3 * 3600);
    let before = snapshot(&index);
    let version = index.version();
    let entries = access::sorted_entries(&index);

    // A zone loaded again (equal, not the same value) is the same zone.
    index.set_time_zone(warsaw());
    assert_eq!(index.version(), version, "no change announced");
    assert_eq!(snapshot(&index), before);
    let again = access::sorted_entries(&index);
    assert_eq!(entries.len(), again.len());
    for (a, b) in entries.iter().zip(again.iter()) {
        assert!(
            std::sync::Arc::ptr_eq(a, b),
            "{} was not parsed again",
            a.path
        );
    }
    assert_eq!(clocked(&index), 3 * 3600);
}

#[test]
fn an_empty_index_takes_the_zone() {
    let mut index = VaultIndex::default();
    let version = index.version();
    index.set_time_zone(warsaw());
    assert_eq!(index.time_zone(), &warsaw());
    assert_eq!(index.version(), version);
    index.update(NOTE, &note("2026-10-25", "Sun"));
    assert_eq!(clocked(&index), 3 * 3600);
}
