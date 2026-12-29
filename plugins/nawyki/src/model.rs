//! Core domain types (Habit, Mark, Marks, Check, Stats, DayState) and streak/grid statistics.

use std::collections::{BTreeMap, BTreeSet};

use crate::i18n::UnitForms;
use crate::schedule::{Period, Schedule, ScheduleKind, block_of, is_scheduled};

pub const MAX_COUNTED_DAYS: i64 = 3660;
pub const MAX_GRID_DAYS: i64 = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Open = 0,
    Skipped = 1,
    Done = 2,
}

impl Mark {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Skipped => "skipped",
            Self::Done => "done",
        }
    }

    pub fn status_char(self) -> &'static str {
        match self {
            Self::Done => "x",
            Self::Skipped => "-",
            Self::Open => " ",
        }
    }

    pub fn from_task(task: &str) -> Self {
        match task {
            "x" | "X" => Self::Done,
            "-" => Self::Skipped,
            _ => Self::Open,
        }
    }

    pub fn from_word(lower_trimmed: &str) -> Option<Self> {
        match lower_trimmed {
            "done" | "x" | "zrobione" | "zrobiony" | "zrobiono" | "tak" | "yes" | "erledigt"
            | "fertig" | "ja" => Some(Self::Done),
            "skipped" | "skip" | "cancelled" | "pominięte" | "pominiete" | "pominięty"
            | "pominiety" | "pomiń" | "pomin" | "übersprungen" | "uebersprungen"
            | "ubersprungen" | "überspringen" | "ueberspringen" | "uberspringen"
            | "abgebrochen" => Some(Self::Skipped),
            "open" | "none" | "todo" | "undo" | "brak" | "nie" | "no" | "otwarte" | "offen"
            | "keine" | "kein" | "nein" | "rückgängig" | "rueckgaengig" | "ruckgangig" => {
                Some(Self::Open)
            }
            _ => None,
        }
    }

    pub fn stronger(existing: Option<Self>, next: Self) -> Self {
        match existing {
            Some(prev) if prev >= next => prev,
            _ => next,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Days,
    Times,
    Weeks,
    Months,
    Years,
}

impl Unit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Days => "days",
            Self::Times => "times",
            Self::Weeks => "weeks",
            Self::Months => "months",
            Self::Years => "years",
        }
    }

    pub fn forms(self, units: &UnitForms) -> &[&'static str] {
        match self {
            Self::Days => units.days,
            Self::Times => units.times,
            Self::Weeks => units.weeks,
            Self::Months => units.months,
            Self::Years => units.years,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayState {
    Outside,
    Future,
    Rest,
    Due,
    Done,
    Skipped,
    Missed,
}

impl DayState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outside => "outside",
            Self::Future => "future",
            Self::Rest => "rest",
            Self::Due => "due",
            Self::Done => "done",
            Self::Skipped => "skipped",
            Self::Missed => "missed",
        }
    }

    pub fn next_mark(self) -> Mark {
        match self {
            Self::Done | Self::Skipped => Mark::Open,
            _ => Mark::Done,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Habit {
    /// Canonical FNV-1a 64 ID (`hab-<16 hex>`), matching `study.rs::habit_id`.
    pub id: String,
    /// Displayed name (plain when unique by `key`, else full name with tags e.g. `Leki #rano`).
    pub name: String,
    /// Full name written into check lines (with tags intact, or page title for page habits).
    pub write_name: String,
    /// Folded plain key (without tags, links as labels; kept for JSON `key` compatibility).
    pub key: String,
    /// Lower-cased non-check tags (excluding `nawyk` and `habit`).
    pub tags: BTreeSet<String>,
    pub schedule_text: String,
    pub schedule: Option<Schedule>,
    pub start: Option<i64>,
    pub goal: Option<f64>,
    pub unit: Option<String>,
    pub icon: Option<String>,
    pub paused: bool,
    pub archived: bool,
    pub path: String,
    /// 0-based (0 for a page).
    pub line: i64,
    pub reference: String,
    pub is_page: bool,
    pub duplicate: bool,
}

impl Habit {
    pub fn valid(&self) -> bool {
        self.schedule.is_some() && !self.key.is_empty() && !self.duplicate && !self.archived
    }
}

/// Recorded marks per day (sorted ascending by day number).
#[derive(Debug, Clone, Default)]
pub struct Marks {
    pub days: BTreeMap<i64, Mark>,
}

impl Marks {
    pub fn record(&mut self, day: i64, mark: Mark) {
        let entry = self.days.entry(day).or_insert(mark);
        if mark > *entry {
            *entry = mark;
        }
    }

    pub fn first_day(&self) -> Option<i64> {
        self.days.keys().next().copied()
    }
}

#[derive(Debug, Clone)]
pub struct Check {
    pub reference: String,
    pub key: String,
    pub tags: BTreeSet<String>,
    pub mark: Mark,
    pub path: String,
    /// 1-based line number from `brulion.blocks`.
    pub line: i64,
}

#[derive(Debug, Clone)]
pub struct Stats {
    pub start: i64,
    pub current: i64,
    pub longest: i64,
    pub unit: Unit,
    pub done: i64,
    pub met: i64,
    pub expected: i64,
    pub due_today: bool,
    pub today_mark: Mark,
    pub today_recorded: bool,
    pub period_done: i64,
    pub period_target: i64,
    pub last_done: Option<i64>,
}

pub fn unit_of(s: &Schedule) -> Unit {
    match s.kind {
        ScheduleKind::Days => {
            if s.interval == 1 {
                Unit::Days
            } else {
                Unit::Times
            }
        }
        ScheduleKind::Weekdays | ScheduleKind::MonthDay => Unit::Times,
        ScheduleKind::Times => match s.period {
            Period::Week => Unit::Weeks,
            Period::Month => Unit::Months,
            Period::Year => Unit::Years,
        },
    }
}

/// The habit's start: `start::`, else its first recorded day, else today.
pub fn effective_start(h: &Habit, m: &Marks, today: i64) -> i64 {
    if let Some(s) = h.start {
        return s;
    }
    if let Some(first) = m.first_day()
        && first <= today
    {
        return first;
    }
    today
}

/// Done and skipped days in `[from, to]`.
pub fn count_in(m: &Marks, from: i64, to: i64) -> (i64, i64) {
    if from > to {
        return (0, 0);
    }
    let mut done = 0;
    let mut skipped = 0;
    for (_, &mark) in m.days.range(from..=to) {
        match mark {
            Mark::Done => done += 1,
            Mark::Skipped => skipped += 1,
            Mark::Open => {}
        }
    }
    (done, skipped)
}

/// What a times block amounts to: `(done, target, met, excused)`.
pub fn evaluate(
    s: &Schedule,
    m: &Marks,
    first: i64,
    last: i64,
    from: i64,
    today: i64,
) -> (i64, i64, bool, bool) {
    let (done, skipped) = count_in(m, first.max(from), last.min(today));
    let target = (s.times - skipped).max(0);
    let met = done > 0 && done >= target;
    let excused = !met && target == 0;
    (done, target, met, excused)
}

pub fn stats_of(h: &Habit, m: &Marks, today: i64, week_start: i64) -> Stats {
    let mut st = Stats {
        start: today,
        current: 0,
        longest: 0,
        unit: Unit::Days,
        done: 0,
        met: 0,
        expected: 0,
        due_today: false,
        today_mark: Mark::Open,
        today_recorded: false,
        period_done: 0,
        period_target: 0,
        last_done: None,
    };
    let Some(s) = h.schedule.as_ref() else {
        return st;
    };
    st.unit = unit_of(s);
    st.start = effective_start(h, m, today);
    if let Some(&tm) = m.days.get(&today) {
        st.today_recorded = true;
        st.today_mark = tm;
    }
    st.last_done = m
        .days
        .range(..=today)
        .rev()
        .find(|(_, mark)| **mark == Mark::Done)
        .map(|(&d, _)| d);

    if st.start > today {
        return st;
    }
    let from = st.start.max(today - MAX_COUNTED_DAYS);
    st.done = m
        .days
        .range(from..=today)
        .filter(|(_, mark)| **mark == Mark::Done)
        .count() as i64;

    let mut run = 0;
    if s.kind != ScheduleKind::Times {
        for d in from..=today {
            if !is_scheduled(s, st.start, d, week_start) {
                continue;
            }
            let mark = m.days.get(&d).copied().unwrap_or(Mark::Open);
            match mark {
                Mark::Done => {
                    run += 1;
                    st.met += 1;
                    st.expected += 1;
                    if run > st.longest {
                        st.longest = run;
                    }
                }
                Mark::Skipped => continue,
                Mark::Open => {
                    if d < today {
                        run = 0;
                        st.expected += 1;
                    } else {
                        st.due_today = true; // today, not done yet: pending
                    }
                }
            }
        }
        st.current = run;
        return st;
    }

    let (mut first, mut last) = block_of(s, st.start, from, week_start);
    while first <= today {
        let (done, target, met, excused) = evaluate(s, m, first, last, from, today);
        let current = last >= today;
        let partial = first < from;
        if current {
            st.period_done = done;
            st.period_target = target;
            st.due_today = !met && !excused;
        }
        if met {
            run += 1;
            st.met += 1;
            st.expected += 1;
            if run > st.longest {
                st.longest = run;
            }
        } else if excused || current || partial {
            // not counted
        } else {
            run = 0;
            st.expected += 1;
        }
        (first, last) = block_of(s, st.start, last + 1, week_start);
    }
    st.current = run;
    st
}

/// Each day's state of `[from, to]` (at most 400 days) for the month grid.
pub fn days_of(
    h: &Habit,
    m: &Marks,
    from: i64,
    mut to: i64,
    today: i64,
    week_start: i64,
) -> Vec<DayState> {
    if from > to {
        return Vec::new();
    }
    if to - from >= MAX_GRID_DAYS {
        to = from + MAX_GRID_DAYS - 1;
    }
    let s = h.schedule.as_ref();
    let start = effective_start(h, m, today);
    let mut period_open = false;
    if let Some(sched) = s
        && sched.kind == ScheduleKind::Times
        && today >= from
        && today <= to
        && start <= today
    {
        let (first, last) = block_of(sched, start, today, week_start);
        let (_, _, met, excused) = evaluate(
            sched,
            m,
            first,
            last,
            start.max(today - MAX_COUNTED_DAYS),
            today,
        );
        period_open = !met && !excused;
    }

    let mut out = Vec::with_capacity((to - from + 1) as usize);
    for d in from..=to {
        let mark = m.days.get(&d).copied().unwrap_or(Mark::Open);
        let state = if d > today {
            DayState::Future
        } else if mark == Mark::Done {
            DayState::Done
        } else if mark == Mark::Skipped {
            DayState::Skipped
        } else if d < start {
            DayState::Outside
        } else if let Some(sched) = s {
            if sched.kind == ScheduleKind::Times {
                if d == today && period_open {
                    DayState::Due
                } else {
                    DayState::Rest
                }
            } else if is_scheduled(sched, start, d, week_start) {
                if d == today {
                    DayState::Due
                } else {
                    DayState::Missed
                }
            } else {
                DayState::Rest
            }
        } else {
            DayState::Outside
        };
        out.push(state);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::{add_months, from_civil};
    use crate::schedule::{Period, Schedule, ScheduleKind};

    const MON: i64 = 1;
    const SUN: i64 = 7;

    fn d(y: i64, m: i64, day: i64) -> i64 {
        from_civil(y, m, day)
    }

    fn habit(name: &str, schedule: Option<Schedule>, start: Option<i64>) -> Habit {
        Habit {
            id: format!("hab-{name}"),
            name: name.to_string(),
            write_name: name.to_string(),
            key: name.to_lowercase(),
            tags: BTreeSet::new(),
            schedule_text: String::new(),
            schedule,
            start,
            goal: None,
            unit: None,
            icon: None,
            paused: false,
            archived: false,
            path: "Nawyki.md".to_string(),
            line: 0,
            reference: name.to_string(),
            is_page: false,
            duplicate: false,
        }
    }

    fn marks(list: &[(i64, Mark)]) -> Marks {
        let mut m = Marks::default();
        for &(day, mark) in list {
            m.record(day, mark);
        }
        m
    }

    fn days(interval: i64) -> Schedule {
        Schedule {
            kind: ScheduleKind::Days,
            interval,
            ..Schedule::default()
        }
    }

    fn weekdays(list: &[i64], interval: i64) -> Schedule {
        Schedule {
            kind: ScheduleKind::Weekdays,
            interval,
            weekdays: list.to_vec(),
            ..Schedule::default()
        }
    }

    fn month_day(day: i64) -> Schedule {
        Schedule {
            kind: ScheduleKind::MonthDay,
            month_day: day,
            ..Schedule::default()
        }
    }

    fn times(times: i64, period: Period, interval: i64) -> Schedule {
        Schedule {
            kind: ScheduleKind::Times,
            times,
            period,
            interval,
            ..Schedule::default()
        }
    }

    /// `(current, longest, met, expected, due_today)` of a habit's stats.
    fn summary(st: &Stats) -> (i64, i64, i64, i64, bool) {
        (st.current, st.longest, st.met, st.expected, st.due_today)
    }

    #[test]
    fn day_numbers_used_by_these_tests_are_the_expected_calendar_days() {
        assert_eq!(d(1970, 1, 1), 0);
        assert_eq!(d(2026, 3, 2), 20_514); // Monday
        assert_eq!(d(2026, 3, 8), 20_520); // Sunday
        assert_eq!(d(2026, 12, 16), 20_803); // Wednesday
        assert_eq!(d(2028, 2, 29), 21_243); // Tuesday, leap day
        assert_eq!(d(2026, 12, 16) - MAX_COUNTED_DAYS, d(2016, 12, 8)); // a Thursday
    }

    #[test]
    fn skipped_days_neither_break_nor_extend_a_daily_streak() {
        let d0 = d(2026, 3, 2);
        let h = habit("Medytacja źródłowa", Some(days(1)), Some(d0));
        let m = marks(&[
            (d0, Mark::Done),
            (d0 + 1, Mark::Done),
            (d0 + 2, Mark::Skipped),
            (d0 + 3, Mark::Done),
            // d0 + 4: open and in the past, a missed day
            (d0 + 5, Mark::Done),
        ]);
        let st = stats_of(&h, &m, d0 + 6, MON);
        // run 1, 2, (skip), 3, reset, 1; today (d0 + 6) still pending
        assert_eq!(summary(&st), (1, 3, 4, 5, true));
        assert_eq!(st.done, 4);
        assert_eq!(st.unit, Unit::Days);
        assert_eq!(st.last_done, Some(d0 + 5));
        assert!(!st.today_recorded);

        // done, skip, done: the run is 2, not 1 (no break) and not 3 (no extension)
        let m = marks(&[
            (d0, Mark::Done),
            (d0 + 1, Mark::Skipped),
            (d0 + 2, Mark::Done),
        ]);
        let st = stats_of(&h, &m, d0 + 2, MON);
        assert_eq!(summary(&st), (2, 2, 2, 2, false));

        // a skipped today is neither due nor a break
        let m = marks(&[(d0, Mark::Done), (d0 + 1, Mark::Skipped)]);
        let st = stats_of(&h, &m, d0 + 1, MON);
        assert_eq!(summary(&st), (1, 1, 1, 1, false));
        assert!(st.today_recorded);
        assert_eq!(st.today_mark, Mark::Skipped);

        // only skips: nothing expected, nothing met
        let m = marks(&[
            (d0, Mark::Skipped),
            (d0 + 1, Mark::Skipped),
            (d0 + 2, Mark::Skipped),
        ]);
        let st = stats_of(&h, &m, d0 + 2, MON);
        assert_eq!(summary(&st), (0, 0, 0, 0, false));
    }

    #[test]
    fn skips_and_off_days_of_interval_and_weekday_schedules() {
        let d0 = d(2026, 3, 2); // Monday
        // every 2nd day: due on d0, d0+2, d0+4, d0+6, d0+8
        let h = habit("Bieganie", Some(days(2)), Some(d0));
        let m = marks(&[
            (d0, Mark::Done),
            (d0 + 1, Mark::Done), // not a due day: counted as done, not as met
            (d0 + 2, Mark::Skipped),
            (d0 + 4, Mark::Done),
            (d0 + 6, Mark::Done),
        ]);
        let st = stats_of(&h, &m, d0 + 8, MON);
        assert_eq!(summary(&st), (3, 3, 3, 3, true));
        assert_eq!(st.done, 4);
        assert_eq!(st.unit, Unit::Times);
        // the off day after a due day is not due
        let st = stats_of(&h, &m, d0 + 7, MON);
        assert_eq!(summary(&st), (3, 3, 3, 3, false));

        // Mon/Wed/Fri: a skipped Wednesday between two done days keeps the run
        let h = habit("Siłownia", Some(weekdays(&[1, 3, 5], 1)), Some(d0));
        let m = marks(&[
            (d0, Mark::Done),
            (d0 + 2, Mark::Skipped),
            (d0 + 4, Mark::Done),
            (d0 + 5, Mark::Done), // Saturday: not a due day
            (d0 + 7, Mark::Done),
        ]);
        let st = stats_of(&h, &m, d0 + 8, MON); // Tuesday: rest day
        assert_eq!(summary(&st), (3, 3, 3, 3, false));
        let st = stats_of(&h, &m, d0 + 9, MON); // Wednesday, not done yet
        assert_eq!(summary(&st), (3, 3, 3, 3, true));
        let st = stats_of(&h, &m, d0 + 10, MON); // Thursday: Wednesday was missed
        assert_eq!(summary(&st), (0, 3, 3, 4, false));
    }

    #[test]
    fn times_block_cut_by_the_habit_start_is_partial() {
        // twice a week from Wednesday 2026-03-04: the first week (from Monday 03-02) is partial
        let start = d(2026, 3, 4);
        let h = habit("Czytanie", Some(times(2, Period::Week, 1)), Some(start));
        let m = marks(&[
            (start, Mark::Done),
            (d(2026, 3, 10), Mark::Done),
            (d(2026, 3, 11), Mark::Done),
        ]);
        let st = stats_of(&h, &m, d(2026, 3, 16), MON);
        // week 1 partial and unmet: not counted; week 2 met; week 3 current, unmet
        assert_eq!(summary(&st), (1, 1, 1, 1, true));
        assert_eq!((st.period_done, st.period_target), (0, 2));
        assert_eq!(st.unit, Unit::Weeks);

        // a partial week that is met counts
        let m = marks(&[
            (start, Mark::Done),
            (d(2026, 3, 6), Mark::Done),
            (d(2026, 3, 10), Mark::Done),
            (d(2026, 3, 11), Mark::Done),
        ]);
        let st = stats_of(&h, &m, d(2026, 3, 16), MON);
        assert_eq!(summary(&st), (2, 2, 2, 2, true));
    }

    #[test]
    fn week_block_cut_by_max_counted_days_is_partial() {
        let today = d(2026, 12, 16); // Wednesday
        let from = today - MAX_COUNTED_DAYS; // Thursday 2016-12-08, week Mon 12-05..Sun 12-11
        assert_eq!(from, d(2016, 12, 8));
        let h = habit(
            "Pływanie",
            Some(times(1, Period::Week, 1)),
            Some(d(2010, 1, 4)),
        );
        // done every Thursday from 2016-12-15 to 2026-12-10: 522 complete weeks
        let thursdays: Vec<(i64, Mark)> = (0..)
            .map(|k| d(2016, 12, 15) + 7 * k)
            .take_while(|&n| n <= d(2026, 12, 10))
            .map(|n| (n, Mark::Done))
            .collect();
        assert_eq!(thursdays.len(), 522);

        // done in the partial week, but before the window: not counted, not missed
        let mut list = thursdays.clone();
        list.push((d(2016, 12, 6), Mark::Done));
        let st = stats_of(&h, &marks(&list), today, MON);
        assert_eq!(summary(&st), (522, 522, 522, 522, true));
        assert_eq!(st.done, 522);
        assert_eq!(st.start, d(2010, 1, 4));

        // done inside the window's part of the partial week: met
        let mut list = thursdays.clone();
        list.push((d(2016, 12, 9), Mark::Done));
        let st = stats_of(&h, &marks(&list), today, MON);
        assert_eq!(summary(&st), (523, 523, 523, 523, true));
        assert_eq!(st.done, 523);
    }

    #[test]
    fn month_and_year_blocks_cut_by_max_counted_days_are_partial() {
        let today = d(2026, 12, 16);
        // once a month, done on the 10th of every month 2017-01..2026-12 (120 months)
        let h = habit(
            "Przegląd budżetu",
            Some(times(1, Period::Month, 1)),
            Some(d(2010, 1, 15)),
        );
        let tenths: Vec<(i64, Mark)> = (0..120)
            .map(|k| (add_months(d(2017, 1, 10), k), Mark::Done))
            .collect();
        assert_eq!(tenths.last().unwrap().0, d(2026, 12, 10));
        let mut list = tenths.clone();
        list.push((d(2016, 12, 5), Mark::Done)); // partial December 2016, before the window
        let st = stats_of(&h, &marks(&list), today, MON);
        assert_eq!(summary(&st), (120, 120, 120, 120, false));
        assert_eq!((st.period_done, st.period_target), (1, 1));
        let mut list = tenths;
        list.push((d(2016, 12, 10), Mark::Done)); // inside the window
        let st = stats_of(&h, &marks(&list), today, MON);
        assert_eq!(summary(&st), (121, 121, 121, 121, false));

        // once a year: 2016 is partial (2016-01-01 < 2016-12-08)
        let h = habit(
            "Badania",
            Some(times(1, Period::Year, 1)),
            Some(d(2010, 1, 1)),
        );
        let years: Vec<(i64, Mark)> = (2017..=2025).map(|y| (d(y, 6, 1), Mark::Done)).collect();
        let mut list = years.clone();
        list.push((d(2016, 3, 1), Mark::Done));
        let st = stats_of(&h, &marks(&list), today, MON);
        // 2017..2025 met, 2026 current and unmet
        assert_eq!(summary(&st), (9, 9, 9, 9, true));
        assert_eq!(st.unit, Unit::Years);
        let mut list = years;
        list.push((d(2016, 12, 30), Mark::Done));
        let st = stats_of(&h, &marks(&list), today, MON);
        assert_eq!(summary(&st), (10, 10, 10, 10, true));
    }

    #[test]
    fn skips_lower_the_target_and_excuse_a_period() {
        let s = times(2, Period::Week, 1);
        let w = d(2026, 3, 2); // Monday
        // evaluate: (done, target, met, excused)
        let m = marks(&[(w, Mark::Done), (w + 1, Mark::Skipped)]);
        assert_eq!(evaluate(&s, &m, w, w + 6, w, w + 6), (1, 1, true, false));
        let m = marks(&[(w, Mark::Skipped), (w + 1, Mark::Skipped)]);
        assert_eq!(evaluate(&s, &m, w, w + 6, w, w + 6), (0, 0, false, true));
        let m = marks(&[
            (w, Mark::Skipped),
            (w + 1, Mark::Skipped),
            (w + 2, Mark::Skipped),
        ]);
        assert_eq!(evaluate(&s, &m, w, w + 6, w, w + 6), (0, 0, false, true)); // never negative
        let m = marks(&[
            (w, Mark::Skipped),
            (w + 1, Mark::Skipped),
            (w + 2, Mark::Done),
        ]);
        assert_eq!(evaluate(&s, &m, w, w + 6, w, w + 6), (1, 0, true, false));
        let m = marks(&[(w, Mark::Done)]);
        assert_eq!(evaluate(&s, &m, w, w + 6, w, w + 6), (1, 2, false, false));
        // marks outside [max(first, from), min(last, today)] do not count
        let m = marks(&[(w, Mark::Done), (w + 1, Mark::Skipped), (w + 5, Mark::Done)]);
        assert_eq!(
            evaluate(&s, &m, w, w + 6, w + 1, w + 4),
            (0, 1, false, false)
        );
        assert_eq!(evaluate(&s, &m, w, w + 6, w, w + 6), (2, 1, true, false));
        // nothing recorded
        assert_eq!(
            evaluate(&s, &Marks::default(), w, w + 6, w, w + 6),
            (0, 2, false, false)
        );

        let h = habit("Joga", Some(s), Some(w));
        let m = marks(&[
            (w, Mark::Done),
            (w + 1, Mark::Skipped), // week 1: target 1, met
            (w + 7, Mark::Skipped),
            (w + 8, Mark::Skipped), // week 2: target 0, excused
            (w + 14, Mark::Skipped),
            (w + 15, Mark::Skipped),
            (w + 16, Mark::Skipped), // week 3: excused
            (w + 21, Mark::Done),    // week 4: 1 of 2, missed
            (w + 28, Mark::Skipped), // week 5 (current): target 1
        ]);
        let st = stats_of(&h, &m, w + 30, MON);
        assert_eq!(summary(&st), (0, 1, 1, 2, true));
        assert_eq!((st.period_done, st.period_target), (0, 1));
        // excused weeks keep the run
        let st = stats_of(&h, &m, w + 20, MON);
        assert_eq!(summary(&st), (1, 1, 1, 1, false)); // week 3 current, excused: not due
        assert_eq!((st.period_done, st.period_target), (0, 0));
    }

    #[test]
    fn habit_starting_in_the_future_has_empty_stats() {
        let today = d(2026, 12, 16);
        for s in [
            days(1),
            days(3),
            weekdays(&[1, 3], 2),
            month_day(0),
            times(3, Period::Week, 1),
            times(1, Period::Year, 2),
        ] {
            let h = habit("Żeglowanie", Some(s), Some(today + 10));
            let m = marks(&[
                (today - 1, Mark::Done),
                (today, Mark::Done),
                (today + 11, Mark::Done),
            ]);
            let st = stats_of(&h, &m, today, MON);
            assert_eq!(summary(&st), (0, 0, 0, 0, false));
            assert_eq!(st.start, today + 10);
            assert_eq!(st.done, 0);
            assert_eq!((st.period_done, st.period_target), (0, 0));
            assert!(st.today_recorded);
            assert_eq!(st.today_mark, Mark::Done);
            assert_eq!(st.last_done, Some(today)); // the future mark is ignored
            let states = days_of(&h, &m, today - 2, today + 12, today, SUN);
            assert_eq!(states.len(), 15);
            assert_eq!(states[0], DayState::Outside);
            assert_eq!(states[1], DayState::Done);
            assert_eq!(states[2], DayState::Done);
            assert!(states[3..].iter().all(|&s| s == DayState::Future));
        }
        // the far future does not overflow
        let h = habit(
            "Kiedyś",
            Some(times(1, Period::Month, 1)),
            Some(i64::MAX / 2),
        );
        let st = stats_of(&h, &Marks::default(), today, MON);
        assert_eq!(summary(&st), (0, 0, 0, 0, false));
    }

    #[test]
    fn effective_start_prefers_start_then_first_mark_then_today() {
        let today = d(2026, 12, 16);
        let empty = Marks::default();
        assert_eq!(
            effective_start(&habit("a", Some(days(1)), None), &empty, today),
            today
        );
        let past = marks(&[(today - 30, Mark::Skipped), (today - 3, Mark::Done)]);
        assert_eq!(
            effective_start(&habit("a", Some(days(1)), None), &past, today),
            today - 30
        );
        let future = marks(&[(today + 1, Mark::Done)]);
        assert_eq!(
            effective_start(&habit("a", Some(days(1)), None), &future, today),
            today
        );
        let on_today = marks(&[(today, Mark::Open)]);
        assert_eq!(
            effective_start(&habit("a", Some(days(1)), None), &on_today, today),
            today
        );
        // `start::` wins, in the past or in the future
        assert_eq!(
            effective_start(&habit("a", None, Some(today - 100)), &past, today),
            today - 100
        );
        assert_eq!(
            effective_start(&habit("a", None, Some(today + 5)), &past, today),
            today + 5
        );
    }

    #[test]
    fn month_blocks_across_a_leap_february() {
        // once a month from 2028-01-10 (January is partial but met)
        let h = habit(
            "Porządki",
            Some(times(1, Period::Month, 1)),
            Some(d(2028, 1, 10)),
        );
        let m = marks(&[(d(2028, 1, 15), Mark::Done), (d(2028, 2, 29), Mark::Done)]);
        let st = stats_of(&h, &m, d(2028, 2, 29), MON);
        assert_eq!(summary(&st), (2, 2, 2, 2, false));
        assert_eq!((st.period_done, st.period_target), (1, 1));
        // 1 March starts a new month: the leap day belongs to February
        let st = stats_of(&h, &m, d(2028, 3, 1), MON);
        assert_eq!(summary(&st), (2, 2, 2, 2, true));
        assert_eq!((st.period_done, st.period_target), (0, 1));
        let st = stats_of(&h, &m, d(2028, 2, 28), MON);
        assert_eq!(summary(&st), (1, 1, 1, 1, true));

        // non-leap 2026: February ends on the 28th
        let h = habit(
            "Porządki",
            Some(times(1, Period::Month, 1)),
            Some(d(2026, 1, 10)),
        );
        let m = marks(&[(d(2026, 1, 15), Mark::Done), (d(2026, 2, 28), Mark::Done)]);
        let st = stats_of(&h, &m, d(2026, 3, 1), MON);
        assert_eq!(summary(&st), (2, 2, 2, 2, true));

        // the last day of the month is due on 29 Feb 2028 and 28 Feb 2026
        let h = habit("Rachunki", Some(month_day(0)), Some(d(2028, 1, 1)));
        let m = marks(&[(d(2028, 1, 31), Mark::Done)]);
        let st = stats_of(&h, &m, d(2028, 2, 28), MON);
        assert_eq!(summary(&st), (1, 1, 1, 1, false));
        let st = stats_of(&h, &m, d(2028, 2, 29), MON);
        assert_eq!(summary(&st), (1, 1, 1, 1, true));
        let st = stats_of(&h, &m, d(2028, 3, 1), MON);
        assert_eq!(summary(&st), (0, 1, 1, 2, false));
        // the 30th falls back to February's last day
        let h = habit("Rachunki", Some(month_day(30)), Some(d(2026, 1, 1)));
        let m = marks(&[(d(2026, 1, 30), Mark::Done), (d(2026, 2, 28), Mark::Done)]);
        let st = stats_of(&h, &m, d(2026, 3, 1), MON);
        assert_eq!(summary(&st), (2, 2, 2, 2, false));
    }

    #[test]
    fn week_start_monday_versus_sunday() {
        let saturday = d(2026, 3, 7);
        let sunday = d(2026, 3, 8);
        let h = habit(
            "Spacer",
            Some(times(1, Period::Week, 1)),
            Some(d(2026, 3, 2)),
        );
        let m = marks(&[(saturday, Mark::Done)]);
        // Monday weeks: Sunday 03-08 closes the week Mon 03-02..Sun 03-08, already met
        let st = stats_of(&h, &m, sunday, MON);
        assert_eq!(summary(&st), (1, 1, 1, 1, false));
        assert_eq!((st.period_done, st.period_target), (1, 1));
        // Sunday weeks: Sunday 03-08 opens Sun 03-08..Sat 03-14; Sun 03-01..Sat 03-07 was met
        let st = stats_of(&h, &m, sunday, SUN);
        assert_eq!(summary(&st), (1, 1, 1, 1, true));
        assert_eq!((st.period_done, st.period_target), (0, 1));
        // one more Sunday done: two weeks with Sunday weeks, still one with Monday weeks
        let m = marks(&[(saturday, Mark::Done), (sunday, Mark::Done)]);
        assert_eq!(summary(&stats_of(&h, &m, sunday, SUN)), (2, 2, 2, 2, false));
        assert_eq!(summary(&stats_of(&h, &m, sunday, MON)), (1, 1, 1, 1, false));
        // the next Monday: with Monday weeks the earlier week is over and met
        let st = stats_of(&h, &m, sunday + 1, MON);
        assert_eq!(summary(&st), (1, 1, 1, 1, true));
        let st = stats_of(&h, &m, sunday + 7, SUN); // Sunday 03-15: the week of 03-08 is done
        assert_eq!(summary(&st), (2, 2, 2, 2, true));

        // every other week on Sunday from Monday 03-02
        let h = habit(
            "Niedzielny obiad",
            Some(weekdays(&[7], 2)),
            Some(d(2026, 3, 2)),
        );
        let m = marks(&[(sunday, Mark::Done), (sunday + 14, Mark::Done)]);
        // Monday weeks: 03-08 and 03-22 are due; Sunday weeks: 03-15 and 03-29
        let st = stats_of(&h, &m, sunday + 14, MON);
        assert_eq!(summary(&st), (2, 2, 2, 2, false));
        let st = stats_of(&h, &m, sunday + 14, SUN);
        assert_eq!(summary(&st), (0, 0, 0, 1, false));
        assert_eq!(st.done, 2);
        let st = stats_of(&h, &m, sunday + 21, SUN);
        assert_eq!(summary(&st), (0, 0, 0, 1, true));
    }

    #[test]
    fn stats_of_without_schedule_or_history() {
        let today = d(2026, 12, 16);
        let h = habit("Zepsuty", None, Some(today - 10));
        let m = marks(&[(today, Mark::Done)]);
        let st = stats_of(&h, &m, today, MON);
        assert_eq!(st.start, today); // no schedule: nothing is read
        assert_eq!(summary(&st), (0, 0, 0, 0, false));
        assert_eq!(st.unit, Unit::Days);
        assert!(!st.today_recorded);
        assert_eq!(st.last_done, None);

        // a new daily habit with no history: due today, nothing expected yet
        let h = habit("Nowy", Some(days(1)), None);
        let st = stats_of(&h, &Marks::default(), today, MON);
        assert_eq!(summary(&st), (0, 0, 0, 0, true));
        assert_eq!((st.start, st.done, st.last_done), (today, 0, None));
        let h = habit("Nowy", Some(times(3, Period::Month, 1)), None);
        let st = stats_of(&h, &Marks::default(), today, MON);
        assert_eq!(summary(&st), (0, 0, 0, 0, true));
        assert_eq!((st.period_done, st.period_target), (0, 3));
        assert_eq!(st.unit, Unit::Months);

        // an open mark today records the day without completing it
        let h = habit("Nowy", Some(days(1)), None);
        let st = stats_of(&h, &marks(&[(today, Mark::Open)]), today, MON);
        assert!(st.today_recorded);
        assert_eq!(st.today_mark, Mark::Open);
        assert!(st.due_today);
    }

    #[test]
    fn unit_marks_and_counts() {
        assert_eq!(unit_of(&days(1)), Unit::Days);
        assert_eq!(unit_of(&days(2)), Unit::Times);
        assert_eq!(unit_of(&weekdays(&[1], 1)), Unit::Times);
        assert_eq!(unit_of(&month_day(15)), Unit::Times);
        assert_eq!(unit_of(&times(2, Period::Week, 1)), Unit::Weeks);
        assert_eq!(unit_of(&times(2, Period::Month, 3)), Unit::Months);
        assert_eq!(unit_of(&times(2, Period::Year, 1)), Unit::Years);

        let mut m = Marks::default();
        m.record(5, Mark::Skipped);
        m.record(5, Mark::Open);
        assert_eq!(m.days[&5], Mark::Skipped);
        m.record(5, Mark::Done);
        m.record(5, Mark::Skipped);
        assert_eq!(m.days[&5], Mark::Done);
        m.record(-3, Mark::Open);
        assert_eq!(m.first_day(), Some(-3));
        assert_eq!(Marks::default().first_day(), None);
        assert_eq!(Mark::stronger(None, Mark::Open), Mark::Open);
        assert_eq!(Mark::stronger(Some(Mark::Done), Mark::Skipped), Mark::Done);
        assert_eq!(Mark::stronger(Some(Mark::Skipped), Mark::Done), Mark::Done);

        let m = marks(&[
            (1, Mark::Done),
            (2, Mark::Skipped),
            (3, Mark::Open),
            (4, Mark::Done),
        ]);
        assert_eq!(count_in(&m, 1, 4), (2, 1));
        assert_eq!(count_in(&m, 2, 3), (0, 1));
        assert_eq!(count_in(&m, 4, 1), (0, 0));
        assert_eq!(count_in(&m, 4, 4), (1, 0));
    }

    #[test]
    fn days_of_states_for_the_grid() {
        let d0 = d(2026, 3, 2); // Monday
        let h = habit("Siłownia", Some(weekdays(&[1, 3, 5], 1)), Some(d0));
        let m = marks(&[(d0, Mark::Done), (d0 + 2, Mark::Skipped)]);
        let states = days_of(&h, &m, d0 - 1, d0 + 7, d0 + 6, MON);
        use DayState::*;
        assert_eq!(
            states,
            vec![
                Outside, Done, Rest, Skipped, Rest, Missed, Rest, Rest, Future
            ]
        );
        let states = days_of(&h, &m, d0, d0 + 4, d0 + 4, MON);
        assert_eq!(states.last(), Some(&Due));
        assert!(days_of(&h, &m, d0 + 1, d0, d0, MON).is_empty());
        assert_eq!(
            days_of(&h, &m, d0, d0 + 10_000, d0, MON).len() as i64,
            MAX_GRID_DAYS
        );

        // a times habit is due today only while its period is open
        let h = habit("Czytanie", Some(times(1, Period::Week, 1)), Some(d0));
        let states = days_of(&h, &Marks::default(), d0, d0 + 2, d0 + 2, MON);
        assert_eq!(states, vec![Rest, Rest, Due]);
        let m = marks(&[(d0, Mark::Done)]);
        assert_eq!(
            days_of(&h, &m, d0, d0 + 2, d0 + 2, MON),
            vec![Done, Rest, Rest]
        );
        let m = marks(&[(d0, Mark::Skipped)]); // excused
        assert_eq!(
            days_of(&h, &m, d0, d0 + 2, d0 + 2, MON),
            vec![Skipped, Rest, Rest]
        );
        // no schedule
        let h = habit("Zepsuty", None, Some(d0));
        assert_eq!(
            days_of(&h, &Marks::default(), d0, d0 + 1, d0, MON),
            vec![Outside, Future]
        );
    }

    #[test]
    fn from_word_accepts_english_polish_and_german_state_words() {
        let cases = [
            // English
            ("done", Some(Mark::Done)),
            ("x", Some(Mark::Done)),
            ("yes", Some(Mark::Done)),
            ("skipped", Some(Mark::Skipped)),
            ("skip", Some(Mark::Skipped)),
            ("cancelled", Some(Mark::Skipped)),
            ("open", Some(Mark::Open)),
            ("none", Some(Mark::Open)),
            ("todo", Some(Mark::Open)),
            ("undo", Some(Mark::Open)),
            ("no", Some(Mark::Open)),
            // Polish
            ("zrobione", Some(Mark::Done)),
            ("zrobiony", Some(Mark::Done)),
            ("zrobiono", Some(Mark::Done)),
            ("tak", Some(Mark::Done)),
            ("pominięte", Some(Mark::Skipped)),
            ("pominiete", Some(Mark::Skipped)),
            ("pominięty", Some(Mark::Skipped)),
            ("pominiety", Some(Mark::Skipped)),
            ("pomiń", Some(Mark::Skipped)),
            ("pomin", Some(Mark::Skipped)),
            ("brak", Some(Mark::Open)),
            ("nie", Some(Mark::Open)),
            ("otwarte", Some(Mark::Open)),
            // German (with umlauts, ASCII digraphs, and stripped diacritics)
            ("erledigt", Some(Mark::Done)),
            ("fertig", Some(Mark::Done)),
            ("ja", Some(Mark::Done)),
            ("übersprungen", Some(Mark::Skipped)),
            ("uebersprungen", Some(Mark::Skipped)),
            ("ubersprungen", Some(Mark::Skipped)),
            ("überspringen", Some(Mark::Skipped)),
            ("ueberspringen", Some(Mark::Skipped)),
            ("uberspringen", Some(Mark::Skipped)),
            ("abgebrochen", Some(Mark::Skipped)),
            ("offen", Some(Mark::Open)),
            ("keine", Some(Mark::Open)),
            ("kein", Some(Mark::Open)),
            ("nein", Some(Mark::Open)),
            ("rückgängig", Some(Mark::Open)),
            ("rueckgaengig", Some(Mark::Open)),
            ("ruckgangig", Some(Mark::Open)),
            // Rejected inputs
            ("", None),
            ("może", None),
            ("vielleicht", None),
            ("erledigt ", None),
        ];
        for (word, want) in cases {
            assert_eq!(Mark::from_word(word), want, "word: {word:?}");
        }
    }
}
