//! FSRS-6 scheduling math (port of py-fsrs 6.3.3 + ts-fsrs 6 deterministic FNV-1a/Mulberry32 fuzz)
//! and Obsidian Spaced Repetition whole-note SM-2 scheduling (`osr_schedule`).

use std::collections::HashMap;

use brulion_plugin_sdk::Value;

use crate::settings::Settings;

pub const DEFAULT_W: [f64; 21] = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];

const S_MIN: f64 = 0.001;
const FUZZ_RANGES: [(f64, f64, f64); 3] = [
    (2.5, 7.0, 0.15),
    (7.0, 20.0, 0.1),
    (20.0, f64::INFINITY, 0.05),
];

#[derive(Debug, Clone)]
pub struct FsrsWeights {
    pub w: [f64; 21],
    pub decay: f64,
    pub factor: f64,
    sm2_scale: f64,
}

impl Default for FsrsWeights {
    fn default() -> Self {
        Self::from_array(DEFAULT_W)
    }
}

impl FsrsWeights {
    pub fn from_array(w: [f64; 21]) -> Self {
        let decay = -w[20];
        let factor = 0.9_f64.powf(1.0 / decay) - 1.0;
        let sm2_scale = w[8].exp() * (((1.0 - 0.9) * w[10]).exp() - 1.0);
        Self {
            w,
            decay,
            factor,
            sm2_scale,
        }
    }

    pub fn from_value(given: Option<&Value>) -> Self {
        Self::parse(given).map(Self::from_array).unwrap_or_default()
    }

    pub fn parse(given: Option<&Value>) -> Option<[f64; 21]> {
        let given = given?;
        let mut nums = Vec::with_capacity(21);
        match given {
            Value::Array(arr) => {
                if arr.len() != 21 {
                    return None;
                }
                for item in arr {
                    let x = value_to_f64(item)?;
                    if !x.is_finite() {
                        return None;
                    }
                    nums.push(x);
                }
            }
            Value::String(s) => {
                for part in s.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
                    if part.is_empty() {
                        continue;
                    }
                    let x: f64 = part.parse().ok()?;
                    if !x.is_finite() {
                        return None;
                    }
                    nums.push(x);
                }
                if nums.len() != 21 {
                    return None;
                }
            }
            _ => return None,
        }
        let arr: [f64; 21] = nums.try_into().ok()?;
        for &init_s in &arr[0..4] {
            if init_s <= 0.0 {
                return None;
            }
        }
        if arr[20] > 0.0 && arr[20] <= 1.0 {
            Some(arr)
        } else {
            None
        }
    }

    pub fn initial_stability(&self, g: i32) -> f64 {
        clamp_s(self.w[(g - 1) as usize])
    }

    pub fn initial_difficulty(&self, g: i32, clamp: bool) -> f64 {
        let d = self.w[4] - (self.w[5] * f64::from(g - 1)).exp() + 1.0;
        if clamp { clamp_d(d) } else { d }
    }

    pub fn retrievability(&self, elapsed: f64, s: f64) -> f64 {
        (1.0 + self.factor * elapsed / s).powf(self.decay)
    }

    pub fn next_interval(&self, st: &Settings, s: f64) -> i64 {
        let i = round_even(s / self.factor * (st.retention.powf(1.0 / self.decay) - 1.0));
        i.clamp(1, st.max_interval)
    }

    pub fn short_term_stability(&self, s: f64, g: i32) -> f64 {
        let mut inc = (self.w[17] * (f64::from(g) - 3.0 + self.w[18])).exp() * s.powf(-self.w[19]);
        if g >= 2 {
            inc = inc.max(1.0);
        }
        clamp_s(s * inc)
    }

    pub fn next_difficulty(&self, d: f64, g: i32) -> f64 {
        let delta = -(self.w[6] * f64::from(g - 3));
        let damped = d + (10.0 - d) * delta / 9.0;
        clamp_d(self.w[7] * self.initial_difficulty(4, false) + (1.0 - self.w[7]) * damped)
    }

    pub fn forget_stability(&self, d: f64, s: f64, r: f64) -> f64 {
        let long = self.w[11]
            * d.powf(-self.w[12])
            * ((s + 1.0).powf(self.w[13]) - 1.0)
            * ((1.0 - r) * self.w[14]).exp();
        let short = s / (self.w[17] * self.w[18]).exp();
        long.min(short)
    }

    pub fn recall_stability(&self, d: f64, s: f64, r: f64, g: i32) -> f64 {
        let hard = if g == 2 { self.w[15] } else { 1.0 };
        let easy = if g == 4 { self.w[16] } else { 1.0 };
        s * (1.0
            + self.w[8].exp()
                * (11.0 - d)
                * s.powf(-self.w[9])
                * (((1.0 - r) * self.w[10]).exp() - 1.0)
                * hard
                * easy)
    }

    pub fn next_stability(&self, d: f64, s: f64, r: f64, g: i32) -> f64 {
        clamp_s(if g == 1 {
            self.forget_stability(d, s, r)
        } else {
            self.recall_stability(d, s, r, g)
        })
    }

    /// fsrs-rs `memory_state_from_sm2`: stability & difficulty an SM-2 card stands for.
    pub fn memory_from_sm2(&self, ease: f64, interval: f64) -> (f64, f64) {
        let s = interval.max(S_MIN);
        let d = 11.0 - (ease - 1.0) / (self.sm2_scale * s.powf(-self.w[9]));
        (s, clamp_d(d))
    }
}

#[derive(Debug, Clone, Default)]
pub struct Memory {
    /// 0 new, 1 learning, 2 review, 3 relearning
    pub state: i32,
    pub step: i64,
    pub s: f64,
    pub d: f64,
    /// local minutes; 0 while new
    pub due: i64,
    /// last review in local minutes
    pub last: Option<i64>,
    pub reps: i64,
    pub lapses: i64,
    /// scheduled days (0 while learning)
    pub ivl: i64,
}

impl Memory {
    pub fn is_learning(&self) -> bool {
        self.state == 1 || self.state == 3
    }
}

pub fn round_even(x: f64) -> i64 {
    let f = x.floor();
    let r = x - f;
    if r > 0.5 {
        (f + 1.0) as i64
    } else if r < 0.5 {
        f as i64
    } else {
        let fi = f as i64;
        if fi % 2 == 0 { fi } else { fi + 1 }
    }
}

pub fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

pub fn clamp_d(d: f64) -> f64 {
    d.clamp(1.0, 10.0)
}

pub fn clamp_s(s: f64) -> f64 {
    s.max(S_MIN)
}

/// FNV-1a over UTF-8 bytes, matching ts-fsrs `fnv1a32`.
pub fn fnv1a32(s: &str) -> u32 {
    fnv1a32_update(2_166_136_261, s.as_bytes())
}

pub fn fnv1a32_update(mut h: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(16_777_619);
    }
    h
}

pub fn fnv1a32_usize(h: u32, mut n: usize) -> u32 {
    let mut buf = [0u8; 20];
    let mut idx = buf.len();
    if n == 0 {
        idx -= 1;
        buf[idx] = b'0';
    } else {
        while n > 0 {
            idx -= 1;
            buf[idx] = b'0' + (n % 10) as u8;
            n /= 10;
        }
    }
    fnv1a32_update(h, &buf[idx..])
}

/// First output of Mulberry32 seeded with `seed`, in `[0, 1)`.
pub fn mulberry32(seed: u32) -> f64 {
    let mut t = seed.wrapping_add(0x6D2B_79F5);
    t = (t ^ (t >> 15)).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
    f64::from(t ^ (t >> 14)) / 4_294_967_296.0
}

pub fn fuzz_range(st: &Settings, days: f64) -> (i64, i64) {
    let mut delta = 1.0;
    for &(lo, hi, factor) in &FUZZ_RANGES {
        delta += factor * (days.min(hi) - lo).max(0.0);
    }
    let lo = round_even(days - delta).max(2);
    let hi = round_even(days + delta).min(st.max_interval);
    (lo.min(hi), hi)
}

pub fn fuzzed(st: &Settings, days: i64, draw: f64) -> i64 {
    if (days as f64) < 2.5 {
        return days;
    }
    let (lo, hi) = fuzz_range(st, days as f64);
    let span = (hi - lo + 1) as f64;
    ((draw * span + lo as f64).floor() as i64).min(st.max_interval)
}

/// Card memory after a review with grade `g` (1 Again, 2 Hard, 3 Good, 4 Easy) at minute `now`.
pub fn review(st: &Settings, m0: &Memory, g: i32, now: i64, seed: &str) -> Memory {
    let w = &st.weights;
    let mut m = m0.clone();
    let mut state = if m.state == 0 { 1 } else { m.state };
    let days = m.last.map(|last| (now - last).div_euclid(1440));
    let retriev = |s: f64| w.retrievability(days.unwrap_or(0).max(0) as f64, s);

    let mut next_minutes: Option<f64> = None;
    let mut next_days: Option<i64> = None;
    let fresh = m.state == 0 || m.s <= 0.0 || m.d <= 0.0;

    if state == 1 || state == 3 {
        let steps = if state == 1 {
            &st.learning
        } else {
            &st.relearning
        };
        if fresh {
            m.s = w.initial_stability(g);
            m.d = w.initial_difficulty(g, true);
        } else if days.is_some_and(|d| d < 1) {
            m.s = w.short_term_stability(m.s, g);
            m.d = w.next_difficulty(m.d, g);
        } else {
            m.s = w.next_stability(m.d, m.s, retriev(m.s), g);
            m.d = w.next_difficulty(m.d, g);
        }
        let step_len = steps.len() as i64;
        if step_len == 0 || (m.step >= step_len && g >= 2) {
            state = 2;
            m.step = 0;
            next_days = Some(w.next_interval(st, m.s));
        } else if g == 1 {
            m.step = 0;
            next_minutes = Some(steps[0]);
        } else if g == 2 {
            if m.step == 0 && step_len == 1 {
                next_minutes = Some(steps[0] * 1.5);
            } else if m.step == 0 {
                next_minutes = Some((steps[0] + steps[1]) / 2.0);
            } else {
                next_minutes = Some(steps[m.step as usize]);
            }
        } else if g == 3 {
            if m.step + 1 == step_len {
                state = 2;
                m.step = 0;
                next_days = Some(w.next_interval(st, m.s));
            } else {
                m.step += 1;
                next_minutes = Some(steps[m.step as usize]);
            }
        } else {
            state = 2;
            m.step = 0;
            next_days = Some(w.next_interval(st, m.s));
        }
    } else {
        if days.is_some_and(|d| d < 1) {
            m.s = w.short_term_stability(m.s, g);
        } else {
            m.s = w.next_stability(m.d, m.s, retriev(m.s), g);
        }
        m.d = w.next_difficulty(m.d, g);
        if g == 1 {
            m.lapses += 1;
            if st.relearning.is_empty() {
                next_days = Some(w.next_interval(st, m.s));
            } else {
                state = 3;
                m.step = 0;
                next_minutes = Some(st.relearning[0]);
            }
        } else {
            next_days = Some(w.next_interval(st, m.s));
        }
    }

    m.reps += 1;
    m.state = state;
    if let Some(mut nd) = next_days {
        if st.fuzz && state == 2 {
            let draw = mulberry32(fnv1a32(&format!("{seed}{}", m.reps)));
            nd = fuzzed(st, nd, draw);
        }
        m.ivl = nd;
        m.due = now + nd * 1440;
    } else {
        m.ivl = 0;
        m.due = now + js_round(next_minutes.unwrap_or(0.0));
    }
    m.last = Some(now);
    m
}

/// Obsidian Spaced Repetition whole-note SM-2 scheduling with load balancing.
pub fn osr_schedule(
    st: &Settings,
    response: i32,
    interval0: f64,
    ease0: f64,
    late: f64,
    histogram: Option<&HashMap<i64, i64>>,
) -> (f64, f64) {
    let late_days = late.floor().max(0.0);
    let mut interval = interval0.max(1.0);
    let mut ease = ease0;
    if response == 4 {
        ease += 20.0;
        interval = ((interval + late_days) * ease) / 100.0;
        interval *= st.easy_bonus;
    } else if response == 3 {
        interval = ((interval + late_days / 2.0) * ease) / 100.0;
    } else if response == 2 {
        ease = (ease - 20.0).max(130.0);
        interval = ((interval + late_days / 4.0) * st.lapses_interval_change).max(1.0);
    }

    if st.load_balance
        && let Some(h) = histogram
    {
        let mut ivl = js_round(interval);
        if ivl > 7 {
            let fuzz = if ivl <= 21 {
                1
            } else if ivl <= 180 {
                ((ivl as f64 * 0.05).floor() as i64).min(3)
            } else {
                ((ivl as f64 * 0.025).floor() as i64).min(7)
            };
            if h.contains_key(&ivl) {
                let mut best = ivl;
                let original = ivl;
                for i in 1..=fuzz {
                    let mut stop = false;
                    for candidate in [original - i, original + i] {
                        match h.get(&candidate) {
                            None => {
                                best = candidate;
                                stop = true;
                                break;
                            }
                            Some(&cnt) => {
                                if cnt < *h.get(&best).unwrap_or(&i64::MAX) {
                                    best = candidate;
                                }
                            }
                        }
                    }
                    if stop {
                        break;
                    }
                }
                ivl = best;
            }
        }
        interval = ivl as f64;
    }

    interval = interval.min(st.max_note_interval as f64);
    interval = js_round(interval * 10.0) as f64 / 10.0;
    (interval, ease)
}

pub fn value_to_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! Reference vectors. The FSRS rows come from running the real py-fsrs 6.3.3 wheel
    //! (`Scheduler.review_card`, `_next_interval`, `_get_fuzzed_interval`, `_short_term_stability`,
    //! `get_card_retrievability`, Python's `round`) with fuzzing off, or with `random` replaced by
    //! ts-fsrs 6.0.1's own `fnv1aMulberry32Rng(seed)()` (run in Node) for the fuzzed rows. The SM-2
    //! rows come from a verbatim Node port of obsidian-spaced-repetition's `osrSchedule` and
    //! `DueDateHistogram.findLeastUsedIntervalOverRange`. None of them was produced by this file's
    //! code; `plugins/fiszki/reference-vectors/` holds the generators. Rust minutes are `js_round`
    //! of py-fsrs's fractional minutes (5.5 min → 6).

    use super::*;
    use crate::settings::settings_of;
    use brulion_plugin_sdk::{Map, json};

    const TOL: f64 = 1e-9;
    /// The base local minute every vector's offsets are added to.
    const T: i64 = 29_000_000;
    /// `last` of a card never reviewed.
    const NONE: i64 = i64::MIN;

    fn close(got: f64, want: f64, what: &str) {
        assert!(
            (got - want).abs() <= TOL,
            "{what}: got {got:.17}, want {want:.17} (diff {:e})",
            (got - want).abs()
        );
    }

    fn settings(
        learning: &[f64],
        relearning: &[f64],
        retention: f64,
        max_ivl: i64,
        fuzz: bool,
    ) -> Settings {
        let mut st = settings_of(&Map::new());
        st.learning = learning.to_vec();
        st.relearning = relearning.to_vec();
        st.retention = retention;
        st.max_interval = max_ivl;
        st.fuzz = fuzz;
        st
    }

    fn defaults() -> Settings {
        settings(&[1.0, 10.0], &[10.0], 0.9, 36500, false)
    }

    /// One `review` call: the card before, the grade, and py-fsrs 6.3.3's card after.
    struct V {
        name: &'static str,
        state: i32,
        step: i64,
        s: f64,
        d: f64,
        last: i64,
        now: i64,
        g: i32,
        learning: &'static [f64],
        relearning: &'static [f64],
        retention: f64,
        max_ivl: i64,
        seed: &'static str,
        fuzz: bool,
        reps: i64,
        lapses: i64,
        out_state: i32,
        out_step: i64,
        out_s: f64,
        out_d: f64,
        out_ivl: i64,
        out_due: i64,
        out_lapses: i64,
    }

    #[rustfmt::skip]
    const REVIEWS: &[V] = &[
    V { name: "new_g1", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 0.212, out_d: 6.4133, out_ivl: 0, out_due: 1, out_lapses: 0 },
    V { name: "new_g2", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 1.2931, out_d: 5.112170705601056, out_ivl: 0, out_due: 6, out_lapses: 0 },
    V { name: "new_g3", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 1, out_s: 2.3065, out_d: 2.118103970459016, out_ivl: 0, out_due: 10, out_lapses: 0 },
    V { name: "new_g4", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 8.2956, out_d: 1.0, out_ivl: 8, out_due: 11520, out_lapses: 0 },
    V { name: "learning_step1_same_day_g1", state: 1, step: 1, s: 2.3065, d: 2.118103970459016, last: -10, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 0.7750839828558984, out_d: 7.394502741279718, out_ivl: 0, out_due: 1, out_lapses: 0 },
    V { name: "learning_step1_same_day_g2", state: 1, step: 1, s: 2.3065, d: 2.118103970459016, last: -10, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 1, out_s: 2.3065, out_d: 4.752858488532557, out_ivl: 0, out_due: 10, out_lapses: 0 },
    V { name: "learning_step1_same_day_g3", state: 1, step: 1, s: 2.3065, d: 2.118103970459016, last: -10, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 2.3065, out_d: 2.111214235785395, out_ivl: 2, out_due: 2880, out_lapses: 0 },
    V { name: "learning_step1_same_day_g4", state: 1, step: 1, s: 2.3065, d: 2.118103970459016, last: -10, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 3.946054067969477, out_d: 1.0, out_ivl: 4, out_due: 5760, out_lapses: 0 },
    V { name: "learning_step0_after_3_days_g1", state: 1, step: 0, s: 1.2931, d: 5.11, last: -4320, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 0.4310248316521896, out_d: 8.377918621296839, out_ivl: 0, out_due: 1, out_lapses: 0 },
    V { name: "learning_step0_after_3_days_g2", state: 1, step: 0, s: 1.2931, d: 5.11, last: -4320, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 5.35409229474191, out_d: 6.739018495296839, out_ivl: 0, out_due: 6, out_lapses: 0 },
    V { name: "learning_step0_after_3_days_g3", state: 1, step: 0, s: 1.2931, d: 5.11, last: -4320, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 1, out_s: 8.045664507385947, out_d: 5.100118369296839, out_ivl: 0, out_due: 10, out_lapses: 0 },
    V { name: "learning_step0_after_3_days_g4", state: 1, step: 0, s: 1.2931, d: 5.11, last: -4320, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 13.93997806588314, out_d: 3.461218243296839, out_ivl: 14, out_due: 20160, out_lapses: 0 },
    V { name: "review_after_12_days_g1", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 4, lapses: 1, out_state: 3, out_step: 0, out_s: 1.4221525486557165, out_d: 8.341762369296838, out_ivl: 0, out_due: 10, out_lapses: 2 },
    V { name: "review_after_12_days_g2", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 4, lapses: 1, out_state: 2, out_step: 0, out_s: 25.048690373648192, out_d: 6.665995369296838, out_ivl: 25, out_due: 36000, out_lapses: 1 },
    V { name: "review_after_12_days_g3", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 4, lapses: 1, out_state: 2, out_step: 0, out_s: 35.02276417300996, out_d: 4.9902283692968386, out_ivl: 35, out_due: 50400, out_lapses: 1 },
    V { name: "review_after_12_days_g4", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 4, lapses: 1, out_state: 2, out_step: 0, out_s: 56.86513501963035, out_d: 3.3144613692968385, out_ivl: 57, out_due: 82080, out_lapses: 1 },
    V { name: "review_same_day_g1", state: 2, step: 0, s: 10.0, d: 5.0, last: -180, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 3.051248935571638, out_d: 8.341762369296838, out_ivl: 0, out_due: 10, out_lapses: 1 },
    V { name: "review_same_day_g2", state: 2, step: 0, s: 10.0, d: 5.0, last: -180, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 10.0, out_d: 6.665995369296838, out_ivl: 10, out_due: 14400, out_lapses: 0 },
    V { name: "review_same_day_g3", state: 2, step: 0, s: 10.0, d: 5.0, last: -180, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 10.0, out_d: 4.9902283692968386, out_ivl: 10, out_due: 14400, out_lapses: 0 },
    V { name: "review_same_day_g4", state: 2, step: 0, s: 10.0, d: 5.0, last: -180, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 15.534307947166699, out_d: 3.3144613692968385, out_ivl: 16, out_due: 23040, out_lapses: 0 },
    V { name: "review_overdue_400_days_g1", state: 2, step: 0, s: 3.7, d: 8.9, last: -576000, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 1.518318203082401, out_d: 9.623665849296838, out_ivl: 0, out_due: 10, out_lapses: 1 },
    V { name: "review_overdue_400_days_g2", state: 2, step: 0, s: 3.7, d: 8.9, last: -576000, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 16.037944312922175, out_d: 9.254997109296838, out_ivl: 16, out_due: 23040, out_lapses: 0 },
    V { name: "review_overdue_400_days_g3", state: 2, step: 0, s: 3.7, d: 8.9, last: -576000, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 24.215371321786122, out_d: 8.886328369296837, out_ivl: 24, out_due: 34560, out_lapses: 0 },
    V { name: "review_overdue_400_days_g4", state: 2, step: 0, s: 3.7, d: 8.9, last: -576000, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 42.123238948573224, out_d: 8.517659629296839, out_ivl: 42, out_due: 60480, out_lapses: 0 },
    V { name: "relearning_same_day_g1", state: 3, step: 0, s: 2.5, d: 7.0, last: -10, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 0.8356668933068423, out_d: 8.999148769296838, out_ivl: 0, out_due: 10, out_lapses: 0 },
    V { name: "relearning_same_day_g2", state: 3, step: 0, s: 2.5, d: 7.0, last: -10, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 2.5, out_d: 7.993688569296838, out_ivl: 0, out_due: 15, out_lapses: 0 },
    V { name: "relearning_same_day_g3", state: 3, step: 0, s: 2.5, d: 7.0, last: -10, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 2.5, out_d: 6.988228369296839, out_ivl: 2, out_due: 2880, out_lapses: 0 },
    V { name: "relearning_same_day_g4", state: 3, step: 0, s: 2.5, d: 7.0, last: -10, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 4.254489599501837, out_d: 5.982768169296839, out_ivl: 4, out_due: 5760, out_lapses: 0 },
    V { name: "relearning_after_3_days_g1", state: 3, step: 0, s: 0.9, d: 9.5, last: -4320, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 0.3304927321164259, out_d: 9.820881769296838, out_ivl: 0, out_due: 10, out_lapses: 0 },
    V { name: "relearning_after_3_days_g2", state: 3, step: 0, s: 0.9, d: 9.5, last: -4320, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 1.8296831884517932, out_d: 9.653305069296838, out_ivl: 0, out_due: 15, out_lapses: 0 },
    V { name: "relearning_after_3_days_g3", state: 3, step: 0, s: 0.9, d: 9.5, last: -4320, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 2.445864962507139, out_d: 9.485728369296838, out_ivl: 2, out_due: 2880, out_lapses: 0 },
    V { name: "relearning_after_3_days_g4", state: 3, step: 0, s: 0.9, d: 9.5, last: -4320, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 3.79525048827962, out_d: 9.318151669296837, out_ivl: 4, out_due: 5760, out_lapses: 0 },
    V { name: "learning_step_beyond_shrunk_steps_g1", state: 1, step: 3, s: 3.1, d: 4.2, last: -30, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 1.0216631642306815, out_d: 8.078807809296837, out_ivl: 0, out_due: 1, out_lapses: 0 },
    V { name: "learning_step_beyond_shrunk_steps_g2", state: 1, step: 3, s: 3.1, d: 4.2, last: -30, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 3.1, out_d: 6.134918089296838, out_ivl: 3, out_due: 4320, out_lapses: 0 },
    V { name: "learning_step_beyond_shrunk_steps_g3", state: 1, step: 3, s: 3.1, d: 4.2, last: -30, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 3.1, out_d: 4.191028369296839, out_ivl: 3, out_due: 4320, out_lapses: 0 },
    V { name: "learning_step_beyond_shrunk_steps_g4", state: 1, step: 3, s: 3.1, d: 4.2, last: -30, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 5.201420974346958, out_d: 2.247138649296839, out_ivl: 5, out_due: 7200, out_lapses: 0 },
    V { name: "relearning_step_beyond_shrunk_steps_g1", state: 3, step: 2, s: 1.7, d: 6.6, last: -2000, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 0.4408484435194166, out_d: 8.867671489296837, out_ivl: 0, out_due: 10, out_lapses: 0 },
    V { name: "relearning_step_beyond_shrunk_steps_g2", state: 3, step: 2, s: 1.7, d: 6.6, last: -2000, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 3.184861564323217, out_d: 7.728149929296839, out_ivl: 3, out_due: 4320, out_lapses: 0 },
    V { name: "relearning_step_beyond_shrunk_steps_g3", state: 3, step: 2, s: 1.7, d: 6.6, last: -2000, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 4.169008254611269, out_d: 6.588628369296838, out_ivl: 4, out_due: 5760, out_lapses: 0 },
    V { name: "relearning_step_beyond_shrunk_steps_g4", state: 3, step: 2, s: 1.7, d: 6.6, last: -2000, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 6.324205560061444, out_d: 5.449106809296838, out_ivl: 6, out_due: 8640, out_lapses: 0 },
    V { name: "review_no_relearning_steps_g1", state: 2, step: 0, s: 15.0, d: 6.0, last: -20000, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 1.6550233459753716, out_d: 8.670455569296838, out_ivl: 2, out_due: 2880, out_lapses: 1 },
    V { name: "review_no_relearning_steps_g2", state: 2, step: 0, s: 15.0, d: 6.0, last: -20000, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 28.948911600908822, out_d: 7.329841969296838, out_ivl: 29, out_due: 41760, out_lapses: 0 },
    V { name: "review_no_relearning_steps_g3", state: 2, step: 0, s: 15.0, d: 6.0, last: -20000, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 38.194066512984406, out_d: 5.989228369296838, out_ivl: 38, out_due: 54720, out_lapses: 0 },
    V { name: "review_no_relearning_steps_g4", state: 2, step: 0, s: 15.0, d: 6.0, last: -20000, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 58.440167172168486, out_d: 4.648614769296838, out_ivl: 58, out_due: 83520, out_lapses: 0 },
    V { name: "relearning_no_relearning_steps_g1", state: 3, step: 0, s: 2.0, d: 7.0, last: -10, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 0.6784219062855583, out_d: 8.999148769296838, out_ivl: 1, out_due: 1440, out_lapses: 0 },
    V { name: "relearning_no_relearning_steps_g3", state: 3, step: 0, s: 2.0, d: 7.0, last: -10, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 2.007748803366632, out_d: 6.988228369296839, out_ivl: 2, out_due: 2880, out_lapses: 0 },
    V { name: "new_no_learning_steps_g1", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 1, learning: &[], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 0.212, out_d: 6.4133, out_ivl: 1, out_due: 1440, out_lapses: 0 },
    V { name: "new_no_learning_steps_g2", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 2, learning: &[], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 1.2931, out_d: 5.112170705601056, out_ivl: 1, out_due: 1440, out_lapses: 0 },
    V { name: "new_no_learning_steps_g3", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 3, learning: &[], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 2.3065, out_d: 2.118103970459016, out_ivl: 2, out_due: 2880, out_lapses: 0 },
    V { name: "new_no_learning_steps_g4", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 4, learning: &[], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 8.2956, out_d: 1.0, out_ivl: 8, out_due: 11520, out_lapses: 0 },
    V { name: "new_single_learning_step_g1", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 1, learning: &[1.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 0.212, out_d: 6.4133, out_ivl: 0, out_due: 1, out_lapses: 0 },
    V { name: "new_single_learning_step_g2", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 2, learning: &[1.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 1.2931, out_d: 5.112170705601056, out_ivl: 0, out_due: 2, out_lapses: 0 },
    V { name: "new_single_learning_step_g3", state: 0, step: 0, s: 0.0, d: 0.0, last: NONE, now: 0, g: 3, learning: &[1.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 2.3065, out_d: 2.118103970459016, out_ivl: 2, out_due: 2880, out_lapses: 0 },
    V { name: "learning_three_steps_step1_g2", state: 1, step: 1, s: 2.0, d: 5.0, last: -10, now: 0, g: 2, learning: &[1.0, 10.0, 60.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 1, out_s: 2.0, out_d: 6.665995369296838, out_ivl: 0, out_due: 10, out_lapses: 0 },
    V { name: "learning_three_steps_step1_g3", state: 1, step: 1, s: 2.0, d: 5.0, last: -10, now: 0, g: 3, learning: &[1.0, 10.0, 60.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 2, out_s: 2.007748803366632, out_d: 4.9902283692968386, out_ivl: 0, out_due: 60, out_lapses: 0 },
    V { name: "review_clock_moved_back_2_days_g1", state: 2, step: 0, s: 10.0, d: 5.0, last: 2880, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 3.051248935571638, out_d: 8.341762369296838, out_ivl: 0, out_due: 10, out_lapses: 1 },
    V { name: "review_clock_moved_back_2_days_g2", state: 2, step: 0, s: 10.0, d: 5.0, last: 2880, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 10.0, out_d: 6.665995369296838, out_ivl: 10, out_due: 14400, out_lapses: 0 },
    V { name: "review_clock_moved_back_2_days_g3", state: 2, step: 0, s: 10.0, d: 5.0, last: 2880, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 10.0, out_d: 4.9902283692968386, out_ivl: 10, out_due: 14400, out_lapses: 0 },
    V { name: "review_clock_moved_back_2_days_g4", state: 2, step: 0, s: 10.0, d: 5.0, last: 2880, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 15.534307947166699, out_d: 3.3144613692968385, out_ivl: 16, out_due: 23040, out_lapses: 0 },
    V { name: "learning_clock_moved_back_g1", state: 1, step: 1, s: 2.3065, d: 6.0, last: 90, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 1, out_step: 0, out_s: 0.7750839828558984, out_d: 8.670455569296838, out_ivl: 0, out_due: 1, out_lapses: 0 },
    V { name: "learning_clock_moved_back_g3", state: 1, step: 1, s: 2.3065, d: 6.0, last: 90, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 2.3065, out_d: 5.989228369296838, out_ivl: 2, out_due: 2880, out_lapses: 0 },
    V { name: "review_after_100_years_g1", state: 2, step: 0, s: 10.0, d: 5.0, last: -52560000, now: 0, g: 1, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 3, out_step: 0, out_s: 3.847788219622672, out_d: 8.341762369296838, out_ivl: 0, out_due: 10, out_lapses: 1 },
    V { name: "review_after_100_years_g2", state: 2, step: 0, s: 10.0, d: 5.0, last: -52560000, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 133.00736401774958, out_d: 6.665995369296838, out_ivl: 133, out_due: 191520, out_lapses: 0 },
    V { name: "review_after_100_years_g3", state: 2, step: 0, s: 10.0, d: 5.0, last: -52560000, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 214.5350249713162, out_d: 4.9902283692968386, out_ivl: 215, out_due: 309600, out_lapses: 0 },
    V { name: "review_after_100_years_g4", state: 2, step: 0, s: 10.0, d: 5.0, last: -52560000, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 393.0736482687781, out_d: 3.3144613692968385, out_ivl: 393, out_due: 565920, out_lapses: 0 },
    V { name: "review_retention_80_cap_30_g2", state: 2, step: 0, s: 20.0, d: 4.0, last: -30000, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.8, max_ivl: 30, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 47.538395310323, out_d: 6.002148769296838, out_ivl: 30, out_due: 43200, out_lapses: 0 },
    V { name: "review_retention_80_cap_30_g3", state: 2, step: 0, s: 20.0, d: 4.0, last: -30000, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.8, max_ivl: 30, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 65.79048106139507, out_d: 3.9912283692968384, out_ivl: 30, out_due: 43200, out_lapses: 0 },
    V { name: "review_retention_80_cap_30_g4", state: 2, step: 0, s: 20.0, d: 4.0, last: -30000, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.8, max_ivl: 30, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 105.76099197988682, out_d: 1.9803079692968384, out_ivl: 30, out_due: 43200, out_lapses: 0 },
    V { name: "review_tiny_stability_g2", state: 2, step: 0, s: 0.001, d: 10.0, last: -1440, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 0.009448085390921023, out_d: 9.985228369296838, out_ivl: 1, out_due: 1440, out_lapses: 0 },
    V { name: "review_tiny_stability_g3", state: 2, step: 0, s: 0.001, d: 10.0, last: -1440, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 0.015047365132891625, out_d: 9.985228369296838, out_ivl: 1, out_due: 1440, out_lapses: 0 },
    V { name: "review_tiny_stability_g4", state: 2, step: 0, s: 0.001, d: 10.0, last: -1440, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "", fuzz: false, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 0.027309310157392724, out_d: 9.985228369296838, out_ivl: 1, out_due: 1440, out_lapses: 0 },
    V { name: "review_fuzzed_a1b2c3d4_r5_g2", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 2, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "a1b2c3d4", fuzz: true, reps: 5, lapses: 0, out_state: 2, out_step: 0, out_s: 25.048690373648192, out_d: 6.665995369296838, out_ivl: 25, out_due: 36000, out_lapses: 0 },
    V { name: "review_fuzzed_a1b2c3d4_r5_g3", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "a1b2c3d4", fuzz: true, reps: 5, lapses: 0, out_state: 2, out_step: 0, out_s: 35.02276417300996, out_d: 4.9902283692968386, out_ivl: 35, out_due: 50400, out_lapses: 0 },
    V { name: "review_fuzzed_a1b2c3d4_r5_g4", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "a1b2c3d4", fuzz: true, reps: 5, lapses: 0, out_state: 2, out_step: 0, out_s: 56.86513501963035, out_d: 3.3144613692968385, out_ivl: 57, out_due: 82080, out_lapses: 0 },
    V { name: "review_fuzzed_0f00ba11_r0_g3", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "0f00ba11", fuzz: true, reps: 0, lapses: 0, out_state: 2, out_step: 0, out_s: 35.02276417300996, out_d: 4.9902283692968386, out_ivl: 32, out_due: 46080, out_lapses: 0 },
    V { name: "review_fuzzed_ffffffff_r41_g3", state: 2, step: 0, s: 10.0, d: 5.0, last: -17280, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "ffffffff", fuzz: true, reps: 41, lapses: 0, out_state: 2, out_step: 0, out_s: 35.02276417300996, out_d: 4.9902283692968386, out_ivl: 33, out_due: 47520, out_lapses: 0 },
    V { name: "review_fuzzed_long_9e3779b9_g3", state: 2, step: 0, s: 400.0, d: 3.0, last: -500000, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "9e3779b9", fuzz: true, reps: 11, lapses: 0, out_state: 2, out_step: 0, out_s: 973.0694185006134, out_d: 2.9922283692968383, out_ivl: 954, out_due: 1373760, out_lapses: 0 },
    V { name: "review_fuzzed_long_9e3779b9_g4", state: 2, step: 0, s: 400.0, d: 3.0, last: -500000, now: 0, g: 4, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 36500, seed: "9e3779b9", fuzz: true, reps: 11, lapses: 0, out_state: 2, out_step: 0, out_s: 1473.301713909799, out_d: 1.0, out_ivl: 1445, out_due: 2080800, out_lapses: 0 },
    V { name: "review_fuzzed_cap_2", state: 2, step: 0, s: 50.0, d: 3.0, last: -100000, now: 0, g: 3, learning: &[1.0, 10.0], relearning: &[10.0], retention: 0.9, max_ivl: 2, seed: "c0ffee00", fuzz: true, reps: 2, lapses: 0, out_state: 2, out_step: 0, out_s: 190.14929471341563, out_d: 2.9922283692968383, out_ivl: 2, out_due: 2880, out_lapses: 0 },
    ];

    #[test]
    fn review_matches_py_fsrs_6_3_3_for_every_state_and_grade() {
        let mut seen = [[false; 5]; 4];
        for v in REVIEWS {
            let st = settings(v.learning, v.relearning, v.retention, v.max_ivl, v.fuzz);
            let m0 = Memory {
                state: v.state,
                step: v.step,
                s: v.s,
                d: v.d,
                due: 0,
                last: (v.last != NONE).then_some(T + v.last),
                reps: v.reps,
                lapses: v.lapses,
                ivl: 0,
            };
            let now = T + v.now;
            let m = review(&st, &m0, v.g, now, v.seed);
            let n = v.name;
            assert_eq!(m.state, v.out_state, "{n}: state");
            assert_eq!(m.step, v.out_step, "{n}: step");
            close(m.s, v.out_s, &format!("{n}: stability"));
            close(m.d, v.out_d, &format!("{n}: difficulty"));
            assert_eq!(m.ivl, v.out_ivl, "{n}: interval");
            assert_eq!(m.due - now, v.out_due, "{n}: due");
            assert_eq!(m.lapses, v.out_lapses, "{n}: lapses");
            assert_eq!(m.reps, v.reps + 1, "{n}: reps");
            assert_eq!(m.last, Some(now), "{n}: last review");
            // py-fsrs's retrievability of the card right after, at its due day.
            let r = st.weights.retrievability(m.ivl as f64, m.s);
            assert!(r.is_finite() && r > 0.0 && r <= 1.0, "{n}: r {r}");
            seen[v.state as usize][v.g as usize] = true;
        }
        for (state, grades) in seen.iter().enumerate() {
            assert!(
                grades[1..].iter().all(|&x| x),
                "state {state} misses a grade"
            );
        }
    }

    #[test]
    fn retrievability_matches_py_fsrs() {
        #[rustfmt::skip]
        let rows: &[(f64, f64, f64)] = &[
    (0.0, 1.0, 1.0),
    (1.0, 1.0, 0.9),
    (3.0, 2.5, 0.886993023233626),
    (12.0, 10.0, 0.886993023233626),
    (365.0, 10.0, 0.5735586746235102),
    (36500.0, 0.001, 0.06842640193273562),
    (5.0, 1000000.0, 0.999999244154991),
        ];
        let w = FsrsWeights::default();
        for &(elapsed, s, r) in rows {
            close(
                w.retrievability(elapsed, s),
                r,
                &format!("R({elapsed}, {s})"),
            );
        }
    }

    #[test]
    fn next_interval_matches_py_fsrs_rounding_and_clamps() {
        #[rustfmt::skip]
        let rows: &[(f64, i64, f64, i64)] = &[
    (0.9, 36500, 0.001, 1),
    (0.9, 36500, 0.212, 1),
    (0.9, 36500, 1.2931, 1),
    (0.9, 36500, 2.5, 2),
    (0.9, 36500, 10.0, 10),
    (0.9, 36500, 123.456, 123),
    (0.9, 36500, 1000000000.0, 36500),
    (0.8, 36500, 10.0, 33),
    (0.95, 36500, 10.0, 4),
    (0.99, 36500, 100.0, 7),
    (0.7, 30, 20.0, 30),
    (0.9, 1, 500.0, 1),
        ];
        for &(retention, max_ivl, s, days) in rows {
            let st = settings(&[], &[], retention, max_ivl, false);
            assert_eq!(
                st.weights.next_interval(&st, s),
                days,
                "I({retention}, {max_ivl}, {s})"
            );
        }
    }

    #[test]
    fn short_term_stability_matches_py_fsrs_including_hard() {
        #[rustfmt::skip]
        let rows: &[(f64, i32, f64)] = &[
    (0.5, 2, 0.5),
    (5.0, 2, 5.0),
    (5.0, 1, 1.5968179979869215),
    (0.001, 1, 0.001),
    (100.0, 3, 100.0),
    (0.5, 4, 0.9459532818568193),
        ];
        let w = FsrsWeights::default();
        for &(s, g, want) in rows {
            close(w.short_term_stability(s, g), want, &format!("S'({s}, {g})"));
        }
    }

    #[test]
    fn initial_state_formulas_match_py_fsrs() {
        let w = FsrsWeights::default();
        for (g, s) in [(1, 0.212), (2, 1.2931), (3, 2.3065), (4, 8.2956)] {
            close(w.initial_stability(g), s, "S0");
        }
        // py-fsrs `_initial_difficulty(rating, clamp=False)`: w4 - e^(w5 (g - 1)) + 1.
        close(w.initial_difficulty(1, false), 6.4133, "D0(1)");
        close(
            w.initial_difficulty(4, false),
            -4.771_630_703_161_737,
            "D0(4) unclamped",
        );
        close(w.initial_difficulty(4, true), 1.0, "D0(4) clamped");
        // The decay and factor make R(t = S) = 0.9 for any w[20].
        for w20 in [0.1, 0.1542, 0.5, 1.0] {
            let mut arr = DEFAULT_W;
            arr[20] = w20;
            let w = FsrsWeights::from_array(arr);
            close(w.decay, -w20, "decay");
            close(w.retrievability(7.0, 7.0), 0.9, "R(S, S)");
        }
    }

    #[test]
    fn round_even_matches_python_round() {
        #[rustfmt::skip]
        let rows: &[(f64, i64)] = &[
    (0.5, 0),
    (1.5, 2),
    (2.5, 2),
    (3.5, 4),
    (4.5, 4),
    (-0.5, 0),
    (-1.5, -2),
    (-2.5, -2),
    (-3.5, -4),
    (0.49999999999999994, 0),
    (2.5000000000000004, 3),
    (-2.4999999999999996, -2),
    (1000000000000000.5, 1000000000000000),
    (7.0, 7),
    (-7.0, -7),
    (0.0, 0),
        ];
        for &(x, want) in rows {
            assert_eq!(round_even(x), want, "round({x})");
        }
        // NaN casts to 0 (never reached: stability and intervals stay finite).
        assert_eq!(round_even(f64::NAN), 0);
        assert_eq!(js_round(2.5), 3);
        assert_eq!(js_round(-2.5), -2);
        assert_eq!(js_round(5.5), 6);
    }

    #[test]
    fn fuzz_range_matches_py_fsrs_bounds() {
        // py-fsrs `_get_fuzzed_interval` with random() = 0 and = 1 - 2^-32 (the largest Mulberry32
        // draw): the range's ends.
        #[rustfmt::skip]
        let rows: &[(i64, i64, i64, i64)] = &[
    (36500, 3, 2, 4),
    (36500, 4, 3, 5),
    (36500, 5, 4, 6),
    (36500, 7, 5, 9),
    (36500, 8, 6, 10),
    (36500, 13, 11, 15),
    (36500, 20, 17, 23),
    (36500, 21, 18, 24),
    (36500, 100, 93, 107),
    (36500, 365, 345, 385),
    (36500, 36500, 34673, 36500),
    (2, 3, 2, 2),
    (1, 3, 1, 1),
    (1, 100, 1, 1),
    (10, 8, 6, 10),
    (5, 100, 5, 5),
        ];
        let top = f64::from(u32::MAX) / 4_294_967_296.0;
        for &(max_ivl, days, lo, hi) in rows {
            let st = settings(&[], &[], 0.9, max_ivl, true);
            assert_eq!(
                fuzz_range(&st, days as f64),
                (lo, hi),
                "range({max_ivl}, {days})"
            );
            assert_eq!(fuzzed(&st, days, 0.0), lo, "low end({max_ivl}, {days})");
            assert_eq!(fuzzed(&st, days, top), hi, "high end({max_ivl}, {days})");
            // Every draw lands inside [lo, hi] and every day of it is reachable.
            let mut hit = vec![false; (hi - lo + 1) as usize];
            for k in 0..2000 {
                let x = fuzzed(&st, days, f64::from(k) / 2000.0);
                assert!((lo..=hi).contains(&x), "{x} outside [{lo}, {hi}]");
                hit[(x - lo) as usize] = true;
            }
            assert!(
                hit.iter().all(|&h| h),
                "range({max_ivl}, {days}): a day is never drawn"
            );
        }
    }

    #[test]
    fn fuzz_range_below_the_fuzzed_intervals() {
        // The `schedule` command shows the range for any day count; py-fsrs's formula with its
        // `max(2, …)` floor and `min(min_ivl, max_ivl)` (worked by hand: delta = 1 below 2.5).
        let st = settings(&[], &[], 0.9, 36500, true);
        assert_eq!(fuzz_range(&st, 0.0), (1, 1));
        assert_eq!(fuzz_range(&st, 1.0), (2, 2));
        assert_eq!(fuzz_range(&st, 2.0), (2, 3));
        assert_eq!(fuzz_range(&st, 2.5), (2, 4));
        let one = settings(&[], &[], 0.9, 1, true);
        assert_eq!(fuzz_range(&one, 2.0), (1, 1));
    }

    #[test]
    fn fuzzed_leaves_short_intervals_and_respects_tiny_maximums() {
        for max_ivl in [1, 2, 36500] {
            let st = settings(&[], &[], 0.9, max_ivl, true);
            for days in [0, 1, 2] {
                for draw in [0.0, 0.5, 0.999_999] {
                    assert_eq!(fuzzed(&st, days, draw), days, "max {max_ivl}");
                }
            }
        }
        for max_ivl in [1, 2] {
            let st = settings(&[], &[], 0.9, max_ivl, true);
            for days in [3, 10, 36500] {
                for draw in [0.0, 0.5, 0.999_999] {
                    assert_eq!(
                        fuzzed(&st, days, draw),
                        max_ivl,
                        "max {max_ivl}, days {days}"
                    );
                }
            }
            // A whole review never schedules past the maximum, fuzzed or not.
            let m0 = Memory {
                state: 2,
                s: 500.0,
                d: 3.0,
                last: Some(T - 30 * 1440),
                ..Memory::default()
            };
            for g in 1..=4 {
                for fuzz in [false, true] {
                    let st = settings(&[1.0, 10.0], &[], 0.9, max_ivl, fuzz);
                    let m = review(&st, &m0, g, T, "ąćęłńóśźż");
                    assert!((1..=max_ivl).contains(&m.ivl), "g {g}: {}", m.ivl);
                }
            }
        }
    }

    #[test]
    fn fnv1a32_and_mulberry32_match_ts_fsrs_for_ascii_seeds() {
        // ts-fsrs 6.0.1 `fnv1a32` / `mulberry32(seed)()`, and the FNV-1a 32 test vectors.
        assert_eq!(fnv1a32(""), 2_166_136_261);
        assert_eq!(fnv1a32("a"), 0xe40c_292c);
        assert_eq!(fnv1a32("foobar"), 0xbf9c_f968);
        assert_eq!(fnv1a32("string-card-1"), 2_086_300_423);
        close(
            mulberry32(2_086_300_423),
            0.643_895_001_616_329,
            "draw(string-card-1)",
        );
        close(
            mulberry32(3_214_735_720),
            0.941_014_279_378_578_1,
            "draw(foobar)",
        );
        close(mulberry32(0), 0.266_429_208_684_712_65, "draw(0)");
        close(mulberry32(u32::MAX), 0.896_422_614_110_633_7, "draw(max)");
        assert_eq!(fnv1a32_usize(fnv1a32("x"), 12345), 2_881_632_710);
        assert_eq!(fnv1a32_usize(fnv1a32("x"), 0), 291_704_853);
        assert_eq!(
            fnv1a32_usize(7, usize::MAX),
            fnv1a32_update(7, usize::MAX.to_string().as_bytes())
        );
        for k in 0..64u32 {
            let x = mulberry32(k.wrapping_mul(0x9E37_79B9));
            assert!((0.0..1.0).contains(&x));
        }
    }

    #[test]
    fn polish_seeds_hash_their_utf8_bytes_deterministically() {
        // Card ids (the fuzz seeds of real reviews) are ASCII hex, so they agree with ts-fsrs.
        // A non-ASCII seed hashes its UTF-8 bytes (ts-fsrs hashes UTF-16 code units and gives
        // 298681101 for "ąćęłńóśźż1"); this pins the UTF-8 values, which card ids depend on.
        assert_eq!(fnv1a32("ąćęłńóśźż1"), 1_231_773_893);
        assert_eq!(fnv1a32("zażółć gęślą jaźń"), 3_663_367_077);
        close(
            mulberry32(1_231_773_893),
            0.470_843_683_462_59,
            "draw(ąćęłńóśźż1)",
        );
        close(
            mulberry32(3_663_367_077),
            0.821_097_031_468_525_5,
            "draw(zażółć…)",
        );

        let st = settings(&[1.0, 10.0], &[10.0], 0.9, 36500, true);
        let m0 = Memory {
            state: 2,
            s: 40.0,
            d: 5.0,
            last: Some(T - 40 * 1440),
            ..Memory::default()
        };
        let a = review(&st, &m0, 3, T, "ąćęłńóśźż");
        let b = review(&st, &m0, 3, T, "ąćęłńóśźż");
        assert_eq!((a.ivl, a.due), (b.ivl, b.due), "same seed, same day");
        let plain = review(
            &settings(&[1.0, 10.0], &[10.0], 0.9, 36500, false),
            &m0,
            3,
            T,
            "x",
        );
        let (lo, hi) = fuzz_range(&st, plain.ivl as f64);
        let want = fuzzed(&st, plain.ivl, mulberry32(fnv1a32("ąćęłńóśźż1")));
        assert_eq!(a.ivl, want);
        assert!((lo..=hi).contains(&a.ivl));
        let other = review(&st, &m0, 3, T, "ąćęłńóśźż2");
        assert_eq!(
            other.ivl,
            fuzzed(&st, plain.ivl, mulberry32(fnv1a32("ąćęłńóśźż21")))
        );
    }

    #[test]
    fn learning_steps_beyond_a_shortened_list() {
        // A card at step 5 of a list that now has two steps: Again restarts it, others graduate.
        let st = defaults();
        let m0 = Memory {
            state: 1,
            step: 5,
            s: 3.0,
            d: 5.0,
            last: Some(T - 30),
            ..Memory::default()
        };
        let again = review(&st, &m0, 1, T, "c");
        assert_eq!((again.state, again.step, again.due - T), (1, 0, 1));
        for g in 2..=4 {
            let m = review(&st, &m0, g, T, "c");
            assert_eq!((m.state, m.step), (2, 0), "g {g}");
            assert!(m.ivl >= 1);
        }
        // A step equal to the new list's length counts as beyond it too.
        let at_len = Memory {
            step: 2,
            ..m0.clone()
        };
        assert_eq!(review(&st, &at_len, 1, T, "c").state, 1);
        for g in 2..=4 {
            assert_eq!(
                review(&st, &at_len, g, T, "c").state,
                2,
                "step = len, g {g}"
            );
        }
        // Hard at a middle step stays on it; at the last step of three it repeats that step.
        let three = settings(&[1.0, 10.0, 60.0], &[10.0], 0.9, 36500, false);
        let mid = review(
            &three,
            &Memory {
                step: 2,
                ..m0.clone()
            },
            2,
            T,
            "c",
        );
        assert_eq!((mid.state, mid.step, mid.due - T), (1, 2, 60));
        let last = review(
            &three,
            &Memory {
                step: 2,
                ..m0.clone()
            },
            3,
            T,
            "c",
        );
        assert_eq!((last.state, last.step), (2, 0));
        // Relearning likewise against its own list.
        let r0 = Memory {
            state: 3,
            step: 4,
            ..m0.clone()
        };
        assert_eq!(review(&st, &r0, 1, T, "c").state, 3);
        assert_eq!(review(&st, &r0, 2, T, "c").state, 2);
    }

    #[test]
    fn empty_step_lists_go_straight_to_review() {
        let st = settings(&[], &[], 0.9, 36500, false);
        for g in 1..=4 {
            let new = review(&st, &Memory::default(), g, T, "c");
            assert_eq!((new.state, new.step), (2, 0), "new, g {g}");
            assert!(new.ivl >= 1 && new.due == T + new.ivl * 1440);
            let rl = Memory {
                state: 3,
                step: 0,
                s: 2.0,
                d: 7.0,
                last: Some(T - 10),
                ..Memory::default()
            };
            assert_eq!(review(&st, &rl, g, T, "c").state, 2, "relearning, g {g}");
        }
        let lapse = Memory {
            state: 2,
            s: 15.0,
            d: 6.0,
            last: Some(T - 20 * 1440),
            ..Memory::default()
        };
        let m = review(&st, &lapse, 1, T, "c");
        assert_eq!((m.state, m.lapses), (2, 1));
        assert!(m.ivl >= 1);
    }

    #[test]
    fn odd_elapsed_times_never_give_nan_or_a_past_due() {
        let offsets: [i64; 9] = [
            -1_000_000_000, // the clock moved back ~1900 years
            -2880,
            -1,
            0,
            1,
            1439,
            1440,
            525_600 * 100,
            500_000_000_000, // ~950 000 years
        ];
        let cards = [
            Memory::default(),
            Memory {
                state: 1,
                step: 1,
                s: 2.3,
                d: 6.0,
                ..Memory::default()
            },
            Memory {
                state: 2,
                s: 0.001,
                d: 10.0,
                ..Memory::default()
            },
            Memory {
                state: 2,
                s: 36500.0,
                d: 1.0,
                ..Memory::default()
            },
            Memory {
                state: 3,
                step: 0,
                s: 0.5,
                d: 9.0,
                ..Memory::default()
            },
        ];
        for fuzz in [false, true] {
            let st = settings(&[1.0, 10.0], &[10.0], 0.9, 36500, fuzz);
            for card in &cards {
                for &off in &offsets {
                    for g in 1..=4 {
                        let m0 = Memory {
                            last: (card.state != 0).then_some(T - off),
                            ..card.clone()
                        };
                        let m = review(&st, &m0, g, T, "ąćęłńóśźż");
                        let what = format!("state {} off {off} g {g}", card.state);
                        assert!(m.s.is_finite() && m.s >= S_MIN, "{what}: s {}", m.s);
                        assert!(
                            m.d.is_finite() && (1.0..=10.0).contains(&m.d),
                            "{what}: d {}",
                            m.d
                        );
                        assert!(m.due > T, "{what}: due {}", m.due - T);
                        assert!((0..=36500).contains(&m.ivl), "{what}: ivl {}", m.ivl);
                        if m.state == 2 {
                            assert!(m.ivl >= 1, "{what}");
                        }
                    }
                }
            }
        }
        // Negative elapsed days count as zero in R and as "the same day" for stability.
        let w = FsrsWeights::default();
        let back = Memory {
            state: 2,
            s: 10.0,
            d: 5.0,
            last: Some(T + 2880),
            ..Memory::default()
        };
        let m = review(&defaults(), &back, 3, T, "c");
        close(m.s, w.short_term_stability(10.0, 3), "clock moved back");
        close(w.retrievability(0.0, 10.0), 1.0, "R(0)");
    }

    #[test]
    fn weights_parse_accepts_valid_lists() {
        let arr = json!(DEFAULT_W.to_vec());
        assert_eq!(FsrsWeights::parse(Some(&arr)), Some(DEFAULT_W));
        let text: Vec<String> = DEFAULT_W.iter().map(f64::to_string).collect();
        for sep in [",", ", ", " ", "\t", "\n", " ,\r\n"] {
            let s = json!(text.join(sep));
            assert_eq!(
                FsrsWeights::parse(Some(&s)),
                Some(DEFAULT_W),
                "separator {sep:?}"
            );
        }
        // Numbers given as strings in an array are trimmed.
        let mut strs: Vec<Value> = text.iter().map(|t| json!(format!(" {t} "))).collect();
        assert_eq!(
            FsrsWeights::parse(Some(&Value::Array(strs.clone()))),
            Some(DEFAULT_W)
        );
        // w[20] = 1 is the inclusive upper end.
        strs[20] = json!(1);
        assert_eq!(
            FsrsWeights::parse(Some(&Value::Array(strs))).map(|w| w[20]),
            Some(1.0)
        );
    }

    #[test]
    fn weights_parse_rejects_bad_lists() {
        let with = |i: usize, v: Value| {
            let mut a: Vec<Value> = DEFAULT_W.iter().map(|&x| json!(x)).collect();
            a[i] = v;
            Value::Array(a)
        };
        let text = |f: &dyn Fn(&mut Vec<String>)| {
            let mut t: Vec<String> = DEFAULT_W.iter().map(f64::to_string).collect();
            f(&mut t);
            json!(t.join(","))
        };
        let bad = [
            ("w20 zero", with(20, json!(0.0))),
            ("w20 negative", with(20, json!(-0.1542))),
            ("w20 above one", with(20, json!(1.000_000_1))),
            ("w20 huge", with(20, json!(5))),
            ("S0 zero", with(0, json!(0.0))),
            ("S1 negative", with(1, json!(-1.2931))),
            ("S2 zero", with(2, json!(0))),
            ("S3 negative", with(3, json!(-0.001))),
            ("NaN text in array", with(5, json!("NaN"))),
            ("inf text in array", with(5, json!("inf"))),
            ("word in array", with(5, json!("zero"))),
            ("Polish word in array", with(5, json!("źdźbło"))),
            ("bool in array", with(5, json!(true))),
            ("null in array", with(5, Value::Null)),
            ("nested array", with(5, json!([1.0]))),
            ("20 numbers", json!(DEFAULT_W[..20].to_vec())),
            (
                "22 numbers",
                json!([DEFAULT_W.to_vec(), vec![0.5]].concat()),
            ),
            ("empty array", json!([])),
            ("empty text", json!("")),
            ("blank text", json!("  ,\n ,")),
            (
                "20 in text",
                text(&|t| {
                    t.pop();
                }),
            ),
            ("22 in text", text(&|t| t.push("0.5".into()))),
            ("NaN in text", text(&|t| t[7] = "NaN".into())),
            ("inf in text", text(&|t| t[7] = "inf".into())),
            ("-inf in text", text(&|t| t[7] = "-inf".into())),
            ("overflow in text", text(&|t| t[7] = "1e999".into())),
            ("word in text", text(&|t| t[7] = "abc".into())),
            ("Polish decimal comma", text(&|t| t[7] = "0,001".into())),
            ("Polish word in text", text(&|t| t[7] = "żółw".into())),
            (
                "no-break space",
                json!(
                    DEFAULT_W
                        .iter()
                        .map(f64::to_string)
                        .collect::<Vec<_>>()
                        .join("\u{a0}")
                ),
            ),
            ("w20 zero in text", text(&|t| t[20] = "0".into())),
            ("S0 negative in text", text(&|t| t[0] = "-0.212".into())),
            ("number", json!(0.5)),
            ("bool", json!(true)),
            ("object", json!({ "w": DEFAULT_W.to_vec() })),
        ];
        for (what, v) in &bad {
            assert_eq!(FsrsWeights::parse(Some(v)), None, "{what}");
            // A rejected list falls back to the defaults.
            assert_eq!(FsrsWeights::from_value(Some(v)).w, DEFAULT_W, "{what}");
        }
        assert_eq!(FsrsWeights::parse(None), None);
        assert_eq!(FsrsWeights::from_value(None).w, DEFAULT_W);
    }

    #[test]
    fn memory_from_sm2_matches_fsrs_rs_and_round_trips() {
        let w = FsrsWeights::default();
        // fsrs-rs `memory_state_from_sm2`, computed independently in Python.
        for (ease, ivl, s, d) in [
            (2.5, 10.0, 10.0, 6.914_055_235_771_554),
            (3.0, 50.0, 50.0, 3.876_726_317_174_894),
            (1.8, 2.0, 2.0, 9.333_356_102_169_937),
            (1.3, 1.0, 1.0, 10.0),
            (2.5, 0.0, 0.001, 10.0),
            (9.0, 3.0, 3.0, 1.0),
            (1.0, 100.0, 100.0, 10.0),
        ] {
            let (gs, gd) = w.memory_from_sm2(ease, ivl);
            close(gs, s, &format!("S({ease}, {ivl})"));
            close(gd, d, &format!("D({ease}, {ivl})"));
            // Unclamped, a Good review at R = 0.9 multiplies the interval by the ease.
            if (1.0..10.0).contains(&gd) && gd > 1.0 {
                close(w.recall_stability(gd, gs, 0.9, 3), gs * ease, "round trip");
            }
        }
    }

    /// One `osr_schedule` call and obsidian-spaced-repetition's `osrSchedule` result.
    struct O {
        name: &'static str,
        g: i32,
        ivl: f64,
        ease: f64,
        late: f64,
        easy_bonus: f64,
        lic: f64,
        max: i64,
        lb: bool,
        hist: Option<&'static [(i64, i64)]>,
        out_ivl: f64,
        out_ease: f64,
    }

    #[rustfmt::skip]
    const NOTES: &[O] = &[
    O { name: "plain_g2", g: 2, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 5.0, out_ease: 230.0 },
    O { name: "late_5_7_days_g2", g: 2, ivl: 10.0, ease: 250.0, late: 5.7, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 5.6, out_ease: 230.0 },
    O { name: "early_review_g2", g: 2, ivl: 10.0, ease: 250.0, late: -3.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 5.0, out_ease: 230.0 },
    O { name: "zero_interval_g2", g: 2, ivl: 0.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 1.0, out_ease: 230.0 },
    O { name: "odd_ease_g2", g: 2, ivl: 3.3, ease: 137.0, late: 2.0, easy_bonus: 1.7, lic: 0.3, max: 36525, lb: true, hist: None, out_ivl: 1.1, out_ease: 130.0 },
    O { name: "capped_g2", g: 2, ivl: 500.0, ease: 300.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 365, lb: true, hist: Some(&[]), out_ivl: 250.0, out_ease: 280.0 },
    O { name: "plain_g3", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 25.0, out_ease: 250.0 },
    O { name: "late_5_7_days_g3", g: 3, ivl: 10.0, ease: 250.0, late: 5.7, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 31.3, out_ease: 250.0 },
    O { name: "early_review_g3", g: 3, ivl: 10.0, ease: 250.0, late: -3.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 25.0, out_ease: 250.0 },
    O { name: "zero_interval_g3", g: 3, ivl: 0.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 2.5, out_ease: 250.0 },
    O { name: "odd_ease_g3", g: 3, ivl: 3.3, ease: 137.0, late: 2.0, easy_bonus: 1.7, lic: 0.3, max: 36525, lb: true, hist: None, out_ivl: 5.9, out_ease: 137.0 },
    O { name: "capped_g3", g: 3, ivl: 500.0, ease: 300.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 365, lb: true, hist: Some(&[]), out_ivl: 365.0, out_ease: 300.0 },
    O { name: "plain_g4", g: 4, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 35.1, out_ease: 270.0 },
    O { name: "late_5_7_days_g4", g: 4, ivl: 10.0, ease: 250.0, late: 5.7, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 52.7, out_ease: 270.0 },
    O { name: "early_review_g4", g: 4, ivl: 10.0, ease: 250.0, late: -3.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 35.1, out_ease: 270.0 },
    O { name: "zero_interval_g4", g: 4, ivl: 0.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 3.5, out_ease: 270.0 },
    O { name: "odd_ease_g4", g: 4, ivl: 3.3, ease: 137.0, late: 2.0, easy_bonus: 1.7, lic: 0.3, max: 36525, lb: true, hist: None, out_ivl: 14.1, out_ease: 157.0 },
    O { name: "capped_g4", g: 4, ivl: 500.0, ease: 300.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 365, lb: true, hist: Some(&[]), out_ivl: 365.0, out_ease: 320.0 },
    O { name: "hard_ease_floor_from_140", g: 2, ivl: 10.0, ease: 140.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: None, out_ivl: 5.0, out_ease: 130.0 },
    O { name: "hard_ease_floor_at_130", g: 2, ivl: 10.0, ease: 130.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: None, out_ivl: 5.0, out_ease: 130.0 },
    O { name: "hard_interval_floor_1", g: 2, ivl: 1.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.1, max: 36525, lb: true, hist: None, out_ivl: 1.0, out_ease: 230.0 },
    O { name: "rounding_to_tenths", g: 3, ivl: 1.37, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 3.4, out_ease: 250.0 },
    O { name: "rounding_to_tenths_half_up", g: 3, ivl: 1.14, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: None, out_ivl: 2.9, out_ease: 250.0 },
    O { name: "lb_empty_histogram", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[]), out_ivl: 25.0, out_ease: 250.0 },
    O { name: "lb_no_fuzz_at_7", g: 3, ivl: 2.8, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(7, 5)]), out_ivl: 7.0, out_ease: 250.0 },
    O { name: "lb_target_free", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(24, 3), (26, 1)]), out_ivl: 25.0, out_ease: 250.0 },
    O { name: "lb_minus_one_free", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(25, 9), (26, 1)]), out_ivl: 24.0, out_ease: 250.0 },
    O { name: "lb_plus_one_free", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(25, 9), (24, 1), (22, 0)]), out_ivl: 26.0, out_ease: 250.0 },
    O { name: "lb_pick_lowest_minus", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(22, 9), (23, 1), (24, 3), (25, 5), (26, 2), (27, 4), (28, 9)]), out_ivl: 26.0, out_ease: 250.0 },
    O { name: "lb_pick_lowest_plus", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(22, 9), (23, 7), (24, 3), (25, 5), (26, 4), (27, 6), (28, 1)]), out_ivl: 24.0, out_ease: 250.0 },
    O { name: "lb_tie_keeps_earlier", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(22, 2), (23, 2), (24, 2), (25, 2), (26, 2), (27, 2), (28, 2)]), out_ivl: 25.0, out_ease: 250.0 },
    O { name: "lb_zero_bucket_wins", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(22, 5), (23, 5), (24, 0), (25, 5), (26, 0), (27, 5), (28, 5)]), out_ivl: 24.0, out_ease: 250.0 },
    O { name: "lb_saturated_buckets", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(22, 9007199254740991), (23, 9007199254740991), (24, 9007199254740991), (25, 9007199254740991), (26, 9007199254740990), (27, 9007199254740991), (28, 9007199254740991)]), out_ivl: 26.0, out_ease: 250.0 },
    O { name: "lb_window_8_is_1", g: 3, ivl: 3.2, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(7, 9), (8, 9), (9, 1)]), out_ivl: 9.0, out_ease: 250.0 },
    O { name: "lb_window_21_is_1", g: 3, ivl: 8.4, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(19, 0), (20, 3), (21, 9), (22, 1), (23, 0)]), out_ivl: 22.0, out_ease: 250.0 },
    O { name: "lb_window_22_is_1", g: 3, ivl: 8.8, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(20, 0), (21, 3), (22, 9), (23, 1), (24, 0)]), out_ivl: 23.0, out_ease: 250.0 },
    O { name: "lb_window_40_is_2", g: 3, ivl: 16.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(37, 0), (38, 3), (39, 4), (40, 9), (41, 5), (42, 1), (43, 0)]), out_ivl: 42.0, out_ease: 250.0 },
    O { name: "lb_window_180_is_3", g: 3, ivl: 72.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(176, 0), (177, 2), (178, 3), (179, 4), (180, 9), (181, 5), (182, 6), (183, 7), (184, 0)]), out_ivl: 177.0, out_ease: 250.0 },
    O { name: "lb_window_181_is_4", g: 3, ivl: 72.4, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(176, 0), (177, 2), (178, 3), (179, 4), (180, 9), (181, 9), (182, 6), (183, 7), (184, 5), (185, 1), (186, 0)]), out_ivl: 185.0, out_ease: 250.0 },
    O { name: "lb_window_400_is_7", g: 3, ivl: 160.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(392, 0), (393, 1), (394, 3), (395, 3), (396, 3), (397, 3), (398, 3), (399, 3), (400, 9), (401, 3), (402, 3), (403, 3), (404, 3), (405, 3), (406, 3), (407, 2), (408, 0)]), out_ivl: 393.0, out_ease: 250.0 },
    O { name: "lb_window_capped_at_7", g: 3, ivl: 1000.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(2480, 0), (2481, 5), (2482, 5), (2483, 5), (2484, 5), (2485, 5), (2486, 5), (2487, 5), (2488, 5), (2489, 5), (2490, 5), (2491, 5), (2492, 5), (2493, 5), (2494, 5), (2495, 5), (2496, 5), (2497, 5), (2498, 5), (2499, 5), (2500, 5), (2501, 5), (2502, 5), (2503, 5), (2504, 5), (2505, 5), (2506, 5), (2507, 5), (2508, 5), (2509, 5), (2510, 5), (2511, 5), (2512, 5), (2513, 5), (2514, 5), (2515, 5), (2516, 5), (2517, 5), (2518, 5), (2519, 5), (2520, 5)]), out_ivl: 2500.0, out_ease: 250.0 },
    O { name: "lb_free_day_stops_search", g: 3, ivl: 16.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(40, 9), (41, 1), (38, 0), (42, 0)]), out_ivl: 39.0, out_ease: 250.0 },
    O { name: "lb_free_plus_day_stops_search", g: 3, ivl: 72.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: true, hist: Some(&[(180, 9), (179, 5), (177, 0), (183, 0)]), out_ivl: 181.0, out_ease: 250.0 },
    O { name: "lb_off_ignores_histogram", g: 3, ivl: 10.0, ease: 250.0, late: 0.0, easy_bonus: 1.3, lic: 0.5, max: 36525, lb: false, hist: Some(&[(25, 9)]), out_ivl: 25.0, out_ease: 250.0 },
    ];

    #[test]
    fn osr_schedule_matches_obsidian_spaced_repetition() {
        for o in NOTES {
            let mut st = defaults();
            st.easy_bonus = o.easy_bonus;
            st.lapses_interval_change = o.lic;
            st.max_note_interval = o.max;
            st.load_balance = o.lb;
            let hist: Option<HashMap<i64, i64>> = o.hist.map(|h| h.iter().copied().collect());
            let (ivl, ease) = osr_schedule(&st, o.g, o.ivl, o.ease, o.late, hist.as_ref());
            close(ivl, o.out_ivl, &format!("{}: interval", o.name));
            close(ease, o.out_ease, &format!("{}: ease", o.name));
        }
    }

    #[test]
    fn osr_load_balancing_stays_in_its_window() {
        let st = defaults();
        // Every day of the window is taken; the least used one wins, the target on ties.
        for target in [8_i64, 21, 22, 60, 180, 181, 400, 5000] {
            let fuzz = if target <= 21 {
                1
            } else if target <= 180 {
                (target / 20).min(3)
            } else {
                (target * 25 / 1000).min(7)
            };
            let full: HashMap<i64, i64> = (target - 10..=target + 10).map(|d| (d, 50)).collect();
            let ease = 250.0;
            let ivl0 = target as f64 * 100.0 / ease;
            let (ivl, _) = osr_schedule(&st, 3, ivl0, ease, 0.0, Some(&full));
            assert_eq!(ivl, target as f64, "all equal → target {target}");
            for off in 1..=10 {
                for pick in [target - off, target + off] {
                    let mut h = full.clone();
                    h.insert(pick, 1);
                    let (ivl, _) = osr_schedule(&st, 3, ivl0, ease, 0.0, Some(&h));
                    let want = if off <= fuzz { pick } else { target };
                    assert_eq!(ivl, want as f64, "target {target}, emptier day {pick}");
                }
            }
        }
    }
}
