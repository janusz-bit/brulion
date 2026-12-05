//! `tst_reminders_scheduler`: scheduling on the sink, in-app firing with a controllable clock
//! (fire once, restarts, catch-up after a gap, missed reminders, sleep detection), persistence and
//! settings. The C++ test's Qt timers are the host's here (`scheduler.rs`): where it waited for a
//! debounced refresh (`QTRY_…`) the test plays the host — [`Env::settle`] refreshes when one is
//! pending —, and the heartbeat is called with the monotonic time that passed.

mod common;

use std::sync::Arc;

use brulion_dates::UiLocale;
use brulion_qtjson::{Object, Value};
use brulion_reminders::scheduler::{HISTORY_DAYS, MAX_HANDLED, MAX_MISSED};
use brulion_reminders::*;
use brulion_vault::{LocalStore, MemFs, VaultFs};
use common::*;
use jiff::ZonedDateTime;
use jiff::tz::{Offset, TimeZone};

const KEY_LAST_SEEN: &str = "reminders/lastSeen";
const KEY_HANDLED: &str = "reminders/handled";
const KEY_MISSED: &str = "reminders/missed";

fn mem_fs() -> Arc<dyn VaultFs> {
    Arc::new(MemFs::new())
}

/// Everything a scheduler needs, with an in-memory store unless a file system and path are given.
struct Env {
    index: brulion_index::VaultIndex,
    store: LocalStore,
    sink: FakeSink,
    clock: TestClock,
    events: Vec<SchedulerEvent>,
}

impl Env {
    fn new(start: ZonedDateTime, native: bool) -> Self {
        Env::with_store(start, native, mem_fs(), "")
    }

    fn with_store(start: ZonedDateTime, native: bool, fs: Arc<dyn VaultFs>, path: &str) -> Self {
        let mut store = LocalStore::new(fs, path);
        store.set_flush_delay(0);
        Env {
            index: new_index(),
            store,
            sink: FakeSink::new(native),
            clock: TestClock::new(start),
            events: Vec::new(),
        }
    }

    fn scheduler(&self) -> ReminderScheduler {
        let mut s = ReminderScheduler::new(self.clock.clock(), warsaw());
        s.set_debounce_interval(5);
        s
    }

    fn e(&mut self) -> SchedulerEnv<'_> {
        SchedulerEnv {
            index: Some(&self.index),
            sink: &mut self.sink,
            store: Some(&mut self.store),
        }
    }

    /// Run `f` with the environment and keep the events it gave.
    fn run(
        &mut self,
        s: &mut ReminderScheduler,
        f: impl FnOnce(&mut ReminderScheduler, &mut SchedulerEnv<'_>),
    ) {
        f(s, &mut self.e());
        self.events.extend(s.take_events());
    }

    fn start(&mut self, s: &mut ReminderScheduler) {
        self.run(s, |s, e| s.start(e));
    }

    fn stop(&mut self, s: &mut ReminderScheduler) {
        self.run(s, |s, e| s.stop(e));
    }

    fn refresh(&mut self, s: &mut ReminderScheduler) {
        self.run(s, |s, e| s.refresh(e));
    }

    fn check_now(&mut self, s: &mut ReminderScheduler) {
        self.run(s, |s, e| s.check_now(e));
    }

    /// The host after the debounce: refresh when one is pending.
    fn settle(&mut self, s: &mut ReminderScheduler) {
        if s.refresh_pending() {
            self.refresh(s);
        }
    }

    /// An index change as the host reports it (`VaultIndex::changed`), then the debounce.
    fn update(&mut self, s: &mut ReminderScheduler, path: &str, content: &str) {
        self.index.update(path, content);
        s.schedule_refresh();
        self.settle(s);
    }

    fn count(&self, what: fn(&SchedulerEvent) -> bool) -> usize {
        self.events.iter().filter(|e| what(e)).count()
    }

    fn upcoming_changed(&self) -> usize {
        self.count(|e| matches!(e, SchedulerEvent::UpcomingChanged))
    }

    fn missed_changed(&self) -> usize {
        self.count(|e| matches!(e, SchedulerEvent::MissedChanged))
    }

    fn fired(&self) -> Vec<ScheduledNotification> {
        self.events
            .iter()
            .filter_map(|e| match e {
                SchedulerEvent::Fired(n) => Some(n.clone()),
                _ => None,
            })
            .collect()
    }

    fn store_text(&self, key: &str) -> String {
        self.store.get(key).to_qstring()
    }
}

fn stamp(t: &ZonedDateTime) -> Value {
    Value::from(format_stamp(t))
}

fn upcoming_default(
    index: &brulion_index::VaultIndex,
    now: &ZonedDateTime,
) -> Vec<ScheduledNotification> {
    let mut list = upcoming_notifications(index, now, 14, 64, UiLocale::Polish).notifications;
    for n in &mut list {
        n.ring_minutes = DEFAULT_RING_MINUTES;
    }
    list
}

#[test]
fn schedules_upcoming_on_start() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), true);
    fill(&mut env.index, &vault());
    let mut s = env.scheduler();
    assert!(!s.is_running());
    env.start(&mut s);
    assert!(s.is_running());
    assert_eq!(env.sink.scheduled.len(), 1);
    assert_eq!(
        env.sink.scheduled[0],
        upcoming_default(&env.index, &env.clock.now())
    );
    assert_eq!(s.upcoming(), env.sink.scheduled[0]);
    assert_eq!(s.upcoming().len(), 24);
    assert_eq!(s.dropped_count(), 0);
    assert_eq!(env.upcoming_changed(), 1);
    assert!(env.sink.shown.is_empty());
    env.start(&mut s); // no-op
    assert_eq!(env.sink.scheduled.len(), 1);
    // Index changes reschedule (debounced) ...
    env.update(
        &mut s,
        "Nowa.md",
        "- Nowe przypomnienie ⏰ 2026-10-14 10:00",
    );
    assert_eq!(env.sink.scheduled.len(), 2);
    assert_eq!(
        env.sink.scheduled.last().unwrap()[1].title,
        "Nowe przypomnienie"
    );
    assert_eq!(env.upcoming_changed(), 2);
    // ... but an unchanged set is not sent again.
    env.update(&mut s, "Bez.md", "- nic");
    env.refresh(&mut s);
    assert_eq!(env.sink.scheduled.len(), 2);
    env.stop(&mut s);
    assert!(!s.is_running());
    env.update(&mut s, "Nowa2.md", "- Jeszcze ⏰ 2026-10-14 11:00");
    env.refresh(&mut s);
    assert_eq!(env.sink.scheduled.len(), 2);
}

#[test]
fn resend_soon_sends_an_unchanged_set_once() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), true);
    fill(&mut env.index, &vault());
    let mut s = env.scheduler();
    s.resend_soon(); // stopped: nothing
    env.start(&mut s);
    assert_eq!(env.sink.scheduled.len(), 1);
    s.resend_soon();
    env.settle(&mut s);
    assert_eq!(env.sink.scheduled.len(), 2);
    assert_eq!(env.sink.scheduled[1], env.sink.scheduled[0]);
    env.settle(&mut s);
    env.refresh(&mut s);
    assert_eq!(env.sink.scheduled.len(), 2);
    // A change that comes with it goes in the same send.
    s.resend_soon();
    env.update(
        &mut s,
        "Z komputera.md",
        "- Dodane na komputerze ⏰ 2026-10-14 21:15",
    );
    assert_eq!(env.sink.scheduled.len(), 3);
    env.settle(&mut s);
    assert_eq!(env.sink.scheduled.len(), 3);
    assert!(
        env.sink.scheduled[2]
            .iter()
            .any(|n| n.title == "Dodane na komputerze")
    );
}

#[test]
fn start_always_sends_the_set() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), true);
    fill(
        &mut env.index,
        &files(&[("Pusta.md", "- brak przypomnień")]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(env.sink.scheduled.len(), 1);
    assert!(env.sink.scheduled[0].is_empty());
    env.stop(&mut s);
    env.start(&mut s);
    assert_eq!(env.sink.scheduled.len(), 2);
}

fn event(at: ZonedDateTime, title: &str, alarm: bool) -> ScheduledNotification {
    let mut n = ScheduledNotification::new(
        format!("event-{title}{:02}{:02}", at.hour(), at.minute()),
        at,
    );
    n.title = title.into();
    n.alarm = alarm;
    n.path = "calendar:c-1".into();
    n
}

type Shared<T> = std::rc::Rc<std::cell::RefCell<T>>;

fn source_of(events: &Shared<Vec<ScheduledNotification>>, calls: &Shared<usize>) -> ExtraSource {
    let (events, calls) = (events.clone(), calls.clone());
    Box::new(move |from: &ZonedDateTime, to: &ZonedDateTime| {
        *calls.borrow_mut() += 1;
        events
            .borrow()
            .iter()
            .filter(|n| n.at >= *from && n.at <= *to)
            .cloned()
            .collect()
    })
}

#[test]
fn extra_source_is_scheduled_fired_and_missed() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), true);
    fill(
        &mut env.index,
        &files(&[("Praca.md", "- Zwykłe ⏰ 2026-10-14 10:00")]),
    );
    let events: Shared<Vec<ScheduledNotification>> = Default::default();
    events.borrow_mut().extend([
        event(dt(2026, 10, 14, 9, 45), "Zebranie zespołu", false),
        event(dt(2026, 10, 14, 12, 0), "Dentysta", true),
        event(dt(2026, 10, 30, 12, 0), "Za daleko", false),
    ]);
    let calls: Shared<usize> = Default::default();
    let mut s = env.scheduler();
    s.set_extra_source(Some(source_of(&events, &calls)));
    env.start(&mut s);
    assert!(*calls.borrow() > 0);
    let last = env.sink.scheduled.last().unwrap().clone();
    assert_eq!(
        keys(&last),
        [
            "2026-10-14 09:45 Zebranie zespołu",
            "2026-10-14 10:00 Zwykłe",
            "2026-10-14 12:00 Dentysta"
        ]
    );
    let ids: std::collections::HashSet<i32> = last.iter().map(|n| n.native_id).collect();
    assert_eq!(ids.len(), 3);
    assert!(!ids.contains(&0));
    assert!(last[2].alarm);
    // A new alarm appears: the set is handed over again.
    events
        .borrow_mut()
        .push(event(dt(2026, 10, 14, 8, 30), "Nowe z serwera", false));
    let before = env.sink.scheduled.len();
    s.extra_changed();
    env.settle(&mut s);
    assert_eq!(env.sink.scheduled.len(), before + 1);
    assert_eq!(
        env.sink.scheduled.last().unwrap()[0].title,
        "Nowe z serwera"
    );
    assert_eq!(env.sink.scheduled.last().unwrap().len(), 4);
}

#[test]
fn extra_source_fires_in_app() {
    let mut env = Env::new(dt(2026, 10, 14, 9, 44), false);
    fill(
        &mut env.index,
        &files(&[("Praca.md", "- Zwykłe ⏰ 2026-10-14 10:00")]),
    );
    let n: Shared<Vec<ScheduledNotification>> = Default::default();
    let mut one = ScheduledNotification::new("event-1", dt(2026, 10, 14, 9, 45));
    one.title = "Zebranie zespołu".into();
    one.path = "calendar:c-1".into();
    n.borrow_mut().push(one);
    let calls: Shared<usize> = Default::default();
    let mut s = env.scheduler();
    s.set_extra_source(Some(source_of(&n, &calls)));
    env.start(&mut s);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 9, 45)));
    env.clock.set(dts(2026, 10, 14, 9, 45, 1, 0));
    env.check_now(&mut s);
    assert_eq!(env.sink.shown_titles(), ["Zebranie zespołu"]);
    assert_eq!(env.fired().len(), 1);
    env.clock.set(dt(2026, 10, 14, 9, 46));
    env.check_now(&mut s);
    assert_eq!(env.sink.shown.len(), 1);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 10, 0)));
    // The app was closed over the next one: caught up when not too late, else missed.
    env.stop(&mut s);
    drop(s);
    env.clock.set(dt(2026, 10, 14, 17, 0));
    {
        let mut b = n.borrow_mut();
        b[0].at = dt(2026, 10, 14, 9, 50);
        b[0].id = "event-2".into();
    }
    let mut later = env.scheduler();
    later.set_extra_source(Some(source_of(&n, &calls)));
    env.start(&mut later);
    assert_eq!(later.missed().len(), 2);
    assert!(later.missed().iter().any(|m| m.id == "event-2"));
    env.refresh(&mut later);
    assert_eq!(later.missed().len(), 2);
    // The event is gone from the source: its missed entry goes too.
    {
        let mut b = n.borrow_mut();
        b[0].id = "event-3".into();
        b[0].at = dt(2026, 10, 20, 9, 0);
    }
    env.refresh(&mut later);
    assert!(!later.missed().iter().any(|m| m.id == "event-2"));
}

#[test]
fn fires_once() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 59), false);
    fill(
        &mut env.index,
        &files(&[(
            "Praca.md",
            "- Spotkanie z Łucją ⏰ 2026-10-14 09:00\n- Później ⏰ 2026-10-14 11:00",
        )]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert!(env.sink.shown.is_empty());
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 9, 0)));
    env.clock.set(dt(2026, 10, 14, 9, 0));
    env.check_now(&mut s);
    assert_eq!(env.sink.shown_titles(), ["Spotkanie z Łucją"]);
    assert_eq!(env.fired().len(), 1);
    assert_eq!(env.fired()[0].title, "Spotkanie z Łucją");
    assert_eq!(env.sink.shown[0].path, "Praca.md");
    assert_eq!(env.sink.shown[0].line, 0);
    assert!(env.sink.shown[0].native_id > 0);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 11, 0)));
    // Never twice: later checks and refreshes keep it handled ...
    env.clock.set(dts(2026, 10, 14, 9, 0, 30, 0));
    env.check_now(&mut s);
    env.refresh(&mut s);
    assert_eq!(env.sink.shown.len(), 1);
    // ... restarts too ...
    env.stop(&mut s);
    drop(s);
    env.clock.set(dts(2026, 10, 14, 9, 0, 40, 0));
    let mut again = env.scheduler();
    env.start(&mut again);
    assert_eq!(env.sink.shown.len(), 1);
    assert!(again.missed().is_empty());
    // ... and index changes (the set without 09:00 is rescheduled).
    let calls = env.sink.scheduled.len();
    env.clock.set(dts(2026, 10, 14, 9, 1, 30, 0));
    env.update(&mut again, "Inna.md", "- coś");
    assert_eq!(env.sink.scheduled.len(), calls + 1);
    assert_eq!(
        keys(env.sink.scheduled.last().unwrap()),
        ["2026-10-14 11:00 Później"]
    );
    assert_eq!(env.sink.shown.len(), 1);
}

#[test]
fn timer_fires_in_real_time() {
    // The C++ runs the clock and the precise QTimer in real time; here the host's timer fires
    // at next_fire_time() (the clock set to it).
    let mut env = Env::new(dts(2026, 10, 14, 8, 59, 59, 700), false);
    fill(
        &mut env.index,
        &files(&[("Dom.md", "- [ ] Wyłączyć piekarnik ⏰ 2026-10-14 09:00")]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    let fire = s.next_fire_time().cloned().expect("armed");
    assert_eq!(fire, dt(2026, 10, 14, 9, 0));
    env.clock.set(fire);
    env.check_now(&mut s);
    assert_eq!(env.sink.shown.len(), 1);
    assert_eq!(env.sink.shown[0].title, "Wyłączyć piekarnik");
    assert!(s.next_fire_time().is_none());
}

#[test]
fn catch_up_after_gap() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), false);
    fill(
        &mut env.index,
        &files(&[(
            "Dzień.md",
            &lines(&[
                "- Przed ostatnim ⏰ 2026-10-14 07:58",
                "- Rano ⏰ 2026-10-14 09:00",
                "- Południe ⏰ 2026-10-14 12:00",
                "- Alarm dawno ⏰! 2026-10-14 15:30",
                "- Alarm świeży ⏰! 2026-10-14 15:55",
                "- [ ] Zadanie ⏰ 2026-10-14 15:59",
                "- Później ⏰ 2026-10-14 17:00",
            ]),
        )]),
    );
    {
        let mut first = env.scheduler();
        env.start(&mut first);
        env.stop(&mut first);
    }
    assert_eq!(env.store_text(KEY_LAST_SEEN), "2026-10-14T08:00:00.000");
    assert!(env.sink.shown.is_empty());
    env.clock.set(dt(2026, 10, 14, 16, 0));
    let mut s = env.scheduler();
    env.events.clear();
    env.start(&mut s);
    assert_eq!(
        env.sink.shown_keys(),
        [
            "2026-10-14 12:00 Południe",
            "2026-10-14 15:55 Alarm świeży",
            "2026-10-14 15:59 Zadanie"
        ]
    );
    assert_eq!(
        keys(s.missed()),
        ["2026-10-14 09:00 Rano", "2026-10-14 15:30 Alarm dawno"]
    );
    assert!(s.missed()[1].alarm);
    assert_ne!(s.missed()[0].native_id, s.missed()[1].native_id);
    assert!(env.missed_changed() >= 1);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 17, 0)));
    // Missed reminders survive a restart, nothing fires twice.
    env.stop(&mut s);
    drop(s);
    env.clock.set(dt(2026, 10, 14, 16, 5));
    let mut third = env.scheduler();
    env.start(&mut third);
    assert_eq!(env.sink.shown.len(), 3);
    assert_eq!(
        keys(third.missed()),
        ["2026-10-14 09:00 Rano", "2026-10-14 15:30 Alarm dawno"]
    );
    env.events.clear();
    let id = third.missed()[0].id.clone();
    env.run(&mut third, |s, e| s.dismiss_missed(e, &id));
    assert_eq!(keys(third.missed()), ["2026-10-14 15:30 Alarm dawno"]);
    env.run(&mut third, |s, e| s.dismiss_missed(e, "nieznane"));
    assert_eq!(env.missed_changed(), 1);
    env.run(&mut third, |s, e| s.clear_missed(e));
    assert!(third.missed().is_empty());
    assert_eq!(env.missed_changed(), 2);
    assert_eq!(env.store.get(KEY_MISSED).items().len(), 0);
}

#[test]
fn first_start_looks_back_one_minute() {
    let mut env = Env::new(dts(2026, 10, 14, 16, 0, 30, 0), false);
    fill(
        &mut env.index,
        &files(&[(
            "a.md",
            "- A ⏰ 2026-10-14 09:00\n- B ⏰ 2026-10-14 15:59\n- C ⏰ 2026-10-14 16:00",
        )]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(env.sink.shown_titles(), ["C"]);
    assert!(s.missed().is_empty());
}

#[test]
fn reminder_set_for_now() {
    let mut env = Env::new(dts(2026, 10, 14, 10, 0, 10, 0), false);
    fill(&mut env.index, &files(&[("a.md", "- nic")]));
    let mut s = env.scheduler();
    env.start(&mut s);
    env.clock.set(dts(2026, 10, 14, 10, 0, 40, 0));
    env.update(&mut s, "a.md", "- Teraz ⏰ 2026-10-14 10:00");
    assert_eq!(env.sink.shown_titles(), ["Teraz"]);
}

#[test]
fn heartbeat_catches_sleep() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), false);
    fill(
        &mut env.index,
        &files(&[(
            "Posiłki.md",
            "- Śniadanie ⏰ 2026-10-14 09:00\n- Obiad ⏰ 2026-10-14 13:30\n- Nocne ⏰ 2026-10-15 01:00",
        )]),
    );
    let mut s = env.scheduler();
    s.set_heartbeat_interval(20);
    env.start(&mut s);
    assert!(s.heartbeat_wanted());
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 9, 0)));
    assert_eq!(env.sink.scheduled.len(), 1);
    // The computer sleeps until 13:00: the monotonic clock (and the 09:00 timer) stood still.
    env.clock.set(dt(2026, 10, 14, 13, 0));
    env.run(&mut s, |s, e| s.heartbeat(e, 20));
    assert_eq!(env.sink.shown_titles(), ["Śniadanie"]);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 13, 30)));
    assert_eq!(env.sink.scheduled.len(), 2); // rescheduled after the jump
    // A minute later (13:31) with the monotonic clock in step: an ordinary beat fires.
    env.clock.set(dt(2026, 10, 14, 13, 31));
    env.run(&mut s, |s, e| s.heartbeat(e, 31 * 60 * 1000));
    assert_eq!(env.sink.shown_titles(), ["Śniadanie", "Obiad"]);
    // More than 6 h asleep: missed.
    env.events.clear();
    env.clock.set(dt(2026, 10, 15, 8, 0));
    env.run(&mut s, |s, e| s.heartbeat(e, 20));
    assert_eq!(env.missed_changed(), 1);
    assert_eq!(keys(s.missed()), ["2026-10-15 01:00 Nocne"]);
    assert_eq!(env.sink.shown.len(), 2);
}

#[test]
fn recurring_fires_every_occurrence() {
    let mut env = Env::new(dt(2026, 10, 14, 7, 59), false);
    fill(
        &mut env.index,
        &files(&[("Zdrowie.md", "- [ ] Leki 🔁 every day ⏰ 2026-10-14 08:00")]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 8, 0)));
    env.clock.set(dts(2026, 10, 14, 8, 0, 10, 0));
    env.check_now(&mut s);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 15, 8, 0)));
    env.clock.set(dts(2026, 10, 15, 8, 0, 10, 0));
    env.check_now(&mut s);
    assert_eq!(
        env.sink.shown_keys(),
        ["2026-10-14 08:00 Leki", "2026-10-15 08:00 Leki"]
    );
    assert_ne!(env.sink.shown[0].id, env.sink.shown[1].id);
}

#[test]
fn completed_task_does_not_fire() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), false);
    fill(
        &mut env.index,
        &files(&[("a.md", "- [ ] Zadanie ⏰ 2026-10-14 09:00")]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 9, 0)));
    env.index
        .update("a.md", "- [x] Zadanie ⏰ 2026-10-14 09:00 ✅ 2026-10-14");
    env.refresh(&mut s);
    assert!(s.next_fire_time().is_none());
    assert!(env.sink.scheduled.last().unwrap().is_empty());
    env.clock.set(dts(2026, 10, 14, 9, 0, 5, 0));
    env.check_now(&mut s);
    assert!(env.sink.shown.is_empty());
}

#[test]
fn missed_disappears_with_its_reminder() {
    let mut env = Env::new(dt(2026, 10, 14, 16, 0), false);
    env.store.set(KEY_LAST_SEEN, stamp(&dt(2026, 10, 14, 8, 0)));
    fill(
        &mut env.index,
        &files(&[
            (
                "a.md",
                "- [ ] Zadanie ⏰ 2026-10-14 09:00\n- Inne ⏰ 2026-10-14 09:30",
            ),
            ("b.md", "- notatka"),
        ]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(
        keys(s.missed()),
        ["2026-10-14 09:00 Zadanie", "2026-10-14 09:30 Inne"]
    );
    env.events.clear();
    env.index.update(
        "a.md",
        "- [x] Zadanie ⏰ 2026-10-14 09:00\n- Inne ⏰ 2026-10-14 09:30",
    );
    env.refresh(&mut s);
    assert_eq!(keys(s.missed()), ["2026-10-14 09:30 Inne"]);
    assert_eq!(env.missed_changed(), 1);
    env.index.remove("a.md");
    env.refresh(&mut s);
    assert!(s.missed().is_empty());
    assert_eq!(env.missed_changed(), 2);
}

#[test]
fn missed_task_line_follows_the_note() {
    let mut env = Env::new(dt(2026, 10, 14, 16, 0), false);
    env.store.set(KEY_LAST_SEEN, stamp(&dt(2026, 10, 14, 8, 0)));
    fill(
        &mut env.index,
        &files(&[
            (
                "a.md",
                "- [ ] Zażółcić ⏰ 2026-10-14 09:00\n- Inne ⏰ 2026-10-14 09:30",
            ),
            ("b.md", "- notatka"),
        ]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(s.missed().len(), 2);
    assert_eq!(s.missed()[0].task_line, Some(0));
    assert_eq!(s.missed()[1].task_line, None);
    env.events.clear();
    env.index.update(
        "a.md",
        "# Nagłówek\n\n- [ ] Zażółcić ⏰ 2026-10-14 09:00\n- Inne ⏰ 2026-10-14 09:30",
    );
    env.refresh(&mut s);
    assert_eq!(env.missed_changed(), 1);
    assert_eq!(s.missed()[0].task_line, Some(2));
    assert_eq!(s.missed()[1].task_line, None);
    let stored = env.store.get(KEY_MISSED).items().to_vec();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].get("taskLine").to_int(), 2);
    assert!(stored[1].get("taskLine").is_undefined());
    // Kept across a restart while the vault loads (the index is empty then).
    env.stop(&mut s);
    drop(s);
    let empty = new_index();
    let mut again = ReminderScheduler::new(env.clock.clock(), warsaw());
    again.start(&mut SchedulerEnv {
        index: Some(&empty),
        sink: &mut env.sink,
        store: Some(&mut env.store),
    });
    assert_eq!(again.missed().len(), 2);
    assert_eq!(again.missed()[0].task_line, Some(2));
    assert_eq!(again.missed()[1].task_line, None);
}

#[test]
fn missed_kept_while_index_is_empty() {
    let mut env = Env::new(dt(2026, 10, 14, 16, 0), false);
    env.store
        .set(KEY_LAST_SEEN, stamp(&dt(2026, 10, 14, 16, 0)));
    let mut entry = Object::new();
    entry.insert("id", "abc");
    entry.insert("title", "Rano");
    entry.insert("body", "Dzień");
    entry.insert("at", stamp(&dt(2026, 10, 14, 9, 0)));
    entry.insert("alarm", true);
    entry.insert("path", "Dzień.md");
    entry.insert("line", 3);
    let mut old = entry.clone();
    old.insert("id", "old");
    old.insert("at", stamp(&dt(2026, 10, 1, 9, 0)));
    let mut broken = Object::new();
    broken.insert("id", "broken");
    env.store.set(
        KEY_MISSED,
        Value::Array(vec![
            Value::Object(entry),
            Value::Object(old),
            Value::Object(broken),
        ]),
    );
    let mut s = env.scheduler();
    env.start(&mut s); // the vault is still loading: only entries older than 7 days go
    assert_eq!(s.missed().len(), 1);
    let n = &s.missed()[0];
    assert_eq!(n.id, "abc");
    assert_eq!(n.title, "Rano");
    assert_eq!(n.body, "Dzień");
    assert_eq!(n.at, dt(2026, 10, 14, 9, 0));
    assert!(n.alarm);
    assert_eq!(n.path, "Dzień.md");
    assert_eq!(n.line, 3);
    assert_eq!(n.task_line, None);
    assert!(n.native_id > 0);
}

#[test]
fn empty_index_does_not_consume_window() {
    let mut env = Env::new(dt(2026, 10, 14, 10, 0), false);
    env.store.set(KEY_LAST_SEEN, stamp(&dt(2026, 10, 14, 8, 0)));
    let mut s = env.scheduler();
    env.start(&mut s);
    assert!(env.sink.shown.is_empty());
    assert_eq!(env.store_text(KEY_LAST_SEEN), "2026-10-14T08:00:00.000");
    fill(
        &mut env.index,
        &files(&[("a.md", "- Spotkanie ⏰ 2026-10-14 09:00")]),
    );
    env.refresh(&mut s);
    assert_eq!(env.sink.shown_titles(), ["Spotkanie"]);
}

#[test]
fn handled_and_missed_pruned() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), false);
    let mut handled = Object::new();
    handled.insert("old", stamp(&dt(2026, 10, 6, 7, 0)));
    handled.insert("recent", stamp(&dt(2026, 10, 13, 7, 0)));
    handled.insert("broken", "wczoraj");
    env.store.set(KEY_HANDLED, Value::Object(handled));
    fill(&mut env.index, &files(&[("a.md", "- nic")]));
    let mut s = env.scheduler();
    env.start(&mut s);
    let handled = env.store.get(KEY_HANDLED).to_object();
    let keys: Vec<&str> = handled.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["recent"]);
}

#[test]
fn handled_capped() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), false);
    let mut many = Object::new();
    for i in 0..MAX_HANDLED + 3 {
        let t = dt(2026, 10, 13, 0, 0)
            .checked_add(jiff::SignedDuration::from_secs(i as i64))
            .unwrap();
        many.insert(format!("id{i}"), stamp(&t));
    }
    env.store.set(KEY_HANDLED, Value::Object(many));
    fill(&mut env.index, &files(&[("a.md", "- nic")]));
    let mut s = env.scheduler();
    env.start(&mut s);
    let handled = env.store.get(KEY_HANDLED).to_object();
    assert_eq!(handled.iter().count(), MAX_HANDLED);
    assert!(handled.get("id0").is_none());
    assert!(handled.get("id2").is_none());
    assert!(handled.get("id3").is_some());
}

#[test]
fn missed_capped() {
    let mut env = Env::new(dt(2026, 10, 14, 16, 0), false);
    env.store.set(KEY_LAST_SEEN, stamp(&dt(2026, 10, 14, 0, 0)));
    let many: Vec<String> = (0..MAX_MISSED + 5)
        .map(|i| {
            let t = dt(2026, 10, 14, 1, 0)
                .checked_add(jiff::SignedDuration::from_secs(60 * i as i64))
                .unwrap();
            format!("- Nr {i} ⏰ {}", minute(&t))
        })
        .collect();
    fill(&mut env.index, &files(&[("a.md", &many.join("\n"))]));
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(s.missed().len(), MAX_MISSED);
    assert_eq!(s.missed()[0].title, "Nr 5");
    assert_eq!(s.missed().last().unwrap().title, "Nr 104");
    assert!(env.sink.shown.is_empty());
}

#[test]
fn stop_persists_last_check() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), false);
    fill(
        &mut env.index,
        &files(&[("a.md", "- Później ⏰ 2026-10-14 12:00")]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(env.store_text(KEY_LAST_SEEN), "2026-10-14T08:00:00.000");
    env.clock.set(dt(2026, 10, 14, 8, 2));
    env.check_now(&mut s); // saved at most every 5 minutes while running ...
    assert_eq!(env.store_text(KEY_LAST_SEEN), "2026-10-14T08:00:00.000");
    env.clock.set(dt(2026, 10, 14, 8, 3));
    env.stop(&mut s); // ... and by stop(): the last check, not the time of stopping
    assert_eq!(env.store_text(KEY_LAST_SEEN), "2026-10-14T08:02:00.000");
    assert!(s.next_fire_time().is_none());
    env.clock.set(dt(2026, 10, 14, 12, 0));
    env.check_now(&mut s);
    assert!(env.sink.shown.is_empty());
}

#[test]
fn native_sink_does_not_fire_in_app() {
    let mut env = Env::new(dt(2026, 10, 14, 16, 0), true);
    env.store.set(KEY_LAST_SEEN, stamp(&dt(2026, 10, 14, 8, 0)));
    fill(
        &mut env.index,
        &files(&[(
            "a.md",
            "- A ⏰ 2026-10-14 09:00\n- B ⏰ 2026-10-14 15:59\n- C ⏰ 2026-10-14 17:00",
        )]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    env.check_now(&mut s);
    assert!(env.sink.shown.is_empty());
    assert!(s.missed().is_empty());
    assert!(s.next_fire_time().is_none());
    assert!(!s.heartbeat_wanted());
    assert_eq!(
        keys(&env.sink.scheduled[0]),
        ["2026-10-14 15:59 B", "2026-10-14 17:00 C"]
    );
}

#[test]
fn settings() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 0), true);
    fill(&mut env.index, &vault());
    let mut s = env.scheduler();
    env.run(&mut s, |s, e| s.set_max_scheduled(e, 5));
    env.start(&mut s);
    assert_eq!(s.upcoming().len(), 5);
    assert_eq!(s.dropped_count(), 19);
    env.run(&mut s, |s, e| s.set_max_scheduled(e, 64));
    assert_eq!(s.upcoming().len(), 24);
    assert_eq!(s.dropped_count(), 0);
    assert_eq!(env.sink.scheduled.len(), 2);
    env.run(&mut s, |s, e| s.set_alarm_ring_minutes(e, 3));
    assert_eq!(s.alarm_ring_minutes(), 3);
    assert!(
        env.sink
            .scheduled
            .last()
            .unwrap()
            .iter()
            .all(|n| n.ring_minutes == 3)
    );
    env.run(&mut s, |s, e| s.set_locale(e, UiLocale::English));
    assert_eq!(s.locale(), UiLocale::English);
    assert_eq!(s.upcoming()[1].body, "2026-10-14 · due today");
    env.run(&mut s, |s, e| s.set_horizon_days(e, 0));
    assert_eq!(keys(s.upcoming()), ["2026-10-14 08:00 Łyknąć witaminy"]);
    let calls = env.sink.scheduled.len();
    env.run(&mut s, |s, e| s.set_horizon_days(e, 0));
    assert_eq!(env.sink.scheduled.len(), calls);
    env.run(&mut s, |s, e| s.set_alarm_ring_minutes(e, 500));
    assert_eq!(s.alarm_ring_minutes(), 60);
    env.run(&mut s, |s, e| s.set_alarm_ring_minutes(e, 0));
    assert_eq!(s.alarm_ring_minutes(), 1);
    env.run(&mut s, |s, e| s.set_max_scheduled(e, 0));
    assert_eq!(s.max_scheduled(), 1);
    env.run(&mut s, |s, e| s.set_horizon_days(e, -3));
    assert_eq!(s.horizon_days(), 0);
    env.run(&mut s, |s, e| s.set_horizon_days(e, 100_000));
    assert_eq!(s.horizon_days(), 3660);
}

#[test]
fn alarm_ring_minutes_decide_late_alarms() {
    let mut env = Env::new(dt(2026, 10, 14, 16, 0), false);
    env.store
        .set(KEY_LAST_SEEN, stamp(&dt(2026, 10, 14, 15, 0)));
    fill(
        &mut env.index,
        &files(&[(
            "a.md",
            "- Alarm ⏰! 2026-10-14 15:40\n- Starszy ⏰! 2026-10-14 15:20",
        )]),
    );
    let mut s = env.scheduler();
    env.run(&mut s, |s, e| s.set_alarm_ring_minutes(e, 30));
    env.start(&mut s);
    assert_eq!(env.sink.shown_titles(), ["Alarm"]);
    assert_eq!(env.sink.shown[0].ring_minutes, 30);
    assert!(env.sink.shown[0].alarm);
    assert_eq!(keys(s.missed()), ["2026-10-14 15:20 Starszy"]);
}

#[test]
fn clock_goes_backwards() {
    let mut env = Env::new(dt(2026, 10, 14, 8, 59), false);
    fill(
        &mut env.index,
        &files(&[("a.md", "- Spotkanie ⏰ 2026-10-14 09:00")]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    env.clock.set(dts(2026, 10, 14, 9, 0, 5, 0));
    env.check_now(&mut s);
    assert_eq!(env.sink.shown.len(), 1);
    env.clock.set(dt(2026, 10, 14, 8, 30));
    env.refresh(&mut s);
    assert!(s.next_fire_time().is_none());
    env.clock.set(dts(2026, 10, 14, 9, 0, 10, 0));
    env.check_now(&mut s);
    assert_eq!(env.sink.shown.len(), 1);
}

#[test]
fn stop_after_fired() {
    // The C++'s stopFromFiredSlot stops inside fired() and keeps the second reminder for the
    // next start. A Rust host takes the events after the call: both are shown in the one check,
    // and a stop afterwards keeps nothing for later (a documented difference, scheduler.rs).
    let mut env = Env::new(dt(2026, 10, 14, 8, 59), false);
    fill(
        &mut env.index,
        &files(&[(
            "a.md",
            "- Pierwsze ⏰ 2026-10-14 09:00\n- Drugie ⏰ 2026-10-14 09:01",
        )]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    env.clock.set(dts(2026, 10, 14, 9, 1, 30, 0));
    env.check_now(&mut s);
    assert_eq!(env.fired().len(), 2);
    env.stop(&mut s);
    assert!(!s.is_running());
    env.start(&mut s);
    assert_eq!(env.sink.shown_titles(), ["Pierwsze", "Drugie"]);
}

#[test]
fn index_gone() {
    // The C++'s indexDestroyedFirst: without an index nothing fires.
    let mut sink = FakeSink::new(false);
    let mut store = LocalStore::new(mem_fs(), "");
    let clock = TestClock::new(dt(2026, 10, 14, 8, 0));
    let index = index_of(&files(&[("a.md", "- A ⏰ 2026-10-14 09:00")]));
    let mut s = ReminderScheduler::new(clock.clock(), warsaw());
    s.start(&mut SchedulerEnv {
        index: Some(&index),
        sink: &mut sink,
        store: Some(&mut store),
    });
    drop(index);
    clock.set(dt(2026, 10, 14, 9, 0));
    let mut e = SchedulerEnv {
        index: None,
        sink: &mut sink,
        store: Some(&mut store),
    };
    s.check_now(&mut e);
    s.refresh(&mut e);
    s.stop(&mut e);
    assert!(sink.shown.is_empty());
}

#[test]
fn persists_in_a_file() {
    let fs = mem_fs();
    let file = "/dane/store.json";
    let list = files(&[("a.md", "- Spotkanie ⏰ 2026-10-14 09:00")]);
    {
        let mut env = Env::with_store(dts(2026, 10, 14, 9, 0, 20, 0), false, fs.clone(), file);
        fill(&mut env.index, &list);
        let mut s = env.scheduler();
        env.start(&mut s);
        assert_eq!(env.sink.shown.len(), 1);
        env.stop(&mut s);
        env.store.flush();
    }
    {
        let mut env = Env::with_store(dts(2026, 10, 14, 9, 0, 50, 0), false, fs.clone(), file);
        assert!(env.store.contains(KEY_HANDLED));
        assert_eq!(env.store_text(KEY_LAST_SEEN), "2026-10-14T09:00:20.000");
        fill(&mut env.index, &list);
        let mut s = env.scheduler();
        env.start(&mut s);
        assert!(env.sink.shown.is_empty());
    }
}

#[test]
fn clock_in_another_zone() {
    let zone = TimeZone::fixed(Offset::constant(14));
    let mut env = Env::new(dt(2026, 10, 14, 8, 59).with_time_zone(zone.clone()), false);
    fill(
        &mut env.index,
        &files(&[("a.md", "- Spotkanie ⏰ 2026-10-14 09:00")]),
    );
    let mut s = env.scheduler();
    env.start(&mut s);
    assert_eq!(s.next_fire_time(), Some(&dt(2026, 10, 14, 9, 0)));
    assert_eq!(env.store_text(KEY_LAST_SEEN), "2026-10-14T08:59:00.000");
    env.clock
        .set(dts(2026, 10, 14, 9, 0, 5, 0).with_time_zone(zone));
    env.check_now(&mut s);
    assert_eq!(env.sink.shown_titles(), ["Spotkanie"]);
    env.stop(&mut s);
    assert_eq!(env.store_text(KEY_LAST_SEEN), "2026-10-14T09:00:05.000");
    let handled = env.store.get(KEY_HANDLED).to_object();
    assert_eq!(handled.iter().count(), 1);
    assert_eq!(
        handled.iter().next().unwrap().1.to_qstring(),
        "2026-10-14T09:00:05.000"
    );
}

#[test]
fn without_store() {
    let mut sink = FakeSink::new(false);
    let clock = TestClock::new(dt(2026, 10, 14, 8, 59));
    let index = index_of(&files(&[("a.md", "- Spotkanie ⏰ 2026-10-14 09:00")]));
    let mut s = ReminderScheduler::new(clock.clock(), warsaw());
    let mut e = SchedulerEnv {
        index: Some(&index),
        sink: &mut sink,
        store: None,
    };
    s.start(&mut e);
    clock.set(dts(2026, 10, 14, 9, 0, 5, 0));
    s.check_now(&mut e);
    s.stop(&mut e);
    clock.set(dts(2026, 10, 14, 9, 0, 30, 0));
    s.start(&mut e);
    assert_eq!(sink.shown.len(), 1);
}

#[test]
fn refresh_after_an_edit_computes_one_note() {
    let mut env = Env::new(dt(2026, 10, 14, 7, 0), false);
    let mut list = vault();
    for i in 0..40 {
        list.push((
            format!("Notatki/n{i}.md"),
            format!("- [ ] zadanie {i} ⏰ 2026-10-{} 10:00", 15 + i % 10),
        ));
    }
    fill(&mut env.index, &list);
    let mut s = env.scheduler();
    env.start(&mut s);
    let all = env.index.paths().len();
    assert_eq!(s.occurrence_cache().computed_notes(), all);
    let back = TODAY
        .checked_sub(jiff::Span::new().days(HISTORY_DAYS))
        .unwrap();
    assert!(s.occurrence_cache().first_day().unwrap() <= back);
    let ahead = TODAY
        .checked_add(jiff::Span::new().days(i64::from(s.horizon_days())))
        .unwrap();
    assert!(s.occurrence_cache().last_day().unwrap() >= ahead);
    env.index
        .update("Notatki/n3.md", "- [ ] zadanie trzy ⏰ 2026-10-14 07:30");
    env.refresh(&mut s);
    assert_eq!(s.occurrence_cache().computed_notes(), all + 1);
    assert!(keys(s.upcoming()).contains(&"2026-10-14 07:30 zadanie trzy".to_owned()));
    assert_eq!(
        keys(s.upcoming()),
        keys(
            &upcoming_notifications(
                &env.index,
                &env.clock.now(),
                s.horizon_days(),
                s.max_scheduled(),
                UiLocale::Polish
            )
            .notifications
        )
    );
    env.clock.set(dts(2026, 10, 14, 7, 30, 5, 0));
    env.check_now(&mut s);
    assert_eq!(env.sink.shown_titles(), ["zadanie trzy"]);
    assert_eq!(s.occurrence_cache().computed_notes(), all + 1);
    env.clock.set(dt(2026, 10, 15, 8, 0));
    env.refresh(&mut s);
    assert_eq!(s.occurrence_cache().computed_notes(), 2 * all + 1);
    env.run(&mut s, |s, e| s.set_horizon_days(e, 20));
    assert_eq!(s.occurrence_cache().computed_notes(), 3 * all + 1);
    env.stop(&mut s);
    env.start(&mut s);
    assert_eq!(s.occurrence_cache().computed_notes(), 4 * all + 1);
}
