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
