//! Shared in-memory test fixtures for `brulion-app-workspace` integration tests.

#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_app_editor::host::HostEvent;
use brulion_app_workspace::{SharedWorkspace, Workspace, WorkspaceEvent};
use brulion_vault::fs::{VaultClock, VaultFs};
use brulion_vault::memfs::MemFs;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// Deterministic wall clock implementing [`VaultClock`] (default: 2026-05-15T10:30:00Z).
#[derive(Debug)]
pub struct FakeClock {
    now_ms: AtomicI64,
    zone: TimeZone,
}

impl FakeClock {
    pub fn new(dt: DateTime) -> Self {
        let ts = TimeZone::UTC.to_timestamp(dt).expect("valid UTC timestamp");
        Self {
            now_ms: AtomicI64::new(ts.as_millisecond()),
            zone: TimeZone::UTC,
        }
    }

    pub fn default_time() -> Self {
        Self::new(jiff::civil::date(2026, 5, 15).at(10, 30, 0, 0))
    }

    pub fn set_dt(&self, dt: DateTime) {
        let ts = TimeZone::UTC.to_timestamp(dt).expect("valid UTC timestamp");
        self.now_ms.store(ts.as_millisecond(), Ordering::SeqCst);
    }

    pub fn advance_ms(&self, delta: i64) {
        self.now_ms.fetch_add(delta, Ordering::SeqCst);
    }
}

impl VaultClock for FakeClock {
    fn now_ms(&self) -> i64 {
        self.now_ms.load(Ordering::SeqCst)
    }

    fn time_zone(&self) -> TimeZone {
        self.zone.clone()
    }
}

/// Self-contained in-memory vault + workspace harness.
pub struct TestEnv {
    pub fs: Arc<MemFs>,
    pub clock: Arc<FakeClock>,
    pub root: String,
    pub state_dir: String,
    pub cache_dir: String,
}

impl Default for TestEnv {
    fn default() -> Self {
        Self::new()
    }
}

impl TestEnv {
    pub fn new() -> Self {
        let fs = Arc::new(MemFs::new());
        let root = "/vault".to_owned();
        let state_dir = "/state".to_owned();
        let cache_dir = "/cache".to_owned();
        fs.mkdir_p(&root);
        fs.mkdir_p(&state_dir);
        fs.mkdir_p(&cache_dir);
        Self {
            fs,
            clock: Arc::new(FakeClock::default_time()),
            root,
            state_dir,
            cache_dir,
        }
    }

    pub fn abs(&self, rel: &str) -> String {
        if rel.is_empty() {
            self.root.clone()
        } else {
            format!("{}/{}", self.root, rel.trim_start_matches('/'))
        }
    }

    pub fn write_text(&self, rel: &str, text: &str) {
        self.write_bytes(rel, text.as_bytes());
    }

    pub fn write_bytes(&self, rel: &str, bytes: &[u8]) {
        let path = self.abs(rel);
        if let Some(slash) = path.rfind('/') {
            self.fs.mkdir_p(&path[..slash]);
        }
        self.fs.write_file(&path, bytes, Some(self.clock.now_ms()));
    }

    pub fn mkdir(&self, rel: &str) {
        self.fs.mkdir_p(&self.abs(rel));
    }

    pub fn read_text(&self, rel: &str) -> Option<String> {
        let bytes = self.fs.file(&self.abs(rel))?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn read_bytes(&self, rel: &str) -> Option<Vec<u8>> {
        self.fs.file(&self.abs(rel))
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.fs.metadata(&self.abs(rel)).is_some_and(|m| m.exists())
    }

    pub fn make_workspace(&self) -> Workspace {
        let mut ws = Workspace::with_fs_and_clock(
            Arc::clone(&self.fs) as Arc<dyn VaultFs>,
            Arc::clone(&self.clock) as Arc<dyn VaultClock>,
        );
        ws.set_index_cache_dir(&self.cache_dir);
        ws
    }

    pub fn open_workspace(&self) -> Workspace {
        let mut ws = self.make_workspace();
        ws.open(&self.root, &self.state_dir)
            .expect("open in-memory vault");
        ws.finish_indexing();
        let _ = ws.take_events();
        ws
    }

    pub fn open_shared(&self) -> SharedWorkspace {
        SharedWorkspace::new(self.open_workspace())
    }
}

/// Extract `HostEvent`s from a batch of `WorkspaceEvent`s.
pub fn host_events(events: &[WorkspaceEvent]) -> Vec<HostEvent> {
    events
        .iter()
        .filter_map(|e| match e {
            WorkspaceEvent::Host(h) => Some(h.clone()),
            _ => None,
        })
        .collect()
}

/// Minimal valid PNG bytes (1x1 RGBA) for picture tests.
pub fn tiny_png(width: u32, height: u32) -> Vec<u8> {
    let pixels = brulion_util::pixels::make_pixels(width, height);
    brulion_util::pixels::encoded_png(&pixels)
}

/// Build a minimal valid PDF with `pages` blank A4 pages (readable & annotatable by
/// `brulion-pdfoutline`).
pub fn minimal_pdf(pages: usize) -> Vec<u8> {
    let pages = pages.max(1);
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    // 1: Catalog
    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    // 2: Pages
    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 3 + i)).collect();
    offsets.push(out.len());
    out.extend_from_slice(
        format!(
            "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n",
            kids.join(" "),
            pages
        )
        .as_bytes(),
    );
    // 3..: Page objects
    for i in 0..pages {
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] >>\nendobj\n",
                3 + i
            )
            .as_bytes(),
        );
    }
    let xref_pos = out.len();
    let count = offsets.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

/// Build a minimal valid Excalidraw SVG drawing with an optional PDF backdrop.
pub fn sample_drawing_svg(backdrop_pdf: Option<(&str, i32)>) -> Vec<u8> {
    use brulion_drawing::backdrop::{BackdropImage, BackdropSource, new_drawing_on_backdrop};
    use brulion_drawing::edit::EditStamp;
    use brulion_drawing::model::Drawing;
    use brulion_drawing::svgwrite::{SvgOptions, to_svg};

    let drawing = if let Some((pdf_path, page)) = backdrop_pdf {
        let png = tiny_png(100, 140);
        let img = BackdropImage {
            bytes: png,
            mime_type: "image/png".into(),
            width: 100,
            height: 140,
        };
        let src = BackdropSource {
            path: pdf_path.to_owned(),
            page,
        };
        let stamp = EditStamp::default();
        new_drawing_on_backdrop(&img, &src, &stamp).unwrap_or_default()
    } else {
        Drawing::default()
    };
    to_svg(&drawing, &SvgOptions::default())
}
