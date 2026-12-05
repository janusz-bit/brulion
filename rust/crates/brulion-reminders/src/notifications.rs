//! Notifications for reminders (`notifications.h`, docs/SYNTAX.md §6-7): the notification record,
//! the sink the platform implements and the reminder occurrences to schedule.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use brulion_dates::{DateSpec, UiLocale, format_human};
use brulion_index::notecache::{NoteCache, NoteCacheSync};
use brulion_index::{ReminderRef, VaultIndex};
use brulion_markdown::ParsedNote;
use jiff::ZonedDateTime;
use jiff::civil::{Date, Time};

use crate::support::*;

/// Longest title (in UTF-16 code units, "…" included).
pub const MAX_TITLE_LENGTH: usize = 120;
/// Default ring time of alarms before they turn into a missed-alarm notification.
pub const DEFAULT_RING_MINUTES: i32 = 10;

/// One notification to show at a local wall-clock time: one occurrence of a reminder.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledNotification {
    /// Stable id: [`notification_id`] (path, local time, text).
    pub id: String,
    /// Positive 31-bit id for native APIs, unique within one batch ([`assign_native_ids`]); 0
    /// until assigned.
    pub native_id: i32,
    /// Plain text of the reminder's block (at most [`MAX_TITLE_LENGTH`]); else the page title.
    pub title: String,
    /// Page title, plus the due date of the reminder's task ("Dom · termin: dziś 17:00").
    pub body: String,
    /// Local wall-clock time (its zone the local one), seconds 0. Equality compares the instant,
    /// as `QDateTime` does.
    pub at: ZonedDateTime,
    /// `⏰!`: loud, stays until dismissed.
    pub alarm: bool,
    /// Alarms: minutes to ring before turning into a missed-alarm notification (1–60).
    pub ring_minutes: i32,
    pub path: String,
    /// 0-based line of the reminder token.
    pub line: usize,
    /// 0-based first line of the open task the reminder belongs to (`None`: not on a task; the
    /// C++'s -1).
    pub task_line: Option<usize>,
    /// The notebook the occurrence belongs to (an opaque id stamped by the app); empty here.
    pub vault: String,
}

impl ScheduledNotification {
    /// A notification at `at` with the defaults of the C++ struct.
    pub fn new(id: impl Into<String>, at: ZonedDateTime) -> Self {
        ScheduledNotification {
            id: id.into(),
            native_id: 0,
            title: String::new(),
            body: String::new(),
            at,
            alarm: false,
            ring_minutes: DEFAULT_RING_MINUTES,
            path: String::new(),
            line: 0,
            task_line: None,
            vault: String::new(),
        }
    }
}

/// Where notifications go: implemented by the platform layer and by fakes in tests.
pub trait NotificationSink {
    /// True when scheduled notifications fire by themselves, also while the app is closed.
    fn fires_when_closed(&self) -> bool;
    /// Replace the whole set of pending notifications (sorted by time); empty cancels all.
    fn schedule(&mut self, notifications: &[ScheduledNotification]);
    /// Show a notification immediately.
    fn show_now(&mut self, notification: &ScheduledNotification);
}

/// " · termin: dziś 17:00" / " · due today 17:00".
fn due_info(due: &DateSpec, locale: UiLocale, day: Date) -> String {
    let when = format_human(due, locale, Some(day));
    if when.is_empty() {
        return String::new();
    }
    let lead = if locale == UiLocale::Polish {
        " · termin: "
    } else {
        " · due "
    };
    format!("{lead}{when}")
}

/// `HH:mm` of a time.
fn hh_mm(t: Time) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// [`notification_id`] with the text already hashed.
fn id_of(path: &str, at: &ZonedDateTime, text_hash: &str) -> String {
    let key = format!(
        "{path}|{}T{}|{text_hash}",
        brulion_dates::iso_date(at.date()),
        hh_mm(at.time())
    );
    brulion_text::fnv1a64_hex(key.as_bytes())
}

/// Stable id of a reminder occurrence: FNV-1a 64 of "path|yyyy-MM-ddTHH:mm|contentHash(text)"
/// (`at` in the local zone `tz`).
pub fn notification_id(
    path: &str,
    at: &ZonedDateTime,
    text: &str,
    tz: &jiff::tz::TimeZone,
) -> String {
    id_of(
        path,
        &at.with_time_zone(tz.clone()),
        &brulion_text::content_hash(text),
    )
}

/// The preferred native id of a notification id: its FNV-1a 64 hash reduced to 1…2^31-1.
pub fn native_id_for(id: &str) -> i32 {
    let value = (brulion_text::fnv1a64(id.as_bytes()) & 0x7FFF_FFFF) as i32;
    if value == 0 { 1 } else { value }
}

/// Give every notification a native id unique within `notifications` (linear probing).
pub fn assign_native_ids(notifications: &mut [ScheduledNotification]) {
    let mut used = HashSet::with_capacity(notifications.len());
    for n in notifications {
        n.native_id = probe_native_id(native_id_for(&n.id), &used);
        used.insert(n.native_id);
    }
}

/// `extra` joined to `list`: sorted by time (stable), at most `max` kept (`None`: all; the
/// number left out is added to `dropped`), native ids assigned again. Unchanged when `extra` is
/// empty.
pub fn merge_notifications(
    list: &mut Vec<ScheduledNotification>,
    extra: &[ScheduledNotification],
    max: Option<usize>,
    dropped: &mut usize,
) {
    if extra.is_empty() {
        return;
    }
    list.extend_from_slice(extra);
    list.sort_by_key(|n| n.at.timestamp());
    if let Some(max) = max
        && list.len() > max
    {
        *dropped += list.len() - max;
        list.truncate(max);
    }
    assign_native_ids(list);
}

/// A notification that tells nothing of the note: "Reminder" ("Alarm"; "Przypomnienie" in
/// Polish — and in German, as the C++ does), body "Brulion".
pub fn without_note_text(n: &ScheduledNotification, locale: UiLocale) -> ScheduledNotification {
    let mut out = n.clone();
    out.title = if n.alarm {
        "Alarm".to_owned()
    } else if locale == UiLocale::English {
        "Reminder".to_owned()
    } else {
        "Przypomnienie".to_owned()
    };
    out.body = "Brulion".to_owned();
    out
}

/// What the reminders of one block share (computed once per block).
struct BlockInfo<'a> {
    index: &'a VaultIndex,
    path: Arc<str>,
    block: usize,
    src: ReminderSource,
    text_hash: Option<String>,
    title: Option<String>,
}

impl<'a> BlockInfo<'a> {
    fn new(index: &'a VaultIndex, note: Option<&ParsedNote>, r: &ReminderRef) -> Self {
        let note = note.or_else(|| index.note(&r.path));
        BlockInfo {
            index,
            path: r.path.clone(),
            block: r.block,
            src: source_of(note, r),
            text_hash: None,
            title: None,
        }
    }

    fn is_for(&self, r: &ReminderRef) -> bool {
        r.block == self.block && r.path == self.path
    }

    fn text_hash(&mut self) -> &str {
        self.text_hash
            .get_or_insert_with(|| brulion_text::content_hash(&self.src.text))
    }

    fn title(&mut self) -> &str {
        if self.title.is_none() {
            let plain = plain_text(&self.src.text, Some(self.index));
            let t = if plain.is_empty() {
                &self.src.page_title
            } else {
                &plain
            };
            self.title = Some(elide(t, MAX_TITLE_LENGTH));
        }
        self.title.as_deref().unwrap_or_default()
    }
}

/// The occurrences of one note's `refs` within [from, to], merged by id, unsorted. Returns
/// whether a series gave [`MAX_OCCURRENCES`] dates.
fn collect_refs(
    index: &VaultIndex,
    note: Option<&ParsedNote>,
    refs: &[ReminderRef],
    from: &ZonedDateTime,
    to: &ZonedDateTime,
    locale: UiLocale,
    out: &mut Vec<ScheduledNotification>,
) -> bool {
    let tz = from.time_zone().clone();
    let mut capped = false;
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut block: Option<BlockInfo<'_>> = None;
    for r in refs {
        if !block.as_ref().is_some_and(|b| b.is_for(r)) {
            block = Some(BlockInfo::new(index, note, r));
        }
        let Some(info) = block.as_mut() else { continue };
        if is_closed_opt(&info.src.task) {
            continue;
        }
        let specs = reminder_dates(r, true, from.date(), to.date());
        if specs.len() >= MAX_OCCURRENCES {
            capped = true;
        }
        for spec in &specs {
            let Some(at) = spec_local(spec, &tz) else {
                continue;
            };
            if at < *from || at > *to {
                continue;
            }
            let id = id_of(&r.path, &at, info.text_hash());
            if let Some(&i) = by_id.get(&id) {
                out[i].alarm |= r.reminder.alarm;
                continue;
            }
            let mut n = ScheduledNotification::new(id.clone(), at.clone());
            n.title = info.title().to_owned();
            n.body = info.src.page_title.clone();
            if let Some(task) = &info.src.task
                && let Some(due) = &task.due
            {
                n.body += &due_info(due, locale, at.date());
            }
            n.alarm = r.reminder.alarm;
            n.path = r.path.to_string();
            n.line = r.reminder.line;
            n.task_line = info.src.task.as_ref().map(|t| t.line);
            by_id.insert(id, out.len());
            out.push(n);
        }
    }
    capped
}

/// [`collect_refs`] of one note.
fn collect_note(
    index: &VaultIndex,
    path: &Arc<str>,
    note: &ParsedNote,
    from: &ZonedDateTime,
    to: &ZonedDateTime,
    locale: UiLocale,
    out: &mut Vec<ScheduledNotification>,
) -> bool {
    let refs = reminders_of(path, note, from.date(), to.date());
    !refs.is_empty() && collect_refs(index, Some(note), &refs, from, to, locale, out)
}

/// The local time zone as part of the kept days' key: its name and its offsets at both ends.
fn zone_key(day_start: &ZonedDateTime, day_end: &ZonedDateTime) -> String {
    format!(
        "{}|{}|{}",
        day_start.time_zone().iana_name().unwrap_or_default(),
        day_start.offset().seconds(),
        day_end.offset().seconds()
    )
}

/// The occurrences of one note for the kept days.
#[derive(Debug, Clone, Default)]
struct NoteOccurrences {
    list: Vec<ScheduledNotification>,
    /// A series was cut at [`MAX_OCCURRENCES`]: requests compute the note directly.
    capped: bool,
}

/// The reminder occurrences of a window of whole local days kept per note across index changes
/// (`NotificationCache`); [`notifications_between`] and [`upcoming_notifications`] are one
/// without days. The local zone is the index's ([`VaultIndex::time_zone`]).
#[derive(Debug, Default)]
pub struct NotificationCache {
    days: Option<(Date, Date)>,
    notes: NoteCache<NoteOccurrences>,
    last_sync: NoteCacheSync,
    computed: usize,
}

/// What [`NotificationCache::upcoming`] gives: the notifications and how many `max` left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Upcoming {
    pub notifications: Vec<ScheduledNotification>,
    pub dropped: usize,
}

impl NotificationCache {
    pub fn new() -> Self {
        NotificationCache::default()
    }

    /// Keep the occurrences of the local days [first, last] (inclusive).
    pub fn set_days(&mut self, first: Date, last: Date) {
        self.days = Some((first, last));
    }

    pub fn first_day(&self) -> Option<Date> {
        self.days.map(|d| d.0)
    }

    pub fn last_day(&self) -> Option<Date> {
        self.days.map(|d| d.1)
    }

    /// What the last request synced (nothing when computed directly).
    pub fn last_sync(&self) -> &NoteCacheSync {
        &self.last_sync
    }

    /// How many notes were computed for the kept days so far (tests).
    pub fn computed_notes(&self) -> usize {
        self.computed
    }

    /// Forget the kept occurrences (the days stay).
    pub fn clear(&mut self) {
        self.notes.clear();
        self.last_sync = NoteCacheSync::default();
    }

    /// The occurrences within [from, to] (local) in time order, at most `max`, and how many
    /// there are.
    fn occurrences(
        &mut self,
        index: &VaultIndex,
        from: &ZonedDateTime,
        to: &ZonedDateTime,
        locale: UiLocale,
        max: Option<usize>,
    ) -> (Vec<ScheduledNotification>, usize) {
        let mut direct: Vec<ScheduledNotification> = Vec::new();
        let mut timed: Vec<(i64, &ScheduledNotification)> = Vec::new();
        let kept = self
            .days
            .filter(|(first, last)| first <= last && from.date() >= *first && to.date() <= *last);
        let tz = from.time_zone().clone();
        match kept {
            None => {
                self.last_sync = NoteCacheSync::default();
                for_each_note_reminders(index, from.date(), to.date(), &mut |_, refs| {
                    collect_refs(index, None, refs, from, to, locale, &mut direct);
                });
            }
            Some((first, last)) => {
                let day_start = local(first.to_datetime(Time::midnight()), &tz);
                let day_end = local(
                    last.to_datetime(Time::constant(23, 59, 59, 999_000_000)),
                    &tz,
                );
                let (Some(day_start), Some(day_end)) = (day_start, day_end) else {
                    return (Vec::new(), 0);
                };
                let key = format!(
                    "{}|{}|{}|{}",
                    brulion_dates::iso_date(first),
                    brulion_dates::iso_date(last),
                    locale as i32,
                    zone_key(&day_start, &day_end)
                );
                let computed = &mut self.computed;
                let mut compute = |path: &str, note: &ParsedNote| {
                    *computed += 1;
                    let mut o = NoteOccurrences::default();
                    let path: Arc<str> = Arc::from(path);
                    o.capped = collect_note(
                        index,
                        &path,
                        note,
                        &day_start,
                        &day_end,
                        locale,
                        &mut o.list,
                    );
                    o
                };
                let keep = |o: &NoteOccurrences| !o.list.is_empty() || o.capped;
                let mut filled = 0usize;
                let mut fill =
                    |values: &mut std::collections::BTreeMap<Arc<str>, NoteOccurrences>| {
                        for_each_note_reminders(index, first, last, &mut |path, refs| {
                            let mut o = NoteOccurrences::default();
                            o.capped = collect_refs(
                                index,
                                None,
                                refs,
                                &day_start,
                                &day_end,
                                locale,
                                &mut o.list,
                            );
                            if !o.list.is_empty() || o.capped {
                                values.insert(path.clone(), o);
                            }
                        });
                        filled += index.paths().len();
                    };
                self.last_sync =
                    self.notes
                        .sync(index, &key, false, &mut compute, &keep, Some(&mut fill));
                self.computed += filled;
                let (from_ms, to_ms) = (ms(from), ms(to));
                for (path, o) in self.notes.values() {
                    if o.capped {
                        if let Some(note) = index.note(path) {
                            collect_note(index, path, note, from, to, locale, &mut direct);
                        }
                        continue;
                    }
                    for n in &o.list {
                        let t = ms(&n.at);
                        if t >= from_ms && t <= to_ms {
                            timed.push((t, n));
                        }
                    }
                }
            }
        }
        timed.extend(direct.iter().map(|n| (ms(&n.at), n)));
        let total = timed.len();
        let keep = max.map_or(total, |m| m.min(total));
        let earlier = |a: &(i64, &ScheduledNotification), b: &(i64, &ScheduledNotification)| {
            a.0.cmp(&b.0).then_with(|| utf16_cmp(&a.1.id, &b.1.id))
        };
        if keep < total {
            timed.select_nth_unstable_by(keep, earlier);
            timed.truncate(keep);
        }
        timed.sort_by(earlier);
        (timed.into_iter().map(|(_, n)| n.clone()).collect(), total)
    }

    /// [`notifications_between`] through the kept days.
    pub fn between(
        &mut self,
        index: &VaultIndex,
        from: &ZonedDateTime,
        to: &ZonedDateTime,
        locale: UiLocale,
    ) -> Vec<ScheduledNotification> {
        if from > to {
            return Vec::new();
        }
        let tz = index.time_zone();
        let (mut out, _) = self.occurrences(
            index,
            &from.with_time_zone(tz.clone()),
            &to.with_time_zone(tz.clone()),
            locale,
            None,
        );
        assign_native_ids(&mut out);
        out
    }

    /// [`upcoming_notifications`] through the kept days.
    pub fn upcoming(
        &mut self,
        index: &VaultIndex,
        now: &ZonedDateTime,
        horizon_days: i32,
        max: i32,
        locale: UiLocale,
    ) -> Upcoming {
        // Days of the horizon are local calendar days (also across a DST change).
        let local_now = now.with_time_zone(index.time_zone().clone());
        let (Some(from), Some(to)) = (
            add_secs(&local_now, -60),
            add_local_days(
                &local_now,
                i64::from(horizon_days.clamp(0, MAX_HORIZON_DAYS)),
            ),
        ) else {
            return Upcoming::default();
        };
        let (mut notifications, total) =
            self.occurrences(index, &from, &to, locale, Some(max.max(0) as usize));
        assign_native_ids(&mut notifications);
        Upcoming {
            dropped: total - notifications.len(),
            notifications,
        }
    }
}

fn ms(t: &ZonedDateTime) -> i64 {
    t.timestamp().as_millisecond()
}

/// `QString`'s order (UTF-16 code units); ids are hex, so this is byte order.
fn utf16_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    brulion_util::strings::utf16_cmp(a, b)
}

/// All reminder occurrences of the vault within [from, to] (inclusive), sorted by time then id,
/// native ids assigned.
pub fn notifications_between(
    index: &VaultIndex,
    from: &ZonedDateTime,
    to: &ZonedDateTime,
    locale: UiLocale,
) -> Vec<ScheduledNotification> {
    NotificationCache::new().between(index, from, to, locale)
}

/// The notifications to schedule at `now` (see `notifications.h`'s `upcomingNotifications`).
pub fn upcoming_notifications(
    index: &VaultIndex,
    now: &ZonedDateTime,
    horizon_days: i32,
    max: i32,
    locale: UiLocale,
) -> Upcoming {
    NotificationCache::new().upcoming(index, now, horizon_days, max, locale)
}
