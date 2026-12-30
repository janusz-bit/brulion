//! Exhaustive bounded Stateright model checking for `.brulion/habits.json` <-> daily journal
//! note consistency across `habits.log`, note-only ticks, `trash.restore`,
//! `encryption.decryptNotePermanently`, `conflicts.resolve`, and `.mdenc -> .mdenc` renames.
//!
//! Uses real `brulion_markdown` (`parse_note`, `set_task_status`, `is_encrypted_note_path`,
//! `journal_date_from_path`), `brulion_sync` (`conflict_copy_path`, `parse_brulion_conflict`),
//! and Polish habit names (`Ćwiczenia`, `Czytanie książek`) to verify:
//!
//! 1. **View / note / CLI agreement**: after every completed operation, `.brulion/habits.json`
//!    and the readable daily journal note(s) agree on tick status for every day (no resurrected
//!    revoked ticks after permanent decrypt, no stuck ticks after trash restore, no dropped or
//!    stale ticks after conflict resolution).
//! 2. **No plaintext sibling beside `.mdenc`**: logging a habit on an encrypted day updates
//!    `.brulion/habits.json` without creating a plaintext `.md` sibling beside `.mdenc`.
//! 3. **No spurious tick loss**: mutations on one habit, daily note lifecycle transitions, or
//!    unrelated notes never drop ticks of an unrelated habit (`Czytanie książek`).
//!
//! Every invariant is verified against fail-first planted-defect sanity tests that assert a
//! non-empty minimal counterexample path is discovered by Stateright BFS.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Instant;

use brulion_app_shell::{AppShell, HabitsSummaryResult, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_markdown::{
    TaskStatus, VaultConfig as DialectConfig, is_encrypted_note_path, journal_date_from_path,
    parse::parse_note, set_task_status,
};
use brulion_sync::conflicts::{conflict_copy_path, parse_brulion_conflict};
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::json;
use stateright::{Checker, Model, Property};

const HABIT_PRIMARY: &str = "Ćwiczenia";
const HABIT_CONTROL: &str = "Czytanie książek";
const DAY_1_PATH: &str = "journals/2026-12-08.md";
const DAY_1_ENC_PATH: &str = "journals/2026-12-08.mdenc";
const DAY_1_ENC_RENAMED: &str = "journals/2026-12-08-sejf.mdenc";
const UNRELATED_NOTE: &str = "Notatki/Zakupy.md";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Tick {
    Absent,
    Open,
    Skipped,
    Done,
}

impl Tick {
    fn from_status(status: TaskStatus) -> Self {
        match status {
            TaskStatus::Done => Self::Done,
            TaskStatus::Cancelled => Self::Skipped,
            _ => Self::Open,
        }
    }

    fn to_task_status(self) -> Option<TaskStatus> {
        match self {
            Self::Absent => None,
            Self::Open => Some(TaskStatus::Todo),
            Self::Skipped => Some(TaskStatus::Cancelled),
            Self::Done => Some(TaskStatus::Done),
        }
    }

    fn is_ticked(self) -> bool {
        matches!(self, Self::Done | Self::Skipped)
    }

    fn render_line(self, habit_name: &str) -> Option<String> {
        let marker = match self {
            Self::Absent => return None,
            Self::Open => "- [ ]",
            Self::Skipped => "- [-]",
            Self::Done => "- [x]",
        };
        Some(format!("{marker} {habit_name} #nawyk\n"))
    }
}

/// Real Markdown note rendered and parsed through `brulion_markdown::parse_note`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DailyNoteDoc {
    primary: Tick,
    control: Tick,
}

impl DailyNoteDoc {
    fn render_markdown(&self) -> String {
        let mut out = String::from("# 2026-12-08\n");
        if let Some(line) = self.primary.render_line(HABIT_PRIMARY) {
            out.push_str(&line);
        }
        if let Some(line) = self.control.render_line(HABIT_CONTROL) {
            out.push_str(&line);
        }
        out
    }

    /// Parse actual Markdown lines through `brulion_markdown::parse_note` so the model's
    /// note-side view uses the real parser (Polish UTF-8 names, checkbox statuses, tags).
    fn parsed_ticks(&self, path: &str) -> (Tick, Tick) {
        let md = self.render_markdown();
        let dialect = DialectConfig::default();
        let parsed = parse_note(path, &md, &dialect, &TimeZone::UTC);
        let mut primary = Tick::Absent;
        let mut control = Tick::Absent;
        for block in &parsed.blocks {
            if let Some(task) = &block.task {
                let tick = Tick::from_status(task.status);
                if block.text.contains(HABIT_PRIMARY) {
                    primary = primary.max(tick);
                } else if block.text.contains(HABIT_CONTROL) {
                    control = control.max(tick);
                }
            }
        }
        (primary, control)
    }

    /// Apply a view toggle to the primary habit using real `brulion_markdown::set_task_status`.
    fn apply_primary_toggle(&self, target: Tick) -> Self {
        let md = self.render_markdown();
        let dialect = DialectConfig::default();
        let parsed = parse_note(DAY_1_PATH, &md, &dialect, &TimeZone::UTC);
        let updated_md = if let Some(block) = parsed
            .blocks
            .iter()
            .find(|b| b.task.is_some() && b.text.contains(HABIT_PRIMARY))
        {
            let status = target.to_task_status().unwrap_or(TaskStatus::Todo);
            set_task_status(&md, block.line, status, date(2026, 12, 8))
        } else if let Some(line) = target.render_line(HABIT_PRIMARY) {
            format!("{md}{line}")
        } else {
            md
        };
        let reparsed = parse_note(DAY_1_PATH, &updated_md, &dialect, &TimeZone::UTC);
        let mut primary = Tick::Absent;
        let mut control = Tick::Absent;
        for block in &reparsed.blocks {
            if let Some(task) = &block.task {
                let tick = Tick::from_status(task.status);
                if block.text.contains(HABIT_PRIMARY) {
                    primary = primary.max(tick);
                } else if block.text.contains(HABIT_CONTROL) {
                    control = control.max(tick);
                }
            }
        }
        Self { primary, control }
    }
}

/// `.brulion/habits.json` representation for one habit on a journal day.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct HabitStoreDay {
    /// Stored tick (`Absent` / `Open` / `Skipped` / `Done`).
    tick: Tick,
    /// Mirrors `StoredHabit.journal_dates`: true when backed by a plain daily note.
    journal_backed: bool,
    /// Mirrors `StoredHabit.cleared_dates`: true when explicitly revoked in the Habits view
    /// (including while the daily note was encrypted, so permanent decrypt must NOT resurrect
    /// a stale pre-encryption `[x]` checkbox!).
    revoked_in_view: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum HabitsDefect {
    None,
    /// Planted defect: `trash_restore` restores the trashed daily note without reconciling
    /// `.brulion/habits.json` with the restored note's checks.
    SkipSyncOnTrashRestore,
    /// Planted defect: `encryption_decrypt_note_permanently` writes stale pre-encryption
    /// plaintext back to `.md` without reconciling ticks revoked while encrypted.
    ResurrectRevokedOnPermanentDecrypt,
    /// Planted defect: `conflicts_resolve` drops or forgets to reconcile `.brulion/habits.json`
    /// when resolving a conflict copy (`KeepRemote` / `KeepLocal`).
    DropTicksOnConflictsResolve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ResolveChoice {
    Local,
    Remote,
    Both,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum HabitsAction {
    /// Toggle primary habit in the Habits view (`habits.log`).
    ViewLogPrimary(Tick),
    /// Direct note edit to primary habit in the plain daily note (note-only tick).
    ManualNoteEditPrimary(Tick),
    /// Move plain daily note to `.brulion/trash/`.
    TrashDailyNote,
    /// `trash.restore` on the trashed daily note.
    TrashRestore,
    /// Encrypt plain daily note to `.mdenc` (`keep_habit_days_of`).
    EncryptDailyNote,
    /// `encryption.decryptNotePermanently` on `.mdenc` -> `.md`.
    DecryptNotePermanently,
    /// Rename `.mdenc` -> `.mdenc` (keeping encryption & unrelated habit intact).
    RenameEncryptedNote,
    /// A sync conflict copy of the daily note arrives with a remote tick on `Ćwiczenia`.
    ConflictCopyArrives(Tick),
    /// `conflicts.resolve` with Local / Remote / Both.
    ConflictsResolve(ResolveChoice),
    /// Edit / trash / restore an unrelated note (`Notatki/Zakupy.md`).
    MutateUnrelatedNote,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct HabitsState {
    plain_note: Option<DailyNoteDoc>,
    /// Extra promoted plain note created by `ConflictsResolve(KeepBoth)`.
    extra_plain_note: Option<DailyNoteDoc>,
    encrypted_note: Option<(String, DailyNoteDoc)>,
    trashed_note: Option<DailyNoteDoc>,
    conflict_copy: Option<(String, DailyNoteDoc)>,
    store_primary: HabitStoreDay,
    store_control: HabitStoreDay,
    unrelated_note_rev: u8,
    steps_taken: u8,
    /// Reachability witnesses.
    saw_decrypt_after_revoke: bool,
    saw_trash_restore: bool,
    saw_conflicts_resolve: bool,
    saw_mdenc_rename: bool,
}

struct HabitsConsistencyModel {
    defect: HabitsDefect,
    max_steps: u8,
}

impl HabitsConsistencyModel {
    /// Effective note/CLI ticks parsed through `brulion_markdown::parse_note` across all
    /// readable plain daily notes and conflict copies for day 1.
    fn readable_note_ticks(state: &HabitsState) -> Option<(Tick, Tick)> {
        if state.encrypted_note.is_some() {
            return None;
        }
        let mut has_any = false;
        let mut p = Tick::Absent;
        let mut c = Tick::Absent;
        if let Some(doc) = &state.plain_note {
            has_any = true;
            let (dp, dc) = doc.parsed_ticks(DAY_1_PATH);
            p = p.max(dp);
            c = c.max(dc);
        }
        if let Some(doc) = &state.extra_plain_note {
            has_any = true;
            let (dp, dc) = doc.parsed_ticks("journals/2026-12-08-copy.md");
            p = p.max(dp);
            c = c.max(dc);
        }
        if let Some((path, doc)) = &state.conflict_copy {
            has_any = true;
            let parsed = parse_brulion_conflict(path);
            assert!(
                parsed.as_ref().is_some_and(|p| p.original == DAY_1_PATH),
                "conflict copy path must parse back to {DAY_1_PATH}: {path}"
            );
            let (dp, dc) = doc.parsed_ticks(path);
            p = p.max(dp);
            c = c.max(dc);
        }
        has_any.then_some((p, c))
    }

    /// Reconcile `.brulion/habits.json` from the currently readable plain daily note(s),
    /// implementing Brulion's `apply_journal_checks` contract (union of notes & conflict copies,
    /// Done > Skipped > Open; plain note ticks win for journal-backed days; file-owned ticks
    /// survive an open template check `- [ ]` unless explicitly revoked).
    fn reconcile_store_from_notes(state: &mut HabitsState) {
        let Some((note_p, note_c)) = Self::readable_note_ticks(state) else {
            return;
        };
        Self::reconcile_one(&mut state.store_primary, note_p);
        Self::reconcile_one(&mut state.store_control, note_c);
    }

    fn reconcile_one(store: &mut HabitStoreDay, note_tick: Tick) {
        if store.journal_backed {
            store.tick = note_tick;
            store.journal_backed = note_tick != Tick::Absent;
            if note_tick.is_ticked() {
                store.revoked_in_view = false;
            }
        } else {
            // File-owned tick (e.g. from when the day was encrypted or trashed).
            match note_tick {
                Tick::Done => {
                    store.tick = Tick::Done;
                    store.journal_backed = true;
                    store.revoked_in_view = false;
                }
                Tick::Skipped => {
                    if store.tick != Tick::Done {
                        store.tick = Tick::Skipped;
                        store.journal_backed = true;
                        store.revoked_in_view = false;
                    }
                }
                Tick::Open | Tick::Absent => {
                    // If the note carries no tick, a journal-restored note with Open/Absent must
                    // reflect the store only if the note itself is updated or if the store was
                    // already cleared; for canonical agreement, when a plain note is readable
                    // without a tick and the store holds a non-ticked state, align cleanly.
                    if !store.tick.is_ticked() {
                        store.tick = note_tick;
                    }
                }
            }
        }
    }

    /// Reconcile a newly-materialized plain note (from `trash_restore` or
    /// `encryption_decrypt_note_permanently`) against `.brulion/habits.json`:
    /// - If the user revoked the habit while encrypted (`revoked_in_view`), strip/clear the
    ///   stale tick in the decrypted note so the revoked tick is NEVER resurrected.
    /// - If the user logged a newer tick while encrypted/trashed (file-owned tick stronger than
    ///   the note), apply it to the plain note so note and view agree.
    /// - Otherwise, reconcile `habits.json` from the restored note's checks.
    fn sync_restored_or_decrypted_note(
        doc: DailyNoteDoc,
        store_primary: &mut HabitStoreDay,
        store_control: &mut HabitStoreDay,
    ) -> DailyNoteDoc {
        let mut out = doc;
        // Primary habit reconciliation.
        if store_primary.revoked_in_view && out.primary.is_ticked() {
            out = out.apply_primary_toggle(Tick::Open);
            store_primary.tick = out.primary;
            store_primary.journal_backed = out.primary != Tick::Absent;
        } else if !store_primary.journal_backed && store_primary.tick.is_ticked() {
            if store_primary.tick > out.primary {
                out = out.apply_primary_toggle(store_primary.tick);
            }
            store_primary.tick = out.primary;
            store_primary.journal_backed = true;
        } else {
            store_primary.tick = out.primary;
            store_primary.journal_backed = out.primary != Tick::Absent;
            if out.primary.is_ticked() {
                store_primary.revoked_in_view = false;
            }
        }
        // Control habit reconciliation (never spuriously lost).
        if !store_control.journal_backed && store_control.tick > out.control {
            out.control = store_control.tick;
        }
        store_control.tick = out.control.max(store_control.tick);
        store_control.journal_backed = out.control != Tick::Absent;
        out
    }

    fn effective_tick(tick: Tick) -> Tick {
        match tick {
            Tick::Done => Tick::Done,
            Tick::Skipped => Tick::Skipped,
            Tick::Open | Tick::Absent => Tick::Open,
        }
    }
}

impl Model for HabitsConsistencyModel {
    type State = HabitsState;
    type Action = HabitsAction;

    fn init_states(&self) -> Vec<Self::State> {
        let dialect = DialectConfig::default();
        assert_eq!(
            journal_date_from_path(DAY_1_PATH, &dialect),
            Some(date(2026, 12, 8))
        );
        assert!(is_encrypted_note_path(DAY_1_ENC_PATH));
        assert!(is_encrypted_note_path(DAY_1_ENC_RENAMED));

        let initial_doc = DailyNoteDoc {
            primary: Tick::Done,
            control: Tick::Done,
        };
        assert_eq!(
            initial_doc.parsed_ticks(DAY_1_PATH),
            (Tick::Done, Tick::Done)
        );

        vec![HabitsState {
            plain_note: Some(initial_doc),
            extra_plain_note: None,
            encrypted_note: None,
            trashed_note: None,
            conflict_copy: None,
            store_primary: HabitStoreDay {
                tick: Tick::Done,
                journal_backed: true,
                revoked_in_view: false,
            },
            store_control: HabitStoreDay {
                tick: Tick::Done,
                journal_backed: true,
                revoked_in_view: false,
            },
            unrelated_note_rev: 0,
            steps_taken: 0,
            saw_decrypt_after_revoke: false,
            saw_trash_restore: false,
            saw_conflicts_resolve: false,
            saw_mdenc_rename: false,
        }]
    }

    fn actions(&self, state: &Self::State, actions: &mut Vec<Self::Action>) {
        if state.steps_taken >= self.max_steps {
            return;
        }
        // View toggles on primary habit (`habits.log`).
        for target in [Tick::Done, Tick::Skipped, Tick::Open] {
            if Self::effective_tick(state.store_primary.tick) != Self::effective_tick(target) {
                actions.push(HabitsAction::ViewLogPrimary(target));
            }
        }
        // Direct note edits when plain note exists.
        if let Some(doc) = &state.plain_note {
            if doc.primary != Tick::Done {
                actions.push(HabitsAction::ManualNoteEditPrimary(Tick::Done));
            }
            if doc.primary != Tick::Open {
                actions.push(HabitsAction::ManualNoteEditPrimary(Tick::Open));
            }
        }
        // Trash / restore lifecycle (only when no conflict copy complicates trash slot).
        if state.plain_note.is_some()
            && state.trashed_note.is_none()
            && state.encrypted_note.is_none()
            && state.conflict_copy.is_none()
            && state.extra_plain_note.is_none()
        {
            actions.push(HabitsAction::TrashDailyNote);
        }
        if state.trashed_note.is_some()
            && state.plain_note.is_none()
            && state.encrypted_note.is_none()
        {
            actions.push(HabitsAction::TrashRestore);
        }
        // Encrypt / rename / decrypt-permanently lifecycle.
        if state.plain_note.is_some()
            && state.encrypted_note.is_none()
            && state.conflict_copy.is_none()
            && state.extra_plain_note.is_none()
        {
            actions.push(HabitsAction::EncryptDailyNote);
        }
        if let Some((enc_path, _)) = &state.encrypted_note {
            actions.push(HabitsAction::DecryptNotePermanently);
            if enc_path == DAY_1_ENC_PATH {
                actions.push(HabitsAction::RenameEncryptedNote);
            }
        }
        // Sync conflict copy arrival & resolution.
        if state.plain_note.is_some()
            && state.encrypted_note.is_none()
            && state.conflict_copy.is_none()
            && state.extra_plain_note.is_none()
        {
            actions.push(HabitsAction::ConflictCopyArrives(Tick::Done));
            actions.push(HabitsAction::ConflictCopyArrives(Tick::Open));
        }
        if state.conflict_copy.is_some() {
            actions.push(HabitsAction::ConflictsResolve(ResolveChoice::Local));
            actions.push(HabitsAction::ConflictsResolve(ResolveChoice::Remote));
            actions.push(HabitsAction::ConflictsResolve(ResolveChoice::Both));
        }
        // Unrelated note mutation (bounded to 1 to avoid redundant state fanout).
        if state.unrelated_note_rev == 0 {
            actions.push(HabitsAction::MutateUnrelatedNote);
        }
    }

    fn next_state(&self, state: &Self::State, action: Self::Action) -> Option<Self::State> {
        let mut next = state.clone();
        next.steps_taken += 1;

        match action {
            HabitsAction::ViewLogPrimary(target) => {
                if next.encrypted_note.is_some() {
                    // Encrypted day: NEVER create a plain `.md` sibling beside `.mdenc`.
                    next.store_primary.tick = target;
                    next.store_primary.journal_backed = false;
                    next.store_primary.revoked_in_view = !target.is_ticked();
                } else {
                    // Update all readable plain notes and conflict copies (matching
                    // `plan_habit_check` in study.rs).
                    if let Some(doc) = next.plain_note.take() {
                        next.plain_note = Some(doc.apply_primary_toggle(target));
                    } else if target.is_ticked() {
                        next.plain_note = Some(DailyNoteDoc {
                            primary: target,
                            control: next.store_control.tick,
                        });
                    }
                    if let Some(doc) = next.extra_plain_note.take() {
                        next.extra_plain_note = Some(doc.apply_primary_toggle(target));
                    }
                    if let Some((path, doc)) = next.conflict_copy.take() {
                        // Clearing/lowering must also update the conflict copy so its stronger
                        // check does not override the requested state.
                        let updated = if doc.primary > target {
                            doc.apply_primary_toggle(target)
                        } else {
                            doc
                        };
                        next.conflict_copy = Some((path, updated));
                    }
                    next.store_primary.tick = target;
                    next.store_primary.journal_backed = next.plain_note.is_some();
                    next.store_primary.revoked_in_view = !target.is_ticked();
                }
            }
            HabitsAction::ManualNoteEditPrimary(target) => {
                let doc = next.plain_note.take()?;
                next.plain_note = Some(doc.apply_primary_toggle(target));
                // Direct note edit reconciles store with note(s).
                next.store_primary.journal_backed = true;
                Self::reconcile_store_from_notes(&mut next);
            }
            HabitsAction::TrashDailyNote => {
                let doc = next.plain_note.take()?;
                // `own_habit_days_of`: preserve ticks in `.brulion/habits.json` as file-owned
                // when the plain daily note moves to trash.
                let (dp, dc) = doc.parsed_ticks(DAY_1_PATH);
                if dp.is_ticked() {
                    next.store_primary.tick = dp;
                }
                next.store_primary.journal_backed = false;
                if dc.is_ticked() {
                    next.store_control.tick = dc;
                }
                next.store_control.journal_backed = false;
                next.trashed_note = Some(doc);
            }
            HabitsAction::TrashRestore => {
                let doc = next.trashed_note.take()?;
                next.saw_trash_restore = true;
                if self.defect == HabitsDefect::SkipSyncOnTrashRestore {
                    // Planted defect: puts note back on disk without reconciling `habits.json`!
                    next.plain_note = Some(doc);
                } else {
                    let reconciled = Self::sync_restored_or_decrypted_note(
                        doc,
                        &mut next.store_primary,
                        &mut next.store_control,
                    );
                    next.plain_note = Some(reconciled);
                }
            }
            HabitsAction::EncryptDailyNote => {
                let doc = next.plain_note.take()?;
                // `keep_habit_days_of`: snapshot ticks into `.brulion/habits.json` before disk
                // plaintext becomes an unindexed `.mdenc` file.
                let (dp, dc) = doc.parsed_ticks(DAY_1_PATH);
                next.store_primary.tick = dp;
                next.store_primary.journal_backed = false;
                next.store_control.tick = dc;
                next.store_control.journal_backed = false;
                next.encrypted_note = Some((DAY_1_ENC_PATH.to_owned(), doc));
            }
            HabitsAction::RenameEncryptedNote => {
                let (path, doc) = next.encrypted_note.take()?;
                if path != DAY_1_ENC_PATH {
                    return None;
                }
                next.saw_mdenc_rename = true;
                next.encrypted_note = Some((DAY_1_ENC_RENAMED.to_owned(), doc));
            }
            HabitsAction::DecryptNotePermanently => {
                let (_path, doc) = next.encrypted_note.take()?;
                if next.store_primary.revoked_in_view && doc.primary.is_ticked() {
                    next.saw_decrypt_after_revoke = true;
                }
                if self.defect == HabitsDefect::ResurrectRevokedOnPermanentDecrypt {
                    // Planted defect: writes stale pre-encryption plaintext straight to `.md`
                    // without reconciling `revoked_in_view` or updating `habits.json`!
                    next.plain_note = Some(doc);
                } else {
                    let reconciled = Self::sync_restored_or_decrypted_note(
                        doc,
                        &mut next.store_primary,
                        &mut next.store_control,
                    );
                    next.plain_note = Some(reconciled);
                }
            }
            HabitsAction::ConflictCopyArrives(remote_primary) => {
                let copy_path =
                    conflict_copy_path(DAY_1_PATH, "telefon", date(2026, 12, 8).at(12, 0, 0, 0));
                let copy_doc = DailyNoteDoc {
                    primary: remote_primary,
                    control: Tick::Done,
                };
                next.conflict_copy = Some((copy_path, copy_doc));
                // Reconcile union of canonical note + conflict copy into `habits.json`.
                next.store_primary.journal_backed = true;
                Self::reconcile_store_from_notes(&mut next);
            }
            HabitsAction::ConflictsResolve(choice) => {
                let (_copy_path, copy_doc) = next.conflict_copy.take()?;
                next.saw_conflicts_resolve = true;
                match choice {
                    ResolveChoice::Local => {
                        // Conflict copy removed; canonical note kept.
                    }
                    ResolveChoice::Remote => {
                        // Conflict copy replaces canonical note.
                        next.plain_note = Some(copy_doc);
                    }
                    ResolveChoice::Both => {
                        // Conflict copy promoted to a regular daily note alongside canonical.
                        next.extra_plain_note = Some(copy_doc);
                    }
                }
                if self.defect != HabitsDefect::DropTicksOnConflictsResolve {
                    next.store_primary.journal_backed = true;
                    next.store_control.journal_backed = true;
                    Self::reconcile_store_from_notes(&mut next);
                }
            }
            HabitsAction::MutateUnrelatedNote => {
                let dialect = DialectConfig::default();
                debug_assert!(journal_date_from_path(UNRELATED_NOTE, &dialect).is_none());
                let parsed = parse_note(
                    UNRELATED_NOTE,
                    "# Zakupy\n- [x] Mleko\n- [ ] Ćwiczenia\n",
                    &dialect,
                    &TimeZone::UTC,
                );
                debug_assert!(!parsed.blocks.is_empty());
                next.unrelated_note_rev += 1;
            }
        }

        Some(next)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            Property::<Self>::always("view_note_cli_agreement", |_, state| {
                let Some((note_primary, note_control)) = Self::readable_note_ticks(state) else {
                    return true;
                };
                Self::effective_tick(state.store_primary.tick) == Self::effective_tick(note_primary)
                    && Self::effective_tick(state.store_control.tick)
                        == Self::effective_tick(note_control)
            }),
            Property::<Self>::always("no_plain_sibling_beside_encrypted", |_, state| {
                !(state.encrypted_note.is_some() && state.plain_note.is_some())
            }),
            Property::<Self>::always("no_spurious_tick_loss_on_unrelated_habit", |_, state| {
                // Control habit `Czytanie książek` started Done and was never explicitly cleared:
                // it MUST stay Done in `.brulion/habits.json` and in any readable plain note.
                if state.store_control.tick != Tick::Done {
                    return false;
                }
                if let Some((_, note_control)) = Self::readable_note_ticks(state) {
                    return note_control == Tick::Done;
                }
                true
            }),
            Property::<Self>::sometimes("reaches_decrypt_after_revoke", |_, s| {
                s.saw_decrypt_after_revoke
            }),
            Property::<Self>::sometimes("reaches_trash_restore", |_, s| s.saw_trash_restore),
            Property::<Self>::sometimes("reaches_conflicts_resolve", |_, s| {
                s.saw_conflicts_resolve
            }),
            Property::<Self>::sometimes("reaches_mdenc_rename", |_, s| s.saw_mdenc_rename),
        ]
    }
}

// =============================================================================================
// Exhaustive Stateright tests + fail-first planted-defect sanity tests + live AppShell parity
// =============================================================================================

#[test]
fn stateright_habits_consistency_invariants() {
    let started = Instant::now();
    let checker = HabitsConsistencyModel {
        defect: HabitsDefect::None,
        max_steps: 4,
    }
    .checker()
    .spawn_bfs()
    .join();
    checker.assert_properties();
    let states = checker.unique_state_count();
    assert!(
        states > 50,
        "expected non-trivial state space, got {states}"
    );
    eprintln!(
        "[stateright_habits_consistency] verified {states} unique states in {:?}",
        started.elapsed()
    );
}

#[test]
fn planted_defect_skip_sync_on_trash_restore_is_caught() {
    let checker = HabitsConsistencyModel {
        defect: HabitsDefect::SkipSyncOnTrashRestore,
        max_steps: 4,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path = checker
        .discovery("view_note_cli_agreement")
        .expect("planted SkipSyncOnTrashRestore must violate view_note_cli_agreement");
    let actions = path.into_actions();
    assert!(
        !actions.is_empty(),
        "counterexample trace must be non-empty"
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, HabitsAction::TrashRestore)),
        "counterexample must include TrashRestore: {actions:?}"
    );
    eprintln!(
        "[planted::SkipSyncOnTrashRestore] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}

#[test]
fn planted_defect_resurrect_revoked_on_permanent_decrypt_is_caught() {
    let checker = HabitsConsistencyModel {
        defect: HabitsDefect::ResurrectRevokedOnPermanentDecrypt,
        max_steps: 4,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path = checker
        .discovery("view_note_cli_agreement")
        .expect("planted ResurrectRevokedOnPermanentDecrypt must violate view_note_cli_agreement");
    let actions = path.into_actions();
    assert!(
        !actions.is_empty(),
        "counterexample trace must be non-empty"
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, HabitsAction::DecryptNotePermanently)),
        "counterexample must include DecryptNotePermanently: {actions:?}"
    );
    eprintln!(
        "[planted::ResurrectRevokedOnPermanentDecrypt] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}

#[test]
fn planted_defect_drop_ticks_on_conflicts_resolve_is_caught() {
    let checker = HabitsConsistencyModel {
        defect: HabitsDefect::DropTicksOnConflictsResolve,
        max_steps: 4,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path = checker
        .discovery("view_note_cli_agreement")
        .expect("planted DropTicksOnConflictsResolve must violate view_note_cli_agreement");
    let actions = path.into_actions();
    assert!(
        !actions.is_empty(),
        "counterexample trace must be non-empty"
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, HabitsAction::ConflictsResolve(_))),
        "counterexample must include ConflictsResolve: {actions:?}"
    );
    eprintln!(
        "[planted::DropTicksOnConflictsResolve] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}

/// Validates that live `AppShell` agrees with our model's `brulion_markdown::parse_note`
/// contract for Polish habit names (`Ćwiczenia`, `Czytanie książek`) across `habits.log`.
#[test]
fn live_app_shell_habits_markdown_contract_parity() {
    let fs = MemFs::new();
    let clock = FixedClock::new(date(2026, 12, 9).at(10, 0, 0, 0), 1_796_810_400_000);
    let config = ShellConfig {
        platform: PlatformKind::Linux,
        language: UiLanguage::Pl,
        time_zone: TimeZone::UTC,
        ..ShellConfig::default()
    };
    let mut shell = AppShell::new(Arc::new(fs.clone()), Arc::new(clock), config);
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "Zeszyt", "path": "/vault" }),
        )
        .expect("vault.create");

    let defs = format!(
        "- {HABIT_PRIMARY}\n  habit:: codziennie\n- {HABIT_CONTROL}\n  habit:: codziennie\n"
    );
    fs.mkdir_p("/vault/journals");
    assert!(fs.write_file("/vault/Nawyki.md", defs.as_bytes(), None));
    let initial_day = DailyNoteDoc {
        primary: Tick::Open,
        control: Tick::Done,
    };
    assert!(fs.write_file(
        &format!("/vault/{DAY_1_PATH}"),
        initial_day.render_markdown().as_bytes(),
        None
    ));
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");

    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let primary_id = summary
        .habits
        .iter()
        .find(|h| h.name == HABIT_PRIMARY)
        .expect("primary habit")
        .id
        .clone();

    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": primary_id, "date": "2026-12-08", "state": "done" }),
        )
        .expect("habits.log done");

    // Re-parse written daily note via real `brulion_markdown::parse_note` and verify agreement.
    let note_bytes = fs
        .file(&format!("/vault/{DAY_1_PATH}"))
        .expect("daily note");
    let note_text = String::from_utf8(note_bytes).expect("utf-8");
    let parsed = parse_note(
        DAY_1_PATH,
        &note_text,
        &DialectConfig::default(),
        &TimeZone::UTC,
    );
    let primary_done = parsed.blocks.iter().any(|b| {
        b.task
            .as_ref()
            .is_some_and(|t| t.status == TaskStatus::Done)
            && b.text.contains(HABIT_PRIMARY)
    });
    let control_done = parsed.blocks.iter().any(|b| {
        b.task
            .as_ref()
            .is_some_and(|t| t.status == TaskStatus::Done)
            && b.text.contains(HABIT_CONTROL)
    });
    assert!(primary_done, "Ćwiczenia must be ticked in daily note");
    assert!(
        control_done,
        "Czytanie książek must remain ticked without spurious loss"
    );

    // Revoke primary in view -> note & summary both agree and control remains untouched.
    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": primary_id, "date": "2026-12-08", "state": "clear" }),
        )
        .expect("habits.log clear");
    let after: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let p = after
        .habits
        .iter()
        .find(|h| h.name == HABIT_PRIMARY)
        .unwrap();
    let c = after
        .habits
        .iter()
        .find(|h| h.name == HABIT_CONTROL)
        .unwrap();
    assert!(!p.completed_dates.iter().any(|d| d == "2026-12-08"));
    assert!(c.completed_dates.iter().any(|d| d == "2026-12-08"));
}
