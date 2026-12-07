//! `GraphSimulation` (`graphsimulation.h`): runs a `ForceLayout` for `GraphModel` as a state
//! machine the host drives — the C++'s worker (a thread of its own, or inline slices on the owner's
//! thread in the browser) without the threads: one `GraphSimulation` holds the worker's state, the
//! owner calls `start` / `command` / `take_frame`, and the host calls `step()` on every tick of the
//! pacing timer (`timer_interval_ms()` is `Some` while the timer should run). Where the build has
//! threads the host may run the simulation on one and hand frames over; the logic is the same.
//!
//! * Pacing: a normal run unfolds over at least `min_run_ms` (several steps per frame, at most one
//!   frame per `frame_interval_ms`); a run that cannot keep up runs flat out. While a node is
//!   dragged (alpha target > 0) exactly one step per frame, like d3's drag behaviour.
//! * Fast cooling: after the first 3 steps of a run (a fixed step, so the result is deterministic
//!   for a given decision) a run whose steps cost more than `slow_tick_ms` on average cools in
//!   ~100 steps instead of ~300. Not while dragging, not with reduced motion.
//! * Reduced motion: the run is computed without intermediate frames; only the final one is
//!   published.
//! * The simulation keeps the layout after a run has cooled down, so commands that arrive late (a
//!   drag that starts just as the run ends) still apply: it runs again and publishes new frames.
//!   Every command batch that leaves it idle publishes a final frame (with the full state).
//! * Deterministic: the frames of a run are the states after whole steps of the same sequence of
//!   `ForceLayout` steps whatever the timing, pauses or coalescing (commands change it, of course).
//!
//! Differences from the C++: no queue between two threads — a command applies at once (the worker
//! applies it before its next step; consecutive `Fix`es of one node are one command there, the
//! last position wins here too); the clock is the host's (`SimClock`, monotonic ns: the C++'s
//! `QElapsedTimer`); "frameReady" is `SimEvent::FrameReady`, at most one pending; `interrupt` has
//! nothing to interrupt (a step loop is not preempted).

use std::rc::Rc;

use super::forcelayout::ForceLayout;

/// Steps of a run measured before the fast-cooling decision (a fixed step: deterministic).
const DECISION_TICKS: i32 = 3;
/// Fast cooling: ~100 steps instead of ~300.
const FAST_ALPHA_DECAY: f64 = 0.067;

/// The host's monotonic clock in nanoseconds.
pub type SimClock = Rc<dyn Fn() -> i64>;

/// One run of the force layout as the owner hands it over.
#[derive(Debug, Clone)]
pub struct SimRun {
    /// The owner's run id (frames of other runs are dropped).
    pub generation: u64,
    /// The start state (the simulation owns its copy).
    pub layout: ForceLayout,
    /// Compute to the end, publish only the final frame.
    pub reduced_motion: bool,
    /// Normal cooling (~300 steps).
    pub alpha_decay: f64,
    /// Fast cooling when the first steps cost more than this, ms.
    pub slow_tick_ms: f64,
    /// At most one frame per interval.
    pub frame_interval_ms: i32,
    /// A normal run unfolds over at least this long (animation).
    pub min_run_ms: i32,
}

impl SimRun {
    /// A run of `layout` with the C++'s defaults.
    pub fn new(generation: u64, layout: ForceLayout) -> Self {
        SimRun {
            generation,
            layout,
            reduced_motion: false,
            alpha_decay: 0.0228,
            slow_tick_ms: 5.0,
            frame_interval_ms: 16,
            min_run_ms: 1000,
        }
    }
}

/// What the simulation publishes (the newest one wins; an unread older frame is replaced).
#[derive(Debug, Clone)]
pub struct SimFrame {
    pub generation: u64,
    /// Node positions (world units).
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub alpha: f64,
    /// False: the layout has cooled down — `state` holds it.
    pub running: bool,
    pub fast_cooling: bool,
    /// Average cost of the run's first steps, ms.
    pub tick_ms: f64,
    /// Steps of the current run so far (diagnostics, tests).
    pub ticks: i32,
    /// The full state (velocities included), final frames only.
    pub state: Option<ForceLayout>,
}

/// What a command does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimCommandKind {
    /// Pin `node` at (x, y).
    Fix,
    /// Release `node`.
    Unfix,
    /// Alpha target = value (0.3 while dragging; back to 0 starts a new run segment).
    AlphaTarget,
    /// alpha = max(value, alpha), a new run segment (pacing, cooling decision).
    ReheatTo,
    /// Stop stepping, keep the state (the view is hidden).
    Pause,
    Resume,
    /// Drop the run (no more frames).
    Cancel,
    /// Frames (and inline slices) every `value` ms from now on.
    FrameInterval,
}

/// A command from the owner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimCommand {
    pub kind: SimCommandKind,
    pub node: i32,
    pub x: f64,
    pub y: f64,
    pub value: f64,
}

impl SimCommand {
    pub fn of(kind: SimCommandKind) -> Self {
        SimCommand {
            kind,
            node: -1,
            x: 0.0,
            y: 0.0,
            value: 0.0,
        }
    }

    pub fn with_value(kind: SimCommandKind, value: f64) -> Self {
        SimCommand {
            value,
            ..SimCommand::of(kind)
        }
    }

    pub fn at_node(kind: SimCommandKind, node: i32, x: f64, y: f64) -> Self {
        SimCommand {
            node,
            x,
            y,
            ..SimCommand::of(kind)
        }
    }
}

/// What the simulation tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimEvent {
    /// A new frame can be taken (at most one pending).
    FrameReady,
}

/// The simulation.
pub struct GraphSimulation {
    clock: SimClock,
    threaded: bool,
    latest: Option<SimFrame>,
    frame_pending: bool,
    events: Vec<SimEvent>,
    started: bool,
    has: bool,
    paused: bool,
    run: Option<SimRun>,
    run_ticks: i32,
    // The current segment (a run, a reheat, the rest after a drag).
    seg_ticks: i32,
    seg_tick_ms: f64,
    fast: bool,
    expected: i32,
    active_ns: i64,
    clock_start: i64,
    timer_active: bool,
    timer_interval_ms: i32,
}

impl std::fmt::Debug for GraphSimulation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphSimulation")
            .field("has_run", &self.has)
            .field("paused", &self.paused)
            .field("run_ticks", &self.run_ticks)
            .finish()
    }
}

impl GraphSimulation {
    /// A simulation on `clock`; `threaded`: the host runs it off the owner's thread (a step batch
    /// then lasts a whole frame interval, inline only half of it, 8–25 ms).
    pub fn new(clock: SimClock, threaded: bool) -> Self {
        GraphSimulation {
            clock,
            threaded,
            latest: None,
            frame_pending: false,
            events: Vec::new(),
            started: false,
            has: false,
            paused: false,
            run: None,
            run_ticks: 0,
            seg_ticks: 0,
            seg_tick_ms: 0.0,
            fast: false,
            expected: 0,
            active_ns: 0,
            clock_start: 0,
            timer_active: false,
            timer_interval_ms: 16,
        }
    }

    /// Runs on a thread of its own (false in the browser and in tests).
    pub fn threaded(&self) -> bool {
        self.threaded
    }

    /// The events since the last call.
    pub fn take_events(&mut self) -> Vec<SimEvent> {
        std::mem::take(&mut self.events)
    }

    /// The pacing timer's interval while it should run (the host calls `step()` on each tick).
    pub fn timer_interval_ms(&self) -> Option<i32> {
        self.timer_active.then_some(self.timer_interval_ms)
    }

    /// A run is on (paused or not): `Cancel` ends it.
    pub fn has_run(&self) -> bool {
        self.has
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    /// Replaces any current run (its unread frames are dropped).
    pub fn start(&mut self, run: SimRun) {
        self.started = true;
        self.latest = None; // frames of the replaced run
        self.apply_run(run);
        self.schedule(true);
    }

    /// Applies a command (see the module docs).
    pub fn command(&mut self, command: SimCommand) {
        if !self.started {
            return; // nothing runs: nothing to command
        }
        if command.kind == SimCommandKind::Cancel {
            self.latest = None;
        }
        let changed = self.apply_command(command);
        self.schedule(changed);
    }

    /// The newest unread frame; `None`: none.
    pub fn take_frame(&mut self) -> Option<SimFrame> {
        self.frame_pending = false;
        self.latest.take()
    }

    fn apply_run(&mut self, run: SimRun) {
        self.run = Some(run);
        self.has = true;
        self.paused = false;
        self.run_ticks = 0;
        self.begin_segment();
        if let Some(r) = self.run.as_mut() {
            r.frame_interval_ms = r.frame_interval_ms.clamp(1, 1000);
            self.timer_interval_ms = r.frame_interval_ms;
        }
    }

    /// Applies one command; true when the layout's state changed.
    fn apply_command(&mut self, c: SimCommand) -> bool {
        match c.kind {
            SimCommandKind::Cancel => {
                self.has = false;
                self.paused = false;
                self.timer_active = false;
                false
            }
            SimCommandKind::Pause => {
                if self.has && !self.paused {
                    self.paused = true;
                    self.active_ns += self.now() - self.clock_start;
                    self.timer_active = false;
                }
                false
            }
            SimCommandKind::Resume => {
                if self.has && self.paused {
                    self.paused = false;
                    self.clock_start = self.now();
                }
                false
            }
            SimCommandKind::Fix => {
                if let (true, Some(run)) = (self.has, self.run.as_mut()) {
                    run.layout.fix(c.node, c.x, c.y);
                    return true;
                }
                false
            }
            SimCommandKind::Unfix => {
                if let (true, Some(run)) = (self.has, self.run.as_mut()) {
                    run.layout.unfix(c.node);
                    return true;
                }
                false
            }
            SimCommandKind::AlphaTarget => {
                if !self.has {
                    return false;
                }
                let Some(run) = self.run.as_mut() else {
                    return false;
                };
                let was_dragging = run.layout.alpha_target() > 0.0;
                run.layout.set_alpha_target(c.value);
                if was_dragging && c.value <= 0.0 {
                    self.begin_segment(); // the drag ended: the rest cools like a new run
                }
                true
            }
            SimCommandKind::ReheatTo => {
                if !self.has {
                    return false;
                }
                let Some(run) = self.run.as_mut() else {
                    return false;
                };
                let alpha = c.value.max(run.layout.alpha());
                run.layout.set_alpha(alpha);
                self.begin_segment();
                true
            }
            SimCommandKind::FrameInterval => {
                if let (true, Some(run)) = (self.has, self.run.as_mut()) {
                    // The timer keeps running (restarted with the new interval) or starts later.
                    run.frame_interval_ms = (c.value as i32).clamp(1, 1000);
                    self.timer_interval_ms = run.frame_interval_ms;
                }
                false
            }
        }
    }

    /// After commands: step on (timer), or tell the owner the (idle) state.
    fn schedule(&mut self, changed: bool) {
        if !self.has {
            self.timer_active = false;
            return;
        }
        if self.paused {
            return;
        }
        let running = self.run.as_ref().is_some_and(|r| r.layout.running());
        if running {
            self.timer_active = true;
        } else if changed {
            self.publish(true);
        }
    }

    /// A new run segment: the normal cooling, a fresh decision, a fresh pacing clock.
    fn begin_segment(&mut self) {
        self.seg_ticks = 0;
        self.seg_tick_ms = 0.0;
        self.fast = false;
        if let Some(run) = self.run.as_mut() {
            run.layout.params_mut().alpha_decay = run.alpha_decay;
            self.expected = run.layout.expected_ticks();
        }
        self.active_ns = 0;
        self.clock_start = self.now();
    }

    /// One tick of the pacing timer: as many steps as the pacing allows within a frame's budget,
    /// then a frame (the final one when the layout has cooled down).
    pub fn step(&mut self) {
        if !self.has || self.paused {
            self.timer_active = false;
            return;
        }
        let Some(mut run) = self.run.take() else {
            self.timer_active = false;
            return;
        };
        let dragging = run.layout.alpha_target() > 0.0;
        // Reduced motion: as many as the budget allows.
        let mut allowed: i64 = i64::MAX;
        if dragging {
            allowed = i64::from(self.seg_ticks) + 1;
        } else if !run.reduced_motion && run.min_run_ms > 0 && self.expected >= 0 {
            let elapsed_ms = (self.active_ns + (self.now() - self.clock_start)) as f64 / 1e6;
            let paced =
                (f64::from(self.expected) * elapsed_ms / f64::from(run.min_run_ms)).ceil() as i64;
            allowed = (i64::from(self.seg_ticks) + 1).max(paced);
        }
        let frame_ms = f64::from(run.frame_interval_ms); // kept in [1, 1000]
        let budget_ms = if self.threaded {
            frame_ms
        } else {
            (0.5 * frame_ms).clamp(8.0, 25.0)
        };
        let batch_start = self.now();
        let mut steps = 0;
        while run.layout.running() && i64::from(self.seg_ticks) < allowed {
            if steps > 0 && (self.now() - batch_start) as f64 / 1e6 >= budget_ms {
                break;
            }
            let t = self.now();
            run.layout.tick();
            let ms = (self.now() - t) as f64 / 1e6;
            steps += 1;
            self.seg_ticks += 1;
            self.run_ticks += 1;
            if self.seg_ticks <= DECISION_TICKS {
                self.seg_tick_ms += (ms - self.seg_tick_ms) / f64::from(self.seg_ticks);
                if self.seg_ticks == DECISION_TICKS
                    && !dragging
                    && !run.reduced_motion
                    && self.seg_tick_ms > run.slow_tick_ms
                {
                    // Too slow to unfold within the pacing: cool down in ~100 steps.
                    self.fast = true;
                    run.layout.params_mut().alpha_decay = FAST_ALPHA_DECAY;
                    let rest = run.layout.expected_ticks();
                    self.expected = if rest < 0 { -1 } else { self.seg_ticks + rest };
                }
            }
        }
        let running = run.layout.running();
        let reduced = run.reduced_motion;
        self.run = Some(run);
        if !running {
            self.timer_active = false;
            self.publish(true);
        } else if steps > 0 && !reduced {
            self.publish(false);
        }
    }

    fn publish(&mut self, final_frame: bool) {
        let Some(run) = self.run.as_ref() else {
            return;
        };
        let layout = &run.layout;
        let frame = SimFrame {
            generation: run.generation,
            x: layout.xs().to_vec(),
            y: layout.ys().to_vec(),
            alpha: layout.alpha(),
            running: !final_frame,
            fast_cooling: self.fast,
            tick_ms: self.seg_tick_ms,
            ticks: self.run_ticks,
            state: final_frame.then(|| layout.clone()),
        };
        self.latest = Some(frame);
        if !self.frame_pending {
            self.frame_pending = true;
            self.events.push(SimEvent::FrameReady);
        }
    }
}
