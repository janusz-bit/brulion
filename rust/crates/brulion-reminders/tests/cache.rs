//! `tst_reminders_cache`: CalendarCache and NotificationCache kept across random edit sequences
//! give exactly what calendar_items(), notifications_between() and upcoming_notifications() give
//! at every step, follow a change of the local zone, and after one edit cost a fraction of
//! computing everything again.

mod common;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use brulion_dates::UiLocale;
use brulion_reminders::*;
use common::*;
use jiff::ToSpan;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ZonedDateTime};

const PATHS: [&str; 7] = [
    "journals/2026-10-14.md",
    "journals/2026-10-25.md",
    "Zdrowie.md",
    "Projekty/Dom.md",
    "Ż.md",
    "żółw.md",
    "x/Ala.md",
];
const LINES: [&str; 18] = [
    "- [ ] Odebrać paczkę 📅 2026-10-14 ⏰ 2026-10-14 17:30",
    "- [x] Zadzwonić do hydraulika ⏰ 2026-10-14 09:00 ✅ 2026-10-14",
    "- [-] Anulowane spotkanie ⏰ 2026-10-15 10:00",
    "- ⏰! 2026-10-15 06:30 Pobudka na lotnisko",
    "- [ ] Łyknąć **witaminy** 🔁 every day ⏰ 2026-10-10 08:00",
    "- Siłownia 🔁 co tydzień ⏰ 2026-10-12 18:00",
    "- [ ] Czynsz 📅 2026-10-15 🔁 every month on the 15th ⏰ 2026-10-14 18:00",
    "  - ⏰ 2026-10-16 07:00",
    "- [ ] Zmiana czasu ⏰ 2026-10-25 02:30",
    "- Spotkanie z ekipą (@2026-10-20 07:30)",
    "- [ ] zobacz ((blok1)) 📅 2026-10-16 ⏰ 2026-10-16 09:15",
    "- Treść bloku z żółwiem ^blok1",
    "- inna treść ^blok1",
    "- zepsute ⏰ 2026-13-45 🔁 co nigdy",
    "- [/] w toku ⏳ 2026-10-13 🛫 2026-10-12 📅 2026-10-17",
    "- [ ] z linkiem [[Ż|żółwiem]] ⏰ 2026-10-14 12:00",
    "Akapit z przypomnieniem ⏰ 2026-10-14 20:00",
    "- [ ] co tydzień 📅 2026-10-12 🔁 every week ⏰ 2026-10-11 19:00 ⏰! 2026-10-12 07:00",
];

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn bounded(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

fn random_content(rng: &mut Rng) -> String {
    let n = 1 + rng.bounded(5);
    (0..n)
        .map(|_| format!("{}\n", LINES[rng.bounded(LINES.len())]))
        .collect()
}

fn describe_items(items: &[CalendarItem]) -> Vec<String> {
    items
        .iter()
        .map(|i| {
            format!(
                "{} {} {:?} {}|{}|{}|{:?}|{}{}{}|{}",
                brulion_dates::iso_date(i.date),
                i.time.map_or("-".to_owned(), |t| format!(
                    "{:02}:{:02}",
                    t.hour(),
                    t.minute()
                )),
                i.kind,
                i.title,
                i.path,
                i.line,
                i.status,
                u8::from(i.recurring),
                u8::from(i.alarm),
                i.rule,
                i.written.map_or("-".to_owned(), |w| w.to_string())
            )
        })
        .collect()
}

fn describe(list: &[ScheduledNotification]) -> Vec<String> {
    list.iter()
        .map(|n| {
            format!(
                "{} {}|{}|{}|{}|{}|{}|{}|{:?}|{}",
                minute(&n.at),
                n.id,
                n.native_id,
                n.title,
                n.body,
                u8::from(n.alarm),
                n.path,
                n.line,
                n.task_line,
                n.at.timestamp().as_millisecond()
            )
        })
        .collect()
}

fn days(d: Date, n: i64) -> Date {
    d.checked_add(n.days()).unwrap()
}

fn plus_days(t: &ZonedDateTime, n: i64) -> ZonedDateTime {
    local(days(t.date(), n).to_datetime(t.time()), t.time_zone()).unwrap()
}

fn plus_secs(t: &ZonedDateTime, s: i64) -> ZonedDateTime {
    t.checked_add(SignedDuration::from_secs(s)).unwrap()
}

#[test]
fn caches_equal_stateless_functions() {
    for seed in [1u64, 7, 42, 2026] {
        let mut ranges: Vec<(Date, Date, CalendarCache)> = vec![
            (date(2026, 9, 28), date(2026, 11, 8), CalendarCache::new()),
            (date(2026, 10, 12), date(2026, 10, 18), CalendarCache::new()),
            (date(2026, 10, 14), date(2026, 10, 14), CalendarCache::new()),
            (date(2026, 10, 24), date(2026, 10, 26), CalendarCache::new()),
        ];
        let mut notes = NotificationCache::new();
        let mut now = dt(2026, 10, 14, 12, 0);
        notes.set_days(days(now.date(), -8), days(now.date(), 15));
        let mut locale = UiLocale::Polish;
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut index = new_index();
        let mut files: HashMap<String, String> = HashMap::new();
        let mut partial = 0;
        for step in 0..120 {
            let path = PATHS[rng.bounded(PATHS.len())].to_owned();
            let op = rng.bounded(100);
            let mut what;
            if op < 70 {
                let c = random_content(&mut rng);
                index.update(&path, &c);
                files.insert(path.clone(), c);
                what = format!("update {path}");
            } else if op < 85 {
                files.remove(&path);
                index.remove(&path);
                what = format!("remove {path}");
            } else {
                let to = PATHS[rng.bounded(PATHS.len())].to_owned();
                if !files.contains_key(&path) || to == path {
                    continue;
                }
                let c = files.remove(&path).unwrap();
                index.rename(&path, &to, &c);
                files.insert(to.clone(), c);
                what = format!("rename {path} -> {to}");
            }
            if step % 10 == 9 {
                now = plus_days(&now, 1);
                notes.set_days(days(now.date(), -8), days(now.date(), 15));
                what += ", next day";
            }
            if step % 7 == 6 {
                locale = if locale == UiLocale::Polish {
                    UiLocale::English
                } else {
                    UiLocale::Polish
                };
                what += ", other language";
            }
            let ctx = format!("seed {seed} step {step}: {what}");
            for (from, to, cache) in &mut ranges {
                assert_eq!(
                    describe_items(&cache.items(&index, *from, *to)),
                    describe_items(&calendar_items(&index, *from, *to)),
                    "{ctx}"
                );
                if !cache.last_sync().full {
                    partial += 1;
                }
            }
            let (a, b) = (plus_days(&now, -1), plus_days(&now, 2));
            assert_eq!(
                describe(&notes.between(&index, &a, &b, locale)),
                describe(&notifications_between(&index, &a, &b, locale)),
                "{ctx}"
            );
            let cached = notes.upcoming(&index, &now, 14, 5, locale);
            let direct = upcoming_notifications(&index, &now, 14, 5, locale);
            assert_eq!(
                describe(&cached.notifications),
                describe(&direct.notifications),
                "{ctx}"
            );
            assert_eq!(cached.dropped, direct.dropped, "{ctx}");
            assert_eq!(
                describe(&notes.upcoming(&index, &now, 30, 64, locale).notifications),
                describe(&upcoming_notifications(&index, &now, 30, 64, locale).notifications),
                "{ctx}"
            );
            let back = plus_days(&now, -20);
            assert_eq!(
                describe(&notes.between(&index, &back, &now, locale)),
                describe(&notifications_between(&index, &back, &now, locale)),
                "{ctx}"
            );
        }
        assert!(partial > 200, "{partial}");
        assert!(notes.computed_notes() > 0);
    }
}

#[test]
fn edge_cases() {
    let mut index = index_of(&vault());
    let mut calendar = CalendarCache::new();
    assert!(
        calendar
            .items(&index, date(2026, 10, 15), date(2026, 10, 14))
            .is_empty()
    );
    assert_eq!(
        describe_items(&calendar.items(&index, TODAY, TODAY)),
        describe_items(&calendar_items(&index, TODAY, TODAY))
    );
    assert!(calendar.last_sync().full);
    assert_eq!(
        describe_items(&calendar.items(&index, TODAY, TODAY)),
        describe_items(&calendar_items(&index, TODAY, TODAY))
    );
    assert!(!calendar.last_sync().any());
    // A ((id)) title follows the block it shows, in another note.
    index.update("Bloki.md", "- Kupić **mleko** ^mleko");
    index.update("Lista.md", "- [ ] ((mleko)) 📅 2026-10-14");
    assert!(
        describe_items(&calendar.items(&index, TODAY, TODAY))
            .join("\n")
            .contains("Kupić mleko")
    );
    index.update("Bloki.md", "- Kupić **chleb** ^mleko");
    let items = calendar.items(&index, TODAY, TODAY);
    let changed: Vec<Arc<str>> = vec!["Bloki.md".into(), "Lista.md".into()];
    assert_eq!(calendar.last_sync().changed, changed);
    assert_eq!(
        describe_items(&items),
        describe_items(&calendar_items(&index, TODAY, TODAY))
    );
    assert!(describe_items(&items).join("\n").contains("Kupić chleb"));
    calendar.clear();
    calendar.items(&index, TODAY, TODAY);
    assert!(calendar.last_sync().full);
    // Notifications: without days every request is computed directly; invalid windows.
    let mut notes = NotificationCache::new();
    let now = dt(2026, 10, 14, 8, 0);
    let up = |n: &mut NotificationCache, index: &brulion_index::VaultIndex, now: &ZonedDateTime| {
        describe(
            &n.upcoming(index, now, 14, 64, UiLocale::Polish)
                .notifications,
        )
    };
    let direct = |index: &brulion_index::VaultIndex, now: &ZonedDateTime| {
        describe(&upcoming_notifications(index, now, 14, 64, UiLocale::Polish).notifications)
    };
    assert_eq!(up(&mut notes, &index, &now), direct(&index, &now));
    assert!(!notes.last_sync().any());
    assert_eq!(notes.computed_notes(), 0);
    assert!(
        notes
            .between(&index, &now, &plus_secs(&now, -1), UiLocale::Polish)
            .is_empty()
    );
    let zero = notes.upcoming(&index, &now, 14, 0, UiLocale::Polish);
    assert!(zero.notifications.is_empty());
    assert!(zero.dropped > 0);
    notes.set_days(days(TODAY, -1), days(TODAY, 20));
    assert_eq!(notes.first_day(), Some(days(TODAY, -1)));
    assert_eq!(notes.last_day(), Some(days(TODAY, 20)));
    assert_eq!(up(&mut notes, &index, &now), direct(&index, &now));
    assert!(notes.last_sync().full);
    let computed = notes.computed_notes();
    assert_eq!(computed, index.paths().len());
    // A UTC "now" is converted to local time first.
    assert_eq!(
        up(&mut notes, &index, &now.with_time_zone(TimeZone::UTC)),
        direct(&index, &now)
    );
    assert_eq!(notes.computed_notes(), computed);
    // One edit: one note computed again.
    index.update(
        "Zdrowie.md",
        "- [ ] Łyknąć witaminy D 🔁 every day ⏰ 2026-10-10 08:30",
    );
    assert_eq!(up(&mut notes, &index, &now), direct(&index, &now));
    assert_eq!(notes.computed_notes(), computed + 1);
    // Another language: everything.
    notes.upcoming(&index, &now, 14, 64, UiLocale::English);
    assert!(notes.last_sync().full);
    notes.clear();
    notes.upcoming(&index, &now, 14, 64, UiLocale::English);
    assert!(notes.last_sync().full);
    // A daily series longer than the occurrences a series gives (500): asked as it is asked.
    index.update(
        "Codziennie.md",
        "- codziennie 🔁 every day ⏰ 2025-01-01 07:00",
    );
    let mut wide = NotificationCache::new();
    wide.set_days(date(2025, 1, 1), date(2027, 12, 31));
    let later = dt(2026, 10, 14, 0, 0);
    let end = plus_days(&later, 30);
    assert_eq!(
        describe(&wide.between(&index, &later, &end, UiLocale::Polish)),
        describe(&notifications_between(
            &index,
            &later,
            &end,
            UiLocale::Polish
        ))
    );
}

/// The kept instants follow the local zone (the index's): after a change every reminder keeps
/// its wall-clock time, exactly as the free functions give it.
#[test]
fn zone_change_computes_again() {
    for zone in ["UTC", "Europe/London", "Europe/Moscow", "Europe/Kyiv"] {
        let mut index = index_of(&vault());
        index.update(
            "Spotkania.md",
            "- [ ] Spotkanie z Łucją ⏰ 2026-10-14 09:00\n- ⏰! 2026-10-26 07:15 Pobudka po zmianie czasu\n",
        );
        let mut notes = NotificationCache::new();
        notes.set_days(days(TODAY, -8), days(TODAY, 15));
        assert!(
            !notes
                .upcoming(&index, &dt(2026, 10, 14, 7, 0), 14, 64, UiLocale::Polish)
                .notifications
                .is_empty()
        );
        assert!(notes.last_sync().full);
        let tz = TimeZone::get(zone).unwrap();
        index.set_time_zone(tz.clone());
        let at = |h: i8, m: i8, s: i8| local(date(2026, 10, 14).at(h, m, s, 0), &tz).unwrap();
        let now = at(8, 59, 30);
        let up = |n: &mut NotificationCache, i: &brulion_index::VaultIndex, t: &ZonedDateTime| {
            describe(&n.upcoming(i, t, 14, 64, UiLocale::Polish).notifications)
        };
        assert_eq!(
            up(&mut notes, &index, &now),
            describe(&upcoming_notifications(&index, &now, 14, 64, UiLocale::Polish).notifications),
            "{zone}"
        );
        assert!(notes.last_sync().full, "{zone}");
        let nine = at(9, 0, 0);
        let due = notes.between(&index, &now, &nine, UiLocale::Polish);
        assert_eq!(
            describe(&due),
            describe(&notifications_between(
                &index,
                &now,
                &nine,
                UiLocale::Polish
            ))
        );
        assert_eq!(due.len(), 1, "{zone}");
        assert_eq!(due[0].title, "Spotkanie z Łucją");
        assert_eq!(due[0].at.timestamp(), nine.timestamp());
        let meeting =
            |l: &[ScheduledNotification]| l.iter().any(|n| n.title == "Spotkanie z Łucją");
        assert!(!meeting(&notes.between(
            &index,
            &plus_secs(&nine, -3 * 3600),
            &plus_secs(&nine, -60),
            UiLocale::Polish
        )));
        assert!(!meeting(&notes.between(
            &index,
            &plus_secs(&nine, 60),
            &plus_secs(&nine, 3 * 3600),
            UiLocale::Polish
        )));
        let wake = local(date(2026, 10, 26).at(7, 15, 0, 0), &tz).unwrap();
        let (a, b) = (plus_secs(&wake, -30), plus_secs(&wake, 30));
        assert_eq!(
            describe(&notes.between(&index, &a, &b, UiLocale::Polish)),
            describe(&notifications_between(&index, &a, &b, UiLocale::Polish))
        );
        assert_eq!(notes.between(&index, &a, &b, UiLocale::Polish).len(), 1);
        notes.upcoming(&index, &now, 14, 64, UiLocale::Polish);
        assert!(!notes.last_sync().any(), "{zone}");
        // Back in Central European time.
        index.set_time_zone(warsaw());
        let (now_here, nine_here) = (dts(2026, 10, 14, 8, 59, 30, 0), dt(2026, 10, 14, 9, 0));
        assert_eq!(
            describe(&notes.between(&index, &now_here, &nine_here, UiLocale::Polish)),
            describe(&notifications_between(
                &index,
                &now_here,
                &nine_here,
                UiLocale::Polish
            ))
        );
        assert!(notes.last_sync().full);
        assert_eq!(
            notes
                .between(&index, &now_here, &nine_here, UiLocale::Polish)
                .len(),
            1
        );
    }
}

fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

#[test]
fn one_edit_costs_a_fraction() {
    let mut index = new_index();
    for i in 0..3000i64 {
        let due = brulion_dates::iso_date(days(TODAY, i % 41 - 20));
        let mut text =
            format!("- [ ] zadanie {i} o żółwiu 📅 {due} ⏰ {due} 09:00\n- notatka {i}\n");
        if i % 10 == 0 {
            text += &format!("- [ ] cykliczne {i} 🔁 every week 📅 {due} ⏰ {due} 18:00\n");
        }
        index.update(&format!("Notatki/n{i}.md"), &text);
    }
    let path = "Notatki/n1500.md";
    let original = index.content(path).unwrap().to_string();
    let edited = format!("{original}- [ ] nowe ⏰ 2026-10-15 18:00\n");
    let from = date(2026, 9, 28);
    let to = days(from, 41);
    let now = dt(2026, 10, 14, 12, 0);
    let mut calendar = CalendarCache::new();
    let mut notes = NotificationCache::new();
    notes.set_days(days(now.date(), -8), days(now.date(), 15));
    calendar.items(&index, from, to);
    notes.upcoming(&index, &now, 14, 64, UiLocale::Polish);
    let (mut cached, mut stateless) = (Vec::new(), Vec::new());
    let mut sink = 0;
    for rep in 0..5 {
        index.update(path, if rep % 2 == 1 { &original } else { &edited });
        let t = Instant::now();
        sink += calendar.items(&index, from, to).len()
            + notes
                .upcoming(&index, &now, 14, 64, UiLocale::Polish)
                .notifications
                .len();
        cached.push(t.elapsed().as_nanos());
        let t = Instant::now();
        sink += calendar_items(&index, from, to).len()
            + upcoming_notifications(&index, &now, 14, 64, UiLocale::Polish)
                .notifications
                .len();
        stateless.push(t.elapsed().as_nanos());
    }
    assert!(sink > 0);
    let (c, s) = (median(cached), median(stateless));
    assert!(c * 4 <= s, "cached {c} ns, stateless {s} ns");
}
