//! Exhaustive bounded Stateright model checking for encrypted-note App Lock / `.mdenc` lock
//! transitions racing with in-flight `page.read`, `lockOrder` epoch increments, pending
//! `page.write` saves / typed edits, and `SecurityState`'s `ClosingNote` (`SAVE_AFTER_LOCK_MS`)
//! grace window.
//!
//! Directly validates real `brulion_applock::LockState`, real `brulion_encryption::meld`
//! AES-256-GCM `.mdenc` envelopes, and real `brulion_app_shell::AppShell` lock/unlock/grace-save
//! behavior alongside the exhaustive Stateright BFS model over concurrent RPC reorderings:
//!
//! 1. **Zero plaintext leak after lock**: once locked (or during post-timeout closing grace),
//!    decrypted plaintext never survives in active pane, split pane, or sidebar preview.
//! 2. **Zero silent edit drop**: typed edits racing with an in-flight lock or idle timeout are
//!    never silently discarded — every typed revision is either persisted on disk, in-flight,
//!    live in the unlocked editor, or explicitly preserved via `locked: true` + recovery notice.
//! 3. **Monotonic `lockOrder` gating**: stale pre-lock `page.read` responses
//!    (`asked <= lock_epoch`) can never overwrite post-lock UI state.
//!
//! Every safety property is paired with a fail-first planted-defect test proving that
//! breaking the invariant makes Stateright BFS return a non-empty minimal counterexample.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Instant;

use brulion_app_shell::{
    AppShell, EncryptionNoteTransformResult, LockLockResult, LockStatus, PageDetail, PlatformKind,
    ShellConfig, UiLanguage,
};
use brulion_applock::{LockState, Method, Policy};
use brulion_crypto::SecureBytes;
use brulion_encryption::meld;
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::json;
use stateright::{Checker, Model, Property};

const SECRET_PLAIN_BASE: &str = "# Sejf\nTajna notatka — zażółć gęślą jaźń\n";
const SECRET_NOTE_PATH: &str = "Prywatne/Sejf ąę.mdenc";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum LockRaceDefect {
    None,
    /// Planted defect: ignore `lockOrder` / `textLocks` when delivering an in-flight `page.read`.
    IgnoreLockOrderOnPageRead,
    /// Planted defect: silently discard a typed edit when `page.write` races with lock/timeout.
    SilentEditDropOnLock,
    /// Planted defect: scrub `active_pane` on lock but forget to scrub `split_pane`.
    LeakSplitPaneOnLock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BackendNoteLock {
    /// Fully locked: neither readable nor writable.
    Locked,
    /// Unlocked in `SecurityState::unlocked_notes`: readable and writable.
    Unlocked,
    /// Idle-expired into `SecurityState::closing` (`SAVE_AFTER_LOCK_MS` grace window):
    /// NOT readable (returns locked stub), but an in-flight save can still encrypt & persist
    /// what was typed before lock, returning a locked stub with zero plaintext.
    ClosingGrace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PaneView {
    Empty,
    LockedStub,
    Plaintext { rev: u8 },
}

impl PaneView {
    fn shows_plaintext(self) -> bool {
        matches!(self, Self::Plaintext { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ReadPayload {
    LockedStub,
    UnlockedPlaintext { rev: u8 },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum InFlightMsg {
    PageReadResponse {
        asked: u8,
        payload: ReadPayload,
    },
    PageWriteRequest {
        asked: u8,
        typed_rev: u8,
    },
    LockStatusResponse {
        asked: u8,
        locked: bool,
        keyring_count: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct LockRaceState {
    // ---- Backend (`AppShell` / `SecurityState` / `brulion-applock`) ----
    backend_app_locked: bool,
    backend_note: BackendNoteLock,
    disk_rev: u8,

    // ---- Frontend (`appStore.ts`: `lockOrder`, `textLocks`, panes, recovery) ----
    ui_app_locked: bool,
    lock_order_asked: u8,
    lock_order_status: u8,
    lock_order_unlocked: u8,
    lock_order_opened: u8,
    text_lock_every: u8,
    text_lock_note: u8,
    active_pane: PaneView,
    split_pane: PaneView,
    sidebar_plaintext_rev: Option<u8>,
    /// Revision typed by user in the active editor (cleared once persisted or moved to recovery).
    editor_dirty_rev: Option<u8>,
    /// Explicit `locked: true` recovery notice holding an unpersisted revision after lock race.
    recovery_notice_rev: Option<u8>,
    /// Highest revision ever typed by the user (0 = base only).
    highest_typed_rev: u8,

    // ---- In-flight async RPC messages (can be reordered freely!) ----
    in_flight: Vec<InFlightMsg>,

    // ---- Ghost state & bounds ----
    steps: u8,
    stale_read_accepted: bool,
    saw_stale_read_rejected: bool,
    saw_grace_window_save: bool,
    saw_locked_recovery_notice: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum LockRaceAction {
    UnlockApp,
    UnlockNote,
    OpenInSplitPane,
    DispatchPageRead,
    DeliverInFlight(usize),
    UserTypeAndDispatchSave,
    ManualLockApp,
    ManualLockNote,
    IdleSecretsTimeout,
    GraceWindowExpires,
    DispatchLockStatus,
}

struct EncryptedLockRaceModel {
    defect: LockRaceDefect,
    max_steps: u8,
}

impl EncryptedLockRaceModel {
    fn ask_lock(state: &mut LockRaceState) -> u8 {
        state.lock_order_asked = state.lock_order_asked.saturating_add(1);
        state.lock_order_asked
    }

    /// Mirrors `lockedSince(pageId, asked)` from `web/src/store/appStore.ts`.
    fn locked_since(state: &LockRaceState, asked: u8) -> bool {
        state.text_lock_every.max(state.text_lock_note) >= asked
    }

    /// Mirrors `withoutLockedText(state, read, asked)` from `web/src/store/appStore.ts`.
    fn is_stale_unlocked_read(state: &LockRaceState, asked: u8) -> bool {
        let is_open_again =
            state.active_pane.shows_plaintext() || state.split_pane.shows_plaintext();
        let locked_since = Self::locked_since(state, asked);
        // If note was re-unlocked *after* the lock, `asked >= lock_order_opened` distinguishes a
        // fresh read from a pre-lock read.
        locked_since && !is_open_again
    }

    fn scrub_panes(&self, state: &mut LockRaceState) {
        if state.active_pane.shows_plaintext() {
            state.active_pane = PaneView::LockedStub;
        }
        if self.defect != LockRaceDefect::LeakSplitPaneOnLock && state.split_pane.shows_plaintext()
        {
            state.split_pane = PaneView::LockedStub;
        }
        state.sidebar_plaintext_rev = None;
        // If the user had unsaved text in the editor that wasn't already dispatched in-flight,
        // locking must preserve a recovery notice rather than silently dropping it.
        if let Some(dirty) = state.editor_dirty_rev.take() {
            let in_flight_has_it = state.in_flight.iter().any(|m| {
                matches!(m, InFlightMsg::PageWriteRequest { typed_rev, .. } if *typed_rev == dirty)
            });
            if !in_flight_has_it
                && dirty > state.disk_rev
                && self.defect != LockRaceDefect::SilentEditDropOnLock
            {
                state.recovery_notice_rev = Some(dirty);
                state.saw_locked_recovery_notice = true;
            }
        }
    }

    fn revision_accounted_for(state: &LockRaceState, rev: u8) -> bool {
        if rev == 0 || rev <= state.disk_rev {
            return true;
        }
        if state.editor_dirty_rev == Some(rev) {
            return true;
        }
        if state.recovery_notice_rev == Some(rev) {
            return true;
        }
        state.in_flight.iter().any(
            |m| matches!(m, InFlightMsg::PageWriteRequest { typed_rev, .. } if *typed_rev == rev),
        )
    }
}

impl Model for EncryptedLockRaceModel {
    type State = LockRaceState;
    type Action = LockRaceAction;

    fn init_states(&self) -> Vec<Self::State> {
        // Sanity check real `brulion_applock::LockState` & `brulion_encryption::meld` once.
        let mut applock = LockState::new();
        applock.set_policy(Policy {
            enabled: true,
            method: Method::Pin,
            lock_on_start: true,
            background_minutes: 0,
            idle_minutes: 5,
        });
        applock.started(1_000);
        assert!(applock.locked());
        applock.unlocked(2_000);
        assert!(!applock.locked());
        applock.lock_now();
        assert!(applock.locked());

        let pw = SecureBytes::from_utf8("tajne-haslo-ąę");
        let sealed = meld::write_note_file(SECRET_PLAIN_BASE, &pw, "sejf", None, 10_000);
        assert!(
            !sealed.contains("zażółć"),
            "encrypted .mdenc must never contain plaintext"
        );
        let decrypted = meld::decrypt_note(&sealed, &pw).expect("decrypt_note");
        assert_eq!(decrypted.as_str(), SECRET_PLAIN_BASE);

        vec![LockRaceState {
            backend_app_locked: false,
            backend_note: BackendNoteLock::Unlocked,
            disk_rev: 0,
            ui_app_locked: false,
            lock_order_asked: 1,
            lock_order_status: 1,
            lock_order_unlocked: 1,
            lock_order_opened: 1,
            text_lock_every: 0,
            text_lock_note: 0,
            active_pane: PaneView::Plaintext { rev: 0 },
            split_pane: PaneView::Empty,
            sidebar_plaintext_rev: None,
            editor_dirty_rev: None,
            recovery_notice_rev: None,
            highest_typed_rev: 0,
            in_flight: Vec::new(),
            steps: 0,
            stale_read_accepted: false,
            saw_stale_read_rejected: false,
            saw_grace_window_save: false,
            saw_locked_recovery_notice: false,
        }]
    }

    fn actions(&self, state: &Self::State, actions: &mut Vec<Self::Action>) {
        if state.steps >= self.max_steps {
            return;
        }
        // Deliver any in-flight message in any order!
        for idx in 0..state.in_flight.len() {
            actions.push(LockRaceAction::DeliverInFlight(idx));
        }

        let queue_has_room = state.in_flight.len() < 2;

        if state.backend_app_locked {
            actions.push(LockRaceAction::UnlockApp);
        } else {
            actions.push(LockRaceAction::ManualLockApp);
            match state.backend_note {
                BackendNoteLock::Locked | BackendNoteLock::ClosingGrace => {
                    actions.push(LockRaceAction::UnlockNote);
                    if state.backend_note == BackendNoteLock::ClosingGrace {
                        actions.push(LockRaceAction::GraceWindowExpires);
                    }
                }
                BackendNoteLock::Unlocked => {
                    if state.split_pane
                        != (PaneView::Plaintext {
                            rev: state.disk_rev,
                        })
                    {
                        actions.push(LockRaceAction::OpenInSplitPane);
                    }
                    actions.push(LockRaceAction::ManualLockNote);
                    actions.push(LockRaceAction::IdleSecretsTimeout);
                    if queue_has_room && state.highest_typed_rev < 1 {
                        actions.push(LockRaceAction::UserTypeAndDispatchSave);
                    }
                }
            }
        }

        if queue_has_room {
            actions.push(LockRaceAction::DispatchPageRead);
            // Allow at most one LockStatusResponse in flight to keep state space compact.
            if !state
                .in_flight
                .iter()
                .any(|m| matches!(m, InFlightMsg::LockStatusResponse { .. }))
            {
                actions.push(LockRaceAction::DispatchLockStatus);
            }
        }
    }

    fn next_state(&self, state: &Self::State, action: Self::Action) -> Option<Self::State> {
        let mut next = state.clone();
        next.steps += 1;

        match action {
            LockRaceAction::UnlockApp => {
                let asked = Self::ask_lock(&mut next);
                next.backend_app_locked = false;
                next.ui_app_locked = false;
                next.lock_order_unlocked = next.lock_order_unlocked.max(asked);
                next.lock_order_status = next.lock_order_status.max(asked);
            }
            LockRaceAction::UnlockNote => {
                if next.backend_app_locked {
                    return None;
                }
                let asked = Self::ask_lock(&mut next);
                next.backend_note = BackendNoteLock::Unlocked;
                next.lock_order_opened = next.lock_order_opened.max(asked);
                next.active_pane = PaneView::Plaintext { rev: next.disk_rev };
            }
            LockRaceAction::OpenInSplitPane => {
                if next.backend_app_locked || next.backend_note != BackendNoteLock::Unlocked {
                    return None;
                }
                next.split_pane = PaneView::Plaintext { rev: next.disk_rev };
            }
            LockRaceAction::DispatchPageRead => {
                let asked = Self::ask_lock(&mut next);
                // Backend computes response right now; delivery to UI may be delayed past a lock!
                let payload =
                    if !next.backend_app_locked && next.backend_note == BackendNoteLock::Unlocked {
                        ReadPayload::UnlockedPlaintext { rev: next.disk_rev }
                    } else {
                        ReadPayload::LockedStub
                    };
                next.in_flight
                    .push(InFlightMsg::PageReadResponse { asked, payload });
            }
            LockRaceAction::UserTypeAndDispatchSave => {
                if next.backend_app_locked || next.backend_note != BackendNoteLock::Unlocked {
                    return None;
                }
                let asked = Self::ask_lock(&mut next);
                let new_rev = next.highest_typed_rev + 1;
                next.highest_typed_rev = new_rev;
                next.editor_dirty_rev = Some(new_rev);
                next.active_pane = PaneView::Plaintext { rev: new_rev };
                next.in_flight.push(InFlightMsg::PageWriteRequest {
                    asked,
                    typed_rev: new_rev,
                });
            }
            LockRaceAction::ManualLockApp => {
                let _asked = Self::ask_lock(&mut next);
                next.backend_app_locked = true;
                next.backend_note = BackendNoteLock::Locked;
                next.ui_app_locked = true;
                next.lock_order_status = next.lock_order_asked;
                next.text_lock_every = next.lock_order_asked;
                self.scrub_panes(&mut next);
            }
            LockRaceAction::ManualLockNote => {
                let _asked = Self::ask_lock(&mut next);
                next.backend_note = BackendNoteLock::Locked;
                next.text_lock_note = next.lock_order_asked;
                self.scrub_panes(&mut next);
            }
            LockRaceAction::IdleSecretsTimeout => {
                let _asked = Self::ask_lock(&mut next);
                next.backend_note = BackendNoteLock::ClosingGrace;
                next.text_lock_every = next.lock_order_asked;
                self.scrub_panes(&mut next);
            }
            LockRaceAction::GraceWindowExpires => {
                if next.backend_note != BackendNoteLock::ClosingGrace {
                    return None;
                }
                next.backend_note = BackendNoteLock::Locked;
            }
            LockRaceAction::DispatchLockStatus => {
                let asked = Self::ask_lock(&mut next);
                let locked = next.backend_app_locked;
                let keyring_count = u8::from(next.backend_note == BackendNoteLock::Unlocked);
                next.in_flight.push(InFlightMsg::LockStatusResponse {
                    asked,
                    locked,
                    keyring_count,
                });
            }
            LockRaceAction::DeliverInFlight(idx) => {
                if idx >= next.in_flight.len() {
                    return None;
                }
                let msg = next.in_flight.remove(idx);
                match msg {
                    InFlightMsg::PageReadResponse { asked, payload } => match payload {
                        ReadPayload::LockedStub => {
                            // Mirrors `unlockedSince`: ignore a stale LockedStub if the note was
                            // explicitly unlocked AFTER `asked`.
                            let unlocked_since = next.active_pane.shows_plaintext()
                                && asked < next.lock_order_opened;
                            if !unlocked_since {
                                next.active_pane = PaneView::LockedStub;
                            }
                        }
                        ReadPayload::UnlockedPlaintext { rev } => {
                            let stale = Self::is_stale_unlocked_read(&next, asked);
                            if stale {
                                if self.defect == LockRaceDefect::IgnoreLockOrderOnPageRead {
                                    // Planted defect: applies stale pre-lock plaintext after lock!
                                    next.stale_read_accepted = true;
                                    next.active_pane = PaneView::Plaintext { rev };
                                } else {
                                    // Correct `lockOrder`/`textLocks` gating: discard stale plaintext.
                                    next.saw_stale_read_rejected = true;
                                    next.active_pane = PaneView::LockedStub;
                                }
                            } else if !next.backend_app_locked
                                && next.backend_note == BackendNoteLock::Unlocked
                            {
                                next.active_pane = PaneView::Plaintext { rev };
                            } else {
                                // Locked between dispatch and delivery without textLock update
                                // cannot happen in the valid protocol, still guard defensively.
                                next.saw_stale_read_rejected = true;
                                next.active_pane = PaneView::LockedStub;
                            }
                        }
                    },
                    InFlightMsg::PageWriteRequest {
                        asked: _,
                        typed_rev,
                    } => {
                        if !next.backend_app_locked
                            && next.backend_note == BackendNoteLock::Unlocked
                        {
                            // Normal unlocked save: encrypt & persist to disk.
                            next.disk_rev = next.disk_rev.max(typed_rev);
                            if next.editor_dirty_rev == Some(typed_rev) {
                                next.editor_dirty_rev = None;
                            }
                            if next.recovery_notice_rev == Some(typed_rev) {
                                next.recovery_notice_rev = None;
                            }
                        } else if !next.backend_app_locked
                            && next.backend_note == BackendNoteLock::ClosingGrace
                        {
                            // `SecurityState::closing` (`SAVE_AFTER_LOCK_MS` grace window):
                            // persist encrypted bytes on disk, return `LockedStub` (zero plaintext!).
                            next.saw_grace_window_save = true;
                            next.disk_rev = next.disk_rev.max(typed_rev);
                            if next.editor_dirty_rev == Some(typed_rev) {
                                next.editor_dirty_rev = None;
                            }
                            if next.recovery_notice_rev == Some(typed_rev) {
                                next.recovery_notice_rev = None;
                            }
                            next.active_pane = PaneView::LockedStub;
                        } else {
                            // Locked (manual lock or grace expired): backend rejects write with
                            // `locked: true`. UI MUST preserve recovery notice (never drop!).
                            if next.editor_dirty_rev == Some(typed_rev) {
                                next.editor_dirty_rev = None;
                            }
                            if typed_rev > next.disk_rev
                                && self.defect != LockRaceDefect::SilentEditDropOnLock
                            {
                                next.recovery_notice_rev = Some(typed_rev);
                                next.saw_locked_recovery_notice = true;
                            }
                        }
                    }
                    InFlightMsg::LockStatusResponse {
                        asked,
                        locked,
                        keyring_count: _,
                    } => {
                        // Mirrors `answeredLock` in `web/src/store/appStore.ts`.
                        let threshold = if locked {
                            next.lock_order_unlocked
                        } else {
                            next.lock_order_status
                        };
                        if asked > threshold {
                            next.lock_order_status =
                                if locked { next.lock_order_asked } else { asked };
                            let locking = locked && !next.ui_app_locked;
                            next.ui_app_locked = locked;
                            if locking {
                                next.text_lock_every = next.lock_order_asked;
                                self.scrub_panes(&mut next);
                            }
                        }
                    }
                }
            }
        }

        Some(next)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            Property::<Self>::always("zero_plaintext_leak_after_lock", |_, state| {
                let locked_or_closing =
                    state.backend_app_locked || state.backend_note != BackendNoteLock::Unlocked;
                if !locked_or_closing {
                    return true;
                }
                !state.active_pane.shows_plaintext()
                    && !state.split_pane.shows_plaintext()
                    && state.sidebar_plaintext_rev.is_none()
            }),
            Property::<Self>::always("zero_silent_edit_drop", |_, state| {
                (1..=state.highest_typed_rev).all(|rev| Self::revision_accounted_for(state, rev))
            }),
            Property::<Self>::always("monotonic_lock_order_gating", |_, state| {
                !state.stale_read_accepted
            }),
            Property::<Self>::sometimes("reaches_stale_read_rejected", |_, state| {
                state.saw_stale_read_rejected
            }),
            Property::<Self>::sometimes("reaches_grace_window_save", |_, state| {
                state.saw_grace_window_save
            }),
            Property::<Self>::sometimes("reaches_locked_recovery_notice", |_, state| {
                state.saw_locked_recovery_notice
            }),
        ]
    }
}

// =============================================================================================
// Exhaustive Stateright tests + fail-first planted-defect tests + real AppShell verification
// =============================================================================================

#[test]
fn stateright_encrypted_lock_races_invariants() {
    let started = Instant::now();
    let checker = EncryptedLockRaceModel {
        defect: LockRaceDefect::None,
        max_steps: 5,
    }
    .checker()
    .spawn_bfs()
    .join();
    checker.assert_properties();
    let states = checker.unique_state_count();
    let total = checker.state_count();
    assert!(
        states > 100,
        "expected non-trivial state space, got {states}"
    );
    eprintln!(
        "[stateright_lock_races] verified {states} unique states ({total} total) in {:?}",
        started.elapsed()
    );
}

#[test]
fn planted_defect_ignore_lock_order_on_page_read_is_caught() {
    let checker = EncryptedLockRaceModel {
        defect: LockRaceDefect::IgnoreLockOrderOnPageRead,
        max_steps: 5,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path_leak = checker
        .discovery("zero_plaintext_leak_after_lock")
        .expect("IgnoreLockOrderOnPageRead must violate zero_plaintext_leak_after_lock");
    let path_order = checker
        .discovery("monotonic_lock_order_gating")
        .expect("IgnoreLockOrderOnPageRead must violate monotonic_lock_order_gating");
    let actions = path_leak.into_actions();
    assert!(!actions.is_empty(), "counterexample must be non-empty");
    assert!(
        !path_order.into_actions().is_empty(),
        "lockOrder counterexample must be non-empty"
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, LockRaceAction::DeliverInFlight(_))),
        "counterexample must include DeliverInFlight: {actions:?}"
    );
    eprintln!(
        "[planted::IgnoreLockOrderOnPageRead] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}

#[test]
fn planted_defect_silent_edit_drop_on_lock_is_caught() {
    let checker = EncryptedLockRaceModel {
        defect: LockRaceDefect::SilentEditDropOnLock,
        max_steps: 5,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path = checker
        .discovery("zero_silent_edit_drop")
        .expect("SilentEditDropOnLock must violate zero_silent_edit_drop");
    let actions = path.into_actions();
    assert!(!actions.is_empty(), "counterexample must be non-empty");
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, LockRaceAction::UserTypeAndDispatchSave)),
        "counterexample must include UserTypeAndDispatchSave: {actions:?}"
    );
    eprintln!(
        "[planted::SilentEditDropOnLock] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}

#[test]
fn planted_defect_leak_split_pane_on_lock_is_caught() {
    let checker = EncryptedLockRaceModel {
        defect: LockRaceDefect::LeakSplitPaneOnLock,
        max_steps: 5,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path = checker
        .discovery("zero_plaintext_leak_after_lock")
        .expect("LeakSplitPaneOnLock must violate zero_plaintext_leak_after_lock");
    let actions = path.into_actions();
    assert!(!actions.is_empty(), "counterexample must be non-empty");
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, LockRaceAction::OpenInSplitPane)),
        "counterexample must include OpenInSplitPane: {actions:?}"
    );
    eprintln!(
        "[planted::LeakSplitPaneOnLock] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}

/// Validates that the real `AppShell` enforces the exact `.mdenc` lock, grace-window save
/// (`SAVE_AFTER_LOCK_MS`), and post-lock plaintext scrubbing contract modeled above.
#[test]
fn live_app_shell_encrypted_lock_and_grace_save_parity() {
    let fs = MemFs::new();
    let start_ms = 1_796_810_400_000i64;
    let clock = Arc::new(FixedClock::new(date(2026, 12, 9).at(10, 0, 0, 0), start_ms));
    let config = ShellConfig {
        platform: PlatformKind::Linux,
        language: UiLanguage::Pl,
        time_zone: TimeZone::UTC,
        ..ShellConfig::default()
    };
    let mut shell = AppShell::new(Arc::new(fs.clone()), Arc::clone(&clock) as Arc<_>, config);
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "Zeszyt", "path": "/vault" }),
        )
        .expect("vault.create");
    fs.mkdir_p("/vault/Prywatne");
    assert!(fs.write_file(
        "/vault/Prywatne/Sejf ąę.md",
        SECRET_PLAIN_BASE.as_bytes(),
        None
    ));
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");

    // 1. Encrypt note -> disk holds ciphertext, never plaintext.
    let encrypted: EncryptionNoteTransformResult = serde_json::from_value(
        shell
            .handle_rpc(
                "encryption.encryptNote",
                json!({
                    "pageId": "Prywatne/Sejf ąę.md",
                    "password": "haslo-sejf",
                    "hint": "podpowiedź"
                }),
            )
            .expect("encryption.encryptNote"),
    )
    .unwrap();
    assert!(encrypted.ok);
    assert_eq!(encrypted.page_id, SECRET_NOTE_PATH);
    let raw_disk = String::from_utf8(
        fs.file(&format!("/vault/{SECRET_NOTE_PATH}"))
            .expect(".mdenc file"),
    )
    .unwrap();
    assert!(!raw_disk.contains("zażółć"));

    // 2. Unlock note and verify `page.read` returns plaintext.
    let unlocked_res = shell
        .handle_rpc(
            "encryption.unlockNote",
            json!({ "pageId": SECRET_NOTE_PATH, "password": "haslo-sejf" }),
        )
        .expect("encryption.unlockNote");
    assert_eq!(unlocked_res["ok"], json!(true));
    let read_open: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": SECRET_NOTE_PATH }))
            .expect("page.read unlocked"),
    )
    .unwrap();
    assert!(read_open.content.contains("zażółć"));

    // 3. Advance clock past the 5-minute default secrets timeout into the 10s grace window:
    //    `page.read` MUST return a locked stub (zero plaintext leak!), while an in-flight
    //    `page.write` with matching `baseContent` still persists encrypted bytes AND returns a
    //    locked stub!
    clock.advance(5 * 60_000 + 1_000);
    let read_after_timeout: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": SECRET_NOTE_PATH }))
            .expect("page.read after timeout"),
    )
    .unwrap();
    assert!(
        !read_after_timeout.content.contains("zażółć"),
        "page.read after idle timeout MUST NOT leak plaintext"
    );

    let updated_plain = format!("{SECRET_PLAIN_BASE}Dopisek przed blokadą ąćęłńóśźż\n");
    let grace_write: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.write",
                json!({
                    "pageId": SECRET_NOTE_PATH,
                    "content": updated_plain,
                    "baseContent": SECRET_PLAIN_BASE,
                }),
            )
            .expect("page.write during grace window"),
    )
    .unwrap();
    assert!(
        !grace_write.content.contains("Dopisek"),
        "grace-window save must return locked stub with zero plaintext"
    );

    // 4. Advance clock past SAVE_AFTER_LOCK_MS (10s): subsequent write MUST be refused (no
    //    silent accept/drop), and re-unlocking proves the grace-window edit persisted!
    clock.advance(15_000);
    let refused = shell.handle_rpc(
        "page.write",
        json!({
            "pageId": SECRET_NOTE_PATH,
            "content": "Spóźniony zapis\n",
            "baseContent": updated_plain,
        }),
    );
    assert!(
        refused.is_err(),
        "page.write after grace window expired must return an explicit lock error"
    );

    // Re-unlock and confirm the grace-window edit survived on disk.
    shell
        .handle_rpc(
            "encryption.unlockNote",
            json!({ "pageId": SECRET_NOTE_PATH, "password": "haslo-sejf" }),
        )
        .expect("re-unlock");
    let read_again: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": SECRET_NOTE_PATH }))
            .expect("page.read after re-unlock"),
    )
    .unwrap();
    assert!(
        read_again
            .content
            .contains("Dopisek przed blokadą ąćęłńóśźż")
    );

    // 5. Manual `lock.lock` immediately clears all secrets & refuses writes (no grace window).
    shell
        .handle_rpc(
            "lock.configure",
            json!({ "enabled": true, "pin": "1234", "idleTimeoutMinutes": 5 }),
        )
        .expect("lock.configure");
    let lock_res: LockLockResult =
        serde_json::from_value(shell.handle_rpc("lock.lock", json!({})).expect("lock.lock"))
            .unwrap();
    assert!(lock_res.locked);
    let status: LockStatus = serde_json::from_value(
        shell
            .handle_rpc("lock.status", json!({}))
            .expect("lock.status"),
    )
    .unwrap();
    assert!(status.locked);
    assert_eq!(status.keyring_count, 0);
    let refused_after_manual_lock = shell.handle_rpc(
        "page.write",
        json!({
            "pageId": SECRET_NOTE_PATH,
            "content": "Próba po ręcznej blokadzie\n",
            "baseContent": updated_plain,
        }),
    );
    assert!(
        refused_after_manual_lock.is_err(),
        "manual lock.lock must immediately revoke grace-window saves too"
    );
}
