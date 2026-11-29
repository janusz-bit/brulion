//! The scenario of tests/bench/bench_atrament_window, in GPUI, with its JSON lines:
//! an empty window (30 frames) → memory "empty"; the page opened → "opened" and the time to its
//! first frame; two passes through the page in scroll steps of 120 px (`ListState::scroll_by`)
//! → per step the input → presented time, the frame's draw (render, layout, prepaint, paint: the
//! scene) and present (the wgpu submission), memory after each; then 39 keystrokes in block 500.
//!
//! Each action is taken in `Window::on_next_frame` — at the frame's signal, before its draw —
//! and the frame's times come from GPUI's own profiler (`FrameTimingCollector`).

use std::{cell::Cell, fmt::Write as _, rc::Rc};

use web_time::Instant;

use gpui::{
    AnyElement, App, Context, Entity, FrameEvent, FrameTimingCollector, IntoElement, Keystroke, ListOffset, ListState, Render,
    Window, WindowOptions, div, prelude::*, px, rgb,
};

use crate::page::Block;
use crate::view::PageView;

/// When main() started (the start-up's measure: main → the first frame presented).
pub static MAIN_STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

const STEP: f32 = 120.;
const EDITED_ROW: usize = 500;
const TYPED: &str = "zażółć gęślą jaźń pchnąć w tę łódź jeża";

pub fn open(cx: &mut App, options: WindowOptions, blocks: Vec<Block>, out: String) {
    gpui::set_trace_enabled(true);
    cx.open_window(options, |window, cx| {
        let root = cx.new(|_| Driver::new(blocks, out));
        let r = root.clone();
        window.on_next_frame(move |w, cx| r.update(cx, |d, cx| d.tick(w, cx)));
        root
    })
    .unwrap();
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Empty,
    Settle(Next),
    Pass(u8),
    Typing,
    Done,
}

#[derive(Clone, Copy, PartialEq)]
enum Next {
    Pass(u8),
    Typing,
}

struct Driver {
    blocks: Option<Vec<Block>>,
    page: Option<Entity<PageView>>,
    list: Option<ListState>,
    out_path: String,
    out: String,
    phase: Phase,
    frames: usize,
    settle: usize,
    collector: FrameTimingCollector,
    injected: Option<Instant>,
    opened_at: Option<Instant>,
    last_top: Option<ListOffset>,
    steps: usize,
    cpu_start: f64,
    latency: Vec<f64>,
    scene: Vec<f64>,
    present: Vec<f64>,
    layout: Vec<f64>,
    prepaint: Vec<f64>,
    paint: Vec<f64>,
    typed: usize,
    insns: ThreadInstructions,
    insns_start: f64,
    first_frame_seen: bool,
    key_injected: Rc<Cell<Option<Instant>>>,
}

impl Driver {
    fn new(blocks: Vec<Block>, out_path: String) -> Self {
        Self {
            blocks: Some(blocks),
            page: None,
            list: None,
            out_path,
            out: String::new(),
            phase: Phase::Empty,
            frames: 0,
            settle: 0,
            collector: FrameTimingCollector::new(),
            injected: None,
            opened_at: None,
            last_top: None,
            steps: 0,
            cpu_start: 0.,
            latency: vec![],
            scene: vec![],
            present: vec![],
            layout: vec![],
            prepaint: vec![],
            paint: vec![],
            typed: 0,
            insns: ThreadInstructions::new(),
            insns_start: 0.,
            first_frame_seen: false,
            key_injected: Rc::default(),
        }
    }

    /// At each frame's signal: the previous frame's times, then the scenario's next action.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.frames += 1;
        let frame = self.last_frame();
        if let (false, Some(f), Some(start)) = (self.first_frame_seen, &frame, MAIN_STARTED.get()) {
            self.first_frame_seen = true;
            let _ = writeln!(self.out, r#"{{"event":"start","main_to_first_frame_ms":{:.3}}}"#, ms(f.present_end - *start));
            // (The browser's harness times the page's load to this line: logged at once.)
            #[cfg(target_family = "wasm")]
            web_sys::console::log_1(&"BENCH-FIRST-FRAME".into());
        }
        match self.phase {
            Phase::Empty => {
                if self.frames >= 30 {
                    self.memory("empty");
                    self.open_page(window, cx);
                } else {
                    cx.notify();
                }
            }
            Phase::Settle(next) => {
                if let (Some(opened), Some(f)) = (self.opened_at, frame) {
                    let _ = writeln!(
                        self.out,
                        r#"{{"event":"open","page_to_first_frame_ms":{:.3}}}"#,
                        ms(f.present_end - opened)
                    );
                    self.opened_at = None;
                }
                self.settle += 1;
                if self.settle >= 10 {
                    match next {
                        Next::Pass(n) => {
                            if n == 1 {
                                self.memory("opened");
                            }
                            self.start_pass(n, cx);
                        }
                        Next::Typing => {
                            self.phase = Phase::Typing;
                            self.latency.clear();
                            self.type_one(window, cx);
                        }
                    }
                } else {
                    cx.notify();
                }
            }
            Phase::Pass(n) => {
                let top = self.list().logical_scroll_top();
                let moved = self.last_top.as_ref() != Some(&top);
                if moved {
                    self.record(frame);
                    self.step(cx);
                } else {
                    self.steps -= 1; // (the last step did not move the page)
                    self.end_pass(n, window, cx);
                }
            }
            Phase::Typing => {
                if let (Some(t), Some(f)) = (self.key_injected.get(), frame) {
                    self.latency.push(ms(f.present_end - t));
                }
                if self.typed < TYPED.chars().count() {
                    self.type_one(window, cx);
                } else {
                    self.finish(cx);
                    return;
                }
            }
            Phase::Done => return,
        }
        let me = cx.entity();
        window.on_next_frame(move |w, cx| me.update(cx, |d, cx| d.tick(w, cx)));
    }

    fn list(&self) -> ListState {
        self.list.clone().expect("the page is open")
    }

    fn open_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let blocks = self.blocks.take().unwrap();
        let page = cx.new(|cx| PageView::new(blocks, cx));
        // (ListState is a shared handle: the clone scrolls the page's list.)
        self.list = Some(page.read(cx).list.clone());
        self.page = Some(page);
        self.opened_at = Some(Instant::now());
        self.settle_then(Next::Pass(1), cx);
    }

    fn settle_then(&mut self, next: Next, cx: &mut Context<Self>) {
        self.phase = Phase::Settle(next);
        self.settle = 0;
        cx.notify();
    }

    fn start_pass(&mut self, n: u8, cx: &mut Context<Self>) {
        self.phase = Phase::Pass(n);
        self.steps = 0;
        for v in [&mut self.latency, &mut self.scene, &mut self.present, &mut self.layout, &mut self.prepaint, &mut self.paint] {
            v.clear();
        }
        self.cpu_start = cpu_ms();
        self.insns_start = self.insns.now();
        self.step(cx);
    }

    fn step(&mut self, cx: &mut Context<Self>) {
        let list = self.list();
        self.last_top = Some(list.logical_scroll_top());
        self.steps += 1;
        self.injected = Some(Instant::now());
        list.scroll_by(px(STEP));
        self.page.as_ref().unwrap().update(cx, |_, cx| cx.notify());
    }

    fn record(&mut self, frame: Option<Frame>) {
        let (Some(t), Some(f)) = (self.injected, frame) else { return };
        self.latency.push(ms(f.present_end - t));
        self.scene.push(f.draw);
        self.present.push(f.present);
        self.layout.push(f.layout);
        self.prepaint.push(f.prepaint);
        self.paint.push(f.paint);
    }

    fn end_pass(&mut self, n: u8, window: &mut Window, cx: &mut Context<Self>) {
        let cpu = cpu_ms() - self.cpu_start;
        let _ = writeln!(
            self.out,
            r#"{{"event":"pass","name":"pass{n}","steps":{},"input_to_present_ms":{},"work_ms":{},"scene_ms":{},"present_ms":{},"cpu_ms_per_step":{:.3},"ui_thread_minsns_per_step":{:.4},"request_layout_ms":{},"prepaint_ms":{},"paint_ms":{}}}"#,
            self.steps,
            stats(&self.latency),
            stats(&self.latency),
            stats(&self.scene),
            stats(&self.present),
            if self.steps > 0 { cpu / self.steps as f64 } else { 0. },
            if self.steps > 0 { (self.insns.now() - self.insns_start) / 1e6 / self.steps as f64 } else { 0. },
            stats(&self.layout),
            stats(&self.prepaint),
            stats(&self.paint),
        );
        self.memory(&format!("pass{n}"));
        if n == 1 {
            self.list().scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
            self.settle_then(Next::Pass(2), cx);
            return;
        }
        let page = self.page.clone().unwrap();
        page.update(cx, |v, cx| {
            v.list.scroll_to(ListOffset { item_ix: EDITED_ROW - 5, offset_in_item: px(0.) });
            v.start_editing(EDITED_ROW, window, cx);
        });
        self.settle_then(Next::Typing, cx);
    }

    /// One keystroke through the window's dispatch, as the platform sends it — deferred out of
    /// this entity's update: `dispatch_keystroke` draws a dirty window first, which renders it.
    fn type_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = TYPED.chars().nth(self.typed).unwrap();
        self.typed += 1;
        let key = if c == ' ' { "space".to_string() } else { c.to_string() };
        let keystroke = Keystroke { key, key_char: Some(c.to_string()), ..Keystroke::default() };
        let handle = window.window_handle();
        let injected = self.key_injected.clone();
        cx.defer(move |cx| {
            handle
                .update(cx, |_, window, cx| {
                    injected.set(Some(Instant::now()));
                    window.dispatch_keystroke(keystroke, cx);
                })
                .ok();
        });
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Done;
        let page = self.page.as_ref().unwrap().read(cx);
        let ok = page.edited().map(|e| e.read(cx).content.ends_with("łódź jeża")).unwrap_or(false);
        let _ = writeln!(
            self.out,
            r#"{{"event":"typing","row":{EDITED_ROW},"keys":{},"input_to_present_ms":{},"typed_ok":{ok}}}"#,
            TYPED.chars().count(),
            stats(&self.latency)
        );
        let _ = writeln!(self.out, r#"{{"event":"done","framework":"gpui","platform":"{}","frames":{}}}"#, platform_name(), self.frames);
        emit(&self.out, &self.out_path);
        cx.quit();
    }

    fn memory(&mut self, at: &str) {
        let m = memory_now();
        let _ = writeln!(
            self.out,
            r#"{{"event":"memory","at":"{at}","rss_kb":{},"pss_kb":{},"private_kb":{},"heap_kb":{:.1}}}"#,
            m.0, m.1, m.2, m.3
        );
    }

    /// The last frame drawn and presented since the previous call.
    fn last_frame(&mut self) -> Option<Frame> {
        let mut draw = None;
        let mut present = None;
        for e in self.collector.collect_unseen() {
            match e {
                FrameEvent::Draw(d) => draw = Some(d),
                FrameEvent::Present(p) => present = Some(p),
            }
        }
        let (d, p) = (draw?, present?);
        Some(Frame {
            draw: ms(d.draw_end - d.draw_start),
            layout: ms(d.phases.request_layout),
            prepaint: ms(d.phases.prepaint),
            paint: ms(d.phases.paint),
            present: ms(p.present_end - p.present_start),
            present_end: p.present_end,
        })
    }
}

struct Frame {
    draw: f64,
    layout: f64,
    prepaint: f64,
    paint: f64,
    present: f64,
    present_end: Instant,
}

impl Render for Driver {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        match &self.page {
            Some(page) => div().size_full().child(page.clone()).into_any_element(),
            None => div().size_full().bg(rgb(0xffffff)).into_any_element() as AnyElement,
        }
    }
}

fn ms<D: Into<DurationLike>>(d: D) -> f64 {
    d.into().0
}

struct DurationLike(f64);

impl From<std::time::Duration> for DurationLike {
    fn from(d: std::time::Duration) -> Self {
        Self(d.as_secs_f64() * 1e3)
    }
}

fn stats(v: &[f64]) -> String {
    if v.is_empty() {
        return "null".into();
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |p: f64| s[((p * (s.len() - 1) as f64) + 0.5) as usize];
    format!(r#"{{"n":{},"p50":{:.3},"p95":{:.3},"max":{:.3}}}"#, s.len(), q(0.5), q(0.95), s[s.len() - 1])
}

/// The run's JSON lines: stdout and the file (native), the console (the browser).
fn emit(out: &str, path: &str) {
    #[cfg(not(target_family = "wasm"))]
    {
        print!("{out}");
        std::fs::write(path, out).expect("the bench's output");
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = path;
        for line in out.lines() {
            web_sys::console::log_1(&format!("BENCH {line}").into());
        }
    }
}

/// The calling (UI) thread's user-space instructions (perf_event_open; perf_event_paranoid 2
/// allows counting one's own threads): work independent of the CPU's clock.
struct ThreadInstructions(i32);

#[cfg(not(target_os = "linux"))]
impl ThreadInstructions {
    fn new() -> Self {
        Self(-1)
    }
    fn now(&self) -> f64 {
        0.
    }
}

#[cfg(target_os = "linux")]
impl ThreadInstructions {
    fn new() -> Self {
        // perf_event_attr, its first (VER0, 64-byte) layout: type, size, config, …, flags.
        let mut attr = [0u8; 64];
        attr[0..4].copy_from_slice(&0u32.to_ne_bytes()); // PERF_TYPE_HARDWARE
        attr[4..8].copy_from_slice(&64u32.to_ne_bytes());
        attr[8..16].copy_from_slice(&1u64.to_ne_bytes()); // PERF_COUNT_HW_INSTRUCTIONS
        attr[40..48].copy_from_slice(&((1u64 << 5) | (1u64 << 6)).to_ne_bytes()); // exclude_kernel, exclude_hv
        let fd = unsafe { libc::syscall(libc::SYS_perf_event_open, attr.as_ptr(), 0, -1, -1, 0) };
        Self(fd as i32)
    }

    fn now(&self) -> f64 {
        let mut v = 0u64;
        let n = unsafe { libc::read(self.0, (&mut v as *mut u64).cast(), 8) };
        if n == 8 { v as f64 } else { 0. }
    }
}

#[cfg(not(target_os = "linux"))]
fn cpu_ms() -> f64 {
    0.
}

#[cfg(not(any(target_os = "linux", target_family = "wasm")))]
fn memory_now() -> (u64, u64, u64, f64) {
    (0, 0, 0, 0.)
}

#[cfg(target_family = "wasm")]
fn memory_now() -> (u64, u64, u64, f64) {
    // The wasm linear memory (what the page's module holds), as "rss"; the rest unknown.
    let bytes = core::arch::wasm32::memory_size(0) as u64 * 65536;
    (bytes / 1024, 0, 0, 0.)
}

#[cfg(target_os = "linux")]
fn cpu_ms() -> f64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    (u.ru_utime.tv_sec + u.ru_stime.tv_sec) as f64 * 1e3 + (u.ru_utime.tv_usec + u.ru_stime.tv_usec) as f64 / 1e3
}

#[cfg(target_os = "linux")]
/// Rss, Pss, Private (kB) from /proc/self/smaps_rollup and glibc's heap in use (kB).
fn memory_now() -> (u64, u64, u64, f64) {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let field = |name: &str| -> u64 {
        text.lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let heap = unsafe { libc::mallinfo2() }.uordblks as f64 / 1024.;
    (field("Rss:"), field("Pss:"), field("Private_Clean:") + field("Private_Dirty:"), heap)
}

fn platform_name() -> &'static str {
    if cfg!(target_family = "wasm") {
        return "web";
    }
    if cfg!(windows) {
        return "windows";
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() { "wayland-wgpu" } else { "x11-wgpu" }
}
