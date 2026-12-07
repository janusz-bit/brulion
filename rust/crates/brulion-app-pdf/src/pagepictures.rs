//! Slot-keyed page picture cache and render scheduler (`src/app/pdf/pdfpagepictures.{h,cpp}`).
//!
//! Keeps one rendered [`Pixels`] picture per named slot (e.g. `"1/base"`, `"1/detail"`), queues
//! render jobs for missing or resized URLs while keeping the previous picture on screen until the
//! new one arrives, cancels superseded or dropped slots via an [`AtomicBool`], and emits
//! [`PagePictureEvent::Changed`] on delivery.
//!
//! Host-driven (docs/RUST.md R7): call [`PdfPagePictures::take_jobs`] to fetch pending
//! [`PagePictureJob`]s, execute [`PagePictureJob::run`] on a worker pool (ordered by
//! [`PagePictureJob::priority`]), and feed non-`None` results back via
//! [`PdfPagePictures::deliver`]. Single-threaded callers and tests may use
//! [`PdfPagePictures::drain_jobs`].

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_util::pixels::Pixels;

use crate::backend::{IntRect, IntSize};
use crate::picture::{PdfPictureRequest, parse_picture_id, picture_pixels, render_picture};
use crate::pool::{PdfReaderPool, RenderPriority};

/// Events emitted by [`PdfPagePictures`] (replaces the `changed()` Qt signal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagePictureEvent {
    Changed,
}

/// Completed picture returned by [`PagePictureJob::run`].
#[derive(Debug, Clone)]
pub struct PagePictureResult {
    pub slot: String,
    pub key: String,
    pub image: Pixels,
}

/// A cancellable background picture render task produced by [`PdfPagePictures`].
#[derive(Debug, Clone)]
pub struct PagePictureJob {
    pub slot: String,
    pub key: String,
    pub request: PdfPictureRequest,
    pub full: IntSize,
    pub clip: IntRect,
    pub priority: RenderPriority,
    cancelled: Arc<AtomicBool>,
}

impl PagePictureJob {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Executes the render against `pool`. Returns `None` if cancelled before completion.
    pub fn run(self, pool: &PdfReaderPool) -> Option<PagePictureResult> {
        let image = render_picture(pool, &self.request, self.full, self.clip, &self.cancelled);
        if self.cancelled.load(Ordering::Acquire) {
            return None;
        }
        Some(PagePictureResult {
            slot: self.slot,
            key: self.key,
            image,
        })
    }
}

#[derive(Debug, Default)]
struct Slot {
    key: String,
    image: Pixels,
    pending: String,
    cancelled: Option<Arc<AtomicBool>>,
}

/// Slot-keyed page picture manager (`brulion::pdfview::PdfPagePictures`).
#[derive(Debug, Default)]
pub struct PdfPagePictures {
    pdf_available: bool,
    slots: HashMap<String, Slot>,
    jobs: Vec<PagePictureJob>,
    events: Vec<PagePictureEvent>,
}

impl Drop for PdfPagePictures {
    fn drop(&mut self) {
        for slot in self.slots.values() {
            if let Some(flag) = &slot.cancelled {
                flag.store(true, Ordering::Release);
            }
        }
    }
}

fn key_of(url: &str, pixels: IntSize) -> String {
    format!("{url}@{}x{}", pixels.width, pixels.height)
}

impl PdfPagePictures {
    pub fn new(pdf_available: bool) -> Self {
        Self {
            pdf_available,
            slots: HashMap::new(),
            jobs: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Extracts the provider id from an `image://pdfview/…` URL (empty string for any other URL).
    pub fn id_of(url: &str) -> &str {
        url.strip_prefix("image://pdfview/").unwrap_or("")
    }

    /// Returns whether `slot` currently holds a non-null picture for `(url, pixels)`.
    pub fn current(&self, slot: &str, url: &str, pixels: IntSize) -> bool {
        self.slots
            .get(slot)
            .is_some_and(|s| s.key == key_of(url, pixels) && !s.image.is_null())
    }

    /// Returns the currently available picture for `slot` (possibly null or the previous picture
    /// while a new size/URL is being rendered) and schedules a [`PagePictureJob`] if needed.
    pub fn picture(&mut self, slot: &str, url: &str, pixels: IntSize) -> Pixels {
        let key = key_of(url, pixels);
        let entry = self.slots.entry(slot.to_owned()).or_default();
        if entry.key == key || entry.pending == key {
            return entry.image.clone();
        }
        let request = parse_picture_id(Self::id_of(url));
        let Some((full, clip)) = self
            .pdf_available
            .then(|| picture_pixels(&request, pixels))
            .flatten()
        else {
            return entry.image.clone();
        };
        if let Some(flag) = &entry.cancelled {
            flag.store(true, Ordering::Release);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        entry.pending = key.clone();
        entry.cancelled = Some(Arc::clone(&cancelled));
        let priority = if clip.is_empty() {
            RenderPriority::Page
        } else {
            RenderPriority::Detail
        };
        self.jobs.push(PagePictureJob {
            slot: slot.to_owned(),
            key,
            request,
            full,
            clip,
            priority,
            cancelled,
        });
        entry.image.clone()
    }

    /// Delivers a finished [`PagePictureResult`] on the UI thread.
    pub fn deliver(&mut self, result: PagePictureResult) {
        let Some(entry) = self.slots.get_mut(&result.slot) else {
            return;
        };
        if entry.pending != result.key {
            return;
        }
        entry.pending.clear();
        entry.cancelled = None;
        if result.image.is_null() {
            return;
        }
        entry.key = result.key;
        entry.image = result.image;
        self.events.push(PagePictureEvent::Changed);
    }

    /// Keeps only `slots`, cancelling and dropping every other slot.
    pub fn keep(&mut self, slots: &HashSet<String>) {
        self.slots.retain(|name, entry| {
            if slots.contains(name) {
                true
            } else {
                if let Some(flag) = &entry.cancelled {
                    flag.store(true, Ordering::Release);
                }
                false
            }
        });
    }

    pub fn count(&self) -> usize {
        self.slots.len()
    }

    pub fn pending(&self) -> usize {
        self.slots
            .values()
            .filter(|s| !s.pending.is_empty())
            .count()
    }

    /// Drains queued [`PagePictureJob`]s to run on the host's worker pool.
    pub fn take_jobs(&mut self) -> Vec<PagePictureJob> {
        std::mem::take(&mut self.jobs)
    }

    /// Drains [`PagePictureEvent`]s emitted since the last call.
    pub fn take_events(&mut self) -> Vec<PagePictureEvent> {
        std::mem::take(&mut self.events)
    }

    /// Convenience helper for single-threaded hosts and tests: executes all queued jobs in
    /// descending priority order against `pool` and delivers their results.
    pub fn drain_jobs(&mut self, pool: &PdfReaderPool) {
        let mut jobs = self.take_jobs();
        jobs.sort_by_key(|a| std::cmp::Reverse(a.priority));
        for job in jobs {
            if let Some(result) = job.run(pool) {
                self.deliver(result);
            }
        }
    }
}
