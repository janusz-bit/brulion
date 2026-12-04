//! tst_atrament_frametiming's cases in Rust: Atrament's frame profiler (src/frametiming.rs), after
//! GPUI's — each frame a window draws, with its phases' times and its present, collected while
//! tracing is on, what a benchmark or a debug overlay reads without a hook of its own.
//!
//! The ring is the process's, as the C++'s: the tests take turns (`serial()`) where the C++ ones
//! run one after another, and tracing is off again after each, as the C++ `cleanup()` does.

use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError};

use atrament_base::{Size, rgb};
use atrament_text::FontCollection;
use atrament_ui::frametiming::{
    FRAME_TIMING_CAPACITY, FrameTimingCollector, set_frame_timing_enabled,
};
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::*;

/// One test at a time; tracing off again when it ends.
struct Serial(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Drop for Serial {
    fn drop(&mut self) {
        set_frame_timing_enabled(false);
    }
}

fn serial() -> Serial {
    static LOCK: Mutex<()> = Mutex::new(());
    Serial(LOCK.lock().unwrap_or_else(PoisonError::into_inner))
}

struct Boxes {
    count: usize,
}

impl Render for Boxes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_col()
            .gap(4.0)
            .p(8.0)
            .children((0..self.count).map(|_| div().h(20.0).bg(rgb(0x3366cc))))
    }
}

fn open(width: f32, height: f32) -> (App, TestWindow, Entity<Boxes>) {
    let platform: Rc<TestPlatform> = TestPlatform::new();
    let mut app = App::new(platform.clone(), FontCollection::new());
    let boxes = app.new_entity(|_| Boxes { count: 3 });
    let tw = platform.open_window(&mut app, Size { width, height }, 1.0, boxes.view());
    tw.settle(&mut app);
    (app, tw, boxes)
}

fn redraw(app: &mut App, tw: &TestWindow, boxes: &Entity<Boxes>) {
    boxes.update(app, |_, cx| cx.notify());
    tw.settle(app);
}

#[test]
fn nothing_while_tracing_is_off() {
    let _serial = serial();
    let mut collector = FrameTimingCollector::new();
    let (_app, _tw, _boxes) = open(200.0, 120.0);
    assert!(collector.collect_unseen().is_empty());
}

#[test]
fn each_frame_with_its_phases() {
    let _serial = serial();
    set_frame_timing_enabled(true);
    let mut collector = FrameTimingCollector::new();
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), FontCollection::new());
    let boxes = app.new_entity(|_| Boxes { count: 3 });
    let size = Size {
        width: 200.0,
        height: 120.0,
    };
    let tw = platform.open_window(&mut app, size, 1.0, boxes.view());
    tw.set_rasterize(true);
    tw.settle(&mut app);
    boxes.update(&mut app, |b, cx| {
        b.count = 5;
        cx.notify();
    });
    tw.settle(&mut app);
    let frames = collector.collect_unseen();
    let window = app.window(tw.id).expect("the window");
    assert_eq!(frames.len() as u64, window.frame_count());
    assert_eq!(frames.len(), 2);
    for f in &frames {
        assert_eq!(f.window, tw.id);
        // In order: the frame started, laid out, prepainted, painted, presented.
        assert!(f.start <= f.laid_out);
        assert!(f.laid_out <= f.prepainted);
        assert!(f.prepainted <= f.painted);
        assert!(f.painted <= f.present_start);
        assert!(f.present_start <= f.present_end);
        assert!(f.primitives > 0);
    }
    assert_eq!(frames[0].frame + 1, frames[1].frame);
    assert!(frames[1].primitives > frames[0].primitives); // (five boxes, not three)
    // The CPU renderer's raster is the present's time.
    assert!(frames[1].present_end > frames[1].present_start);
}

#[test]
fn a_collector_sees_only_what_came_after_it() {
    let _serial = serial();
    set_frame_timing_enabled(true);
    let (mut app, tw, boxes) = open(200.0, 120.0);
    let mut late = FrameTimingCollector::new();
    assert!(late.collect_unseen().is_empty());
    redraw(&mut app, &tw, &boxes);
    assert_eq!(late.collect_unseen().len(), 1);
    assert!(late.collect_unseen().is_empty()); // (seen once)
}

#[test]
fn the_ring_keeps_the_latest() {
    let _serial = serial();
    set_frame_timing_enabled(true);
    let mut collector = FrameTimingCollector::new();
    let (mut app, tw, boxes) = open(100.0, 60.0);
    for _ in 0..FRAME_TIMING_CAPACITY + 10 {
        redraw(&mut app, &tw, &boxes);
    }
    let frames = collector.collect_unseen();
    assert_eq!(frames.len(), FRAME_TIMING_CAPACITY);
    let window = app.window(tw.id).expect("the window");
    assert_eq!(frames.last().unwrap().frame, window.frame_count());
}
