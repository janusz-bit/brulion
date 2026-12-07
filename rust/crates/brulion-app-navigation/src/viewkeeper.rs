//! Which hidden views a pane keeps alive (`src/app/shell/viewkeeper.h/.cpp`,
//! docs/UI.md "Navigation", docs/PERFORMANCE.md "Memory: only what is in use").
//!
//! Bounds hidden views by an LRU limit (`limit`, `-1` = unlimited, `0` = none) and an idle
//! timeout (`idle_ms`, `0` = never). Timers are host-driven (R7): the host reacts to
//! [`ViewKeeperEvent::StartIdleTimer`] / [`ViewKeeperEvent::StopIdleTimer`] and calls
//! [`ViewKeeper::fire_idle_timer`] when the timer expires.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Weak;

use crate::navigation::Route;

/// A pane loader managed by [`ViewKeeper`] (stands for `KeptLoader` in QML or a cached view
/// instance in Tauri v2).
pub trait ViewLoader {
    /// Set whether this loader keeps its hidden view alive (`kept = false` lets it go).
    fn set_kept(&mut self, kept: bool);

    /// Read the currently loaded view's `viewState()` before it is let go (`None` when none).
    fn view_state(&self) -> Option<Route> {
        None
    }
}

/// Events emitted by [`ViewKeeper`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewKeeperEvent {
    LimitChanged,
    IdleMsChanged,
    HiddenChanged,
    /// The view `key` was let go (`kept` was set to `false`).
    LetGo(String),
    /// A view was released; the host may schedule a memory trim (`MemoryKeeper::released()`).
    MemoryReleased,
    /// Start or restart the single-shot idle timer for the given duration in milliseconds.
    StartIdleTimer(i32),
    /// Cancel any running idle timer.
    StopIdleTimer,
}

type LoaderRef = Weak<RefCell<dyn ViewLoader>>;

/// LRU and idle-timeout keeper for a pane's hidden views.
pub struct ViewKeeper {
    loaders: HashMap<String, LoaderRef>,
    /// Hidden views currently kept, most recently shown first.
    hidden: Vec<String>,
    shown: String,
    limit: i32,
    idle_ms: i32,
    idle_active: bool,
    idle_generation: u64,
    /// Saved `viewState()` of views that were let go, taken once via [`Self::take_state`].
    states: HashMap<String, Route>,
    events: Vec<ViewKeeperEvent>,
}

impl fmt::Debug for ViewKeeper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewKeeper")
            .field("loaders", &self.loaders.len())
            .field("hidden", &self.hidden)
            .field("shown", &self.shown)
            .field("limit", &self.limit)
            .field("idle_ms", &self.idle_ms)
            .field("idle_active", &self.idle_active)
            .field("states", &self.states.len())
            .finish()
    }
}

impl Default for ViewKeeper {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewKeeper {
    pub fn new() -> Self {
        Self {
            loaders: HashMap::new(),
            hidden: Vec::new(),
            shown: String::new(),
            limit: -1,
            idle_ms: 0,
            idle_active: false,
            idle_generation: 0,
            states: HashMap::new(),
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<ViewKeeperEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn limit(&self) -> i32 {
        self.limit
    }

    pub fn set_limit(&mut self, limit: i32) {
        if self.limit == limit {
            return;
        }
        self.limit = limit;
        self.events.push(ViewKeeperEvent::LimitChanged);
        self.trim();
    }

    pub fn idle_ms(&self) -> i32 {
        self.idle_ms
    }

    pub fn set_idle_ms(&mut self, ms: i32) {
        if self.idle_ms == ms {
            return;
        }
        self.idle_ms = ms;
        self.events.push(ViewKeeperEvent::IdleMsChanged);
        if self.idle_ms <= 0 {
            self.stop_idle();
        } else if !self.hidden.is_empty() {
            self.start_idle();
        }
    }

    /// Hidden views currently kept, most recently shown first.
    pub fn hidden(&self) -> &[String] {
        &self.hidden
    }

    /// Whether the single-shot idle timer is currently armed.
    pub fn idle_timer_active(&self) -> bool {
        self.idle_active
    }

    /// Active idle timer duration in milliseconds, or `None` when inactive.
    pub fn idle_timer_ms(&self) -> Option<i32> {
        self.idle_active.then_some(self.idle_ms)
    }

    /// Monotonically increasing counter bumped every time the idle timer starts or restarts.
    pub fn idle_timer_generation(&self) -> u64 {
        self.idle_generation
    }

    /// Called by the host when the idle timer fires.
    pub fn fire_idle_timer(&mut self) {
        if self.idle_active {
            self.let_go_hidden();
        }
    }

    /// Register `loader` under `key` (empty keys and dead references are ignored).
    pub fn add(&mut self, key: &str, loader: LoaderRef) {
        if !key.is_empty() && loader.strong_count() > 0 {
            self.loaders.insert(key.to_owned(), loader);
        }
    }

    /// The view `key` is shown now (`""` or an unregistered key means none of the kept views).
    pub fn show(&mut self, key: &str) {
        let now = if self.loaders.contains_key(key) {
            key.to_owned()
        } else {
            String::new()
        };
        let before = self.hidden.clone();
        if now != self.shown {
            if !self.shown.is_empty() {
                let prev = std::mem::take(&mut self.shown);
                self.hidden.retain(|k| k != &prev);
                self.hidden.insert(0, prev);
            }
            self.shown = now.clone();
        }
        self.hidden.retain(|k| k != &now);
        self.trim();
        if self.hidden != before {
            self.events.push(ViewKeeperEvent::HiddenChanged);
        }
        if self.idle_ms > 0 && !self.hidden.is_empty() {
            self.start_idle();
        } else {
            self.stop_idle();
        }
    }

    /// The view `key` was built ahead while hidden: held like one shown just before the current.
    pub fn built(&mut self, key: &str) {
        if !self.loaders.contains_key(key)
            || key == self.shown
            || self.hidden.iter().any(|k| k == key)
        {
            return;
        }
        self.hidden.insert(0, key.to_owned());
        self.trim();
        self.events.push(ViewKeeperEvent::HiddenChanged);
        if self.idle_ms > 0 && !self.idle_active && !self.hidden.is_empty() {
            self.start_idle();
        }
    }

    /// Let go of every hidden view now (e.g. when the idle timer fires or the app is backgrounded).
    pub fn let_go_hidden(&mut self) {
        self.stop_idle();
        if self.hidden.is_empty() {
            return;
        }
        let gone = std::mem::take(&mut self.hidden);
        for key in gone {
            self.drop_view(&key);
        }
        self.events.push(ViewKeeperEvent::HiddenChanged);
    }

    /// Forget all kept views and saved states without calling `let_go` (the pane cleared its own
    /// loaders).
    pub fn clear(&mut self) {
        self.stop_idle();
        self.shown.clear();
        self.states.clear();
        if self.hidden.is_empty() {
            return;
        }
        self.hidden.clear();
        self.events.push(ViewKeeperEvent::HiddenChanged);
    }

    /// Take the saved `viewState()` of a view that was let go (empty if none or already taken).
    pub fn take_state(&mut self, key: &str) -> Route {
        self.states.remove(key).unwrap_or_default()
    }

    /// Whether [`Self::take_state`] has a saved state for `key`.
    pub fn has_state(&self, key: &str) -> bool {
        self.states.contains_key(key)
    }

    fn start_idle(&mut self) {
        self.idle_active = true;
        self.idle_generation += 1;
        self.events
            .push(ViewKeeperEvent::StartIdleTimer(self.idle_ms));
    }

    fn stop_idle(&mut self) {
        if self.idle_active {
            self.idle_active = false;
            self.events.push(ViewKeeperEvent::StopIdleTimer);
        }
    }

    fn trim(&mut self) {
        if self.limit < 0 {
            return;
        }
        let limit = self.limit as usize;
        let mut changed = false;
        while self.hidden.len() > limit {
            if let Some(key) = self.hidden.pop() {
                self.drop_view(&key);
                changed = true;
            }
        }
        if changed {
            self.events.push(ViewKeeperEvent::HiddenChanged);
        }
    }

    fn drop_view(&mut self, key: &str) {
        if let Some(loader_rc) = self.loaders.get(key).and_then(Weak::upgrade) {
            let state = loader_rc.borrow().view_state();
            if let Some(state) = state
                && !state.is_empty()
            {
                self.states.insert(key.to_owned(), state);
            }
            loader_rc.borrow_mut().set_kept(false);
        }
        self.events.push(ViewKeeperEvent::MemoryReleased);
        self.events.push(ViewKeeperEvent::LetGo(key.to_owned()));
    }
}
