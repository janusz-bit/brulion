//! In-memory test doubles for [`TerminalHost`] and [`PtyTransport`]: scripted PTY output/exit,
//! movable monotonic clock, virtual directories/files, clipboard and primary selection.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_acp::ClockHandle;
use brulion_host::Clock;

use crate::host::{PtyEvent, PtyStart, PtyTransport, TerminalHost, TerminalPlatform};

/// Monotonic test clock implementing [`brulion_host::Clock`].
#[derive(Debug)]
pub struct TestClock {
    monotonic_ms: AtomicU64,
}

impl Default for TestClock {
    fn default() -> Self {
        Self::new(1000)
    }
}

impl TestClock {
    pub fn new(start_ms: u64) -> Self {
        Self {
            monotonic_ms: AtomicU64::new(start_ms),
        }
    }

    pub fn advance(&self, delta_ms: u64) {
        self.monotonic_ms.fetch_add(delta_ms, Ordering::SeqCst);
    }

    pub fn set(&self, ms: u64) {
        self.monotonic_ms.store(ms, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        jiff::civil::date(2026, 12, 7).at(12, 0, 0, 0)
    }

    fn now_utc_ms(&self) -> i64 {
        self.monotonic_ms.load(Ordering::SeqCst) as i64
    }

    fn monotonic_ms(&self) -> u64 {
        self.monotonic_ms.load(Ordering::SeqCst)
    }
}

/// Shared state of a [`FakePty`], inspectable and scriptable from tests via [`FakePtyHandle`].
#[derive(Debug, Default)]
pub struct FakePtyState {
    pub started: Vec<PtyStart>,
    pub written: Vec<Vec<u8>>,
    pub resizes: Vec<(usize, usize)>,
    pub terminated: usize,
    pub running: bool,
    pub has_foreground_job: bool,
    pub current_directory: Option<String>,
    pub start_error: Option<String>,
    pub auto_echo: bool,
    pub events: VecDeque<PtyEvent>,
}

/// Handle to a [`FakePty`] created by [`FakeTerminalHost`].
#[derive(Debug, Clone)]
pub struct FakePtyHandle {
    state: Rc<RefCell<FakePtyState>>,
}

impl FakePtyHandle {
    pub fn state(&self) -> std::cell::Ref<'_, FakePtyState> {
        self.state.borrow()
    }

    pub fn state_mut(&self) -> std::cell::RefMut<'_, FakePtyState> {
        self.state.borrow_mut()
    }

    /// Enqueues output bytes to be delivered on the next `session.poll()`.
    pub fn push_output(&self, bytes: &[u8]) {
        self.state
            .borrow_mut()
            .events
            .push_back(PtyEvent::Data(bytes.to_vec()));
    }

    /// Enqueues child exit to be delivered on the next `session.poll()`.
    pub fn push_exit(&self, exit_code: i32, crashed: bool) {
        let mut st = self.state.borrow_mut();
        st.running = false;
        st.events
            .push_back(PtyEvent::Finished { exit_code, crashed });
    }

    /// Concatenates all bytes written to this PTY.
    pub fn all_written(&self) -> Vec<u8> {
        let st = self.state.borrow();
        let mut out = Vec::new();
        for chunk in &st.written {
            out.extend_from_slice(chunk);
        }
        out
    }

    pub fn set_foreground_job(&self, busy: bool) {
        self.state.borrow_mut().has_foreground_job = busy;
    }

    pub fn set_current_directory(&self, dir: Option<&str>) {
        self.state.borrow_mut().current_directory = dir.map(str::to_owned);
    }

    pub fn set_start_error(&self, err: Option<&str>) {
        self.state.borrow_mut().start_error = err.map(str::to_owned);
    }
}

/// In-memory [`PtyTransport`] backed by [`FakePtyState`].
#[derive(Debug)]
pub struct FakePty {
    state: Rc<RefCell<FakePtyState>>,
}

impl PtyTransport for FakePty {
    fn start(&mut self, spec: &PtyStart) -> Result<(), String> {
        let mut st = self.state.borrow_mut();
        if let Some(err) = &st.start_error {
            return Err(err.clone());
        }
        st.started.push(spec.clone());
        st.running = true;
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut st = self.state.borrow_mut();
        st.written.push(bytes.to_vec());
        if st.auto_echo {
            st.events.push_back(PtyEvent::Data(bytes.to_vec()));
        }
    }

    fn resize(&mut self, columns: usize, rows: usize) {
        self.state.borrow_mut().resizes.push((columns, rows));
    }

    fn terminate(&mut self) {
        let mut st = self.state.borrow_mut();
        st.terminated += 1;
        if st.running {
            st.running = false;
            st.events.push_back(PtyEvent::Finished {
                exit_code: 1,
                crashed: true,
            });
        }
    }

    fn has_foreground_job(&self) -> bool {
        self.state.borrow().has_foreground_job
    }

    fn current_directory(&self) -> Option<String> {
        self.state.borrow().current_directory.clone()
    }

    fn poll(&mut self) -> Vec<PtyEvent> {
        self.state.borrow_mut().events.drain(..).collect()
    }
}

#[derive(Debug)]
struct FakeHostState {
    platform: TerminalPlatform,
    pty_available: bool,
    atrament_available: bool,
    user_shell: String,
    default_env: Vec<String>,
    home_dir: String,
    dirs: HashSet<String>,
    files: HashSet<String>,
    double_click_interval_ms: u64,
    accessibility_active: bool,
    clipboard: String,
    supports_selection: bool,
    selection_clipboard: String,
    ptys: Vec<FakePtyHandle>,
    next_start_error: Option<String>,
}

/// Configurable in-memory [`TerminalHost`] for unit, integration, and property tests.
#[derive(Debug)]
pub struct FakeTerminalHost {
    clock: Arc<TestClock>,
    state: RefCell<FakeHostState>,
}

impl Default for FakeTerminalHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeTerminalHost {
    pub fn new() -> Self {
        let mut dirs = HashSet::new();
        dirs.insert("/home/user".to_owned());
        dirs.insert("/tmp".to_owned());
        Self {
            clock: Arc::new(TestClock::new(1000)),
            state: RefCell::new(FakeHostState {
                platform: TerminalPlatform::Unix,
                pty_available: true,
                atrament_available: false,
                user_shell: "/bin/sh".to_owned(),
                default_env: vec![
                    "PATH=/usr/bin:/bin".to_owned(),
                    "TERM=xterm-256color".to_owned(),
                ],
                home_dir: "/home/user".to_owned(),
                dirs,
                files: HashSet::new(),
                double_click_interval_ms: 400,
                accessibility_active: false,
                clipboard: String::new(),
                supports_selection: true,
                selection_clipboard: String::new(),
                ptys: Vec::new(),
                next_start_error: None,
            }),
        }
    }

    pub fn shared() -> Rc<Self> {
        Rc::new(Self::new())
    }

    pub fn set_platform(&self, platform: TerminalPlatform) {
        self.state.borrow_mut().platform = platform;
    }

    pub fn set_pty_available(&self, available: bool) {
        self.state.borrow_mut().pty_available = available;
    }

    pub fn set_atrament_available(&self, available: bool) {
        self.state.borrow_mut().atrament_available = available;
    }

    pub fn set_user_shell(&self, shell: &str) {
        self.state.borrow_mut().user_shell = shell.to_owned();
    }

    pub fn set_default_environment(&self, env: Vec<String>) {
        self.state.borrow_mut().default_env = env;
    }

    pub fn set_home_dir(&self, home: &str) {
        let mut st = self.state.borrow_mut();
        st.home_dir = home.to_owned();
        st.dirs.insert(home.to_owned());
    }

    pub fn add_dir(&self, path: &str) {
        self.state.borrow_mut().dirs.insert(path.to_owned());
    }

    pub fn add_file(&self, path: &str) {
        self.state.borrow_mut().files.insert(path.to_owned());
    }

    pub fn set_accessibility_active(&self, active: bool) {
        self.state.borrow_mut().accessibility_active = active;
    }

    pub fn set_supports_selection_clipboard(&self, supported: bool) {
        self.state.borrow_mut().supports_selection = supported;
    }

    pub fn set_next_start_error(&self, err: Option<&str>) {
        self.state.borrow_mut().next_start_error = err.map(str::to_owned);
    }

    pub fn advance_ms(&self, delta_ms: u64) {
        self.clock.advance(delta_ms);
    }

    pub fn set_monotonic_ms(&self, ms: u64) {
        self.clock.set(ms);
    }

    /// Returns handles to every [`FakePty`] created so far, in creation order.
    pub fn ptys(&self) -> Vec<FakePtyHandle> {
        self.state.borrow().ptys.clone()
    }

    /// Returns the most recently created [`FakePtyHandle`].
    pub fn last_pty(&self) -> Option<FakePtyHandle> {
        self.state.borrow().ptys.last().cloned()
    }
}

impl TerminalHost for FakeTerminalHost {
    fn platform(&self) -> TerminalPlatform {
        self.state.borrow().platform
    }

    fn pty_available(&self) -> bool {
        self.state.borrow().pty_available
    }

    fn create_pty(&self) -> Box<dyn PtyTransport> {
        let mut st = self.state.borrow_mut();
        let pty_state = Rc::new(RefCell::new(FakePtyState {
            start_error: st.next_start_error.take(),
            ..FakePtyState::default()
        }));
        st.ptys.push(FakePtyHandle {
            state: Rc::clone(&pty_state),
        });
        Box::new(FakePty { state: pty_state })
    }

    fn user_shell(&self) -> String {
        self.state.borrow().user_shell.clone()
    }

    fn default_environment(&self) -> Vec<String> {
        self.state.borrow().default_env.clone()
    }

    fn home_dir(&self) -> String {
        self.state.borrow().home_dir.clone()
    }

    fn is_dir(&self, path: &str) -> bool {
        self.state.borrow().dirs.contains(path)
    }

    fn is_file(&self, path: &str) -> bool {
        self.state.borrow().files.contains(path)
    }

    fn clock(&self) -> ClockHandle {
        Arc::clone(&self.clock) as ClockHandle
    }

    fn double_click_interval_ms(&self) -> u64 {
        self.state.borrow().double_click_interval_ms
    }

    fn accessibility_active(&self) -> bool {
        self.state.borrow().accessibility_active
    }

    fn clipboard_text(&self) -> String {
        self.state.borrow().clipboard.clone()
    }

    fn set_clipboard_text(&self, text: &str) {
        self.state.borrow_mut().clipboard = text.to_owned();
    }

    fn supports_selection_clipboard(&self) -> bool {
        self.state.borrow().supports_selection
    }

    fn selection_clipboard_text(&self) -> String {
        self.state.borrow().selection_clipboard.clone()
    }

    fn set_selection_clipboard_text(&self, text: &str) {
        self.state.borrow_mut().selection_clipboard = text.to_owned();
    }

    fn atrament_available(&self) -> bool {
        self.state.borrow().atrament_available
    }
}
