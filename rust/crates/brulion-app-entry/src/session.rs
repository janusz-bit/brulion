//! App entry lifecycle (`src/app/entry/appentry.cpp`: `makeApp`, `openApp`, `release`) modeled
//! as a UI-free state machine over [`EntryHost`]: cleans the notebook path, derives the device
//! state directory via [`brulion_notebook::device_state_path`], opens the notebook, loads fonts
//! with [`FALLBACK_FONT_FAMILIES`], configures [`JournalLook`] and [`JournalPageMetrics`], wires
//! deferred scroll-state restoration ([`PendingRestore`]), tracks window activity and scale
//! factor, and tears down resources in reverse dependency order on [`AppSession::release`] /
//! `Drop`.

use std::rc::Rc;

use brulion_notebook::device_state_path;
use brulion_qt::clean_path;
use brulion_vault::VaultFs;

use crate::journal::{JournalLook, JournalPageMetrics, journal_look, journal_metrics};
use crate::start::{AppStart, FALLBACK_FONT_FAMILIES};
use crate::state::{JournalViewState, PendingRestore, encode_saved_state};

/// Lifecycle events emitted by [`AppSession`].
#[derive(Debug, Clone, PartialEq)]
pub enum EntryEvent {
    NotebookOpened {
        notebook_path: String,
        device_state_path: String,
    },
    FontsLoaded {
        fallback_families: Vec<String>,
    },
    WindowOpened {
        active: bool,
        scale_factor: f64,
    },
    ActivityChanged(bool),
    RestoreRequested(JournalViewState),
    Released,
}

/// Narrow host interface lent to [`AppSession`] (R7).
pub trait EntryHost: std::fmt::Debug {
    /// Opens the workspace/notebook at `notebook_path` with its device state at `state_dir`.
    fn open_notebook(&self, notebook_path: &str, state_dir: &str) -> Result<(), String>;
    /// Loads the app's fonts and sets `fallback_families` (`appentry.cpp:fontsOf`).
    fn load_fonts(&self, fallback_families: &[&str]);
    /// Installs platform bridges (clipboard, URL opener, picture codec) when the session starts.
    fn install_bridges(&self);
    /// Uninstalls platform bridges and display-ratio source when the session releases.
    fn uninstall_bridges(&self);
    /// Reports app active/foreground state transitions (`platform::AppActivity`).
    fn set_app_active(&self, active: bool);
    /// Installs or clears the display scale-factor source (`platform::setDisplayRatioSource`).
    fn set_display_scale(&self, scale: Option<f64>);
    /// Closes the workspace when the session releases.
    fn close_notebook(&self);
}

/// UI-free entry session representing `AppEntry` + `OpenedApp`.
#[derive(Debug)]
pub struct AppSession {
    start: AppStart,
    notebook_path: String,
    state_dir: String,
    look: JournalLook,
    metrics: JournalPageMetrics,
    host: Rc<dyn EntryHost>,
    window_open: bool,
    active: bool,
    scale_factor: f64,
    current_view_state: JournalViewState,
    pending_restore: PendingRestore,
    released: bool,
    events: Vec<EntryEvent>,
}

impl AppSession {
    /// Opens the notebook and initializes the entry (`appentry.cpp:makeApp`).
    ///
    /// On failure, returns `Err` (with `"the notebook did not open"` if the host returns an empty
    /// error message) without loading fonts or installing bridges.
    pub fn make_app(
        start: AppStart,
        vault_fs: &dyn VaultFs,
        host: Rc<dyn EntryHost>,
    ) -> Result<Self, String> {
        let notebook_path = clean_path(&start.notebook);
        let state_dir = device_state_path(vault_fs, &start.data_dir, &notebook_path);
        if let Err(err) = host.open_notebook(&notebook_path, &state_dir) {
            return Err(if err.is_empty() {
                "the notebook did not open".to_owned()
            } else {
                err
            });
        }
        host.install_bridges();
        host.load_fonts(&FALLBACK_FONT_FAMILIES);
        let look = journal_look(start.touch);
        let metrics = journal_metrics(start.touch);
        let pending_restore = PendingRestore::from_saved_json(&start.saved_state);
        let events = vec![
            EntryEvent::NotebookOpened {
                notebook_path: notebook_path.clone(),
                device_state_path: state_dir.clone(),
            },
            EntryEvent::FontsLoaded {
                fallback_families: FALLBACK_FONT_FAMILIES
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
            },
        ];
        Ok(Self {
            start,
            notebook_path,
            state_dir,
            look,
            metrics,
            host,
            window_open: false,
            active: false,
            scale_factor: 1.0,
            current_view_state: JournalViewState::default(),
            pending_restore,
            released: false,
            events,
        })
    }

    /// Attaches the root view to a window (`appentry.cpp:openApp`), wiring activity, display
    /// scale, and attempting immediate restoration of `AppStart::saved_state` if its day is
    /// already listed (`has_date`).
    pub fn open_window(
        &mut self,
        active: bool,
        scale_factor: f64,
        has_date: impl FnOnce(&str) -> bool,
    ) {
        if self.released {
            return;
        }
        self.window_open = true;
        self.active = active;
        self.scale_factor = scale_factor;
        self.host.set_app_active(active);
        self.host.set_display_scale(Some(scale_factor));
        self.events.push(EntryEvent::WindowOpened {
            active,
            scale_factor,
        });
        self.on_days_listed(has_date);
    }

    /// Invoked whenever the journal days model updates (`JournalListModel::countChanged`): tries
    /// to restore any pending saved state if the user has not scrolled first.
    pub fn on_days_listed(&mut self, has_date: impl FnOnce(&str) -> bool) -> bool {
        if self.released || !self.window_open {
            return false;
        }
        if let Some(place) = self
            .pending_restore
            .try_restore(&self.current_view_state.date, has_date)
        {
            self.current_view_state = place.clone();
            self.events.push(EntryEvent::RestoreRequested(place));
            true
        } else {
            false
        }
    }

    /// Updates the journal's current scroll position (e.g. after user scrolling or layout).
    pub fn set_view_state(&mut self, state: JournalViewState) {
        if !state.date.is_empty() {
            // User moved away from stream start: cancel any deferred restore (user wins).
            let _ = self.pending_restore.try_restore(&state.date, |_| false);
        }
        self.current_view_state = state;
    }

    /// Updates window foreground/active status (`opened.onActiveChanged`).
    pub fn on_active_changed(&mut self, active: bool) {
        if self.released || !self.window_open {
            return;
        }
        self.active = active;
        self.host.set_app_active(active);
        self.events.push(EntryEvent::ActivityChanged(active));
    }

    /// Updates the window's display scale factor (e.g. when moved between monitors).
    pub fn on_scale_factor_changed(&mut self, scale_factor: f64) {
        if self.released || !self.window_open {
            return;
        }
        self.scale_factor = scale_factor;
        self.host.set_display_scale(Some(scale_factor));
    }

    /// Serializes the current journal view state as compact JSON (`OpenedApp::saveState`).
    pub fn save_state(&self) -> String {
        if self.released || !self.window_open {
            return String::new();
        }
        encode_saved_state(&self.current_view_state)
    }

    /// Tears down the session in exact reverse dependency order (`AppEntry::release`): display
    /// scale and bridges first, then the workspace. Idempotent.
    pub fn release(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        self.window_open = false;
        self.host.set_display_scale(None);
        self.host.uninstall_bridges();
        self.host.close_notebook();
        self.events.push(EntryEvent::Released);
    }

    pub fn take_events(&mut self) -> Vec<EntryEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn start(&self) -> &AppStart {
        &self.start
    }

    pub fn notebook_path(&self) -> &str {
        &self.notebook_path
    }

    pub fn device_state_dir(&self) -> &str {
        &self.state_dir
    }

    pub fn look(&self) -> &JournalLook {
        &self.look
    }

    pub fn metrics(&self) -> JournalPageMetrics {
        self.metrics
    }

    pub fn is_window_open(&self) -> bool {
        self.window_open
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    pub fn has_pending_restore(&self) -> bool {
        self.pending_restore.is_pending()
    }

    pub fn view_state(&self) -> &JournalViewState {
        &self.current_view_state
    }
}

impl Drop for AppSession {
    fn drop(&mut self) {
        self.release();
    }
}
