//! `cpus.h` / `cpus.cpp`: which processor cores the model on the device computes on. A phone's
//! cores are not alike: a few fast ones and some slow, efficient ones ("big.LITTLE"). llama.cpp
//! splits every step evenly among its threads and waits for the last one, so one thread on a slow
//! core holds all the others back — the model computes on the fast cores only, one thread each.
//!
//! Linux (Android too) tells a core's speed in sysfs: `cpu_capacity`, the highest clock in
//! `cpufreq/cpuinfo_max_freq`, and which logical processors share a physical core
//! (`topology/core_cpus_list`): a PC's SMT sibling computes nothing a thread on its core does not
//! — one thread per physical core. Elsewhere nothing is chosen and the runner keeps its own rule.

use std::path::Path;

use brulion_qt::{bytes_to_i32, bytes_to_i64};

/// A processor core as the system describes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuCore {
    /// The system's number for it (cpu4: 4).
    pub index: i32,
    /// How fast it is next to the fastest (1024); 0: not told.
    pub capacity: i32,
    /// Its highest clock; 0: not told.
    pub max_khz: i64,
    /// The first logical processor of its physical core (SMT: two of a PC's logical processors
    /// share one core — cpu0 and cpu1 are both 0); -1: not told.
    pub first_sibling: i32,
}

impl CpuCore {
    pub fn new(index: i32, capacity: i32, max_khz: i64) -> Self {
        Self {
            index,
            capacity,
            max_khz,
            first_sibling: -1,
        }
    }
}

/// The most cores read: far above any phone or PC (and llama.cpp's own limit of threads).
const MAX_CORES: i32 = 1024;

/// The most threads the model computes with: more seldom helps on one device.
pub const MAX_COMPUTE_THREADS: usize = 8;

/// A small sysfs file's first bytes, trimmed (empty when there is none).
fn read_line(path: &Path) -> Vec<u8> {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    if file.take(256).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    trimmed(&bytes).to_vec()
}

/// `QByteArray::trimmed()`.
fn trimmed(bytes: &[u8]) -> &[u8] {
    let space = |b: &u8| brulion_qt::ascii_space(*b);
    let start = bytes.iter().position(|b| !space(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !space(b))
        .map_or(start, |e| e + 1);
    &bytes[start..end]
}

fn read_number(path: &Path) -> i64 {
    match bytes_to_i64(&read_line(path)) {
        Some(value) if value > 0 => value,
        _ => 0,
    }
}

/// "0-3,5": the indexes listed, in ascending order, without repeats; nothing for a list that is
/// not one.
fn parse_list(text: &[u8]) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::new();
    for part in text.split(|b| *b == b',') {
        let item = trimmed(part);
        if item.is_empty() {
            continue;
        }
        let dash = item.iter().position(|b| *b == b'-');
        let from_text = dash.map_or(item, |d| &item[..d]);
        let from = bytes_to_i32(from_text);
        let to = match dash {
            None => from,
            Some(d) => bytes_to_i32(&item[d + 1..]),
        };
        let (Some(from), Some(to)) = (from, to) else {
            return Vec::new();
        };
        if from < 0 || to < from || to >= MAX_CORES {
            return Vec::new();
        }
        out.extend(from..=to);
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The cores whose `speed` is at the levels above the widest gap between neighbouring levels,
/// when that gap is at least `gap` (the faster level `gap` times the slower one) and leaves two
/// cores at least; else all of them.
fn above_widest_gap(cores: &[CpuCore], speed: fn(&CpuCore) -> i64, gap: f64) -> Vec<CpuCore> {
    let mut levels: Vec<i64> = cores.iter().map(speed).collect();
    levels.sort_unstable_by(|a, b| b.cmp(a));
    levels.dedup();

    let mut widest = 1.0;
    let mut cut = 0i64;
    for pair in levels.windows(2) {
        let above = cores.iter().filter(|c| speed(c) >= pair[0]).count();
        let ratio = pair[0] as f64 / pair[1] as f64;
        if above >= 2 && ratio > widest {
            widest = ratio;
            cut = pair[0];
        }
    }
    if widest < gap {
        return cores.to_vec();
    }
    cores.iter().filter(|c| speed(c) >= cut).copied().collect()
}

/// The cores that are online, read from `root` (Linux's /sys/devices/system/cpu). Empty where
/// there is no such folder.
pub fn cpu_cores(root: &Path) -> Vec<CpuCore> {
    if !root.is_dir() {
        return Vec::new();
    }
    let mut indexes = parse_list(&read_line(&root.join("online")));
    if indexes.is_empty() {
        // No list of the online cores: the cores' own folders.
        if let Ok(entries) = std::fs::read_dir(root) {
            for entry in entries.flatten() {
                if !entry.path().is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some(digits) = name.strip_prefix("cpu") else {
                    continue;
                };
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                if let Ok(index) = digits.parse::<i32>()
                    && (0..MAX_CORES).contains(&index)
                {
                    indexes.push(index);
                }
            }
        }
        indexes.sort_unstable();
    }
    let mut cores = Vec::new();
    for index in indexes {
        let core = root.join(format!("cpu{index}"));
        let mut siblings = parse_list(&read_line(&core.join("topology/core_cpus_list")));
        if siblings.is_empty() {
            // (thread_siblings_list: the older name of the same list.)
            siblings = parse_list(&read_line(&core.join("topology/thread_siblings_list")));
        }
        cores.push(CpuCore {
            index,
            capacity: read_number(&core.join("cpu_capacity")).min(1 << 20) as i32,
            max_khz: read_number(&core.join("cpufreq/cpuinfo_max_freq")),
            first_sibling: if siblings.contains(&index) {
                siblings[0]
            } else {
                -1
            },
        });
    }
    cores
}

/// This machine's own cores (`/sys/devices/system/cpu`).
pub fn cpu_cores_here() -> Vec<CpuCore> {
    cpu_cores(Path::new("/sys/devices/system/cpu"))
}

/// The cores a model should compute on, in ascending order: one logical processor per physical
/// core, without the slow cores of a processor that has some (the cluster below the widest gap of
/// speeds, where that gap is a real one), at most [`MAX_COMPUTE_THREADS`], the fastest first.
/// Empty when the cores do not tell their capacity (an older kernel): the caller decides then.
pub fn compute_cores(cores: &[CpuCore]) -> Vec<i32> {
    if cores.is_empty() || cores.iter().any(|c| c.capacity <= 0) {
        return Vec::new(); // not told how fast they are (an older kernel): the caller's rule
    }

    // One logical processor per physical core: an SMT sibling only halves its core's time.
    let physical: Vec<CpuCore> = cores
        .iter()
        .filter(|core| {
            core.first_sibling < 0
                || core.first_sibling == core.index
                || !cores.iter().any(|c| c.index == core.first_sibling)
        })
        .copied()
        .collect();

    let capacity_of: fn(&CpuCore) -> i64 = |c| i64::from(c.capacity);
    let clock_of: fn(&CpuCore) -> i64 = |c| c.max_khz;
    let alike = physical.iter().all(|c| c.capacity == physical[0].capacity);
    let mut kept = if !alike {
        // A slow core has well under two thirds of the next faster one's capacity (an Arm
        // Cortex-A5xx next to an A7xx: a third); fast cores of two kinds differ by less.
        above_widest_gap(&physical, capacity_of, 1.5)
    } else if physical.iter().all(|c| c.max_khz > 0) {
        // Alike as far as the kernel says — one that does not know their capacities says 1024
        // for each —, their clocks may still differ: slow cores run at three quarters of the
        // fast ones' clock or less (an A520 at 1.95 GHz beside A720s at 2.6), fast cores of two
        // kinds closer (Oryon cores at 3.53 and 4.32 GHz).
        above_widest_gap(&physical, clock_of, 1.25)
    } else {
        physical
    };
    kept.sort_by(|a, b| {
        b.capacity
            .cmp(&a.capacity)
            .then(b.max_khz.cmp(&a.max_khz))
            .then(a.index.cmp(&b.index))
    });
    let mut out: Vec<i32> = kept
        .iter()
        .take(MAX_COMPUTE_THREADS)
        .map(|c| c.index)
        .collect();
    out.sort_unstable();
    out
}

/// "4-7", "0,2,4-5": cores as the system writes them.
pub fn core_list(cores: &[i32]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < cores.len() {
        let mut j = i;
        while j + 1 < cores.len() && cores[j + 1] == cores[j] + 1 {
            j += 1;
        }
        parts.push(if j == i {
            cores[i].to_string()
        } else {
            format!("{}-{}", cores[i], cores[j])
        });
        i = j + 1;
    }
    parts.join(",")
}
