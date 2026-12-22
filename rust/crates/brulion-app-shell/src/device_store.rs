//! Keeping the open notebook's device store on the disk (docs/TAURI.md "Device state").
//!
//! [`brulion_vault::LocalStore`] (`<device state>/store.json`: flashcard schedules, saved task
//! queries, favourites, backup settings, …) keeps a change in memory and leaves the debounced
//! save to its host's timer. The shell owns no timer (R7), so it saves the store itself at the
//! end of every request that changed it ([`crate::AppShell::handle_rpc`]): a change is on the
//! disk when its call is answered, whichever module made it, on every host (desktop, Android,
//! the browser build, whose snapshot follows the write). The hosts call
//! [`crate::AppShell::save_device_store`] when the app goes to the background or ends, and now
//! and then, for a save that failed and for changes made outside a request.
//!
//! A request that changes nothing writes nothing (the store knows what is pending). A save that
//! fails (a read-only folder, a full disk) keeps the changes pending and is tried again at the
//! first request [`RETRY_MS`] later; it is reported once as a toast until a save succeeds again,
//! not at every call, and it never fails the request whose change it was.

use std::collections::HashMap;
use std::sync::Arc;

use brulion_vault::{LocalStore, PendingChanges, VaultFs};

use crate::protocol::UiLanguage;

/// How long after a failed save the next request tries again (a forced save tries at once).
pub(crate) const RETRY_MS: u64 = 5_000;

/// The same for the changes put aside for a notebook that is not open (each try reads its
/// file): a notebook that stays unwritable is not read again every few seconds.
pub(crate) const PARKED_RETRY_MS: u64 = 60_000;

/// How a save is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveTrigger {
    /// The end of a request: a failed save waits for its retry delay.
    Request,
    /// Now, whatever the delay: the app goes to the background or ends, the notebook closes.
    Forced,
    /// Now, for a request whose answer is the save's error (`extensions.setSetting`): a failure
    /// is told by that answer, not by a toast as well.
    Answer,
}

/// The state of the saves of one notebook's store.
#[derive(Debug, Default)]
pub(crate) struct DeviceStoreSaves {
    /// No try before this monotonic time (a save failed).
    retry_at_ms: Option<u64>,
    /// The user was told of a failure (a toast) and no save has succeeded since. Apart from
    /// the retry: a failure answered by its request (`SaveTrigger::Answer`) told no one of the
    /// changes of other calls, so the next failure is still told.
    told: bool,
}

/// What one [`DeviceStoreSaves::persist`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PersistOutcome {
    /// A file was written.
    pub saved: bool,
    /// The save failed: its message (logged at every failure).
    pub failed: Option<String>,
    /// A failure the user has not been told of yet: its message.
    pub report_failure: Option<String>,
    /// The changes are on the disk again after a failure the user was told of.
    pub recovered: bool,
    /// The store's warnings (a file that is not JSON, set aside).
    pub warnings: Vec<String>,
}

impl DeviceStoreSaves {
    /// Writes `store`'s pending changes, unless a failed save is still waiting for its retry
    /// and `trigger` is a request.
    pub(crate) fn persist(
        &mut self,
        store: &mut LocalStore,
        now_ms: u64,
        trigger: SaveTrigger,
    ) -> PersistOutcome {
        let mut out = PersistOutcome {
            warnings: store.take_warnings(),
            ..PersistOutcome::default()
        };
        if !store.has_pending_changes() {
            // Nothing pending while a failure was told: the changes reached the disk meanwhile
            // (a direct `flush()`), so a new failure is a new one again.
            out.recovered = self.succeeded();
            return out;
        }
        if trigger == SaveTrigger::Request && self.retry_at_ms.is_some_and(|at| now_ms < at) {
            return out;
        }
        if store.flush() {
            // Nothing to write is no write: an in-memory store (no device state folder) clears
            // its changes here too.
            out.saved = store.is_persistent();
            out.recovered = self.succeeded();
        } else {
            let error = store
                .take_save_failures()
                .pop()
                .unwrap_or_else(|| store.error_string());
            self.retry_at_ms = Some(now_ms.saturating_add(RETRY_MS));
            if !self.told && trigger != SaveTrigger::Answer {
                self.told = true;
                out.report_failure = Some(error.clone());
            }
            out.failed = Some(error);
        }
        // The warnings of the save itself (the file became unreadable and was set aside).
        out.warnings.extend(store.take_warnings());
        out
    }

    /// A save succeeded (or nothing was left to save): whether a failure had been told.
    fn succeeded(&mut self) -> bool {
        self.retry_at_ms = None;
        std::mem::take(&mut self.told)
    }
}

/// What a notebook's store could not write when the notebook was loaded again or closed: kept
/// by the store file's path, given to the next store of that file (the same notebook loaded
/// again, or opened again later) and, while no store of it is open, tried with a store of its
/// own at the host's saves.
#[derive(Debug, Default)]
pub(crate) struct ParkedStores(HashMap<String, Parked>);

#[derive(Debug)]
struct Parked {
    pending: PendingChanges,
    saves: DeviceStoreSaves,
    /// The notebook's folder (its clean root, `/` or `E:/` kept as they are): while it is not
    /// there (deleted, moved away, its drive unplugged) nothing is read or made for it.
    notebook: String,
    /// No try before this monotonic time while it is put aside ([`PARKED_RETRY_MS`] after a
    /// failed one); its own, so the notebook open again tries after [`RETRY_MS`] as usual.
    retry_at_ms: Option<u64>,
}

impl ParkedStores {
    /// Keeps `store`'s unwritten changes (none: nothing is kept) with the state of its saves;
    /// `notebook` is the folder of the notebook it belongs to.
    pub(crate) fn park(&mut self, store: &mut LocalStore, saves: DeviceStoreSaves, notebook: &str) {
        if !store.is_persistent() || !store.has_pending_changes() {
            return;
        }
        let pending = store.take_pending();
        let retry_at_ms = saves.retry_at_ms;
        self.0.insert(
            store.file_path().to_owned(),
            Parked {
                pending,
                saves,
                notebook: notebook.to_owned(),
                retry_at_ms,
            },
        );
    }

    /// Drops what was kept for a notebook deleted with its files: its state must not come back,
    /// neither in the app's data nor in a folder made at that path. `is_it` is asked of each
    /// entry's notebook folder and of its store file (a notebook put aside under another
    /// spelling of its path — a link, another letter case on Windows — has the same file).
    pub(crate) fn forget_notebook(&mut self, is_it: impl Fn(&str) -> bool) {
        self.0
            .retain(|store_file, parked| !is_it(&parked.notebook) && !is_it(store_file));
    }

    /// Gives `store` the changes kept for its file, and the state of their saves (a fresh one
    /// when none were kept).
    pub(crate) fn unpark(&mut self, store: &mut LocalStore) -> DeviceStoreSaves {
        match self.0.remove(store.file_path()) {
            Some(parked) => {
                store.adopt_pending(parked.pending);
                parked.saves
            }
            None => DeviceStoreSaves::default(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Tries to write every kept store with a store of its own; what is written is let go.
    pub(crate) fn persist(
        &mut self,
        fs: &Arc<dyn VaultFs>,
        now_ms: u64,
        trigger: SaveTrigger,
    ) -> Vec<PersistOutcome> {
        let mut outcomes = Vec::new();
        let paths: Vec<String> = self.0.keys().cloned().collect();
        for path in paths {
            let Some(mut parked) = self.0.remove(&path) else {
                continue;
            };
            // A notebook whose folder is not there — moved away, or on a drive unplugged for a
            // while: nothing tells them apart — is waited for, and nothing is made for it.
            let notebook_there = fs.metadata(&parked.notebook).is_some_and(|m| m.is_dir());
            let waiting =
                trigger == SaveTrigger::Request && parked.retry_at_ms.is_some_and(|at| now_ms < at);
            if !notebook_there || waiting {
                self.0.insert(path, parked);
                continue;
            }
            let mut store = LocalStore::new(Arc::clone(fs), &path);
            store.adopt_pending(std::mem::take(&mut parked.pending));
            let out = parked
                .saves
                .persist(&mut store, now_ms, SaveTrigger::Forced);
            if out.failed.is_some() {
                parked.pending = store.take_pending();
                parked.retry_at_ms = Some(now_ms.saturating_add(PARKED_RETRY_MS));
                self.0.insert(path, parked);
            }
            outcomes.push(out);
        }
        outcomes
    }
}

/// The toast of a failed save.
pub(crate) fn failure_message(language: UiLanguage, error: &str) -> String {
    match language {
        UiLanguage::En => format!(
            "Could not save this device’s notebook data (flashcard progress, favorites, saved \
             queries). Trying again. {error}"
        ),
        UiLanguage::Pl => format!(
            "Nie udało się zapisać danych notesu na tym urządzeniu (postępy fiszek, ulubione, \
             zapisane zapytania). Ponowię próbę. {error}"
        ),
        UiLanguage::De => format!(
            "Die Daten des Notizbuchs auf diesem Gerät konnten nicht gespeichert werden \
             (Lernfortschritt, Favoriten, gespeicherte Abfragen). Neuer Versuch folgt. {error}"
        ),
    }
}

/// The toast of a save that succeeded after a failure was told.
pub(crate) fn recovered_message(language: UiLanguage) -> String {
    match language {
        UiLanguage::En => "This device’s notebook data is saved again.",
        UiLanguage::Pl => "Dane notesu na tym urządzeniu znów są zapisywane.",
        UiLanguage::De => "Die Daten des Notizbuchs auf diesem Gerät werden wieder gespeichert.",
    }
    .to_owned()
}

/// The toast of a store file that could not be read (set aside as `store.json.corrupt`).
pub(crate) fn warning_message(language: UiLanguage) -> String {
    match language {
        UiLanguage::En => {
            "Could not read this device’s notebook data. The file was set aside and the data \
             starts empty."
        }
        UiLanguage::Pl => {
            "Nie udało się odczytać danych notesu na tym urządzeniu. Plik odłożono na bok, dane \
             zaczynają się od nowa."
        }
        UiLanguage::De => {
            "Die Daten des Notizbuchs auf diesem Gerät konnten nicht gelesen werden. Die Datei \
             wurde beiseitegelegt, die Daten beginnen leer."
        }
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brulion_qtjson::Value;
    use brulion_vault::{MemFs, VaultFs};

    use super::*;

    const FILE: &str = "/stan/Zeszyt żółwia/store.json";

    fn store(fs: &MemFs) -> LocalStore {
        LocalStore::new(Arc::new(fs.clone()) as Arc<dyn VaultFs>, FILE)
    }

    #[test]
    fn a_change_is_written_and_no_change_writes_nothing() {
        let fs = MemFs::new();
        let mut s = store(&fs);
        let mut saves = DeviceStoreSaves::default();
        assert_eq!(
            saves.persist(&mut s, 0, SaveTrigger::Request),
            PersistOutcome::default()
        );
        assert!(fs.file(FILE).is_none(), "nothing pending, nothing written");

        s.set("shell/favorites/Żółw.md", Value::Bool(true));
        let out = saves.persist(&mut s, 1, SaveTrigger::Request);
        assert!(out.saved && out.failed.is_none(), "{out:?}");
        let written = fs.file(FILE).expect("the store file");
        assert!(String::from_utf8_lossy(&written).contains("Żółw.md"));

        // The same value again is no change.
        s.set("shell/favorites/Żółw.md", Value::Bool(true));
        assert!(!saves.persist(&mut s, 2, SaveTrigger::Request).saved);
    }

    #[test]
    fn a_failure_is_reported_once_retried_later_and_recovers() {
        let fs = MemFs::new();
        fs.mkdir_p("/stan");
        // A file where the notebook's folder would be: the folder cannot be made.
        fs.write_file("/stan/Zeszyt żółwia", b"zajete", None);
        let mut s = store(&fs);
        let mut saves = DeviceStoreSaves::default();
        s.set("shell/tasks/saved_queries", Value::from("[]"));

        let first = saves.persist(&mut s, 1_000, SaveTrigger::Request);
        assert!(!first.saved);
        assert!(first.failed.is_some());
        assert!(first.report_failure.is_some(), "the first failure is told");
        assert!(s.has_pending_changes(), "the change is kept");

        // Within the retry delay nothing is tried.
        s.set("shell/favorites/Łąka.md", Value::Bool(true));
        assert_eq!(
            saves.persist(&mut s, 2_000, SaveTrigger::Request),
            PersistOutcome::default()
        );

        // Later it is tried again, and not told again.
        let again = saves.persist(&mut s, 1_000 + RETRY_MS, SaveTrigger::Request);
        assert!(again.failed.is_some());
        assert_eq!(again.report_failure, None);

        // A forced save tries within the delay.
        assert!(
            saves
                .persist(&mut s, 1_001 + RETRY_MS, SaveTrigger::Forced)
                .failed
                .is_some()
        );

        // The disk is free again: the next try writes every change.
        fs.remove_file("/stan/Zeszyt żółwia");
        let ok = saves.persist(&mut s, 1_001 + 2 * RETRY_MS, SaveTrigger::Request);
        assert!(ok.saved && ok.recovered, "{ok:?}");
        let text = String::from_utf8(fs.file(FILE).expect("written")).expect("UTF-8");
        assert!(
            text.contains("saved_queries") && text.contains("Łąka.md"),
            "{text}"
        );

        // A new failure after a success is told again.
        fs.remove_file(FILE);
        fs.remove_dir_all("/stan/Zeszyt żółwia");
        fs.write_file("/stan/Zeszyt żółwia", b"zajete", None);
        s.set("shell/favorites/Żółw.md", Value::Bool(true));
        let later = saves.persist(&mut s, 1_001 + 3 * RETRY_MS, SaveTrigger::Request);
        assert!(later.report_failure.is_some(), "{later:?}");
    }

    /// Blocks the store's folder (a file in its place) or frees it.
    fn block(fs: &MemFs, blocked: bool) {
        if blocked {
            fs.remove_dir_all("/stan/Zeszyt żółwia");
            fs.mkdir_p("/stan");
            fs.write_file("/stan/Zeszyt żółwia", b"zajete", None);
        } else {
            fs.remove_file("/stan/Zeszyt żółwia");
        }
    }

    #[test]
    fn a_save_made_elsewhere_ends_the_failure_and_the_next_one_is_told_at_once() {
        let fs = MemFs::new();
        block(&fs, true);
        let mut s = store(&fs);
        let mut saves = DeviceStoreSaves::default();
        s.set("shell/favorites/Łąka.md", Value::Bool(true));
        assert!(
            saves
                .persist(&mut s, 1_000, SaveTrigger::Request)
                .report_failure
                .is_some()
        );
        // The disk is free and another caller's `flush()` writes the changes.
        block(&fs, false);
        assert!(s.flush());
        let seen = saves.persist(&mut s, 1_001, SaveTrigger::Request);
        assert!(seen.recovered && !seen.saved, "{seen:?}");
        // Full again within the retry delay: the save is tried and told.
        block(&fs, true);
        s.set("shell/favorites/Żółw.md", Value::Bool(true));
        let again = saves.persist(&mut s, 1_002, SaveTrigger::Request);
        assert!(again.failed.is_some(), "tried at once: {again:?}");
        assert!(again.report_failure.is_some(), "told again: {again:?}");
    }

    #[test]
    fn a_failure_answered_by_the_request_is_not_toasted_too() {
        let fs = MemFs::new();
        block(&fs, true);
        let mut s = store(&fs);
        let mut saves = DeviceStoreSaves::default();
        let before = s.key_snapshot("extensions/settings/fiszki");
        s.set("extensions/settings/fiszki", Value::Bool(true));
        let out = saves.persist(&mut s, 0, SaveTrigger::Answer);
        assert!(out.failed.is_some());
        assert_eq!(out.report_failure, None);
        // The refused setting is put back (the shell does): the end of the same request has
        // nothing to save and nothing to tell — no "saved again" for a failure nobody was told.
        s.restore_key(before);
        assert_eq!(
            saves.persist(&mut s, 1, SaveTrigger::Request),
            PersistOutcome::default()
        );
        // Another change failing later is told: the answer told no one of it.
        s.set("shell/favorites/Łąka.md", Value::Bool(true));
        assert!(
            saves
                .persist(&mut s, 2, SaveTrigger::Request)
                .report_failure
                .is_some()
        );
    }

    #[test]
    fn parked_changes_go_to_the_next_store_of_the_file_or_are_written_alone() {
        let fs = MemFs::new();
        let dynfs: Arc<dyn VaultFs> = Arc::new(fs.clone());
        block(&fs, true);
        let mut parked = ParkedStores::default();
        let mut s = store(&fs);
        let mut saves = DeviceStoreSaves::default();
        s.set("shell/favorites/Łąka.md", Value::Bool(true));
        s.remove("shell/favorites/Żółw.md");
        assert!(
            saves
                .persist(&mut s, 0, SaveTrigger::Forced)
                .failed
                .is_some()
        );
        fs.mkdir_p("/notatki");
        parked.park(&mut s, saves, "/notatki");
        assert!(!s.has_pending_changes(), "taken out of the old store");
        drop(s);

        // The same file opened again: the changes and the failure go on in it.
        let mut again = store(&fs);
        let mut saves = parked.unpark(&mut again);
        assert!(parked.is_empty());
        assert!(again.get("shell/favorites/Łąka.md").to_bool());
        let still = saves.persist(&mut again, 1, SaveTrigger::Forced);
        assert!(
            still.failed.is_some() && still.report_failure.is_none(),
            "{still:?}"
        );

        // Closed while failing: written alone once the disk is free, at the host's save.
        parked.park(&mut again, saves, "/notatki");
        drop(again);
        assert_eq!(
            parked.persist(&dynfs, 2, SaveTrigger::Request),
            Vec::new(),
            "within the retry delay"
        );
        let failed = parked.persist(&dynfs, 3, SaveTrigger::Forced);
        assert!(failed[0].failed.is_some());
        assert!(!parked.is_empty(), "kept");
        // Not read again a few seconds later: put aside, it waits longer.
        assert_eq!(
            parked.persist(&dynfs, 3 + RETRY_MS, SaveTrigger::Request),
            Vec::new()
        );
        assert_eq!(
            parked
                .persist(&dynfs, 3 + PARKED_RETRY_MS, SaveTrigger::Request)
                .len(),
            1
        );
        block(&fs, false);
        let done = parked.persist(&dynfs, 4, SaveTrigger::Forced);
        assert!(done[0].saved && done[0].recovered, "{done:?}");
        assert!(parked.is_empty());
        let text = String::from_utf8(fs.file(FILE).expect("written")).expect("UTF-8");
        assert!(text.contains("Łąka.md"), "{text}");
    }

    /// Failed, put aside, failed again there, and opened again.
    fn parked_after_two_failures(fs: &MemFs, notebook: &str) -> (ParkedStores, LocalStore) {
        let dynfs: Arc<dyn VaultFs> = Arc::new(fs.clone());
        block(fs, true);
        let mut parked = ParkedStores::default();
        let mut s = store(fs);
        let mut saves = DeviceStoreSaves::default();
        s.set("shell/favorites/Łąka.md", Value::Bool(true));
        assert!(
            saves
                .persist(&mut s, 0, SaveTrigger::Request)
                .failed
                .is_some()
        );
        parked.park(&mut s, saves, notebook);
        drop(s);
        assert!(
            parked.persist(&dynfs, 1, SaveTrigger::Forced)[0]
                .failed
                .is_some()
        );
        (parked, store(fs))
    }

    #[test]
    fn a_notebook_open_again_retries_after_the_usual_delay_not_the_put_aside_one() {
        let fs = MemFs::new();
        fs.mkdir_p("/notatki");
        let (mut parked, mut again) = parked_after_two_failures(&fs, "/notatki");
        let mut saves = parked.unpark(&mut again);
        let out = saves.persist(&mut again, 1 + RETRY_MS, SaveTrigger::Request);
        assert!(out.failed.is_some(), "tried after {RETRY_MS} ms: {out:?}");
    }

    #[test]
    fn a_notebook_at_the_root_is_written_and_one_is_forgotten_by_its_store_file() {
        // `/` (or `E:/`) is a folder that is there: not an empty path waited for for ever.
        let fs = MemFs::new();
        let dynfs: Arc<dyn VaultFs> = Arc::new(fs.clone());
        let (mut parked, _) = parked_after_two_failures(&fs, "/");
        block(&fs, false);
        let done = parked.persist(&dynfs, 2, SaveTrigger::Forced);
        assert!(done.first().is_some_and(|o| o.saved), "{done:?}");
        assert!(parked.is_empty());

        // Put aside under a link's path: forgotten by its store file all the same.
        fs.mkdir_p("/notatki/dowiązanie");
        let (mut parked, _) = parked_after_two_failures(&fs, "/notatki/dowiązanie");
        parked.forget_notebook(|path| path == "/notatki/prawdziwy");
        assert!(!parked.is_empty(), "another notebook's folder");
        parked.forget_notebook(|path| path == FILE);
        assert!(parked.is_empty());
    }

    /// On a real disk an empty path is no folder (`MemFs` takes it for the root): the root's
    /// slash is kept, or a notebook at `/` (or `E:/`) would be waited for for ever.
    #[test]
    fn a_notebook_at_the_root_of_a_real_disk_is_written() {
        let dir = std::env::temp_dir().join(format!(
            "brulion-device-store-{}-korzeń",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = format!("{}/store.json", dir.to_string_lossy().replace('\\', "/"));
        let fs: Arc<dyn VaultFs> = Arc::new(brulion_vault::StdFs::new());
        let mut s = LocalStore::new(Arc::clone(&fs), &file);
        s.set("shell/favorites/Łąka.md", Value::Bool(true));
        let mut parked = ParkedStores::default();
        let root = if cfg!(windows) { "C:/" } else { "/" };
        parked.park(&mut s, DeviceStoreSaves::default(), root);
        drop(s);
        let done = parked.persist(&fs, 0, SaveTrigger::Forced);
        let written = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(done.first().is_some_and(|o| o.saved), "{done:?}");
        assert!(written.contains("Łąka.md"), "{written}");
    }

    #[test]
    fn an_unreadable_file_is_a_warning() {
        let fs = MemFs::new();
        fs.mkdir_p("/stan/Zeszyt żółwia");
        fs.write_file(FILE, b"{ to nie jest JSON", None);
        let mut s = store(&fs);
        let out = DeviceStoreSaves::default().persist(&mut s, 0, SaveTrigger::Request);
        assert_eq!(out.warnings.len(), 1, "{out:?}");
        assert!(fs.file(&format!("{FILE}.corrupt")).is_some());
    }

    #[test]
    fn messages_name_the_error_in_every_language() {
        for language in [UiLanguage::En, UiLanguage::Pl, UiLanguage::De] {
            assert!(failure_message(language, "Dysk pełny").ends_with("Dysk pełny"));
            assert!(!warning_message(language).is_empty());
            assert!(!recovered_message(language).is_empty());
        }
    }
}
