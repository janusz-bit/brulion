//! Atrament's frame profiler (`ui/frametiming.h`), after GPUI's (`crates/gpui/src/profiler.rs`:
//! `FrameTiming`, `FrameTimingCollector`): while tracing is on, every frame a window draws is
//! recorded — when it started, when its layout, prepaint and paint ended, its present's start and
//! end — into a ring of the latest [`FRAME_TIMING_CAPACITY`] frames, which any number of
//! collectors read without a hook in the code they measure (a benchmark, a debug overlay). Off, a
//! frame costs one relaxed load. Frames are drawn on the UI thread; collectors may read from any.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

// (std's on native targets; the browser's clock on the web, where std's has none.)
use web_time::Instant;

use crate::app::WindowId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameTiming {
    /// An identity only: the window may be gone when this is read.
    pub window: WindowId,
    /// The window's frame count.
    pub frame: u64,
    /// The draw began.
    pub start: Instant,
    /// The views rendered and the layout computed.
    pub laid_out: Instant,
    /// Bounds, hitboxes, text at its width.
    pub prepainted: Instant,
    /// The scene complete.
    pub painted: Instant,
    /// The platform's present (a renderer: raster or GPU submission).
    pub present_start: Instant,
    pub present_end: Instant,
    pub primitives: usize,
}

pub const FRAME_TIMING_CAPACITY: usize = 256;

static ENABLED: AtomicBool = AtomicBool::new(false);

struct Ring {
    frames: Vec<FrameTiming>,
    /// Frames recorded ever; frame n lives at n % capacity.
    pushed: u64,
}

static RING: Mutex<Ring> = Mutex::new(Ring {
    frames: Vec::new(),
    pushed: 0,
});

fn ring() -> MutexGuard<'static, Ring> {
    RING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn set_frame_timing_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn frame_timing_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// (`Window::draw`'s: records a frame while tracing is on.)
pub fn record_frame_timing(timing: FrameTiming) {
    if !frame_timing_enabled() {
        return;
    }
    let mut r = ring();
    let at = (r.pushed % FRAME_TIMING_CAPACITY as u64) as usize;
    if at < r.frames.len() {
        r.frames[at] = timing;
    } else {
        r.frames.push(timing);
    }
    r.pushed += 1;
}

/// Reads the frames recorded after it was made, each once.
#[derive(Debug)]
pub struct FrameTimingCollector {
    cursor: u64,
}

impl Default for FrameTimingCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameTimingCollector {
    pub fn new() -> FrameTimingCollector {
        FrameTimingCollector {
            cursor: ring().pushed,
        }
    }

    /// The frames recorded since the last call (or since it was made) that the ring still holds.
    pub fn collect_unseen(&mut self) -> Vec<FrameTiming> {
        let r = ring();
        let capacity = FRAME_TIMING_CAPACITY as u64;
        // The oldest frame the ring still holds; older unseen ones were overwritten.
        let oldest = r.pushed.saturating_sub(capacity);
        let out = (self.cursor.max(oldest)..r.pushed)
            .map(|n| r.frames[(n % capacity) as usize])
            .collect();
        self.cursor = r.pushed;
        out
    }
}
