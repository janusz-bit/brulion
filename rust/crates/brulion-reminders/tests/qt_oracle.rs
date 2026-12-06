//! The differential test against the C++ module: every session of `qt_oracle.txt.gz` (written by
//! `oracle/generate.py` from what `oracle/oracle.cpp` answered: generated notebooks, upcoming
//! notifications and windows around the changes of time, month ends and leap days, calendars,
//! day plans, snoozes, plain-text titles and scheduler runs, in Europe/Warsaw) is run here and its
//! dump must equal the C++'s byte for byte.
//!
//! BRULION_REMINDERS_ORACLE_VERBOSE=1 prints every differing item, not only the first ones;
//! BRULION_REMINDERS_ORACLE_FILE=<path> runs another fixture (e.g. of other seeds).

mod common;

use std::cell::RefCell;
use std::io::Read;
use std::rc::Rc;
use std::sync::Arc;

use brulion_dates::UiLocale;
use brulion_markdown::{Priority, TaskStatus};
use brulion_qtjson::{JsonFormat, Value, to_json};
use brulion_reminders::*;
use brulion_vault::{LocalStore, MemFs, VaultFs};
use common::{new_index, warsaw};
use jiff::ZonedDateTime;
use jiff::civil::{Date, DateTime, Time};

const F: char = '\u{1f}';
const R: char = '\u{1e}';
const I: char = '\u{1d}';
const J: char = '\u{1c}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn parse_time(s: &str) -> ZonedDateTime {
    let dt: DateTime = s.parse().expect("time");
    local(dt, &warsaw()).expect("local")
}

fn parse_day(s: &str) -> Date {
    s.parse().expect("day")
}

fn locale_of(s: &str) -> UiLocale {
    match s {
        "1" => UiLocale::English,
        "2" => UiLocale::German,
        _ => UiLocale::Polish,
    }
}

fn stamp_of(t: Option<&ZonedDateTime>) -> String {
    t.map_or("-".to_owned(), |t| {
        format!("{}@{}", format_stamp(t), t.timestamp().as_millisecond())
    })
}

fn dump_n(n: &ScheduledNotification) -> String {
    [
        stamp_of(Some(&n.at)),
        n.id.clone(),
        n.native_id.to_string(),
        n.title.clone(),
        n.body.clone(),
        u8::from(n.alarm).to_string(),
        n.ring_minutes.to_string(),
        n.path.clone(),
        n.line.to_string(),
        n.task_line.map_or(-1, |l| l as i64).to_string(),
    ]
    .join(&J.to_string())
}

fn dump_list(list: &[ScheduledNotification]) -> String {
    list.iter()
        .map(dump_n)
        .collect::<Vec<_>>()
        .join(&I.to_string())
}

fn time_of(t: Option<Time>) -> String {
    t.map_or("-".to_owned(), |t| {
        format!("{:02}:{:02}", t.hour(), t.minute())
    })
}

fn status(s: Option<TaskStatus>) -> String {
    s.map_or("-".to_owned(), |s| (s as i32).to_string())
}

fn kind_number(k: CalendarKind) -> i32 {
    match k {
        CalendarKind::Journal => 0,
        CalendarKind::Due => 1,
        CalendarKind::Scheduled => 2,
        CalendarKind::Start => 3,
        CalendarKind::Reminder => 4,
        CalendarKind::Done => 5,
    }
}

fn priority_number(p: Priority) -> i32 {
    p as i32
}

fn dump_item(i: &CalendarItem) -> String {
    [
        brulion_dates::iso_date(i.date),
        time_of(i.time),
        kind_number(i.kind).to_string(),
        i.title.to_string(),
        i.path.to_string(),
        i.line.to_string(),
        status(i.status),
        u8::from(i.recurring).to_string(),
        u8::from(i.alarm).to_string(),
        i.written.map_or("-".to_owned(), |w| w.to_string()),
        i.rule.clone(),
        priority_number(i.priority).to_string(),
    ]
    .join(&J.to_string())
}

fn dump_entry(e: &DayPlanEntry) -> String {
    let flags: String = [e.due, e.scheduled, e.reminder, e.alarm, e.recurring]
        .iter()
        .map(|b| if *b { '1' } else { '0' })
        .collect();
    [
        time_of(e.time),
        e.title.clone(),
        e.path.to_string(),
        e.line.to_string(),
        status(e.status),
        flags,
    ]
    .join(&J.to_string())
}

struct Sink {
    native: bool,
    scheduled: Vec<String>,
    shown: Vec<String>,
}

impl NotificationSink for Sink {
    fn fires_when_closed(&self) -> bool {
        self.native
    }

    fn schedule(&mut self, list: &[ScheduledNotification]) {
        self.scheduled.push(dump_list(list));
    }

    fn show_now(&mut self, n: &ScheduledNotification) {
        self.shown.push(dump_n(n));
    }
}

fn json(v: &Value) -> String {
    match v {
        Value::Undefined => "-".to_owned(),
        Value::Object(_) | Value::Array(_) => to_json(v, JsonFormat::Compact),
        other => other.to_qstring(),
    }
}

fn run_scheduler(index: &mut brulion_index::VaultIndex, native: bool, script: &str) -> String {
    let mut sink = Sink {
        native,
        scheduled: Vec::new(),
        shown: Vec::new(),
    };
    let fs: Arc<dyn VaultFs> = Arc::new(MemFs::new());
    let mut store = LocalStore::new(fs, "");
    let now = Rc::new(RefCell::new(parse_time("2026-10-14T08:00:00")));
    let clock = now.clone();
    let mut s = ReminderScheduler::new(Box::new(move || clock.borrow().clone()), warsaw());
    let (mut fired, mut missed_changed, mut upcoming_changed) = (Vec::new(), 0, 0);
    let mut nexts = Vec::new();
    let mut take = |s: &mut ReminderScheduler| {
        for e in s.take_events() {
            match e {
                SchedulerEvent::Fired(n) => fired.push(n.id),
                SchedulerEvent::MissedChanged => missed_changed += 1,
                SchedulerEvent::UpcomingChanged => upcoming_changed += 1,
            }
        }
    };
    for step in script.split(I).filter(|s| !s.is_empty()) {
        let c = step.chars().next().expect("step");
        let arg = &step[c.len_utf8()..];
        match c {
            't' => *now.borrow_mut() = parse_time(arg),
            'e' => {
                let (p, content) = arg.split_once(J).expect("edit");
                index.update(p, content);
                s.schedule_refresh();
            }
            'o' => {
                index.remove(arg);
                s.schedule_refresh();
            }
            _ => {
                let mut e = SchedulerEnv {
                    index: Some(index),
                    sink: &mut sink,
                    store: Some(&mut store),
                };
                match c {
                    's' => s.start(&mut e),
                    'x' => s.stop(&mut e),
                    'r' => s.refresh(&mut e),
                    'c' => s.check_now(&mut e),
                    'h' => s.set_horizon_days(&mut e, arg.parse().expect("n")),
                    'm' => s.set_max_scheduled(&mut e, arg.parse().expect("n")),
                    'a' => s.set_alarm_ring_minutes(&mut e, arg.parse().expect("n")),
                    'l' => s.set_locale(&mut e, locale_of(arg)),
                    'd' => {
                        if let Some(id) = s.missed().first().map(|n| n.id.clone()) {
                            s.dismiss_missed(&mut e, &id);
                        }
                    }
                    'q' => s.clear_missed(&mut e),
                    other => panic!("unknown step {other}"),
                }
            }
        }
        take(&mut s);
        nexts.push(stamp_of(s.next_fire_time()));
    }
    s.stop(&mut SchedulerEnv {
        index: Some(index),
        sink: &mut sink,
        store: Some(&mut store),
    });
    take(&mut s);
    [
        sink.scheduled.join("\n"),
        sink.shown.join(&I.to_string()),
        dump_list(s.missed()),
        dump_list(s.upcoming()),
        s.dropped_count().to_string(),
        nexts.join(&I.to_string()),
        fired.join(&I.to_string()),
        format!("{missed_changed}/{upcoming_changed}"),
        json(&store.get("reminders/lastSeen")),
        json(&store.get("reminders/handled")),
        json(&store.get("reminders/missed")),
    ]
    .join(&F.to_string())
}

fn session(script: &str) -> String {
    let mut index = new_index();
    let mut out = Vec::new();
    for record in script.split(R) {
        let f: Vec<&str> = record.split(F).collect();
        match f[0] {
            "N" => index.update(f[1], f[2]),
            "X" => index.remove(f[1]),
            "U" => {
                let up = upcoming_notifications(
                    &index,
                    &parse_time(f[1]),
                    f[2].parse().expect("horizon"),
                    f[3].parse().expect("max"),
                    locale_of(f[4]),
                );
                out.push(format!("{}{F}{}", dump_list(&up.notifications), up.dropped));
            }
            "B" => out.push(dump_list(&notifications_between(
                &index,
                &parse_time(f[1]),
                &parse_time(f[2]),
                locale_of(f[3]),
            ))),
            "C" => {
                let items = calendar_items(&index, parse_day(f[1]), parse_day(f[2]));
                out.push(
                    items
                        .iter()
                        .map(dump_item)
                        .collect::<Vec<_>>()
                        .join(&I.to_string()),
                );
            }
            "D" => {
                let items = calendar_items(&index, parse_day(f[1]), parse_day(f[2]));
                let plan = day_plan(&items, parse_day(f[3]));
                out.push(
                    plan.iter()
                        .map(dump_entry)
                        .collect::<Vec<_>>()
                        .join(&I.to_string()),
                );
            }
            "Z" => out.push(snooze_reminder(
                f[1],
                f[2].parse().expect("line"),
                &parse_time(f[3]),
                &warsaw(),
            )),
            "P" => out.push(plain_text(f[1], Some(&index))),
            "K" => out.push(run_scheduler(&mut index, f[1] == "1", f[2])),
            other => panic!("unknown record {other}"),
        }
    }
    out.join(&R.to_string())
}

#[test]
fn matches_the_cpp_module() {
    let bytes = match std::env::var_os("BRULION_REMINDERS_ORACLE_FILE") {
        Some(path) => std::fs::read(path).expect("fixture file"),
        None => include_bytes!("qt_oracle.txt.gz").to_vec(),
    };
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..])
        .read_to_string(&mut text)
        .expect("fixture");
    let verbose = std::env::var_os("BRULION_REMINDERS_ORACLE_VERBOSE").is_some();
    let (mut items, mut differing, mut shown) = (0, 0, 0);
    for (n, line) in text.lines().enumerate() {
        let (input, answer) = line.split_once('\t').expect("tab");
        let script = String::from_utf8(unhex(input)).expect("utf-8");
        let expected = String::from_utf8(unhex(answer)).expect("utf-8");
        let got = session(&script);
        let asked: Vec<&str> = script
            .split(R)
            .filter(|r| !r.starts_with("N\u{1f}") && !r.starts_with("X\u{1f}"))
            .collect();
        let (e, g): (Vec<&str>, Vec<&str>) = (expected.split(R).collect(), got.split(R).collect());
        assert_eq!(e.len(), g.len(), "session {n}: items");
        for (i, (x, y)) in e.iter().zip(g.iter()).enumerate() {
            items += 1;
            if x != y {
                differing += 1;
                if verbose || shown < 4 {
                    shown += 1;
                    let at = x
                        .char_indices()
                        .zip(y.chars())
                        .find(|((_, a), b)| a != b)
                        .map_or(x.len().min(y.len()), |((k, _), _)| k);
                    let from = x[..at].char_indices().rev().nth(80).map_or(0, |(k, _)| k);
                    eprintln!(
                        "session {n} item {i}: {:?}\n  C++:  …{:?}\n  Rust: …{:?}",
                        asked
                            .get(i)
                            .map(|a| a.chars().take(300).collect::<String>()),
                        x[from..].chars().take(240).collect::<String>(),
                        y.get(from..)
                            .unwrap_or("")
                            .chars()
                            .take(240)
                            .collect::<String>()
                    );
                }
            }
        }
    }
    eprintln!("{items} items, {differing} differing");
    assert_eq!(differing, 0);
}
