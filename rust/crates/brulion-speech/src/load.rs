//! `load.h`/`load.cpp`: how many threads speech recognition computes with (docs/PERFORMANCE.md
//! "Speech recognition on a busy processor"). ggml splits every step of Whisper's computation
//! among its threads and waits at the end of the step for the last one — spinning, whatever its
//! thread pool's poll level says (`ggml_barrier`) —, so a thread the system took off its core
//! holds up all the others: with the processor busy with other programs, four threads took 225 s
//! for what one idle core hears in a few. The recognizer takes as many threads as the fast cores
//! (`brulion_ai::cpus::compute_cores`, at most four) and no more than the processor has free from
//! other programs now: what they kept busy since the last look (Linux and Android's /proc/stat),
//! the recognizer's own process left out (/proc/self/stat — its own threads of a window heard a
//! moment ago are not "others"). Where the system tells none of it (Windows, macOS, an Android
//! that hides /proc/stat) the fast cores alone decide.
//!
//! ```text
//! let before = sample_cpu(STAT_FILE, SELF_FILE, &clock);
//! // … (at least 100 ms later)
//! let busy = others_busy(&before, &sample_cpu(STAT_FILE, SELF_FILE, &clock), logical_cpus); // cores; -1 unknown
//! let threads = speech_threads(fast_cores, logical_cpus, busy);
//! ```

use std::fs::File;
use std::io::Read;

use brulion_host::Clock;
use brulion_qt::{ascii_space, bytes_to_i64};

/// The most threads Whisper computes with (whisper.cpp's own default): more seldom make it faster.
pub const MAX_SPEECH_THREADS: i32 = 4;

/// Linux's file of the processor's time, and of the process's own.
pub const STAT_FILE: &str = "/proc/stat";
pub const SELF_FILE: &str = "/proc/self/stat";

/// The processor's time so far, in the system's clock ticks (all of them: every core).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTimes {
    /// user, nice, system, irq, softirq, steal
    pub busy: i64,
    /// busy and idle, iowait
    pub total: i64,
}

/// The words of `bytes` as `QByteArray::simplified().split(' ')` leaves them (ASCII white space
/// between them; none for a text without any).
fn fields(bytes: &[u8]) -> Vec<&[u8]> {
    bytes
        .split(|&b| ascii_space(b))
        .filter(|w| !w.is_empty())
        .collect()
}

/// The first line of Linux's /proc/stat ("cpu  4705 356 584 3699 23 23 0 0 0 0"); `None` when it
/// is not one.
pub fn parse_proc_stat(text: &[u8]) -> Option<CpuTimes> {
    let line = text.split(|&b| b == b'\n').next().unwrap_or(&[]);
    let fields = fields(line);
    if fields.len() < 5 || fields[0] != b"cpu" {
        return None;
    }
    // user nice system idle iowait irq softirq steal [guest guest_nice: inside user and nice]
    let mut values = [0i64; 8];
    for (value, field) in values.iter_mut().zip(&fields[1..]) {
        *value = bytes_to_i64(field).filter(|&v| v >= 0)?;
    }
    let busy = values[0] + values[1] + values[2] + values[5] + values[6] + values[7];
    Some(CpuTimes {
        busy,
        total: busy + values[3] + values[4],
    })
}

/// The time a process computed (its user and system time, clock ticks) from its /proc/<pid>/stat
/// line — fields 14 and 15, after the name in parentheses (which may hold spaces and
/// parentheses); -1 when it is not one.
pub fn parse_process_time(text: &[u8]) -> i64 {
    // "1234 (name (with) spaces) S 1 …": the fields after the name's last ')'.
    let Some(close) = text.iter().rposition(|&b| b == b')') else {
        return -1;
    };
    let fields = fields(&text[close + 1..]);
    // fields[0] is the state (field 3); utime and stime are fields 14 and 15.
    if fields.len() < 13 {
        return -1;
    }
    match (bytes_to_i64(fields[11]), bytes_to_i64(fields[12])) {
        (Some(user), Some(system)) if user >= 0 && system >= 0 => user + system,
        _ => -1,
    }
}

/// One look at the processor: the time of all of it and of this process, when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuSample {
    pub all: Option<CpuTimes>,
    /// This process's own time (the C++'s `self`); -1: not known.
    pub own: i64,
    /// A monotonic clock.
    pub at_ms: i64,
}

impl Default for CpuSample {
    fn default() -> Self {
        Self {
            all: None,
            own: -1,
            at_ms: 0,
        }
    }
}

impl CpuSample {
    pub fn is_valid(&self) -> bool {
        self.all.is_some() && self.own >= 0
    }
}

/// What a /proc file holds, its first 4096 bytes (a /proc file has no size: what comes is enough
/// for the first lines); nothing for a file that is not there.
fn read_small(file: &str) -> Vec<u8> {
    let Ok(f) = File::open(file) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    let _ = f.take(4096).read_to_end(&mut bytes);
    bytes
}

/// Now (files: [`STAT_FILE`], [`SELF_FILE`]; tests give others), at the monotonic time of
/// `clock`.
pub fn sample_cpu(stat_file: &str, self_file: &str, clock: &dyn Clock) -> CpuSample {
    CpuSample {
        at_ms: i64::try_from(clock.monotonic_ms()).unwrap_or(i64::MAX),
        all: parse_proc_stat(&read_small(stat_file)),
        own: parse_process_time(&read_small(self_file)),
    }
}

/// How many cores other programs kept busy between two samples, on average (`cpus`: the logical
/// processors — /proc/stat's line sums them); -1 when either sample is invalid or no time passed.
pub fn others_busy(before: &CpuSample, after: &CpuSample, cpus: i32) -> f64 {
    let (Some(first), Some(second)) = (before.all, after.all) else {
        return -1.0;
    };
    if !before.is_valid() || !after.is_valid() || cpus <= 0 {
        return -1.0;
    }
    let total = second.total - first.total;
    let busy = second.busy - first.busy;
    let own = after.own - before.own;
    if total <= 0 || busy < 0 || own < 0 {
        return -1.0;
    }
    let others = (busy - own).max(0) as f64 / total as f64;
    others.clamp(0.0, 1.0) * f64::from(cpus)
}

/// The threads to compute with: `fast_cores` (one per fast physical core; ≤ 0: half of `cpus`),
/// at most [`MAX_SPEECH_THREADS`], and no more than the logical processors `cpus` minus the ones
/// others keep busy (`busy` cores, rounded; < 0: not known) — at least one.
pub fn speech_threads(fast_cores: i32, cpus: i32, busy: f64) -> i32 {
    let mut n = if fast_cores > 0 {
        fast_cores
    } else {
        (cpus / 2).max(1)
    };
    n = n.min(MAX_SPEECH_THREADS);
    if busy >= 0.0 && cpus > 0 {
        n = n.min(cpus - busy.round() as i32);
    }
    n.max(1)
}
