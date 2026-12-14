//! Core domain types (Habit, Mark, Marks, Check, Stats, DayState) and streak/grid statistics.

use std::collections::BTreeMap;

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
    pub name: String,
    pub key: String,
    pub schedule_text: String,
    pub schedule: Option<Schedule>,
    pub start: Option<i64>,
    pub path: String,
    /// 0-based (0 for a page).
    pub line: i64,
    pub reference: String,
    pub is_page: bool,
    pub duplicate: bool,
}

impl Habit {
    pub fn valid(&self) -> bool {
        self.schedule.is_some() && !self.key.is_empty() && !self.duplicate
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
    use super::Mark;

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
