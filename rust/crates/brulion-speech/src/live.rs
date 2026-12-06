//! `live.h`/`live.cpp`: text while it is being recorded (docs/UI.md "Voice notes" → "Text while
//! recording"): the recording so far heard again and again in short windows, as whisper.cpp's
//! stream example does — a window grows by a step of a few seconds each time it is heard, its text
//! replacing the one before (tentative), until it is long enough; then its text is kept
//! (committed) and the next window starts where it ended. Pure: the caller feeds the samples as
//! they are recorded, takes a window when one is [`LiveWindows::due`], has the recognizer hear it
//! (off the GUI thread: the app's speech worker) and hands back what was heard.
//!
//! ```text
//! let mut live = LiveWindows::new(48000);
//! live.append(&samples);                       // as the microphone gives them
//! if live.due() && !busy {
//!     let w = live.take();
//!     // … hear w.samples (at live.sample_rate()), then: live.heard(&w, &segments);
//! }
//! show(&live.text());
//! ```
//!
//! A kept window keeps all its segments but a last one that reaches its end (a word may be cut
//! there): the next window starts at that segment and hears it whole; a window of one segment is
//! kept whole and the next one starts a moment before its end (the overlap catches a word cut in
//! two). A word the next kept text repeats at the seam is dropped.

use brulion_util::unicode::{is_letter_or_number, to_lower};

use crate::speech::{Segment, spoken_segments};

/// When [`LiveWindows`] hears a window again, keeps it, gives up on what waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveRules {
    /// A window is heard again once this much more is recorded.
    pub step_ms: i64,
    /// A window this long is kept: the next one starts after it.
    pub length_ms: i64,
    /// A window never holds more (a slow recognizer fell behind).
    pub longest_ms: i64,
    /// What the next window hears again of a window kept whole.
    pub overlap_ms: i64,
    /// Less than this is not worth hearing.
    pub shortest_ms: i64,
    /// More waiting than this: the oldest is never heard live.
    pub buffered_ms: i64,
}

impl Default for LiveRules {
    fn default() -> Self {
        Self {
            step_ms: 3000,
            length_ms: 10000,
            longest_ms: 25000,
            overlap_ms: 200,
            shortest_ms: 1000,
            buffered_ms: 60000,
        }
    }
}

/// A stretch of the recording to hear: samples `[from, to)` of it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Window {
    pub from: i64,
    pub to: i64,
    pub samples: Vec<f32>,
    /// Its text is kept once heard (it is long enough): the next window starts after it.
    pub closing: bool,
}

impl Window {
    pub fn is_null(&self) -> bool {
        self.to <= self.from
    }
}

/// `word` without the punctuation around it, lower-cased: how two hearings of it compare. (A
/// letter outside the basic plane is no letter here: the C++ looks at UTF-16 units.)
fn bare(word: &str) -> String {
    let letter = |c: char| c.len_utf16() == 1 && is_letter_or_number(c);
    to_lower(word.trim_matches(|c: char| !letter(c)))
}

fn joined(a: &str, b: &str) -> String {
    if a.is_empty() {
        b.to_string()
    } else if b.is_empty() {
        a.to_string()
    } else {
        format!("{a} {b}")
    }
}

/// The windows of a recording that is going (`LiveWindows`).
#[derive(Debug, Clone)]
pub struct LiveWindows {
    rate: i64,
    rules: LiveRules,
    /// From `buffer_start` on.
    samples: Vec<f32>,
    buffer_start: i64,
    /// Samples recorded.
    total: i64,
    /// Where the current window starts (everything before is kept text).
    start: i64,
    /// The end of the last window taken.
    last_take: i64,
    committed: String,
    tentative: String,
    segments: Vec<Segment>,
}

impl LiveWindows {
    /// `sample_rate`: of the samples [`LiveWindows::append`] is given (one channel); the default
    /// rules.
    pub fn new(sample_rate: i32) -> Self {
        Self::with_rules(sample_rate, LiveRules::default())
    }

    pub fn with_rules(sample_rate: i32, rules: LiveRules) -> Self {
        Self {
            rate: i64::from(sample_rate.max(1)),
            rules,
            samples: Vec::new(),
            buffer_start: 0,
            total: 0,
            start: 0,
            last_take: 0,
            committed: String::new(),
            tentative: String::new(),
            segments: Vec::new(),
        }
    }

    pub fn sample_rate(&self) -> i32 {
        i32::try_from(self.rate).unwrap_or(i32::MAX)
    }

    pub fn rules(&self) -> &LiveRules {
        &self.rules
    }

    /// Samples just recorded (one channel, floats in [-1, 1]).
    pub fn append(&mut self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        self.samples.extend_from_slice(samples);
        self.total += samples.len() as i64;
        // A recognizer far behind: what waits longest is never heard live (the transcript, heard
        // whole when the recording ends, has it).
        let most = self.samples_of(self.rules.buffered_ms);
        if self.total - self.start > most {
            self.start = self.total - self.samples_of(self.rules.longest_ms);
            self.last_take = self.last_take.max(self.start);
            self.tentative.clear();
            self.drop_before(self.start);
        }
    }

    /// How much is recorded, in milliseconds.
    pub fn recorded_ms(&self) -> i64 {
        self.ms_of(self.total)
    }

    /// The recording reached where the next window should be heard (a step more since the last
    /// one was taken, and enough to hear).
    pub fn due(&self) -> bool {
        self.total - self.last_take >= self.samples_of(self.rules.step_ms)
            && self.total - self.start >= self.samples_of(self.rules.shortest_ms)
    }

    /// The window to hear now: from where the text kept so far ends to what is recorded (at most
    /// `longest_ms`). Null when nothing is there to hear.
    pub fn take(&mut self) -> Window {
        let mut w = Window::default();
        if self.total - self.start < self.samples_of(self.rules.shortest_ms) {
            return w;
        }
        w.from = self.start;
        w.to = self
            .total
            .min(self.start + self.samples_of(self.rules.longest_ms));
        w.closing = w.to - w.from >= self.samples_of(self.rules.length_ms);
        let offset = usize::try_from(w.from - self.buffer_start).unwrap_or(0);
        let length = usize::try_from(w.to - w.from).unwrap_or(0);
        let from = offset.min(self.samples.len());
        let to = offset.saturating_add(length).min(self.samples.len());
        w.samples = self.samples[from..to].to_vec();
        self.last_take = w.to;
        w
    }

    /// What the recognizer heard in `window` ([`LiveWindows::take`]'s; the segments' times from
    /// the window's start). A window the recording has moved past meanwhile (not the current one)
    /// is ignored.
    pub fn heard(&mut self, window: &Window, segments: &[Segment]) {
        if window.is_null() || window.from != self.start {
            return;
        }
        let from_ms = self.ms_of(window.from);
        let length_ms = self.ms_of(window.to - window.from);
        let mut spoken: Vec<Segment> = Vec::new();
        for s in spoken_segments(segments) {
            // (Times past the window's end: Whisper's guess at the last one's end.)
            let start = s.start_ms.clamp(0, length_ms);
            let end = s.end_ms.clamp(start, length_ms);
            let text = without_loops(&s.text);
            // (A segment that only says again what the one before said: stuck in a loop.)
            if let [.., before, last] = spoken.as_slice()
                && !bare(&text).is_empty()
                && bare(&last.text) == bare(&text)
                && bare(&before.text) == bare(&text)
            {
                continue;
            }
            spoken.push(Segment::new(from_ms + start, from_ms + end, text));
        }
        if !window.closing {
            let texts: Vec<&str> = spoken.iter().map(|s| s.text.as_str()).collect();
            self.tentative = without_repeat(&self.committed, &without_loops(&texts.join(" ")));
            return;
        }
        self.tentative.clear();
        // The last segment reaching the window's end may hold a word cut in two: heard again,
        // whole, at the start of the next window — unless it is the only one (no progress then).
        let end_ms = self.ms_of(window.to);
        let cut_ms = 1000;
        let cut_last = spoken.len() >= 2
            && spoken.last().is_some_and(|last| {
                last.end_ms >= end_ms - cut_ms && last.start_ms > from_ms + cut_ms
            });
        if cut_last && let Some(last) = spoken.pop() {
            self.keep(spoken);
            self.start = self
                .samples_of(last.start_ms)
                .clamp(window.from + 1, window.to);
        } else {
            self.keep(spoken);
            self.start = (window.from + 1).max(window.to - self.samples_of(self.rules.overlap_ms));
        }
        self.last_take = self.last_take.max(self.start);
        self.drop_before(self.start);
    }

    fn keep(&mut self, segments: Vec<Segment>) {
        for mut s in segments {
            s.text = without_repeat(&self.committed, &s.text);
            if s.text.is_empty() {
                continue;
            }
            self.committed = joined(&self.committed, &s.text);
            self.segments.push(s);
        }
    }

    fn drop_before(&mut self, sample: i64) {
        let most = i64::try_from(self.samples.len()).unwrap_or(i64::MAX);
        let gone = (sample - self.buffer_start).clamp(0, most);
        if gone <= 0 {
            return;
        }
        self.samples = self.samples.split_off(gone as usize);
        self.buffer_start += gone;
    }

    /// The text kept so far.
    pub fn committed(&self) -> &str {
        &self.committed
    }

    /// What the window heard last says, after the kept text (replaced by the next one).
    pub fn tentative(&self) -> &str {
        &self.tentative
    }

    /// Both, as one text.
    pub fn text(&self) -> String {
        joined(&self.committed, &self.tentative)
    }

    /// The kept text's segments, their times in the recording.
    pub fn committed_segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Starts again: nothing recorded, nothing heard.
    pub fn reset(&mut self) {
        self.samples.clear();
        self.buffer_start = 0;
        self.total = 0;
        self.start = 0;
        self.last_take = 0;
        self.committed.clear();
        self.tentative.clear();
        self.segments.clear();
    }

    /// Milliseconds of `samples` samples at this rate.
    pub fn ms_of(&self, samples: i64) -> i64 {
        samples * 1000 / self.rate
    }

    /// The samples of `ms` milliseconds at this rate.
    pub fn samples_of(&self, ms: i64) -> i64 {
        ms * self.rate / 1000
    }
}

/// The last `max_chars` characters (UTF-16 units) of `text` from the start of a word, "…" before
/// them when it was cut — what a small field shows of a text that grows at its end. All of it
/// when it fits.
pub fn text_tail(text: &str, max_chars: i32) -> String {
    let t = text.trim();
    let Ok(max) = usize::try_from(max_chars) else {
        return String::new();
    };
    if max == 0 {
        return String::new();
    }
    let units: Vec<u16> = t.encode_utf16().collect();
    if units.len() <= max {
        return t.to_string();
    }
    let mut from = units.len() - max;
    // From the next word on (a word longer than the whole tail: cut inside it).
    if let Some(offset) = units[from..].iter().position(|&u| u == u16::from(b' '))
        && from + offset + 1 < units.len()
    {
        from += offset + 1;
    }
    // (Not inside a surrogate pair.)
    if from > 0 && from < units.len() && (0xDC00..0xE000).contains(&units[from]) {
        from += 1;
    }
    format!("…{}", String::from_utf16_lossy(&units[from..]))
}

/// `text` with a phrase of up to eight words said three or more times in a row once — what
/// Whisper writes when greedy decoding gets stuck in a loop ("Dzień dobry. Dzień dobry. Dzień
/// dobry. …") —, the words compared without case and punctuation, white space between words made
/// single. Twice is kept (people say "nie, nie").
pub fn without_loops(text: &str) -> String {
    const LONGEST_PHRASE: usize = 8;
    const LOOP: usize = 3;
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    let bares: Vec<String> = words.iter().map(|w| bare(w)).collect();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut skip = 0;
        let mut n = 1;
        while n <= LONGEST_PHRASE && i + n * LOOP <= words.len() {
            let mut times = 1;
            while i + (times + 1) * n <= words.len() {
                let same = (0..n)
                    .all(|k| !bares[i + k].is_empty() && bares[i + k] == bares[i + times * n + k]);
                if !same {
                    break;
                }
                times += 1;
            }
            if times >= LOOP {
                skip = n * times;
                // Once, as it was first said — ending as it was last (its full stop).
                out.extend_from_slice(&words[i..i + n - 1]);
                out.push(words[i + skip - 1]);
                break;
            }
            n += 1;
        }
        if skip > 0 {
            i += skip;
        } else {
            out.push(words[i]);
            i += 1;
        }
    }
    out.join(" ")
}

/// `next` without a first word that repeats the last word of `before` (any case, punctuation
/// aside) — what two windows heard twice at their seam.
pub fn without_repeat(before: &str, next: &str) -> String {
    let n = next.trim();
    if before.is_empty() || n.is_empty() {
        return n.to_string();
    }
    let last = bare(before.rsplit(' ').next().unwrap_or(before));
    let (first_word, rest) = match n.split_once(' ') {
        Some((first, rest)) => (first, Some(rest)),
        None => (n, None),
    };
    if last.is_empty() || bare(first_word) != last {
        return n.to_string();
    }
    rest.map_or_else(String::new, |r| r.trim().to_string())
}
