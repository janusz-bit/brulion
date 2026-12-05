//! Shared helpers of the reminders tests (`reminderstest.h`): index fixtures in Europe/Warsaw, a
//! recording sink and a clock the test moves. "Today" is Wednesday 2026-10-14.
#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;

use brulion_index::VaultIndex;
use brulion_markdown::VaultConfig;
use brulion_reminders::*;
use jiff::ZonedDateTime;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

pub const TODAY: Date = date(2026, 10, 14);

pub fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("zone")
}

pub fn lines(l: &[&str]) -> String {
    l.join("\n")
}

/// Local (Warsaw) date-time.
pub fn dt(y: i16, m: i8, d: i8, h: i8, min: i8) -> ZonedDateTime {
    dts(y, m, d, h, min, 0, 0)
}

pub fn dts(y: i16, m: i8, d: i8, h: i8, min: i8, s: i8, ms: i32) -> ZonedDateTime {
    local(date(y, m, d).at(h, min, s, ms * 1_000_000), &warsaw()).expect("local time")
}

pub type Files = Vec<(String, String)>;

pub fn files(list: &[(&str, &str)]) -> Files {
    list.iter()
        .map(|(p, c)| ((*p).to_owned(), (*c).to_owned()))
        .collect()
}

/// An index in Europe/Warsaw.
pub fn new_index() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.set_time_zone(warsaw());
    index
}

pub fn fill(index: &mut VaultIndex, files: &Files) {
    for (path, content) in files {
        index.update(path, content);
    }
}

pub fn index_of(files: &Files) -> VaultIndex {
    let mut index = new_index();
    fill(&mut index, files);
    index
}

/// A sample vault with reminders of every kind (Polish text).
pub fn vault() -> Files {
    vec![
        (
            "journals/2026-10-14.md".to_owned(),
            lines(&[
                "- [ ] Odebrać paczkę 📅 2026-10-14 ⏰ 2026-10-14 17:30",
                "- [x] Zadzwonić do hydraulika ⏰ 2026-10-14 09:00 ✅ 2026-10-14",
                "- [-] Anulowane spotkanie ⏰ 2026-10-14 10:00",
                "- ⏰! 2026-10-15 06:30 Pobudka na lotnisko",
                "- Wczorajsze przypomnienie ⏰ 2026-10-13 08:00",
                "- Bez godziny ⏰ 2026-10-16",
            ]),
        ),
        (
            "Zdrowie.md".to_owned(),
            lines(&[
                "# Zdrowie",
                "",
                "- [ ] Łyknąć **witaminy** 🔁 every day ⏰ 2026-10-10 08:00",
                "- Siłownia z [[Ludzie/Łukasz|Łukaszem]] 🔁 every week on Monday, Friday ⏰ 2026-10-12 18:00",
            ]),
        ),
        (
            "Projekty/Dom.md".to_owned(),
            lines(&[
                "- [/] Malowanie salonu 📅 2026-10-16 ⏰ 2026-10-15 12:00",
                "- Spotkanie z ekipą (@2026-10-20 07:30)",
                "",
                "```",
                "- [ ] w kodzie ⏰ 2026-10-14 12:00",
                "```",
            ]),
        ),
    ]
}

/// "yyyy-MM-dd HH:mm" of a time in its own zone.
pub fn minute(t: &ZonedDateTime) -> String {
    format!(
        "{} {:02}:{:02}",
        brulion_dates::iso_date(t.date()),
        t.hour(),
        t.minute()
    )
}

/// "yyyy-MM-dd HH:mm title" of notifications.
pub fn keys(list: &[ScheduledNotification]) -> Vec<String> {
    list.iter()
        .map(|n| format!("{} {}", minute(&n.at), n.title))
        .collect()
}

/// A sink recording every call.
#[derive(Debug, Default)]
pub struct FakeSink {
    pub native: bool,
    pub scheduled: Vec<Vec<ScheduledNotification>>,
    pub shown: Vec<ScheduledNotification>,
}

impl FakeSink {
    pub fn new(native: bool) -> Self {
        FakeSink {
            native,
            ..FakeSink::default()
        }
    }

    pub fn shown_titles(&self) -> Vec<String> {
        self.shown.iter().map(|n| n.title.clone()).collect()
    }

    pub fn shown_keys(&self) -> Vec<String> {
        keys(&self.shown)
    }
}

impl NotificationSink for FakeSink {
    fn fires_when_closed(&self) -> bool {
        self.native
    }

    fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        self.scheduled.push(notifications.to_vec());
    }

    fn show_now(&mut self, notification: &ScheduledNotification) {
        self.shown.push(notification.clone());
    }
}

/// A wall clock the test sets.
#[derive(Debug, Clone)]
pub struct TestClock(Rc<RefCell<ZonedDateTime>>);

impl TestClock {
    pub fn new(start: ZonedDateTime) -> Self {
        TestClock(Rc::new(RefCell::new(start)))
    }

    pub fn now(&self) -> ZonedDateTime {
        self.0.borrow().clone()
    }

    pub fn set(&self, t: ZonedDateTime) {
        *self.0.borrow_mut() = t;
    }

    pub fn clock(&self) -> Clock {
        let c = self.0.clone();
        Box::new(move || c.borrow().clone())
    }
}
