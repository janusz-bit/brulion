//! Memory conservation policy (`src/app/ui/memorypolicy.{h,cpp}`, `memoryhost.h`): when hidden
//! views, caches, and program pages are let go, and when the app counts as away or idle.
//!
//! Pure state machine without Qt, timers, or global state (R7): the host supplies monotonic
//! milliseconds (`now_ms`), observes [`MemoryPolicyEvent`]s via [`MemoryPolicy::take_events`],
//! schedules wake-ups for [`MemoryPolicy::next_deadline_ms`], and calls [`MemoryPolicy::advance`]
//! when time moves on.

/// How visible the application currently is (`MemoryHost::Presence`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Presence {
    /// A window of the app is active in the foreground.
    #[default]
    InFront,
    /// At least one window is shown, but another program is in front (or not active).
    Shown,
    /// No window of the app is shown (minimised, tray, phone home screen).
    Away,
}

/// Delay after `LetGo` before cached graphics and allocator pages are released (ms).
pub const RELEASE_DELAY_MS: u64 = 250;
/// Interval between low-memory polls on desktop hosts (ms).
pub const LOW_CHECK_INTERVAL_MS: u64 = 30_000;
/// Default number of hidden views kept per pane when `saves_memory` is on.
pub const DEFAULT_KEPT_VIEWS: i32 = 3;
/// Default lifetime of a hidden view when `saves_memory` is on (5 minutes).
pub const DEFAULT_HIDDEN_VIEW_MS: u64 = 5 * 60 * 1000;
/// Default delay before an unfocused app counts as away (60 seconds).
pub const DEFAULT_UNFOCUSED_MS: u64 = 60 * 1000;
/// Default delay before a hidden app counts as away (8 seconds).
pub const DEFAULT_HIDDEN_MS: u64 = 8 * 1000;
/// Minimum delay when started without ever showing a window (20 seconds).
pub const DEFAULT_START_MS: u64 = 20 * 1000;
/// Default user-inactivity delay before releasing program pages (12 seconds).
pub const DEFAULT_IDLE_MS: u64 = 12 * 1000;

/// Initial configuration of [`MemoryPolicy`] (environment overrides read by the host).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryPolicyConfig {
    /// `BRULION_MEMORY_POLICY=0`: disable all automatic memory conservation.
    pub switched_off: bool,
    pub kept_views: i32,
    pub hidden_view_ms: u64,
    pub unfocused_ms: u64,
    pub hidden_ms: u64,
    pub start_ms: u64,
    pub idle_ms: u64,
}

impl Default for MemoryPolicyConfig {
    fn default() -> Self {
        Self {
            switched_off: false,
            kept_views: DEFAULT_KEPT_VIEWS,
            hidden_view_ms: DEFAULT_HIDDEN_VIEW_MS,
            unfocused_ms: DEFAULT_UNFOCUSED_MS,
            hidden_ms: DEFAULT_HIDDEN_MS,
            start_ms: DEFAULT_START_MS,
            idle_ms: DEFAULT_IDLE_MS,
        }
    }
}

impl MemoryPolicyConfig {
    /// Build configuration from environment variables (`BRULION_MEMORY_POLICY`,
    /// `BRULION_HIDDEN_VIEW_MS`, `BRULION_IDLE_MS`, `BRULION_AWAY_MS`) via a lookup closure.
    pub fn from_env(env: impl Fn(&str) -> Option<String>) -> Self {
        let mut cfg = Self::default();
        if env("BRULION_MEMORY_POLICY").as_deref() == Some("0") {
            cfg.switched_off = true;
        }
        let parse_ms = |name: &str| -> Option<u64> {
            env(name)
                .and_then(|v| v.trim().parse::<i64>().ok())
                .filter(|&v| v >= 0)
                .map(|v| v as u64)
        };
        if let Some(ms) = parse_ms("BRULION_HIDDEN_VIEW_MS") {
            cfg.hidden_view_ms = ms;
        }
        if let Some(ms) = parse_ms("BRULION_IDLE_MS") {
            cfg.idle_ms = ms;
        }
        if let Some(ms) = parse_ms("BRULION_AWAY_MS") {
            cfg.unfocused_ms = ms;
            cfg.hidden_ms = ms;
            cfg.start_ms = ms;
        }
        cfg
    }
}

/// Events emitted by [`MemoryPolicy`] for the host to execute and forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryPolicyEvent {
    /// `in_use` or `build_ahead` changed.
    InUseChanged,
    /// `kept_views`, `hidden_view_ms`, `saves_memory`, or `keeps_everything` changed.
    LimitsChanged,
    /// Drop hidden views, closed popups, and dictionaries (`hidden`: no window is shown).
    LetGo { hidden: bool },
    /// Release window/renderer caches after `LetGo` deletions settle (`MemoryHost::releaseCaches`).
    ReleaseCaches { hidden: bool },
    /// Return free allocator pages immediately on leaving the foreground (`MemoryKeeper::releaseNow`).
    ReleaseMemoryNow,
    /// Return allocator and program pages (`MemoryKeeper::releaseAll`).
    ReleaseMemoryAll,
    /// Emitted right after caches and memory were released.
    Released { hidden: bool },
    /// In use, but no user activity for `idle_ms`: program pages are released.
    Idle,
}

/// Pure memory-policy state machine (`src/app/ui/memorypolicy.{h,cpp}`).
#[derive(Debug, Clone)]
pub struct MemoryPolicy {
    switched_off: bool,
    saves_memory: bool,
    was_low: bool,
    presence: Presence,
    has_host: bool,
    kept_views: i32,
    hidden_view_ms: u64,
    unfocused_ms: u64,
    hidden_ms: u64,
    start_ms: u64,
    idle_ms: u64,
    runs: usize,
    follows: bool,
    active: bool,
    shown: bool,
    ever_active: bool,
    ever_shown: bool,
    in_use: bool,
    away_hidden: bool,
    release_hidden: bool,
    let_go_hidden: bool,
    last_use_ms: Option<u64>,
    away_deadline_ms: Option<u64>,
    release_deadline_ms: Option<u64>,
    idle_deadline_ms: Option<u64>,
    events: Vec<MemoryPolicyEvent>,
}

impl Default for MemoryPolicy {
    fn default() -> Self {
        Self::new(MemoryPolicyConfig::default())
    }
}

impl MemoryPolicy {
    pub fn new(config: MemoryPolicyConfig) -> Self {
        Self {
            switched_off: config.switched_off,
            saves_memory: false,
            was_low: false,
            presence: Presence::InFront,
            has_host: false,
            kept_views: config.kept_views,
            hidden_view_ms: config.hidden_view_ms,
            unfocused_ms: config.unfocused_ms,
            hidden_ms: config.hidden_ms,
            start_ms: config.start_ms,
            idle_ms: config.idle_ms,
            runs: 0,
            follows: true,
            active: false,
            shown: true,
            ever_active: false,
            ever_shown: false,
            in_use: true,
            away_hidden: false,
            release_hidden: false,
            let_go_hidden: false,
            last_use_ms: None,
            away_deadline_ms: None,
            release_deadline_ms: None,
            idle_deadline_ms: None,
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<MemoryPolicyEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn switched_off(&self) -> bool {
        self.switched_off
    }

    pub fn build_ahead(&self) -> bool {
        self.in_use || self.keeps_everything()
    }

    pub fn in_use(&self) -> bool {
        self.in_use
    }

    pub fn saves_memory(&self) -> bool {
        self.saves_memory
    }

    pub fn set_saves_memory(&mut self, on: bool, now_ms: u64) {
        if self.saves_memory == on {
            return;
        }
        let built = self.build_ahead();
        self.saves_memory = on;
        self.idle_deadline_ms = None;
        if on && self.ever_shown {
            self.used(now_ms);
        }
        self.events.push(MemoryPolicyEvent::LimitsChanged);
        if built != self.build_ahead() {
            self.events.push(MemoryPolicyEvent::InUseChanged);
        }
    }

    pub fn keeps_everything(&self) -> bool {
        !self.saves_memory || self.switched_off
    }

    pub fn kept_views(&self) -> i32 {
        if self.keeps_everything() {
            -1
        } else {
            self.kept_views
        }
    }

    pub fn set_kept_views(&mut self, count: i32) {
        if self.kept_views == count {
            return;
        }
        self.kept_views = count;
        self.events.push(MemoryPolicyEvent::LimitsChanged);
    }

    pub fn hidden_view_ms(&self) -> u64 {
        if self.keeps_everything() {
            0
        } else {
            self.hidden_view_ms
        }
    }

    pub fn set_hidden_view_ms(&mut self, ms: u64) {
        if self.hidden_view_ms == ms {
            return;
        }
        self.hidden_view_ms = ms;
        self.events.push(MemoryPolicyEvent::LimitsChanged);
    }

    pub fn unfocused_ms(&self) -> u64 {
        self.unfocused_ms
    }
    pub fn set_unfocused_ms(&mut self, ms: u64) {
        self.unfocused_ms = ms;
    }

    pub fn hidden_ms(&self) -> u64 {
        self.hidden_ms
    }
    pub fn set_hidden_ms(&mut self, ms: u64) {
        self.hidden_ms = ms;
    }

    pub fn start_ms(&self) -> u64 {
        self.start_ms
    }
    pub fn set_start_ms(&mut self, ms: u64) {
        self.start_ms = ms;
    }

    pub fn idle_ms(&self) -> u64 {
        self.idle_ms
    }
    pub fn set_idle_ms(&mut self, ms: u64, now_ms: u64) {
        self.idle_ms = ms;
        self.idle_deadline_ms = None;
        if self.ever_shown {
            self.used(now_ms);
        }
    }

    pub fn runs(&self) -> usize {
        self.runs
    }

    pub fn follows_application(&self) -> bool {
        self.follows
    }

    pub fn set_follows_application(&mut self, follows: bool) {
        self.follows = follows;
    }

    /// Attach or detach a presence-reporting host; when attaching while following, pass its
    /// initial presence immediately via [`Self::evaluate_presence`].
    pub fn set_has_host(&mut self, has_host: bool) {
        self.has_host = has_host;
    }

    pub fn has_host(&self) -> bool {
        self.has_host
    }

    /// Earliest active timer deadline (`away`, `release`, or `idle`), in monotonic milliseconds.
    pub fn next_deadline_ms(&self) -> Option<u64> {
        [
            self.away_deadline_ms,
            self.release_deadline_ms,
            self.idle_deadline_ms,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Advance the monotonic clock to `now_ms`, firing every timer whose deadline is `<= now_ms`
    /// in chronological order.
    pub fn advance(&mut self, now_ms: u64) {
        loop {
            let candidates = [
                (0u8, self.away_deadline_ms),
                (1u8, self.release_deadline_ms),
                (2u8, self.idle_deadline_ms),
            ];
            let next = candidates
                .into_iter()
                .filter_map(|(kind, dl)| dl.filter(|&t| t <= now_ms).map(|t| (t, kind)))
                .min();
            let Some((t, kind)) = next else {
                break;
            };
            match kind {
                0 => self.fire_away(t),
                1 => self.fire_release(),
                _ => self.fire_idle(t),
            }
        }
    }

    /// The user performed an input action (key, click, touch, wheel).
    pub fn used(&mut self, now_ms: u64) {
        self.last_use_ms = Some(now_ms);
        if self.idle_ms > 0 && self.idle_deadline_ms.is_none() && !self.keeps_everything() {
            self.idle_deadline_ms = Some(now_ms.saturating_add(self.idle_ms));
        }
    }

    /// Host reported a presence update (`MemoryPolicy::evaluate`).
    pub fn evaluate_presence(&mut self, presence: Presence, now_ms: u64) {
        if !self.follows || !self.has_host {
            return;
        }
        let was = std::mem::replace(&mut self.presence, presence);
        if presence != Presence::InFront && was == Presence::InFront {
            self.events.push(MemoryPolicyEvent::ReleaseMemoryNow);
        }
        self.set_state(
            presence == Presence::InFront,
            presence != Presence::Away,
            now_ms,
        );
    }

    /// Drive the policy state directly (`active` = in front, `shown` = at least one window shown).
    pub fn set_state(&mut self, active: bool, shown: bool, now_ms: u64) {
        self.active = active;
        self.shown = shown;
        if self.switched_off {
            return;
        }
        if active {
            self.ever_active = true;
            if shown {
                self.shown_once(now_ms);
            }
            self.away_deadline_ms = None;
            self.let_go_hidden = false;
            if !self.in_use {
                self.in_use = true;
                self.events.push(MemoryPolicyEvent::InUseChanged);
            }
            return;
        }
        if shown {
            self.shown_once(now_ms);
        }
        if shown && !self.ever_active {
            self.away_deadline_ms = None;
            return;
        }
        let hidden = !shown;
        if !self.in_use {
            if hidden
                && !self.let_go_hidden
                && !(self.away_deadline_ms.is_some() && self.away_hidden)
            {
                self.away_hidden = true;
                self.away_deadline_ms = Some(now_ms.saturating_add(self.hidden_ms));
            } else if !hidden && self.away_deadline_ms.is_some() {
                self.away_deadline_ms = None;
            }
            return;
        }
        if self.away_deadline_ms.is_none() || hidden != self.away_hidden {
            self.away_hidden = hidden;
            let delay = if hidden {
                if self.ever_shown {
                    self.hidden_ms
                } else {
                    self.hidden_ms.max(self.start_ms)
                }
            } else {
                self.unfocused_ms
            };
            self.away_deadline_ms = Some(now_ms.saturating_add(delay));
        }
    }

    /// Put the app away immediately (or back in use), disabling automatic application following.
    pub fn set_away(&mut self, away: bool, hidden: bool, now_ms: u64) {
        if self.switched_off {
            return;
        }
        self.follows = false;
        self.away_deadline_ms = None;
        self.active = !away;
        self.shown = !away || !hidden;
        if !away {
            self.ever_active = true;
            self.let_go_hidden = false;
            if !self.in_use {
                self.in_use = true;
                self.events.push(MemoryPolicyEvent::InUseChanged);
            }
            return;
        }
        if self.in_use {
            self.in_use = false;
            self.events.push(MemoryPolicyEvent::InUseChanged);
        }
        if !self.keeps_everything() {
            self.let_go_now(hidden, now_ms);
        }
    }

    /// Release everything hidden immediately (keeps the app in use).
    pub fn let_go_now(&mut self, hidden: bool, now_ms: u64) {
        if self.switched_off {
            return;
        }
        self.runs += 1;
        if hidden {
            self.let_go_hidden = true;
        }
        self.events.push(MemoryPolicyEvent::LetGo { hidden });
        self.release_hidden = self.release_hidden || hidden;
        self.release_deadline_ms = Some(now_ms.saturating_add(RELEASE_DELAY_MS));
    }

    /// System low-memory notification (releases hidden memory even when `saves_memory` is off).
    pub fn low_on_memory(&mut self, now_ms: u64) {
        self.let_go_now(!self.shown, now_ms);
    }

    /// Poll result for desktop low-memory check: triggers [`Self::low_on_memory`] on rising edge.
    pub fn check_system_memory(&mut self, is_low: bool, now_ms: u64) {
        if is_low && !self.was_low {
            self.low_on_memory(now_ms);
        }
        self.was_low = is_low;
    }

    /// Fire the away timer (called by [`Self::advance`]).
    pub fn fire_away(&mut self, now_ms: u64) {
        self.away_deadline_ms = None;
        if self.active {
            return;
        }
        let hidden = !self.shown;
        if self.in_use {
            self.in_use = false;
            self.events.push(MemoryPolicyEvent::InUseChanged);
        }
        if !self.keeps_everything() {
            self.let_go_now(hidden, now_ms);
        }
    }

    /// Fire the delayed cache/allocator release timer (called by [`Self::advance`]).
    pub fn fire_release(&mut self) {
        self.release_deadline_ms = None;
        let hidden = std::mem::replace(&mut self.release_hidden, false);
        if self.has_host {
            self.events
                .push(MemoryPolicyEvent::ReleaseCaches { hidden });
        }
        self.events.push(MemoryPolicyEvent::ReleaseMemoryAll);
        self.events.push(MemoryPolicyEvent::Released { hidden });
    }

    /// Fire the user-inactivity timer (called by [`Self::advance`]).
    pub fn fire_idle(&mut self, now_ms: u64) {
        self.idle_deadline_ms = None;
        let since = self
            .last_use_ms
            .map_or(self.idle_ms, |t| now_ms.saturating_sub(t));
        if since.saturating_add(20) < self.idle_ms {
            self.idle_deadline_ms = Some(now_ms.saturating_add(self.idle_ms - since));
            return;
        }
        if !self.in_use || self.keeps_everything() {
            return;
        }
        self.events.push(MemoryPolicyEvent::Idle);
        self.events.push(MemoryPolicyEvent::ReleaseMemoryAll);
    }

    fn shown_once(&mut self, now_ms: u64) {
        if std::mem::replace(&mut self.ever_shown, true) {
            return;
        }
        self.used(now_ms);
    }
}
