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

use brulion_vault::LocalStore;

use crate::protocol::UiLanguage;

/// How long after a failed save the next request tries again (a forced save tries at once).
pub(crate) const RETRY_MS: u64 = 5_000;

/// The state of the saves of one open notebook's store.
#[derive(Debug, Default)]
pub(crate) struct DeviceStoreSaves {
    /// No try before this monotonic time (a save failed).
    retry_at_ms: Option<u64>,
    /// A failure was reported and no save has succeeded since.
    failing: bool,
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
    /// The store's warnings (a file that is not JSON, set aside).
    pub warnings: Vec<String>,
}

impl DeviceStoreSaves {
    /// Writes `store`'s pending changes, unless a failed save is still waiting for its retry
    /// (`force` tries anyway: the app goes to the background or ends, the notebook closes).
    pub(crate) fn persist(
        &mut self,
        store: &mut LocalStore,
        now_ms: u64,
        force: bool,
    ) -> PersistOutcome {
        let mut out = PersistOutcome {
            warnings: store.take_warnings(),
            ..PersistOutcome::default()
        };
        if !store.has_pending_changes() {
            return out;
        }
        if !force && self.retry_at_ms.is_some_and(|at| now_ms < at) {
            return out;
        }
        if store.flush() {
            // Nothing to write is no write: an in-memory store (no device state folder) clears
            // its changes here too.
            out.saved = store.is_persistent();
            self.retry_at_ms = None;
            self.failing = false;
        } else {
            let error = store
                .take_save_failures()
                .pop()
                .unwrap_or_else(|| store.error_string());
            self.retry_at_ms = Some(now_ms.saturating_add(RETRY_MS));
            if !self.failing {
                self.failing = true;
                out.report_failure = Some(error.clone());
            }
            out.failed = Some(error);
        }
        // The warnings of the save itself (the file became unreadable and was set aside).
        out.warnings.extend(store.take_warnings());
        out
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
        assert_eq!(saves.persist(&mut s, 0, false), PersistOutcome::default());
        assert!(fs.file(FILE).is_none(), "nothing pending, nothing written");

        s.set("shell/favorites/Żółw.md", Value::Bool(true));
        let out = saves.persist(&mut s, 1, false);
        assert!(out.saved && out.failed.is_none(), "{out:?}");
        let written = fs.file(FILE).expect("the store file");
        assert!(String::from_utf8_lossy(&written).contains("Żółw.md"));

        // The same value again is no change.
        s.set("shell/favorites/Żółw.md", Value::Bool(true));
        assert!(!saves.persist(&mut s, 2, false).saved);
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

        let first = saves.persist(&mut s, 1_000, false);
        assert!(!first.saved);
        assert!(first.failed.is_some());
        assert!(first.report_failure.is_some(), "the first failure is told");
        assert!(s.has_pending_changes(), "the change is kept");

        // Within the retry delay nothing is tried.
        s.set("shell/favorites/Łąka.md", Value::Bool(true));
        assert_eq!(
            saves.persist(&mut s, 2_000, false),
            PersistOutcome::default()
        );

        // Later it is tried again, and not told again.
        let again = saves.persist(&mut s, 1_000 + RETRY_MS, false);
        assert!(again.failed.is_some());
        assert_eq!(again.report_failure, None);

        // A forced save tries within the delay.
        assert!(
            saves
                .persist(&mut s, 1_001 + RETRY_MS, true)
                .failed
                .is_some()
        );

        // The disk is free again: the next try writes every change.
        fs.remove_file("/stan/Zeszyt żółwia");
        let ok = saves.persist(&mut s, 1_001 + 2 * RETRY_MS, false);
        assert!(ok.saved, "{ok:?}");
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
        let later = saves.persist(&mut s, 1_001 + 3 * RETRY_MS, false);
        assert!(later.report_failure.is_some(), "{later:?}");
    }

    #[test]
    fn an_unreadable_file_is_a_warning() {
        let fs = MemFs::new();
        fs.mkdir_p("/stan/Zeszyt żółwia");
        fs.write_file(FILE, b"{ to nie jest JSON", None);
        let mut s = store(&fs);
        let out = DeviceStoreSaves::default().persist(&mut s, 0, false);
        assert_eq!(out.warnings.len(), 1, "{out:?}");
        assert!(fs.file(&format!("{FILE}.corrupt")).is_some());
    }

    #[test]
    fn messages_name_the_error_in_every_language() {
        for language in [UiLanguage::En, UiLanguage::Pl, UiLanguage::De] {
            assert!(failure_message(language, "Dysk pełny").ends_with("Dysk pełny"));
            assert!(!warning_message(language).is_empty());
        }
    }
}
