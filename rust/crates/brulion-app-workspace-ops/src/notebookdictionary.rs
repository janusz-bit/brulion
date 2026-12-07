//! Personal spell-check dictionary (`src/app/shell/notebookdictionary.h/.cpp`): tracks the open
//! notebook's `.brulion/dictionary.txt` (synced between devices) or falls back to the device's
//! settings list (`spelling/words`) while no notebook is open.

use brulion_vault::config::{VAULT_DICTIONARY_PATH, parse_dictionary, serialize_dictionary};
use brulion_vault::{ChangeSource, Vault, VaultChange};

/// Host access to the device-level `spelling/words` list (`AppSettings`).
pub trait DictionarySettings {
    fn spelling_words(&self) -> Vec<String>;
    fn set_spelling_words(&mut self, words: &[String]);
}

/// Signals emitted by [`NotebookDictionary`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictionaryEvent {
    WordsChanged,
}

/// Personal dictionary synchronized with the open notebook (`brulion::shell::NotebookDictionary`).
#[derive(Debug, Clone, Default)]
pub struct NotebookDictionary {
    words: Vec<String>,
    events: Vec<DictionaryEvent>,
}

impl NotebookDictionary {
    /// Creates the dictionary and initializes it from the open vault (if any) or device settings.
    pub fn new(vault: Option<&mut Vault>, settings: &dyn DictionarySettings) -> Self {
        let mut dict = Self::default();
        dict.on_notebook_opened_or_closed(vault, settings);
        dict.events.clear();
        dict
    }

    /// Sorted by UTF-16 code unit, no duplicates.
    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// Writes the user's edited list to `.brulion/dictionary.txt` when a notebook is open, or to
    /// device settings otherwise.
    pub fn set_words(
        &mut self,
        vault: Option<&mut Vault>,
        settings: &mut dyn DictionarySettings,
        words: &[String],
    ) {
        let Some(vault) = vault.filter(|v| v.is_open()) else {
            settings.set_spelling_words(words);
            self.take(device_words(settings));
            return;
        };
        let clean = parse_dictionary(&words.join("\n"));
        if clean == self.words {
            return;
        }
        vault.write_text(
            VAULT_DICTIONARY_PATH,
            &serialize_dictionary(&clean),
            ChangeSource::User,
        );
        self.take(clean);
    }

    /// Called when the open notebook opens or closes (`Workspace::openChanged`).
    pub fn on_notebook_opened_or_closed(
        &mut self,
        vault: Option<&mut Vault>,
        settings: &dyn DictionarySettings,
    ) {
        let Some(vault) = vault.filter(|v| v.is_open()) else {
            self.take(device_words(settings));
            return;
        };
        if !vault.exists(VAULT_DICTIONARY_PATH) {
            // A notebook's first dictionary starts from the device's list, written immediately so
            // other devices receive it too.
            let seed = device_words(settings);
            if !seed.is_empty() {
                vault.write_text(
                    VAULT_DICTIONARY_PATH,
                    &serialize_dictionary(&seed),
                    ChangeSource::User,
                );
            }
            self.take(seed);
            return;
        }
        self.read_notebook(vault);
    }

    /// Called when the device's `spelling/words` setting changed externally
    /// (`AppSettings::spellingWordsChanged`).
    pub fn on_device_words_changed(&mut self, vault_open: bool, settings: &dyn DictionarySettings) {
        if !vault_open {
            self.take(device_words(settings));
        }
    }

    /// Called when the vault reports file changes (`Vault::changed`).
    pub fn on_vault_changed(&mut self, vault: Option<&mut Vault>, changes: &[VaultChange]) {
        let touched = changes
            .iter()
            .any(|c| c.path == VAULT_DICTIONARY_PATH || c.old_path == VAULT_DICTIONARY_PATH);
        if touched && let Some(vault) = vault.filter(|v| v.is_open()) {
            self.read_notebook(vault);
        }
    }

    /// Drains pending events since the last call.
    pub fn take_events(&mut self) -> Vec<DictionaryEvent> {
        std::mem::take(&mut self.events)
    }

    fn read_notebook(&mut self, vault: &mut Vault) {
        if !vault.exists(VAULT_DICTIONARY_PATH) {
            self.take(Vec::new());
            return;
        }
        // A failed read is not treated as an empty dictionary (the next addition would drop words).
        if let Some(text) = vault.read_text(VAULT_DICTIONARY_PATH) {
            self.take(parse_dictionary(&text));
        }
    }

    fn take(&mut self, words: Vec<String>) {
        if words == self.words {
            return;
        }
        self.words = words;
        self.events.push(DictionaryEvent::WordsChanged);
    }
}

fn device_words(settings: &dyn DictionarySettings) -> Vec<String> {
    parse_dictionary(&settings.spelling_words().join("\n"))
}
