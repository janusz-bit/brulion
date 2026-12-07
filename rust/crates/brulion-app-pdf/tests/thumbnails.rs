//! Port of `tests/app/pdf/tst_pdfthumbnails.cpp` (all 11 test functions and every data row) plus
//! LRU eviction and >24h mtime touch tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use brulion_app_pdf::testing::{FakeClock, FakeDocument, FakePage, FakePdfBackend};
use brulion_app_pdf::{
    HEIGHT_KEY, MemoryCacheFs, PAGES_KEY, PdfCapabilities, PdfReaderPool, PdfThumbnails,
    ThumbnailCacheFs, ThumbnailEvent, ThumbnailRendered, ThumbnailRenderer, ThumbnailState,
    read_png_meta,
};
use brulion_qt::geom::Size;
use brulion_util::pixels::Pixels;

struct FakeRenderer {
    calls: Arc<AtomicI32>,
    error: String,
    pages: i32,
    noise: bool,
}

impl FakeRenderer {
    fn new() -> Self {
        Self {
            calls: Arc::new(AtomicI32::new(0)),
            error: String::new(),
            pages: 12,
            noise: false,
        }
    }

    fn make(&self) -> ThumbnailRenderer {
        let counter = Arc::clone(&self.calls);
        let failure = self.error.clone();
        let count = self.pages;
        let random = self.noise;
        Arc::new(move |_, _, _, long_side| {
            let call = counter.fetch_add(1, Ordering::AcqRel) as u64;
            let mut r = ThumbnailRendered {
                image: Pixels::default(),
                pages: count,
                page_points: Size::new(595.5, 842.0),
                error: String::new(),
            };
            if !failure.is_empty() {
                r.error = failure.clone();
                return r;
            }
            let width = ((long_side * 595) / 842).max(1) as u32;
            let height = long_side.max(1) as u32;
            let mut rgba = Vec::with_capacity((width * height * 4) as usize);
            if random {
                let mut s = 0x9e37_79b9_7f4a_7c15u64 ^ call.wrapping_mul(0xbf58_476d_1ce4_e5b9);
                for _ in 0..(width * height) {
                    s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    rgba.push((s >> 56) as u8);
                    rgba.push((s >> 48) as u8);
                    rgba.push((s >> 40) as u8);
                    rgba.push(255);
                }
            } else {
                for _ in 0..(width * height) {
                    rgba.extend_from_slice(&[0xc0, 0xc0, 0xc0, 255]);
                }
            }
            r.image = Pixels {
                width,
                height,
                rgba,
            };
            r
        })
    }
}

#[test]
fn cache_key() {
    let base = "/notatnik/assets/Wykład ąę.pdf";
    let rows: &[(&str, &str, i64, i64, i32, i32, bool)] = &[
        ("same inputs", base, 1000, 5, 1, 768, true),
        (
            "another file",
            "/notatnik/assets/Wykład ąę 2.pdf",
            1000,
            5,
            1,
            768,
            false,
        ),
        ("another size", base, 1001, 5, 1, 768, false),
        ("another mtime", base, 1000, 6, 1, 768, false),
        ("another page", base, 1000, 5, 2, 768, false),
        ("another side", base, 1000, 5, 1, 1024, false),
        (
            "NFD name",
            "/notatnik/assets/Wykład a\u{0328}e\u{0328}.pdf",
            1000,
            5,
            1,
            768,
            false,
        ),
    ];
    let a = PdfThumbnails::cache_key(base, 1000, 5, 1, 768);
    assert_eq!(a.len(), 40);
    for &(name, file, size, mtime, page, side, same) in rows {
        let b = PdfThumbnails::cache_key(file, size, mtime, page, side);
        assert_eq!(a == b, same, "{name}");
    }
    // `%1` in file name is never substituted.
    let p1 = PdfThumbnails::cache_key("/notatnik/%1.pdf", 10, 20, 1, 768);
    let p2 = PdfThumbnails::cache_key("/notatnik/10.pdf", 10, 20, 1, 768);
    assert_ne!(p1, p2);
}

#[test]
fn long_sides() {
    assert_eq!(PdfThumbnails::long_side_for_ratio(1.0), 512);
    assert_eq!(PdfThumbnails::long_side_for_ratio(1.5), 768);
    assert_eq!(PdfThumbnails::long_side_for_ratio(2.0), 1024);
    assert_eq!(PdfThumbnails::long_side_for_ratio(3.0), 1280);
    assert_eq!(PdfThumbnails::long_side_for_ratio(3.5), 1536);
    assert_eq!(PdfThumbnails::long_side_for_ratio(0.0), 512);
    assert_eq!(PdfThumbnails::long_side_for_ratio(f64::NAN), 512);
}

#[test]
fn ready_and_cached_on_disk() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let renderer = FakeRenderer::new();
    let pdf = "/notatnik/Wykład.pdf";
    let dir = "/cache/pdf-thumbnails";

    {
        let mut thumbs = PdfThumbnails::with_renderer(
            dir,
            renderer.make(),
            Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
            Arc::clone(&clock) as Arc<dyn brulion_app_pdf::UtcClock>,
        );
        assert_eq!(thumbs.entry(pdf, 1000, 5, 1).state, ThumbnailState::Loading);
        thumbs.drain_jobs();
        let events = thumbs.take_events();
        assert_eq!(events, vec![ThumbnailEvent::Changed(pdf.to_owned())]);

        let e = thumbs.entry(pdf, 1000, 5, 1);
        assert_eq!(e.state, ThumbnailState::Ready);
        assert!(fs.is_file(&e.file));
        assert_eq!(e.pixels.height, PdfThumbnails::DEFAULT_LONG_SIDE);
        assert_eq!(e.pages, 12);
        assert!((e.page_points.width - 595.5).abs() < 0.01);

        // Verify PNG tEXt chunks without decoding pixels.
        let bytes = fs.read(&e.file).expect("png bytes");
        let meta = read_png_meta(&bytes).expect("valid png meta");
        assert_eq!(meta.texts.get(PAGES_KEY).map(String::as_str), Some("12"));
        assert_eq!(meta.texts.get(HEIGHT_KEY).map(String::as_str), Some("842"));
        assert_eq!(renderer.calls.load(Ordering::Acquire), 1);
    }

    // A new instance (restart): ready immediately from disk without rendering again.
    let mut again = PdfThumbnails::with_renderer(
        dir,
        renderer.make(),
        Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
        Arc::clone(&clock) as Arc<dyn brulion_app_pdf::UtcClock>,
    );
    let e = again.entry(pdf, 1000, 5, 1);
    assert_eq!(e.state, ThumbnailState::Ready);
    assert_eq!(e.pages, 12);
    assert_eq!(renderer.calls.load(Ordering::Acquire), 1);

    // Touch check: reading an entry older than 24 h updates its mtime.
    let png_path = e.file.clone();
    let old_mtime = fs.mtime_secs(&png_path).unwrap();
    clock.set_utc_secs(old_mtime + 25 * 3600);
    let mut third = PdfThumbnails::with_renderer(
        dir,
        renderer.make(),
        Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
        Arc::clone(&clock) as Arc<dyn brulion_app_pdf::UtcClock>,
    );
    assert_eq!(third.entry(pdf, 1000, 5, 1).state, ThumbnailState::Ready);
    assert_eq!(fs.mtime_secs(&png_path), Some(old_mtime + 25 * 3600));

    // Another mtime -> new key -> drawn again.
    assert_eq!(again.entry(pdf, 1000, 6, 1).state, ThumbnailState::Loading);
    again.drain_jobs();
    assert_eq!(again.entry(pdf, 1000, 6, 1).state, ThumbnailState::Ready);
    assert_eq!(renderer.calls.load(Ordering::Acquire), 2);
}

#[test]
fn failures_cached() {
    let rows: &[(&str, bool)] = &[
        ("locked", true),
        ("unreadable", true),
        ("nopages", true),
        ("render", false),
    ];
    for &(error, persisted) in rows {
        let fs = Arc::new(MemoryCacheFs::new());
        let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
        let mut renderer = FakeRenderer::new();
        renderer.error = error.to_owned();
        renderer.pages = 0;
        let pdf = "/notatnik/Sejf źdźbło.pdf";
        let dir = "/cache/thumbs";

        {
            let mut thumbs = PdfThumbnails::with_renderer(
                dir,
                renderer.make(),
                Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
                Arc::clone(&clock) as Arc<dyn brulion_app_pdf::UtcClock>,
            );
            thumbs.entry(pdf, 10, 1, 1);
            thumbs.drain_jobs();
            assert_eq!(thumbs.take_events().len(), 1);
            let e = thumbs.entry(pdf, 10, 1, 1);
            assert_eq!(e.state, ThumbnailState::Failed, "{error}");
            assert_eq!(e.error, error);
            assert_eq!(
                fs.count_with_suffix(dir, ".err"),
                usize::from(persisted),
                "{error}"
            );
            // Remembered in memory either way.
            assert_eq!(thumbs.entry(pdf, 10, 1, 1).state, ThumbnailState::Failed);
            assert_eq!(renderer.calls.load(Ordering::Acquire), 1);
        }

        let mut again = PdfThumbnails::with_renderer(
            dir,
            renderer.make(),
            Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
            Arc::clone(&clock) as Arc<dyn brulion_app_pdf::UtcClock>,
        );
        let e = again.entry(pdf, 10, 1, 1);
        if persisted {
            assert_eq!(e.state, ThumbnailState::Failed, "{error}");
            assert_eq!(e.error, error);
            assert_eq!(renderer.calls.load(Ordering::Acquire), 1);
        } else {
            assert_eq!(e.state, ThumbnailState::Loading, "{error}");
            again.drain_jobs();
            assert_eq!(again.entry(pdf, 10, 1, 1).state, ThumbnailState::Failed);
            assert_eq!(renderer.calls.load(Ordering::Acquire), 2);
        }
    }
}

#[test]
fn pruned_png_drawn_again() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let renderer = FakeRenderer::new();
    let pdf = "/notatnik/Wykład żółw.pdf";
    let dir = "/cache/thumbs";
    let mut thumbs = PdfThumbnails::with_renderer(
        dir,
        renderer.make(),
        Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
        clock,
    );
    thumbs.entry(pdf, 3, 3, 1);
    thumbs.drain_jobs();
    let e = thumbs.entry(pdf, 3, 3, 1);
    assert_eq!(e.state, ThumbnailState::Ready);
    assert!(fs.remove(&e.file));

    // Memory entry is invalidated once its PNG disappears.
    assert_eq!(thumbs.entry(pdf, 3, 3, 1).state, ThumbnailState::Loading);
    thumbs.drain_jobs();
    let e2 = thumbs.entry(pdf, 3, 3, 1);
    assert_eq!(e2.state, ThumbnailState::Ready);
    assert!(fs.is_file(&e2.file));
    assert_eq!(renderer.calls.load(Ordering::Acquire), 2);
}

#[test]
fn truncated_png_drawn_again() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let renderer = FakeRenderer::new();
    let pdf = "/notatnik/Ćwiczenia.pdf";
    let dir = "/cache/thumbs";
    let key = PdfThumbnails::cache_key(pdf, 7, 7, 1, PdfThumbnails::DEFAULT_LONG_SIDE);
    fs.put_file(format!("{dir}/{key}.png"), b"\x89PNG\r\n".to_vec(), 1);

    let mut thumbs = PdfThumbnails::with_renderer(
        dir,
        renderer.make(),
        Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
        clock,
    );
    assert_eq!(thumbs.entry(pdf, 7, 7, 1).state, ThumbnailState::Loading);
    thumbs.drain_jobs();
    assert_eq!(thumbs.entry(pdf, 7, 7, 1).state, ThumbnailState::Ready);
    assert_eq!(renderer.calls.load(Ordering::Acquire), 1);
}

#[test]
fn pruning() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let mut renderer = FakeRenderer::new();
    renderer.noise = true;
    let dir = "/cache/thumbs";
    let mut thumbs = PdfThumbnails::with_renderer(
        dir,
        renderer.make(),
        Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
        clock,
    );
    thumbs.set_long_side(256);
    thumbs.set_cache_bytes(1024 * 1024);

    for i in 0..40 {
        thumbs.entry(&format!("/notatnik/plik {i}.pdf"), 100, i, 1);
    }
    thumbs.drain_jobs();
    assert_eq!(thumbs.take_events().len(), 40);
    assert!(fs.total_bytes(dir) > 1024 * 1024);
    assert!(thumbs.prune_timer_active());

    let prune = thumbs.fire_prune_timer().expect("prune job");
    assert!(!thumbs.prune_timer_active());
    prune.run();

    assert!(fs.total_bytes(dir) <= 1024 * 1024);
    assert_eq!(
        thumbs.entry("/notatnik/plik 39.pdf", 100, 39, 1).state,
        ThumbnailState::Ready
    );
    for i in 0..40 {
        let e = thumbs.entry(&format!("/notatnik/plik {i}.pdf"), 100, i, 1);
        assert!(
            e.state != ThumbnailState::Ready || fs.is_file(&e.file),
            "{i}"
        );
    }
    assert!(fs.file_count(dir) > 0);
}

#[test]
fn unwritable_folder() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    // A regular file blocking the cache folder path.
    fs.put_file("/tmp/plik", b"x".to_vec(), 1);
    let renderer = FakeRenderer::new();
    let mut thumbs = PdfThumbnails::with_renderer(
        "/tmp/plik/pdf-thumbnails",
        renderer.make(),
        Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
        clock,
    );
    thumbs.entry("/notatnik/a.pdf", 1, 1, 1);
    thumbs.drain_jobs();
    let e = thumbs.entry("/notatnik/a.pdf", 1, 1, 1);
    assert_eq!(e.state, ThumbnailState::Failed);
    assert_eq!(e.error, "cache");
}

#[test]
fn in_memory_only() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let renderer = FakeRenderer::new();
    let mut thumbs = PdfThumbnails::with_renderer("", renderer.make(), fs, clock);
    thumbs.entry("/notatnik/a.pdf", 1, 1, 1);
    thumbs.drain_jobs();
    let e = thumbs.entry("/notatnik/a.pdf", 1, 1, 1);
    assert_eq!(e.state, ThumbnailState::Ready);
    assert!(e.file.is_empty());
}

#[test]
fn unsupported() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let mut renderer = FakeRenderer::new();
    renderer.error = "unsupported".to_owned();
    let mut thumbs = PdfThumbnails::with_renderer(
        "",
        renderer.make(),
        Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
        Arc::clone(&clock) as Arc<dyn brulion_app_pdf::UtcClock>,
    );
    thumbs.entry("/notatnik/a.pdf", 1, 1, 1);
    thumbs.drain_jobs();
    assert_eq!(
        thumbs.entry("/notatnik/a.pdf", 1, 1, 1).state,
        ThumbnailState::Unsupported
    );

    // Default renderer with an unavailable backend returns Unsupported immediately.
    let backend = Arc::new(FakePdfBackend::new());
    backend.set_capabilities(PdfCapabilities::default());
    let pool = PdfReaderPool::new(
        backend,
        Arc::clone(&clock) as Arc<dyn brulion_app_pdf::MonotonicClock>,
    );
    let mut plain = PdfThumbnails::with_pool("", pool, fs, clock);
    assert_eq!(
        plain.entry("/notatnik/a.pdf", 1, 1, 1).state,
        ThumbnailState::Unsupported
    );
    assert_eq!(thumbs.entry("", 1, 1, 1).state, ThumbnailState::Failed);
}

#[test]
fn concurrent_asks() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let renderer = FakeRenderer::new();
    let mut thumbs = PdfThumbnails::with_renderer("/cache/thumbs", renderer.make(), fs, clock);
    for _ in 0..10 {
        assert_eq!(
            thumbs.entry("/notatnik/jeden.pdf", 5, 5, 3).state,
            ThumbnailState::Loading
        );
    }
    assert_eq!(thumbs.pending_count(), 1);
    thumbs.drain_jobs();
    assert_eq!(
        thumbs.entry("/notatnik/jeden.pdf", 5, 5, 3).state,
        ThumbnailState::Ready
    );
    assert_eq!(renderer.calls.load(Ordering::Acquire), 1);
}

#[test]
fn pool_renderer_and_page_clamping() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let backend = Arc::new(FakePdfBackend::new());
    let pdf = "/notatnik/Wykład – ćwiczenia.pdf";
    let broken = "/notatnik/zepsuty.pdf";
    backend.insert(
        pdf,
        FakeDocument {
            pages: vec![FakePage::blank(Size::new(595.0, 842.0))],
            ..FakeDocument::default()
        },
    );
    backend.insert(
        broken,
        FakeDocument {
            unreadable: true,
            ..FakeDocument::default()
        },
    );
    let pool = PdfReaderPool::new(
        backend,
        Arc::clone(&clock) as Arc<dyn brulion_app_pdf::MonotonicClock>,
    );
    let mut thumbs = PdfThumbnails::with_pool(
        "/cache/thumbs",
        pool,
        Arc::clone(&fs) as Arc<dyn ThumbnailCacheFs>,
        clock,
    );
    thumbs.set_long_side(512);
    thumbs.entry(pdf, 1000, 10, 1);
    thumbs.drain_jobs();
    let e = thumbs.entry(pdf, 1000, 10, 1);
    assert_eq!(e.state, ThumbnailState::Ready);
    assert_eq!(e.pages, 1);
    assert_eq!(e.pixels.height, 512);

    // Unreadable file fails with "unreadable".
    thumbs.entry(broken, 20, 1, 1);
    thumbs.drain_jobs();
    let eb = thumbs.entry(broken, 20, 1, 1);
    assert_eq!(eb.state, ThumbnailState::Failed);
    assert_eq!(eb.error, "unreadable");

    // Page beyond the end draws page 1.
    thumbs.entry(pdf, 1000, 10, 999);
    thumbs.drain_jobs();
    let e999 = thumbs.entry(pdf, 1000, 10, 999);
    assert_eq!(e999.state, ThumbnailState::Ready);
    assert_eq!(e999.pages, 1);
}

#[test]
fn memory_lru_caps_at_max_entries() {
    let fs = Arc::new(MemoryCacheFs::new());
    let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
    let renderer = FakeRenderer::new();
    let mut thumbs = PdfThumbnails::with_renderer("", renderer.make(), fs, clock);
    let total = PdfThumbnails::MAX_MEMORY_ENTRIES + 10;
    for i in 0..total {
        thumbs.entry(&format!("/notatnik/p{i}.pdf"), 1, i as i64, 1);
    }
    thumbs.drain_jobs();
    assert_eq!(renderer.calls.load(Ordering::Acquire) as usize, total);
    // Entry 0 was evicted from memory (no disk cache), so asking again queues a render.
    assert_eq!(
        thumbs.entry("/notatnik/p0.pdf", 1, 0, 1).state,
        ThumbnailState::Loading
    );
    // The newest entry stays cached in memory.
    assert_eq!(
        thumbs
            .entry(
                &format!("/notatnik/p{}.pdf", total - 1),
                1,
                (total - 1) as i64,
                1
            )
            .state,
        ThumbnailState::Ready
    );
}
