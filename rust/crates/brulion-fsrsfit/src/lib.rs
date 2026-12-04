//! FSRS-6's parameters fitted to one's own reviews — the port of the C++ core module `fsrsfit`
//! (`src/core/fsrsfit`; docs/SYNTAX.md §15 "Fitting the parameters").
//!
//! The flashcards' review log (`Fiszki/Powtórki …`, `Flashcards/Reviews …`) read back, each card's
//! reviews replayed through FSRS-6 as the built-in flashcards extension schedules them
//! (`src/core/extensions/builtin/fiszki.luau`, a port of py-fsrs), and the 21 parameters moved to
//! predict the recalls and lapses better: the mean log loss of the recall predicted at each review
//! a day or more after the last, minimised by Adam with exact gradients (forward-mode, dual
//! numbers), the parameters kept inside fsrs-rs's bounds, with a weak pull towards where they
//! started so a short log moves them little. Pure and UI-free; the log comes from anywhere (a
//! sync), so a line that is none is skipped and the sizes are bounded.
//!
//! # Where it matches Qt on purpose
//!
//! * The log line's pattern was PCRE2 (`QRegularExpression`) without Unicode properties: `\d` and
//!   `\s` are ASCII there, so here they are `[0-9]` and `(?-u:\s)` (space, `\t`, `\n`, `\v`, `\f`,
//!   `\r`); a non-breaking space or an Arabic-Indic digit is no separator and no digit.
//! * PCRE2's `$` also matches before a newline that ends the subject: [`is_log_path`] takes
//!   `"Fiszki/Powtórki 2026-11.md\n"` as the C++ does (pinned by a test).
//! * Dates are `QDate`'s: proleptic Gregorian, year 0 invalid, the Julian day number as minutes'
//!   base; times are `QTime(h, m)`'s (0–23, 0–59).
//! * A grade or state word is matched after `QString::toLower()`, here `str::to_lowercase()` (the
//!   two differ only for a final sigma, which no word has).
//!
//! The arithmetic follows the C++ operation by operation (`a^b` as `exp(b·ln a)`, the same
//! order of products), so results agree to the last bits on the same platform's `libm`.

#![forbid(unsafe_code)]

use regex::Regex;
use std::collections::HashMap;
use std::ops::{Add, Div, Mul, Neg, Sub};
use std::sync::LazyLock;

/// The number of FSRS-6's parameters.
pub const PARAM_COUNT: usize = 21;
/// The papers' w0 … w20.
pub type Weights = [f64; PARAM_COUNT];

const S_MIN: f64 = 0.001;
const MINUTES_A_DAY: i64 = 1440;

/// py-fsrs 6.3.3's (and fsrs-rs's) default parameters.
pub const DEFAULT_WEIGHTS: Weights = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];

/// py-fsrs 6.3.3's (and fsrs-rs's) default parameters.
pub fn default_weights() -> &'static Weights {
    &DEFAULT_WEIGHTS
}

/// fsrs-rs's bounds of FSRS-6's parameters (its parameter clipper with one relearning step and
/// short-term scheduling on, as the extension schedules).
const BOUNDS: [(f64, f64); PARAM_COUNT] = [
    (S_MIN, 100.0),
    (S_MIN, 100.0),
    (S_MIN, 100.0),
    (S_MIN, 100.0),
    (1.0, 10.0),
    (0.001, 4.0),
    (0.001, 4.0),
    (0.001, 0.75),
    (0.0, 4.5),
    (0.0, 0.8),
    (0.001, 3.5),
    (0.001, 5.0),
    (0.001, 0.25),
    (0.001, 0.9),
    (0.0, 4.0),
    (0.0, 1.0),
    (1.0, 6.0),
    (0.0, 2.0),
    (0.0, 2.0),
    (0.01, 0.8),
    (0.1, 0.8),
];

/// `w` inside fsrs-rs's bounds (its parameter clipper for FSRS-6; a NaN is the default's value).
pub fn clipped(w: &Weights) -> Weights {
    std::array::from_fn(|i| {
        if w[i].is_nan() {
            DEFAULT_WEIGHTS[i]
        } else {
            w[i].clamp(BOUNDS[i].0, BOUNDS[i].1)
        }
    })
}

// ---- forward-mode derivatives -------------------------------------------------------------------

/// The scalar operations FSRS needs, for plain numbers and dual numbers alike.
trait Real:
    Copy
    + From<f64>
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
{
    fn value(self) -> f64;
    fn exp_of(self) -> Self;
    fn ln_of(self) -> Self;
}

impl Real for f64 {
    fn value(self) -> f64 {
        self
    }
    fn exp_of(self) -> Self {
        self.exp()
    }
    fn ln_of(self) -> Self {
        self.ln()
    }
}

/// A number with its derivatives by the 21 parameters.
#[derive(Clone, Copy, Debug)]
struct Dual {
    v: f64,
    d: [f64; PARAM_COUNT],
}

impl From<f64> for Dual {
    fn from(v: f64) -> Self {
        Self {
            v,
            d: [0.0; PARAM_COUNT],
        }
    }
}

impl Dual {
    /// The number `value` whose derivatives are ka a' + kb b'.
    fn linear(value: f64, a: &Dual, ka: f64, b: &Dual, kb: f64) -> Dual {
        Dual {
            v: value,
            d: std::array::from_fn(|i| ka * a.d[i] + kb * b.d[i]),
        }
    }

    /// f(a) with f'(a) = `slope`.
    fn chain(a: &Dual, value: f64, slope: f64) -> Dual {
        Dual::linear(value, a, slope, &Dual::from(0.0), 0.0)
    }
}

impl Add for Dual {
    type Output = Dual;
    fn add(self, b: Dual) -> Dual {
        Dual::linear(self.v + b.v, &self, 1.0, &b, 1.0)
    }
}

impl Sub for Dual {
    type Output = Dual;
    fn sub(self, b: Dual) -> Dual {
        Dual::linear(self.v - b.v, &self, 1.0, &b, -1.0)
    }
}

impl Neg for Dual {
    type Output = Dual;
    fn neg(self) -> Dual {
        Dual::chain(&self, -self.v, -1.0)
    }
}

impl Mul for Dual {
    type Output = Dual;
    fn mul(self, b: Dual) -> Dual {
        Dual::linear(self.v * b.v, &self, b.v, &b, self.v)
    }
}

impl Div for Dual {
    type Output = Dual;
    fn div(self, b: Dual) -> Dual {
        self * Dual::chain(&b, 1.0 / b.v, -1.0 / (b.v * b.v))
    }
}

impl Real for Dual {
    fn value(self) -> f64 {
        self.v
    }
    fn exp_of(self) -> Self {
        let e = self.v.exp();
        Dual::chain(&self, e, e)
    }
    fn ln_of(self) -> Self {
        Dual::chain(&self, self.v.ln(), 1.0 / self.v)
    }
}

/// a^b for a > 0.
fn pow_of<T: Real>(a: T, b: T) -> T {
    (b * a.ln_of()).exp_of()
}

fn max_of<T: Real>(a: T, b: T) -> T {
    if a.value() >= b.value() { a } else { b }
}

fn min_of<T: Real>(a: T, b: T) -> T {
    if a.value() <= b.value() { a } else { b }
}

fn clamp_of<T: Real>(x: T, lo: f64, hi: f64) -> T {
    max_of(min_of(x, T::from(hi)), T::from(lo))
}

fn c<T: Real>(x: f64) -> T {
    T::from(x)
}

// ---- FSRS-6 (the extension's port of py-fsrs 6.3.3) ----------------------------------------------

struct Model<'a, T: Real> {
    w: &'a [T; PARAM_COUNT],
    decay: T,
    factor: T,
    /// (The mean difficulty reverts to it.)
    easy_difficulty: T,
}

impl<'a, T: Real> Model<'a, T> {
    fn new(w: &'a [T; PARAM_COUNT]) -> Self {
        let decay = -w[20];
        let factor = pow_of(c(0.9), c::<T>(1.0) / decay) - c(1.0);
        let mut m = Model {
            w,
            decay,
            factor,
            easy_difficulty: c(0.0),
        };
        m.easy_difficulty = m.initial_difficulty(4);
        m
    }

    fn recall(&self, days: T, s: T) -> T {
        pow_of(c::<T>(1.0) + self.factor * days / s, self.decay)
    }

    fn clamp_s(&self, s: T) -> T {
        max_of(s, c(S_MIN))
    }

    fn initial_difficulty(&self, g: i32) -> T {
        self.w[4] - (self.w[5] * c(f64::from(g - 1))).exp_of() + c(1.0)
    }

    fn short_term(&self, s: T, g: i32) -> T {
        let w = self.w;
        let mut inc = (w[17] * (c::<T>(f64::from(g - 3)) + w[18])).exp_of() * pow_of(s, -w[19]);
        if g >= 2 {
            inc = max_of(inc, c(1.0));
        }
        self.clamp_s(s * inc)
    }

    fn next_difficulty(&self, d: T, g: i32) -> T {
        let w = self.w;
        let delta = -(w[6] * c(f64::from(g - 3)));
        let damped = d + (c::<T>(10.0) - d) * delta / c(9.0);
        clamp_of(
            w[7] * self.easy_difficulty + (c::<T>(1.0) - w[7]) * damped,
            1.0,
            10.0,
        )
    }

    fn forget(&self, d: T, s: T, r: T) -> T {
        let w = self.w;
        let long_term = w[11]
            * pow_of(d, -w[12])
            * (pow_of(s + c(1.0), w[13]) - c(1.0))
            * ((c::<T>(1.0) - r) * w[14]).exp_of();
        min_of(long_term, s / (w[17] * w[18]).exp_of())
    }

    fn remembered(&self, d: T, s: T, r: T, g: i32) -> T {
        let w = self.w;
        let hard = if g == 2 { w[15] } else { c(1.0) };
        let easy = if g == 4 { w[16] } else { c(1.0) };
        s * (c::<T>(1.0)
            + w[8].exp_of()
                * (c::<T>(11.0) - d)
                * pow_of(s, -w[9])
                * (((c::<T>(1.0) - r) * w[10]).exp_of() - c(1.0))
                * hard
                * easy)
    }
}

#[derive(Clone, Copy)]
struct State<T: Real> {
    s: T,
    d: T,
}

/// The state after grade `g` `days` whole days after `before` (`None`: the card's first review).
fn step<T: Real>(m: &Model<'_, T>, before: Option<&State<T>>, g: i32, days: f64) -> State<T> {
    let Some(before) = before else {
        return State {
            s: m.clamp_s(m.w[(g - 1) as usize]),
            d: clamp_of(m.initial_difficulty(g), 1.0, 10.0),
        };
    };
    let d = m.next_difficulty(before.d, g);
    if days < 1.0 {
        return State {
            s: m.short_term(before.s, g),
            d,
        };
    }
    let r = m.recall(c(days), before.s);
    let s = if g == 1 {
        m.forget(before.d, before.s, r)
    } else {
        m.remembered(before.d, before.s, r, g)
    };
    State { s: m.clamp_s(s), d }
}

/// A card's memory in FSRS: its stability (days to fall to 90 % recall) and difficulty (1 … 10).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Memory {
    pub stability: f64,
    pub difficulty: f64,
}

/// The memory after a grade `days` whole days after the last review (`before` `None`: the card's
/// first review), as the flashcards extension's FSRS-6 computes it. A grade outside 1 … 4 is the
/// nearest.
pub fn next(w: &Weights, before: Option<&Memory>, grade: i32, days: f64) -> Memory {
    let m = Model::new(w);
    let b = before.map(|b| State {
        s: b.stability,
        d: b.difficulty,
    });
    let s = step(&m, b.as_ref(), grade.clamp(1, 4), days);
    Memory {
        stability: s.s,
        difficulty: s.d,
    }
}

/// The probability of recall `days` after a review that left `stability`.
pub fn retrievability(w: &Weights, days: f64, stability: f64) -> f64 {
    Model::new(w).recall(days, stability)
}

// ---- the review log -----------------------------------------------------------------------------

/// One grade of the review log.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Review {
    /// What names the card: its id (`<!--id-->` at the line's end), else its words.
    pub card: String,
    /// Local wall-clock minutes (only their differences count): `QDate::toJulianDay()` × 1440 plus
    /// the minutes of the day.
    pub minute: i64,
    /// 1 Again, 2 Hard, 3 Good, 4 Easy.
    pub grade: i32,
    /// The card's state before it: 0 new, 1 learning, 2 review, 3 relearning.
    pub state: i32,
}

/// Is `path` (a vault path) a page of the review log — `Fiszki/Powtórki 2026-11.md`,
/// `Flashcards/Reviews 2026-11.md` — whichever language the notebook writes?
pub fn is_log_path(path: &str) -> bool {
    // (`\n?\z`: PCRE2's `$`, which also matches before a final newline.)
    static PAGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:Fiszki/Powtórki|Flashcards/Reviews) [0-9]{4}-[0-9][0-9]\.md\n?\z")
            .expect("valid pattern")
    });
    PAGE.is_match(path)
}

// The log's words (both languages, as the extension reads them; lower case).
const GRADE_WORDS: [(&str, i32); 9] = [
    ("again", 1),
    ("hard", 2),
    ("good", 3),
    ("easy", 4),
    ("znowu", 1),
    ("trudne", 2),
    ("dobrze", 3),
    ("łatwe", 4),
    ("latwe", 4),
];
const STATE_WORDS: [(&str, i32); 9] = [
    ("new", 0),
    ("learning", 1),
    ("review", 2),
    ("relearning", 3),
    ("nowa", 0),
    ("nauka", 1),
    ("powtórka", 2),
    ("powtorka", 2),
    ("ponowna", 3),
];

/// The value of `word` (any case) in `words`.
fn value_of(words: &[(&str, i32)], word: &str) -> Option<i32> {
    let lower = word.to_lowercase();
    words.iter().find(|(w, _)| *w == lower).map(|&(_, v)| v)
}

/// The log's line (PCRE2's ASCII `\s` and `\d`: see the crate's documentation).
static LOG_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?-u:\s)*[-*](?-u:\s)+([0-9]{4})-([0-9][0-9])-([0-9][0-9]) ([0-9][0-9]?):([0-9][0-9]) ",
        r"([^\t\n\x0B\x0C\r ·]+)(?-u:\s)*·(?-u:\s)*([^·]*?)(?-u:\s)*·(?-u:\s)*(.*?)(?-u:\s)*$"
    ))
    .expect("valid pattern")
});

/// What names the card of a line's last part: the id in its closing comment, else its words.
fn card_of(rest: &str) -> &str {
    static ID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"<!--(?-u:\s)*([0-9A-Za-z_-]+)(?-u:\s)*-->\n?\z").expect("valid pattern")
    });
    ID.captures(rest)
        .and_then(|m| m.get(1))
        .map_or(rest, |id| id.as_str())
}

/// The Julian day of a valid proleptic Gregorian date (`QDate::toJulianDay()`), `None` for a date
/// that is none (`QDate`'s rules: no year 0).
fn julian_day(year: i64, month: i64, day: i64) -> Option<i64> {
    if year == 0 || !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > days_in_month {
        return None;
    }
    // (QDate counts no year 0: 1 BC is year −1.)
    let y = if year < 0 { year + 1 } else { year };
    let a = (14 - month) / 12;
    let y = y + 4800 - a;
    let m = month + 12 * a - 3;
    Some(
        day + (153 * m + 2) / 5 + 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400)
            - 32045,
    )
}

/// The review of a log line, `None` for none.
fn review_of(line: &str) -> Option<Review> {
    let m = LOG_LINE.captures(line)?;
    let number = |i: usize| -> i64 { m[i].parse().unwrap_or(-1) };
    let date = julian_day(number(1), number(2), number(3))?;
    let (hour, minute) = (number(4), number(5));
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return None;
    }
    let grade = value_of(&GRADE_WORDS, &m[6])?;
    let state = value_of(&STATE_WORDS, &m[7])?;
    let card = card_of(&m[8]);
    if card.is_empty() {
        return None;
    }
    Some(Review {
        card: card.to_owned(),
        minute: date * MINUTES_A_DAY + hour * 60 + minute,
        grade,
        state,
    })
}

/// The reviews of a review-log page's text (docs/SYNTAX.md "The review log"), in its order:
/// `- 2026-11-20 18:30 dobrze · nowa · Stolica Peru <!--3fa2b1c0-->`, Polish or English words.
pub fn parse_log(text: &str) -> Vec<Review> {
    text.split('\n').filter_map(review_of).collect()
}

// ---- the log replayed ----------------------------------------------------------------------------

/// How [`fit`] runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Adam's steps over the whole log.
    pub iterations: u32,
    pub learning_rate: f64,
    /// Scored reviews (a day or more after the last) needed to fit at all.
    pub min_reviews: usize,
    /// The log's newest are used beyond it.
    pub max_reviews: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            iterations: 300,
            learning_rate: 0.04,
            min_reviews: 64,
            max_reviews: 200_000,
        }
    }
}

/// What [`fit`] found.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct FitResult {
    /// The fitted parameters, or the start's when not `fitted`.
    pub weights: Weights,
    /// False: too few reviews, or no better than the start.
    pub fitted: bool,
    /// Cards whose reviews start with their first (a new card's).
    pub cards: usize,
    /// Reviews scored (a day or more after the card's last).
    pub reviews: usize,
    /// The mean log loss with the start's parameters.
    pub loss_before: f64,
    /// … with the fitted ones (= `loss_before` when not fitted).
    pub loss_after: f64,
}

/// One card's reviews in time order, its first a new card's.
struct Sequence {
    grades: Vec<i32>,
    /// Whole days since the review before (0 for the first).
    days: Vec<f64>,
}

struct Prepared {
    cards: Vec<Sequence>,
    scored: usize,
}

/// The newest `max_reviews` reviews of `log` (all for `None`) with a grade, oldest first.
fn newest(log: &[Review], max_reviews: Option<usize>) -> Vec<&Review> {
    let mut sorted: Vec<&Review> = log.iter().filter(|r| (1..=4).contains(&r.grade)).collect();
    sorted.sort_by_key(|r| r.minute); // (stable)
    if let Some(max) = max_reviews
        && sorted.len() > max
    {
        sorted.drain(..sorted.len() - max);
    }
    sorted
}

/// `reviews` by card, each card's in their order, the cards in the order of their first.
fn by_card<'a>(reviews: &[&'a Review]) -> Vec<Vec<&'a Review>> {
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<Vec<&Review>> = Vec::new();
    for &r in reviews {
        let at = *index.entry(r.card.as_str()).or_insert_with(|| {
            out.push(Vec::new());
            out.len() - 1
        });
        out[at].push(r);
    }
    out
}

fn sequence_of(reviews: &[&Review]) -> Sequence {
    let mut seq = Sequence {
        grades: Vec::with_capacity(reviews.len()),
        days: Vec::with_capacity(reviews.len()),
    };
    for (i, r) in reviews.iter().enumerate() {
        let gap = if i == 0 {
            0
        } else {
            r.minute - reviews[i - 1].minute
        };
        seq.grades.push(r.grade);
        seq.days.push((gap / MINUTES_A_DAY) as f64);
    }
    seq
}

fn prepare(log: &[Review], max_reviews: Option<usize>) -> Prepared {
    let reviews = newest(log, max_reviews);
    let mut out = Prepared {
        cards: Vec::new(),
        scored: 0,
    };
    for card in by_card(&reviews) {
        if card[0].state != 0 {
            continue; // reviewed before the log began
        }
        let seq = sequence_of(&card);
        out.scored += seq.days.iter().filter(|&&d| d >= 1.0).count();
        out.cards.push(seq);
    }
    out
}

/// The summed log loss of the scored reviews of `p` under `w`.
fn summed_loss<T: Real>(p: &Prepared, w: &[T; PARAM_COUNT]) -> T {
    let m = Model::new(w);
    let mut sum = c::<T>(0.0);
    for seq in &p.cards {
        let mut state = step(&m, None, seq.grades[0], 0.0);
        for i in 1..seq.grades.len() {
            let g = seq.grades[i];
            let days = seq.days[i];
            if days >= 1.0 {
                let r = clamp_of(m.recall(c(days), state.s), 1e-6, 1.0 - 1e-6);
                sum = sum
                    - if g > 1 {
                        r.ln_of()
                    } else {
                        (c::<T>(1.0) - r).ln_of()
                    };
            }
            state = step(&m, Some(&state), g, days);
        }
    }
    sum
}

fn mean_loss(p: &Prepared, w: &Weights) -> f64 {
    if p.scored == 0 {
        0.0
    } else {
        summed_loss(p, w) / p.scored as f64
    }
}

/// The objective Adam minimises: the mean loss and a weak pull towards `start`, its derivatives.
fn objective(p: &Prepared, w: &Weights, start: &Weights) -> Dual {
    let x: [Dual; PARAM_COUNT] = std::array::from_fn(|i| {
        let mut x = Dual::from(w[i]);
        x.d[i] = 1.0;
        x
    });
    let scored = Dual::from(p.scored as f64);
    let total = summed_loss(p, &x) / scored;
    // As much as one review per parameter changed by its own size: a short log moves them little.
    let mut pull = Dual::from(0.0);
    for i in 0..PARAM_COUNT {
        let change = (x[i] - Dual::from(start[i])) / Dual::from(start[i].abs() + 0.1);
        pull = pull + change * change;
    }
    total + pull / scored
}

/// Adam's moments (its usual betas).
struct Adam {
    rate: f64,
    m1: [f64; PARAM_COUNT],
    m2: [f64; PARAM_COUNT],
}

impl Adam {
    /// `w` moved against the gradient of `f` at step `t` (1, 2, …).
    #[allow(clippy::needless_range_loop)] // (five arrays walked in step)
    fn step(&mut self, mut w: Weights, f: &Dual, t: u32) -> Weights {
        let t = t as i32;
        for i in 0..PARAM_COUNT {
            // The first stabilities span 0.001 … 100 days: they move by their logarithm (a step
            // is a factor, as fast for 0.2 as for 50).
            let log_scale = i < 4;
            let raw = if log_scale { f.d[i] * w[i] } else { f.d[i] };
            let g = if raw.is_finite() { raw } else { 0.0 };
            self.m1[i] = 0.9 * self.m1[i] + 0.1 * g;
            self.m2[i] = 0.999 * self.m2[i] + 0.001 * g * g;
            let mh = self.m1[i] / (1.0 - 0.9f64.powi(t));
            let vh = self.m2[i] / (1.0 - 0.999f64.powi(t));
            let step = self.rate * mh / (vh.sqrt() + 1e-8);
            w[i] = if log_scale {
                w[i] * (-step).exp()
            } else {
                w[i] - step
            };
        }
        w
    }
}

/// Adam from `from` over `p`'s objective, each step clipped to the bounds; the best point seen.
fn descend(p: &Prepared, from: &Weights, options: &Options) -> Weights {
    let mut w = *from;
    let mut best = *from;
    let mut best_objective = objective(p, from, from).v;
    let mut adam = Adam {
        rate: options.learning_rate,
        m1: [0.0; PARAM_COUNT],
        m2: [0.0; PARAM_COUNT],
    };
    for t in 1..=options.iterations {
        let f = objective(p, &w, from);
        if !f.v.is_finite() {
            break;
        }
        if f.v < best_objective {
            best_objective = f.v;
            best = w;
        }
        w = clipped(&adam.step(w, &f, t));
    }
    let last = objective(p, &w, from).v;
    if last.is_finite() && last < best_objective {
        w
    } else {
        best
    }
}

/// The mean log loss of `w` over `log`'s scored reviews (0 when there are none).
pub fn log_loss(log: &[Review], w: &Weights) -> f64 {
    mean_loss(&prepare(log, None), w)
}

/// The parameters that predict `log`'s recalls best, from `start`. Only the cards whose first
/// review in the log is a new card's are replayed (a card reviewed before the log began has a
/// state the log does not tell); same-day reviews move the state by FSRS's short-term formula and
/// are not scored.
pub fn fit(log: &[Review], start: &Weights, options: &Options) -> FitResult {
    let from = clipped(start);
    let p = prepare(log, Some(options.max_reviews));
    let loss = mean_loss(&p, &from);
    let mut r = FitResult {
        weights: from,
        fitted: false,
        cards: p.cards.len(),
        reviews: p.scored,
        loss_before: loss,
        loss_after: loss,
    };
    if p.scored < options.min_reviews.max(1) {
        return r;
    }
    let best = descend(&p, &from, options);
    let after = mean_loss(&p, &best);
    if after.is_finite() && after < r.loss_before {
        r.weights = best;
        r.loss_after = after;
        r.fitted = true;
    }
    r
}
