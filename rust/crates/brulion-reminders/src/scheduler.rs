//! The reminder scheduler's logic (`scheduler.h`) without its timers (R7): what goes to the sink,
//! what fires when, what was missed, and its state in the [`LocalStore`]. The host owns the
//! timers the C++ `ReminderScheduler` keeps as `QTimer`s and calls in:
//!
//! | C++ timer | the host |
//! |---|---|
//! | the debounce after `VaultIndex::changed` (500 ms) | [`ReminderScheduler::schedule_refresh`] on a change, then [`ReminderScheduler::refresh`] once [`ReminderScheduler::refresh_pending`] has waited [`DEFAULT_DEBOUNCE_MS`] |
//! | the hourly re-plan | [`ReminderScheduler::refresh`] every [`REPLAN_INTERVAL_MS`] while running |
//! | the precise fire timer | [`ReminderScheduler::check_now`] at [`ReminderScheduler::next_fire_time`] |
//! | the 30 s heartbeat (in-app sinks) | [`ReminderScheduler::heartbeat`] every [`DEFAULT_HEARTBEAT_MS`] while [`ReminderScheduler::heartbeat_wanted`], with the monotonic time since the previous beat (or start) |
//!
//! The clock is injected (it gives "now"; any zone — the scheduler reads it in its local zone).
//! Signals are events taken with [`ReminderScheduler::take_events`] after a call: unlike a Qt slot
//! connected to `fired()`, a host cannot stop the scheduler in the middle of a batch of due
//! reminders (the C++'s `stopFromFiredSlot`); it stops after it. The index, sink and store come
//! with every call ([`SchedulerEnv`]); a missing index is the C++'s destroyed one (`QPointer`).

use std::collections::{HashMap, HashSet};

use brulion_dates::UiLocale;
use brulion_index::VaultIndex;
use brulion_qtjson::{Object, Value};
use brulion_vault::localstore::LocalStore;
use jiff::ZonedDateTime;
use jiff::civil::Time;
use jiff::tz::TimeZone;

use crate::notifications::*;
use crate::support::*;

pub const DEFAULT_HORIZON_DAYS: i32 = 14;
pub const DEFAULT_MAX_SCHEDULED: i32 = 64;
pub const DEFAULT_DEBOUNCE_MS: i32 = 500;
pub const DEFAULT_HEARTBEAT_MS: i32 = 30 * 1000;
pub const REPLAN_INTERVAL_MS: i32 = 60 * 60 * 1000;
/// In-app timers are armed only for reminders within this window.
pub const TIMER_WINDOW_HOURS: i64 = 24;
/// Reminders shown later than this are recorded as missed instead.
pub const LATE_LIMIT_HOURS: i64 = 6;
/// Handled ids, missed entries and the catch-up look-back are kept this long.
pub const HISTORY_DAYS: i64 = 7;
/// Wall-clock vs monotonic drift that counts as a clock jump.
pub const CLOCK_JUMP_TOLERANCE_MS: i64 = 60 * 1000;
/// Most entries kept in missed() (the oldest are dropped).
pub const MAX_MISSED: usize = 100;
/// Most handled ids kept (the oldest are dropped first).
pub const MAX_HANDLED: usize = 5000;

const KEY_LAST_SEEN: &str = "reminders/lastSeen";
const KEY_HANDLED: &str = "reminders/handled";
const KEY_MISSED: &str = "reminders/missed";
/// lastSeen is written at most this often while running (and always by stop()).
const LAST_SEEN_SAVE_SECS: i64 = 5 * 60;
const MAX_SCHEDULED_LIMIT: i32 = 1000;

/// The wall clock: "now" in any zone.
pub type Clock = Box<dyn Fn() -> ZonedDateTime>;
/// Notifications from outside the notes (the VALARMs of calendar events) within [from, to].
pub type ExtraSource = Box<dyn FnMut(&ZonedDateTime, &ZonedDateTime) -> Vec<ScheduledNotification>>;

/// What a call works with: the index (`None`: gone), the sink and the store (`None`: the state
/// is kept in memory only).
pub struct SchedulerEnv<'a> {
    pub index: Option<&'a VaultIndex>,
    pub sink: &'a mut dyn NotificationSink,
    pub store: Option<&'a mut LocalStore>,
}

/// The C++'s signals.
#[derive(Debug, Clone, PartialEq)]
pub enum SchedulerEvent {
    /// A reminder was shown in-app with [`NotificationSink::show_now`].
    Fired(ScheduledNotification),
    /// [`ReminderScheduler::missed`] changed.
    MissedChanged,
    /// [`ReminderScheduler::upcoming`] changed (a new set was handed to the sink).
    UpcomingChanged,
}

fn to_json(n: &ScheduledNotification) -> Value {
    let mut o = Object::new();
    o.insert("id", n.id.as_str());
    o.insert("title", n.title.as_str());
    o.insert("body", n.body.as_str());
    o.insert("at", format_stamp(&n.at));
    o.insert("alarm", n.alarm);
    o.insert("path", n.path.as_str());
    o.insert("line", i64::try_from(n.line).unwrap_or(i64::MAX));
    if let Some(t) = n.task_line {
        o.insert("taskLine", i64::try_from(t).unwrap_or(i64::MAX));
    }
    Value::Object(o)
}

fn from_json(o: &Value, tz: &TimeZone) -> Option<ScheduledNotification> {
    let id = o.get("id").to_qstring();
    let at = parse_stamp(&o.get("at").to_qstring(), tz)?;
    if id.is_empty() {
        return None;
    }
    let mut n = ScheduledNotification::new(id, at);
    n.title = o.get("title").to_qstring();
    n.body = o.get("body").to_qstring();
    n.alarm = o.get("alarm").to_bool();
    n.path = o.get("path").to_qstring();
    n.line = o.get("line").to_int().max(0) as usize;
    let task_line = o.get("taskLine").to_int_or(-1);
    n.task_line = usize::try_from(task_line).ok();
    Some(n)
}

fn by_time(list: &mut [ScheduledNotification]) {
    list.sort_by_key(|n| n.at.timestamp());
}

/// Schedules the reminders of a vault on a sink (see the module comment and `scheduler.h`).
pub struct ReminderScheduler {
    clock: Clock,
    tz: TimeZone,
    horizon_days: i32,
    max_scheduled: i32,
    ring_minutes: i32,
    locale: UiLocale,
    debounce_ms: i32,
    heartbeat_ms: i32,
    running: bool,
    in_app: bool,
    force_schedule: bool,
    refresh_pending: bool,
    beat_wall: Option<ZonedDateTime>,
    occurrences: NotificationCache,
    upcoming: Vec<ScheduledNotification>,
    dropped: usize,
    next_fire: Option<ZonedDateTime>,
    last_seen: Option<ZonedDateTime>,
    last_seen_saved: Option<ZonedDateTime>,
    /// id → when it was fired or marked missed.
    handled: HashMap<String, ZonedDateTime>,
    missed: Vec<ScheduledNotification>,
    extra: Option<ExtraSource>,
    events: Vec<SchedulerEvent>,
}

impl ReminderScheduler {
    /// A stopped scheduler reading `clock`, its local zone `tz` (the index's).
    pub fn new(clock: Clock, tz: TimeZone) -> Self {
        ReminderScheduler {
            clock,
            tz,
            horizon_days: DEFAULT_HORIZON_DAYS,
            max_scheduled: DEFAULT_MAX_SCHEDULED,
            ring_minutes: DEFAULT_RING_MINUTES,
            locale: UiLocale::Polish,
            debounce_ms: DEFAULT_DEBOUNCE_MS,
            heartbeat_ms: DEFAULT_HEARTBEAT_MS,
            running: false,
            in_app: false,
            force_schedule: false,
            refresh_pending: false,
            beat_wall: None,
            occurrences: NotificationCache::new(),
            upcoming: Vec::new(),
            dropped: 0,
            next_fire: None,
            last_seen: None,
            last_seen_saved: None,
            handled: HashMap::new(),
            missed: Vec::new(),
            extra: None,
            events: Vec::new(),
        }
    }

    fn now(&self) -> ZonedDateTime {
        (self.clock)().with_time_zone(self.tz.clone())
    }

    /// The local zone reminders are read in.
    pub fn time_zone(&self) -> &TimeZone {
        &self.tz
    }

    /// The local zone changed (a laptop that travelled, a changed system setting): reminders are
    /// wall-clock times, so they are read again in `tz` — a note's `⏰ … 09:00` fires at 09:00
    /// there. Set the index's zone ([`VaultIndex::set_time_zone`]) first. Handled ids stay (an
    /// occurrence's id is its local date and time, so the same wall-clock reminder handled in the
    /// old zone does not fire again), missed entries stay (a note's at its wall-clock time in the
    /// new zone, a calendar event's at its instant), the kept occurrences are dropped (an unnamed
    /// zone's rules may differ where its offsets at the kept days' ends do not) and the sink gets
    /// the new set. Wall-clock times the move skipped (the
    /// clocks jumped ahead) are caught up with once. Returns whether the zone changed; equal
    /// zones (same name and rules, see [`TimeZone`]'s `PartialEq`) change nothing.
    pub fn set_time_zone(&mut self, env: &mut SchedulerEnv<'_>, tz: TimeZone) -> bool {
        if tz == self.tz {
            return false;
        }
        let old = std::mem::replace(&mut self.tz, tz);
        let tz = self.tz.clone();
        let rezone = |t: &mut ZonedDateTime| *t = t.with_time_zone(tz.clone());
        if let Some(last) = self.last_seen.as_mut() {
            // The old wall-clock time of the last check, read in the new zone: earlier than the
            // last check when the clocks jumped ahead, so the catch-up covers the skipped times.
            let rewound = local(last.with_time_zone(old.clone()).datetime(), &tz);
            rezone(last);
            if let Some(rewound) = rewound
                && rewound < *last
            {
                *last = rewound;
            }
        }
        if let Some(saved) = self.last_seen_saved.as_mut() {
            rezone(saved);
        }
        if let Some(beat) = self.beat_wall.as_mut() {
            rezone(beat);
        }
        if let Some(next) = self.next_fire.as_mut() {
            rezone(next);
        }
        self.handled.values_mut().for_each(rezone);
        for n in &mut self.missed {
            // A note's reminder is its wall-clock time (as its id): the same in the new zone, so
            // the entry is still found among the note's occurrences. A calendar event's alarm
            // keeps its instant.
            match local(n.at.datetime(), &tz) {
                Some(wall) if !n.path.starts_with("calendar:") => n.at = wall,
                _ => rezone(&mut n.at),
            }
        }
        if !self.missed.is_empty() {
            by_time(&mut self.missed);
            assign_native_ids(&mut self.missed);
            self.save_missed(env);
            self.events.push(SchedulerEvent::MissedChanged);
        }
        self.occurrences.clear();
        self.force_schedule = true;
        if self.running {
            let now = self.now();
            self.refresh_at(env, &now);
        }
        true
    }

    // ---- settings (each refreshes a running scheduler) -----------------------------------------

    /// Days ahead handed to the sink (0–3660, default 14).
    pub fn set_horizon_days(&mut self, env: &mut SchedulerEnv<'_>, days: i32) {
        let days = days.clamp(0, MAX_HORIZON_DAYS);
        if days != self.horizon_days {
            self.horizon_days = days;
            self.refresh(env);
        }
    }

    pub fn horizon_days(&self) -> i32 {
        self.horizon_days
    }

    /// Most notifications handed to the sink (1–1000, default 64).
    pub fn set_max_scheduled(&mut self, env: &mut SchedulerEnv<'_>, max: i32) {
        let max = max.clamp(1, MAX_SCHEDULED_LIMIT);
        if max != self.max_scheduled {
            self.max_scheduled = max;
            self.refresh(env);
        }
    }

    pub fn max_scheduled(&self) -> i32 {
        self.max_scheduled
    }

    /// Ring time of alarms (1–60 minutes, default 10).
    pub fn set_alarm_ring_minutes(&mut self, env: &mut SchedulerEnv<'_>, minutes: i32) {
        let minutes = minutes.clamp(1, 60);
        if minutes != self.ring_minutes {
            self.ring_minutes = minutes;
            self.refresh(env);
        }
    }

    pub fn alarm_ring_minutes(&self) -> i32 {
        self.ring_minutes
    }

    /// Language of notification bodies (default Polish).
    pub fn set_locale(&mut self, env: &mut SchedulerEnv<'_>, locale: UiLocale) {
        if locale != self.locale {
            self.locale = locale;
            self.refresh(env);
        }
    }

    pub fn locale(&self) -> UiLocale {
        self.locale
    }

    /// Notifications from somewhere else than the notes; call [`Self::extra_changed`] when what
    /// it returns changes.
    pub fn set_extra_source(&mut self, source: Option<ExtraSource>) {
        self.extra = source;
        self.schedule_refresh();
    }

    /// The debounce the host waits after [`Self::schedule_refresh`] (default 500 ms).
    pub fn set_debounce_interval(&mut self, msec: i32) {
        self.debounce_ms = msec.max(0);
    }

    pub fn debounce_interval(&self) -> i32 {
        self.debounce_ms
    }

    /// The heartbeat period the host keeps (default 30 s).
    pub fn set_heartbeat_interval(&mut self, msec: i32) {
        self.heartbeat_ms = msec.max(1);
    }

    pub fn heartbeat_interval(&self) -> i32 {
        self.heartbeat_ms
    }

    // ---- state ----------------------------------------------------------------------------------

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// The set last handed to the sink.
    pub fn upcoming(&self) -> &[ScheduledNotification] {
        &self.upcoming
    }

    /// Notifications left out of upcoming() by max_scheduled at the last refresh.
    pub fn dropped_count(&self) -> usize {
        self.dropped
    }

    /// When the host's fire timer calls [`Self::check_now`] next (`None`: not armed).
    pub fn next_fire_time(&self) -> Option<&ZonedDateTime> {
        self.next_fire.as_ref()
    }

    /// A debounced refresh is waiting (the host calls [`Self::refresh`] after the debounce).
    pub fn refresh_pending(&self) -> bool {
        self.refresh_pending
    }

    /// The host keeps the heartbeat running (an in-app sink while running).
    pub fn heartbeat_wanted(&self) -> bool {
        self.running && self.in_app
    }

    /// The occurrences kept between refreshes (tests).
    pub fn occurrence_cache(&self) -> &NotificationCache {
        &self.occurrences
    }

    /// Reminders that were due while the app was not running and too late to show, oldest first.
    pub fn missed(&self) -> &[ScheduledNotification] {
        &self.missed
    }

    /// The signals since the last call.
    pub fn take_events(&mut self) -> Vec<SchedulerEvent> {
        std::mem::take(&mut self.events)
    }

    /// Forget one missed reminder (by id).
    pub fn dismiss_missed(&mut self, env: &mut SchedulerEnv<'_>, id: &str) {
        let before = self.missed.len();
        self.missed.retain(|n| n.id != id);
        if self.missed.len() == before {
            return;
        }
        self.save_missed(env);
        self.events.push(SchedulerEvent::MissedChanged);
    }

    /// Forget every missed reminder.
    pub fn clear_missed(&mut self, env: &mut SchedulerEnv<'_>) {
        if self.missed.is_empty() {
            return;
        }
        self.missed.clear();
        self.save_missed(env);
        self.events.push(SchedulerEvent::MissedChanged);
    }

    // ---- lifecycle ------------------------------------------------------------------------------

    /// Start: hands the upcoming set to the sink and, for in-app sinks, catches up with reminders
    /// due since the app last ran. No-op when running or without an index.
    pub fn start(&mut self, env: &mut SchedulerEnv<'_>) {
        if self.running || env.index.is_none() {
            return;
        }
        self.running = true;
        self.in_app = !env.sink.fires_when_closed();
        let now = self.now();
        self.load_state(env, &now);
        if self.in_app {
            self.beat_wall = Some(now.clone());
        }
        self.force_schedule = true; // the sink may still hold a set from the previous run
        self.refresh_at(env, &now);
    }

    /// Stop; persists the time of the last check. The sink keeps what it was given. (The C++
    /// destructor stops; here the host calls it before dropping the scheduler.)
    pub fn stop(&mut self, env: &mut SchedulerEnv<'_>) {
        if !self.running {
            return;
        }
        self.running = false;
        self.refresh_pending = false;
        self.next_fire = None;
        self.occurrences.clear();
        if self.in_app
            && let Some(last) = self.last_seen.clone()
        {
            self.set_last_seen(env, &last, true);
        }
    }

    /// Recompute now: reschedules the sink, fires due reminders, re-arms the timer.
    pub fn refresh(&mut self, env: &mut SchedulerEnv<'_>) {
        if self.running {
            let now = self.now();
            self.refresh_at(env, &now);
        }
    }

    /// Fire reminders that are due now (the fire timer; also on resume from sleep).
    pub fn check_now(&mut self, env: &mut SchedulerEnv<'_>) {
        if !self.running || !self.in_app {
            return;
        }
        let now = self.now();
        self.process_due(env, &now);
        self.arm_timer(env, &now);
    }

    /// Hand the set to the sink at the next (debounced) refresh even when unchanged.
    pub fn resend_soon(&mut self) {
        if !self.running {
            return;
        }
        self.force_schedule = true;
        self.schedule_refresh();
    }

    /// The extra source's notifications changed: refresh (debounced).
    pub fn extra_changed(&mut self) {
        self.schedule_refresh();
    }

    /// The index changed (or something else wants a refresh): the host refreshes after the
    /// debounce. No-op while stopped.
    pub fn schedule_refresh(&mut self) {
        if self.running {
            self.refresh_pending = true;
        }
    }

    /// The heartbeat: `monotonic_ms` is the monotonic time since the previous beat (or start).
    /// Fires due reminders; a drift between it and the wall clock over a minute (suspend, clock
    /// or zone change) refreshes.
    pub fn heartbeat(&mut self, env: &mut SchedulerEnv<'_>, monotonic_ms: i64) {
        if !self.running {
            return;
        }
        let now = self.now();
        let wall = self.beat_wall.as_ref().map_or(0, |b| {
            now.timestamp().as_millisecond() - b.timestamp().as_millisecond()
        });
        self.beat_wall = Some(now.clone());
        if (wall - monotonic_ms).abs() > CLOCK_JUMP_TOLERANCE_MS {
            self.refresh_at(env, &now);
            return;
        }
        self.process_due(env, &now);
        if self.next_fire.as_ref().is_some_and(|f| *f <= now) {
            self.arm_timer(env, &now);
        }
    }

    // ---- the work -------------------------------------------------------------------------------

    /// The notes' occurrences within [from, to] and the extra source's, in time order.
    fn between(
        &mut self,
        index: &VaultIndex,
        from: &ZonedDateTime,
        to: &ZonedDateTime,
    ) -> Vec<ScheduledNotification> {
        let mut list = self.occurrences.between(index, from, to, self.locale);
        let Some(extra) = self.extra.as_mut() else {
            return list;
        };
        let more = extra(from, to);
        merge_notifications(&mut list, &more, None, &mut 0);
        list
    }

    /// The days the occurrence cache keeps for `now`.
    fn follow_days(&mut self, now: &ZonedDateTime) {
        let today = now.date();
        let (Ok(first), Ok(last)) = (
            today.checked_sub(jiff::Span::new().days(HISTORY_DAYS + 1)),
            today.checked_add(jiff::Span::new().days(i64::from(self.horizon_days) + 1)),
        ) else {
            return;
        };
        self.occurrences.set_days(first, last);
    }

    fn refresh_at(&mut self, env: &mut SchedulerEnv<'_>, now: &ZonedDateTime) {
        self.refresh_pending = false;
        let Some(index) = env.index else { return };
        if !self.running {
            return;
        }
        self.follow_days(now);
        let up = self.occurrences.upcoming(
            index,
            now,
            self.horizon_days,
            self.max_scheduled,
            self.locale,
        );
        let mut next = up.notifications;
        let mut dropped = up.dropped;
        if let Some(extra) = self.extra.as_mut() {
            let to = local(
                add_days_date(now.date(), i64::from(self.horizon_days))
                    .to_datetime(Time::constant(23, 59, 59, 0)),
                &self.tz,
            );
            if let (Some(from), Some(to)) = (add_secs(now, -60), to) {
                let more = extra(&from, &to);
                merge_notifications(
                    &mut next,
                    &more,
                    Some(self.max_scheduled as usize),
                    &mut dropped,
                );
            }
        }
        self.apply_ring_minutes_to(&mut next);
        self.dropped = dropped;
        if self.force_schedule || next != self.upcoming {
            self.force_schedule = false;
            self.upcoming = next;
            env.sink.schedule(&self.upcoming);
            self.events.push(SchedulerEvent::UpcomingChanged);
        }
        if !self.in_app {
            return;
        }
        self.prune_handled(env, now);
        self.prune_missed(env, now);
        self.process_due(env, now);
        self.arm_timer(env, now);
    }

    fn has_notes(env: &SchedulerEnv<'_>) -> bool {
        env.index.is_some_and(|i| !i.paths().is_empty())
    }

    fn is_too_late(&self, n: &ScheduledNotification, now: &ZonedDateTime) -> bool {
        // QDateTime::secsTo: whole seconds, truncated.
        let late =
            (now.timestamp().as_millisecond() / 1000) - (n.at.timestamp().as_millisecond() / 1000);
        let limit = if n.alarm {
            i64::from(self.ring_minutes) * 60
        } else {
            LATE_LIMIT_HOURS * 3600
        };
        late > limit
    }

    fn apply_ring_minutes_to(&self, list: &mut [ScheduledNotification]) {
        for n in list {
            n.ring_minutes = self.ring_minutes;
        }
    }

    fn process_due(&mut self, env: &mut SchedulerEnv<'_>, now: &ZonedDateTime) {
        // An empty index is a vault still loading: do not consume the catch-up window yet.
        if !self.running || !self.in_app || !Self::has_notes(env) {
            return;
        }
        let Some(index) = env.index else { return };
        let (Some(minute_ago), Some(history)) =
            (add_secs(now, -60), add_local_days(now, -HISTORY_DAYS))
        else {
            return;
        };
        let mut from = minute_ago.clone();
        if let Some(last) = &self.last_seen
            && *last < minute_ago
        {
            from = if *last > history {
                last.clone()
            } else {
                history
            };
        }
        self.follow_days(now);
        let mut due = self.between(index, &from, now);
        self.apply_ring_minutes_to(&mut due);
        let mut handled_changed = false;
        let mut missed_added = false;
        for n in due {
            if self.handled.contains_key(&n.id) {
                continue;
            }
            self.handled.insert(n.id.clone(), now.clone());
            handled_changed = true;
            if self.is_too_late(&n, now) {
                self.missed.push(n);
                missed_added = true;
                continue;
            }
            env.sink.show_now(&n);
            self.events.push(SchedulerEvent::Fired(n));
        }
        if handled_changed {
            self.save_handled(env);
        }
        if missed_added {
            by_time(&mut self.missed);
            if self.missed.len() > MAX_MISSED {
                let extra = self.missed.len() - MAX_MISSED;
                self.missed.drain(..extra);
            }
            assign_native_ids(&mut self.missed);
            self.save_missed(env);
            self.events.push(SchedulerEvent::MissedChanged);
        }
        self.set_last_seen(env, now, false);
    }

    fn arm_timer(&mut self, env: &mut SchedulerEnv<'_>, now: &ZonedDateTime) {
        self.next_fire = None;
        let Some(index) = env.index else { return };
        if !self.running || !self.in_app {
            return;
        }
        self.follow_days(now);
        let Some(end) = add_secs(now, TIMER_WINDOW_HOURS * 3600) else {
            return;
        };
        let soon = self.between(index, now, &end);
        self.next_fire = soon
            .into_iter()
            .find(|n| n.at > *now && !self.handled.contains_key(&n.id))
            .map(|n| n.at);
    }

    // ---- persistence ----------------------------------------------------------------------------

    fn load_state(&mut self, env: &mut SchedulerEnv<'_>, now: &ZonedDateTime) {
        // Without a store the state of the previous start() (in memory) is kept.
        if let Some(store) = env.store.as_deref() {
            self.last_seen = parse_stamp(&store.get(KEY_LAST_SEEN).to_qstring(), &self.tz);
            self.last_seen_saved = self.last_seen.clone();
            self.handled.clear();
            if let Value::Object(handled) = store.get(KEY_HANDLED) {
                for (id, when) in handled.iter() {
                    if let Some(when) = parse_stamp(&when.to_qstring(), &self.tz) {
                        self.handled.insert(id.as_str().to_owned(), when);
                    }
                }
            }
            let before = std::mem::take(&mut self.missed);
            for v in store.get(KEY_MISSED).items() {
                if let Some(n) = from_json(v, &self.tz) {
                    self.missed.push(n);
                }
            }
            by_time(&mut self.missed);
            let ring = self.ring_minutes;
            for n in &mut self.missed {
                n.ring_minutes = ring;
            }
            assign_native_ids(&mut self.missed);
            if self.missed != before {
                self.events.push(SchedulerEvent::MissedChanged);
            }
        }
        self.prune_handled(env, now);
    }

    fn prune_handled(&mut self, env: &mut SchedulerEnv<'_>, now: &ZonedDateTime) {
        let Some(limit) = add_local_days(now, -HISTORY_DAYS) else {
            return;
        };
        let before = self.handled.len();
        self.handled.retain(|_, when| *when >= limit);
        if self.handled.len() > MAX_HANDLED {
            let mut times: Vec<i64> = self
                .handled
                .values()
                .map(|t| t.timestamp().as_millisecond())
                .collect();
            let k = times.len() - MAX_HANDLED;
            let (_, cutoff, _) = times.select_nth_unstable(k);
            let cutoff = *cutoff;
            self.handled
                .retain(|_, when| when.timestamp().as_millisecond() >= cutoff);
        }
        if self.handled.len() != before {
            self.save_handled(env);
        }
    }

    fn prune_missed(&mut self, env: &mut SchedulerEnv<'_>, now: &ZonedDateTime) {
        let (Some(first), Some(last)) = (self.missed.first(), self.missed.last()) else {
            return;
        };
        let from = first.at.clone();
        let to = if last.at > from {
            last.at.clone()
        } else {
            from.clone()
        };
        let Some(limit) = add_local_days(now, -HISTORY_DAYS) else {
            return;
        };
        // Entries whose reminder is gone from the notes — checked only when the index holds notes.
        let mut alive: HashMap<String, Option<usize>> = HashMap::new();
        let check = Self::has_notes(env);
        if check && let Some(index) = env.index {
            self.follow_days(now);
            for n in self.occurrences.between(index, &from, &to, self.locale) {
                alive.insert(n.id, n.task_line);
            }
        }
        // The extra source's stay for HISTORY_DAYS unless the source no longer has them.
        let mut extra_now: HashSet<String> = HashSet::new();
        let has_extra = self.extra.is_some();
        if let Some(extra) = self.extra.as_mut() {
            extra_now.extend(extra(&from, &to).into_iter().map(|n| n.id));
        }
        let before = self.missed.len();
        self.missed.retain(|n| {
            if has_extra && n.path.starts_with("calendar:") {
                return !(n.at < limit || !extra_now.contains(&n.id));
            }
            !(n.at < limit || (check && !alive.contains_key(&n.id)))
        });
        let mut changed = self.missed.len() != before;
        if check {
            for n in &mut self.missed {
                let task_line = alive.get(&n.id).copied().unwrap_or(n.task_line);
                changed |= task_line != n.task_line;
                n.task_line = task_line;
            }
        }
        if !changed {
            return;
        }
        self.save_missed(env);
        self.events.push(SchedulerEvent::MissedChanged);
    }

    fn set_last_seen(&mut self, env: &mut SchedulerEnv<'_>, now: &ZonedDateTime, force: bool) {
        self.last_seen = Some(now.clone());
        let Some(store) = env.store.as_deref_mut() else {
            return;
        };
        let due = match &self.last_seen_saved {
            None => true,
            Some(saved) => {
                now < saved
                    || now.timestamp().as_second() - saved.timestamp().as_second()
                        >= LAST_SEEN_SAVE_SECS
            }
        };
        if !force && !due {
            return;
        }
        store.set(KEY_LAST_SEEN, Value::from(format_stamp(now)));
        self.last_seen_saved = Some(now.clone());
    }

    fn save_handled(&self, env: &mut SchedulerEnv<'_>) {
        let Some(store) = env.store.as_deref_mut() else {
            return;
        };
        let mut object = Object::new();
        for (id, when) in &self.handled {
            object.insert(id.as_str(), format_stamp(when));
        }
        store.set(KEY_HANDLED, Value::Object(object));
    }

    fn save_missed(&self, env: &mut SchedulerEnv<'_>) {
        let Some(store) = env.store.as_deref_mut() else {
            return;
        };
        store.set(
            KEY_MISSED,
            Value::Array(self.missed.iter().map(to_json).collect()),
        );
    }
}

fn add_days_date(d: jiff::civil::Date, days: i64) -> jiff::civil::Date {
    d.checked_add(jiff::Span::new().days(days)).unwrap_or(d)
}

impl std::fmt::Debug for SchedulerEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchedulerEnv")
            .field("index", &self.index.is_some())
            .field("store", &self.store.is_some())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ReminderScheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReminderScheduler")
            .field("running", &self.running)
            .field("in_app", &self.in_app)
            .field("upcoming", &self.upcoming.len())
            .field("missed", &self.missed.len())
            .field("next_fire", &self.next_fire)
            .finish_non_exhaustive()
    }
}
