//! Milestone 6A editor services backed by `brulion-spell`, `brulion-writing`, and
//! `brulion-app-editor`:
//! - Spellchecking backed by real Hunspell `.aff`/`.dic` dictionaries (`brulion-spell` /
//!   `spellbook`) & per-notebook personal dictionary persisted in `.brulion/dictionary.txt`
//! - Writing assistant presets and word-by-word diff (`brulion-writing`)
//! - Smart input rules evaluation (`brulion-app-editor::inputrules`)
//! - Cross-vault block reference (`((`) and heading/alias (`[[Page#Heading]]`) lookups

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use brulion_app_editor::inputrules::{InputRule, input_rule_hit, source_input_rule_protected};
use brulion_index::VaultIndex;
use brulion_markdown::{BlockDocument, BlockKind};
use brulion_spell::{
    HunspellBackend, HunspellDictionary, SpellBackend, SpellChecker, SpellDictionary, WordList,
    find_dictionaries, find_words, normalized_word, primary_language, resolve_languages,
};
use brulion_vault::{ChangeSource, Vault};
use brulion_writing::{
    ChangeKind, Input, MAX_ANSWER, MAX_CONTEXT, MAX_TEXT, action_from, clean,
    diff as writing_word_diff, instruction_for, preset_instruction, presets, problem, replacement,
    request,
};

use crate::protocol::{
    EditorBlockRefDto, EditorBlocksParams, EditorBlocksResult, EditorHeadingRefDto,
    EditorHeadingsParams, EditorHeadingsResult, EditorInputRuleParams, EditorInputRuleResult,
    RpcError, SpellCheckBatchParams, SpellCheckBatchResult, SpellCheckParams, SpellCheckResult,
    SpellConfigResult, SpellDictionaryStatusDto, SpellMarkDto, SpellSetConfigParams,
    SpellSuggestParams, SpellSuggestResult, UiLanguage, WritingDiffChangeDto, WritingDiffParams,
    WritingDiffResult, WritingFinishResult, WritingPresetDto, WritingPresetsResult,
    WritingRequestResult, WritingRunParams,
};
use crate::utf16::{byte_to_utf16_offset, utf16_to_byte_offset};

const DICTIONARY_REL_PATH: &str = ".brulion/dictionary.txt";
const SUPPORTED_UI_SPELL_LANGUAGES: &[&str] = &["en", "pl", "de"];
/// Maximum number of texts accepted in a single `spell.checkBatch` RPC.
pub const MAX_SPELL_CHECK_BATCH_ITEMS: usize = 256;
/// Maximum total UTF-8 bytes accepted across all texts in a single `spell.checkBatch` RPC.
pub const MAX_SPELL_CHECK_BATCH_BYTES: usize = 512 * 1024;
/// Corrections `spell.suggest` gives for one word (the popover shows them as 1–5).
const MAX_SUGGESTIONS: usize = 5;
/// Words whose corrections are remembered (per word and languages); the oldest go first.
const SUGGESTION_CACHE_CAPACITY: usize = 256;
/// A longer "word" gets no corrections (Hunspell skips such words too: `brulion-spell`'s limit is
/// 100 characters); it also bounds what one request can make the dictionaries work through.
const MAX_SUGGEST_WORD_CHARS: usize = 100;

#[derive(Debug, Clone)]
enum DictionarySlot {
    /// Discovered `.aff`/`.dic` pair on disk, compiled lazily on first check.
    OnDisk(SpellDictionary),
    /// Compiled Hunspell dictionary ready for immediate checking and suggestions.
    /// `source` retains the on-disk metadata so the compiled dictionary can revert to
    /// [`Self::OnDisk`] when disabled, switched away from, or released while idle.
    /// `None` when injected directly via [`SpellState::insert_dictionary`].
    Loaded {
        source: Option<SpellDictionary>,
        dict: Arc<HunspellDictionary>,
    },
    /// Failed to read or parse — avoid retrying on every keystroke.
    Failed,
}

impl DictionarySlot {
    fn is_available(&self) -> bool {
        matches!(self, Self::OnDisk(_) | Self::Loaded { .. })
    }

    #[cfg(test)]
    fn is_loaded(&self) -> bool {
        matches!(self, Self::Loaded { .. })
    }

    fn dictionary_name(&self) -> Option<&str> {
        match self {
            Self::OnDisk(dict) => Some(dict.name.as_str()),
            Self::Loaded { dict, .. } => Some(dict.name()),
            Self::Failed => None,
        }
    }

    /// Reverts a disk-backed compiled dictionary back to [`Self::OnDisk`], returning `true` when
    /// memory was released. Injected dictionaries (`source: None`) stay loaded.
    fn evict_to_disk(&mut self) -> bool {
        let should_evict = matches!(
            self,
            Self::Loaded {
                source: Some(_),
                ..
            }
        );
        if !should_evict {
            return false;
        }
        let Self::Loaded {
            source: Some(meta), ..
        } = std::mem::replace(self, Self::Failed)
        else {
            unreachable!("checked above");
        };
        *self = Self::OnDisk(meta);
        true
    }
}

fn ui_language_tag(ui_language: UiLanguage) -> &'static str {
    match ui_language {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

fn default_languages_for_ui(ui_language: UiLanguage) -> Vec<String> {
    resolve_languages(
        "",
        ui_language_tag(ui_language),
        "en",
        SUPPORTED_UI_SPELL_LANGUAGES,
    )
}

fn clean_language_tag(raw: &str) -> Option<String> {
    let tag = primary_language(raw.trim());
    if !tag.is_empty() {
        return Some(tag);
    }
    let lowered = raw.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        None
    } else {
        Some(lowered)
    }
}

/// Pure-Rust spellcheck state kept per `AppShell`.
///
/// Only reports spelling marks for languages that have a real Hunspell dictionary loaded.
/// Without a real dictionary for any configured language, `enabled` defaults to `false` so
/// the WebView/browser's native spell checker handles underlining instead.
#[derive(Debug, Clone)]
pub struct SpellState {
    enabled_override: Option<bool>,
    languages: Vec<String>,
    languages_explicit: bool,
    dictionary: Vec<String>,
    ignored: Vec<String>,
    real_dictionaries: BTreeMap<String, DictionarySlot>,
    /// Corrections already computed by `spell.suggest`, valid for [`Self::generation`].
    suggestions: SuggestionCache,
    /// Bumped whenever the dictionaries, the languages or the word lists change: a correction
    /// computed before is not remembered after (see [`SpellSuggestJob`]).
    generation: u64,
    /// The personal dictionary and the notebook's titles and tags as one normalised list, for
    /// the index state and [`Self::generation`] it was built from.
    personal: Option<PersonalWords>,
    /// Number of times [`Self::personal_words`] rebuilt the vocabulary list (for unit tests).
    #[cfg(test)]
    personal_builds: usize,
}

/// The words `spell.check` takes as right besides the dictionaries' — the personal dictionary
/// and the notebook's page titles and tags ([`notebook_vocabulary`]) —, normalised once per
/// state of the index and of the word lists. `spell.check` runs once per visible block; for a
/// notebook of 5,000 notes (50,000 words) building the list took 60 ms a call in a debug build.
#[derive(Debug, Clone)]
struct PersonalWords {
    index_serial: u64,
    index_version: i64,
    generation: u64,
    list: WordList,
}

/// A small least-recently-used map of `(word, languages)` → corrections.
#[derive(Debug, Clone, Default)]
struct SuggestionCache {
    entries: VecDeque<(SuggestKey, Vec<String>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SuggestKey {
    word: String,
    languages: Vec<String>,
}

impl SuggestionCache {
    fn get(&mut self, key: &SuggestKey) -> Option<Vec<String>> {
        let at = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(at)?;
        let found = entry.1.clone();
        self.entries.push_back(entry);
        Some(found)
    }

    fn insert(&mut self, key: SuggestKey, suggestions: Vec<String>) {
        if let Some(at) = self.entries.iter().position(|(k, _)| k == &key) {
            self.entries.remove(at);
        }
        self.entries.push_back((key, suggestions));
        while self.entries.len() > SUGGESTION_CACHE_CAPACITY {
            self.entries.pop_front();
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.entries.shrink_to_fit();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// What `spell.suggest` does next: answer at once (a remembered word, nothing to look up), or
/// compute the corrections with [`SpellSuggestJob::run`] — which needs no shell state, so a host
/// may run it without holding the shell (`src-tauri` does) — and hand them back with
/// [`crate::AppShell::finish_spell_suggest`].
#[derive(Debug)]
pub enum SpellSuggestPlan {
    Ready(SpellSuggestResult),
    Compute(SpellSuggestJob),
}

/// The corrections of one word, to be computed: the word and the dictionaries of its languages.
#[derive(Debug, Clone)]
pub struct SpellSuggestJob {
    key: SuggestKey,
    generation: u64,
    dictionaries: Vec<Arc<HunspellDictionary>>,
}

impl SpellSuggestJob {
    /// The word the corrections are for.
    pub fn word(&self) -> &str {
        &self.key.word
    }

    /// Computes up to five corrections (Hunspell's suggestion search: the slow part, about
    /// 150 ms a word in a release build). Touches no shell state.
    pub fn run(&self) -> Vec<String> {
        let backends: Vec<Box<dyn SpellBackend>> = self
            .dictionaries
            .iter()
            .map(|dict| Box::new(HunspellBackend::new(Arc::clone(dict))) as Box<dyn SpellBackend>)
            .collect();
        let mut checker = SpellChecker::new();
        checker.set_backends(backends);
        checker.suggestions(&self.key.word, MAX_SUGGESTIONS)
    }
}

impl Default for SpellState {
    fn default() -> Self {
        Self {
            enabled_override: None,
            languages: SUPPORTED_UI_SPELL_LANGUAGES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            languages_explicit: false,
            dictionary: Vec::new(),
            ignored: Vec::new(),
            real_dictionaries: BTreeMap::new(),
            suggestions: SuggestionCache::default(),
            generation: 0,
            personal: None,
            #[cfg(test)]
            personal_builds: 0,
        }
    }
}

impl SpellState {
    /// Builds spellcheck state by discovering Hunspell `.aff`/`.dic` files in `dictionary_dirs`
    /// and applying any persisted explicit user preferences.
    pub fn from_config(
        dictionary_dirs: &[PathBuf],
        ui_language: UiLanguage,
        explicit_enabled: Option<bool>,
        explicit_languages: Option<Vec<String>>,
    ) -> Self {
        let mut state = Self {
            enabled_override: explicit_enabled,
            languages: default_languages_for_ui(ui_language),
            languages_explicit: false,
            dictionary: Vec::new(),
            ignored: Vec::new(),
            real_dictionaries: BTreeMap::new(),
            suggestions: SuggestionCache::default(),
            generation: 0,
            personal: None,
            #[cfg(test)]
            personal_builds: 0,
        };

        for dict in find_dictionaries(dictionary_dirs) {
            state
                .real_dictionaries
                .insert(dict.language.clone(), DictionarySlot::OnDisk(dict));
        }

        if let Some(langs) = explicit_languages {
            let cleaned = state.sanitize_languages(&langs);
            if !cleaned.is_empty() {
                state.languages = cleaned;
                state.languages_explicit = true;
            }
        }

        state
    }

    /// Registers a pre-compiled Hunspell dictionary for its primary language (useful in tests and
    /// host adapters that supply dictionaries directly).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn insert_dictionary(&mut self, dict: Arc<HunspellDictionary>) {
        self.real_dictionaries.insert(
            dict.language().to_owned(),
            DictionarySlot::Loaded { source: None, dict },
        );
        self.forget_suggestions();
    }

    /// Reverts all disk-backed compiled Hunspell dictionaries back to [`DictionarySlot::OnDisk`],
    /// clears cached suggestions, and drops the cached notebook vocabulary list.
    ///
    /// Availability (`has_dictionary`) stays `true` so the next check transparently recompiles
    /// the dictionary from disk. Injected test dictionaries (`source: None`) stay loaded.
    /// Returns the number of compiled dictionaries unloaded.
    pub fn release_memory(&mut self) -> usize {
        let mut unloaded = 0;
        for slot in self.real_dictionaries.values_mut() {
            if slot.evict_to_disk() {
                unloaded += 1;
            }
        }
        self.suggestions.clear();
        self.personal = None;
        unloaded
    }

    /// Reverts disk-backed compiled dictionaries that are no longer needed (either because spell
    /// checking is disabled or because their language is not in `self.languages`).
    fn evict_unused_dictionaries(&mut self) -> usize {
        let enabled = self.is_enabled();
        let active: HashSet<String> = if enabled {
            self.languages
                .iter()
                .filter_map(|lang| clean_language_tag(lang))
                .collect()
        } else {
            HashSet::new()
        };
        let mut unloaded = 0;
        for (lang, slot) in &mut self.real_dictionaries {
            if (!enabled || !active.contains(lang)) && slot.evict_to_disk() {
                unloaded += 1;
            }
        }
        if !enabled {
            self.personal = None;
        }
        unloaded
    }

    #[cfg(test)]
    fn is_dictionary_loaded(&self, lang: &str) -> bool {
        clean_language_tag(lang)
            .and_then(|tag| self.real_dictionaries.get(&tag))
            .is_some_and(DictionarySlot::is_loaded)
    }

    /// Drops the remembered corrections: the dictionaries, the languages or the word lists
    /// changed. A [`SpellSuggestJob`] planned before is not remembered when it finishes.
    fn forget_suggestions(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.suggestions.clear();
    }

    /// Persisted explicit user toggle (`None` when the user has not explicitly overridden it).
    pub fn explicit_enabled(&self) -> Option<bool> {
        self.enabled_override
    }

    /// Persisted explicit user language list (`None` when following the UI language default).
    pub fn explicit_languages(&self) -> Option<Vec<String>> {
        self.languages_explicit.then(|| self.languages.clone())
    }

    /// Restores explicit user preferences (e.g. from a persisted browser snapshot).
    pub fn restore_preferences(&mut self, enabled: Option<bool>, languages: Option<Vec<String>>) {
        self.forget_suggestions();
        self.enabled_override = enabled;
        if let Some(langs) = languages {
            let cleaned = self.sanitize_languages(&langs);
            if !cleaned.is_empty() {
                self.languages = cleaned;
                self.languages_explicit = true;
            }
        }
        self.evict_unused_dictionaries();
    }

    /// Updates default languages when the UI language changes and the user did not set an explicit
    /// spelling language list.
    pub fn sync_ui_language(&mut self, ui_language: UiLanguage) {
        if !self.languages_explicit {
            self.languages = default_languages_for_ui(ui_language);
            self.forget_suggestions();
            self.evict_unused_dictionaries();
        }
    }

    /// Returns `true` when a real Hunspell dictionary is available for `lang`.
    pub fn has_dictionary(&self, lang: &str) -> bool {
        let Some(tag) = clean_language_tag(lang) else {
            return false;
        };
        self.real_dictionaries
            .get(&tag)
            .is_some_and(DictionarySlot::is_available)
    }

    /// Returns `true` when at least one language in `langs` has a real dictionary available.
    pub fn has_any_dictionary_for(&self, langs: &[String]) -> bool {
        langs.iter().any(|l| self.has_dictionary(l))
    }

    /// Effective enabled state: explicit user choice if set, otherwise:
    /// - when the user explicitly configured spelling languages (`languages_explicit`), `true` if
    ///   any chosen language has a real dictionary available;
    /// - when following the UI language default (`!languages_explicit`), `true` only when the
    ///   primary UI language (`languages.first()`) has a real dictionary available, not merely
    ///   because the fallback `"en"` dictionary exists on disk.
    pub fn is_enabled(&self) -> bool {
        self.enabled_override.unwrap_or_else(|| {
            if self.languages_explicit {
                self.has_any_dictionary_for(&self.languages)
            } else {
                self.languages
                    .first()
                    .is_some_and(|primary| self.has_dictionary(primary))
            }
        })
    }

    fn sanitize_languages(&self, langs: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for raw in langs {
            let Some(tag) = clean_language_tag(raw) else {
                continue;
            };
            let allowed = SUPPORTED_UI_SPELL_LANGUAGES.contains(&tag.as_str())
                || self
                    .real_dictionaries
                    .get(&tag)
                    .is_some_and(DictionarySlot::is_available);
            if allowed && !out.contains(&tag) {
                out.push(tag);
            }
        }
        out
    }

    fn ensure_loaded_dictionary(&mut self, lang: &str) -> Option<Arc<HunspellDictionary>> {
        let tag = clean_language_tag(lang)?;
        let slot = self.real_dictionaries.get(&tag)?;
        match slot {
            DictionarySlot::Loaded { dict, .. } => Some(Arc::clone(dict)),
            DictionarySlot::Failed => None,
            DictionarySlot::OnDisk(meta) => {
                let meta = meta.clone();
                match HunspellDictionary::from_paths(
                    &meta.language,
                    &meta.name,
                    &meta.aff_path,
                    &meta.dic_path,
                ) {
                    Ok(compiled) => {
                        let shared = Arc::new(compiled);
                        self.real_dictionaries.insert(
                            tag,
                            DictionarySlot::Loaded {
                                source: Some(meta),
                                dict: Arc::clone(&shared),
                            },
                        );
                        Some(shared)
                    }
                    Err(err) => {
                        // Once per dictionary (the slot remembers it): why a language that has a
                        // dictionary on disk underlines nothing.
                        log::warn!(
                            "spell: the {} dictionary {} did not load ({}, {}): {err}",
                            meta.language,
                            meta.name,
                            meta.aff_path.display(),
                            meta.dic_path.display()
                        );
                        self.real_dictionaries.insert(tag, DictionarySlot::Failed);
                        None
                    }
                }
            }
        }
    }

    pub fn load_from_vault(&mut self, vault: &mut Vault, ui_language: UiLanguage) {
        self.forget_suggestions();
        self.personal = None;
        if !self.languages_explicit {
            self.languages = default_languages_for_ui(ui_language);
        }
        self.ignored.clear();
        self.dictionary = read_dictionary(vault).unwrap_or_default();
    }

    /// Drops the words of the notebook that was closed: its personal dictionary, the session's
    /// ignored words, its titles and tags, and the corrections remembered so far.
    pub fn on_vault_closed(&mut self) {
        self.forget_suggestions();
        self.personal = None;
        self.ignored.clear();
        self.dictionary.clear();
    }

    /// Drops cached notebook vocabulary, remembered suggestions, and session-ignored words when
    /// App Lock or encrypted-note lock engages so words from encrypted notes never linger across
    /// a lock boundary.
    pub fn on_secrets_locked(&mut self) {
        self.forget_suggestions();
        self.personal = None;
        self.ignored.clear();
    }

    /// Reads the personal dictionary (`.brulion/dictionary.txt`) of the open notebook again,
    /// keeping the languages and the session's ignored words: after a backup is restored or
    /// another program (a sync, an editor) changed the file. Returns whether the words changed.
    /// A file that is there but cannot be read keeps the words known so far.
    pub fn reload_dictionary(&mut self, vault: &mut Vault) -> bool {
        let Some(words) = read_dictionary(vault) else {
            return false;
        };
        if words == self.dictionary {
            return false;
        }
        self.dictionary = words;
        self.forget_suggestions();
        true
    }

    pub fn add_word(
        &mut self,
        vault: &mut Vault,
        raw_word: &str,
    ) -> Result<SpellConfigResult, RpcError> {
        let word = normalized_word(raw_word.trim());
        if word.is_empty() {
            return Err(RpcError::invalid_params("Word must not be empty"));
        }
        // The file is the dictionary: words another program put there since it was last read (a
        // sync, a restored backup, an editor) stay, words it took out stay out.
        self.reload_dictionary(vault);
        self.forget_suggestions();
        if !self.dictionary.iter().any(|w| w == &word) {
            self.dictionary.push(word);
            self.dictionary.sort();
        }
        if !vault.write_text(
            DICTIONARY_REL_PATH,
            &dictionary_body(&self.dictionary),
            ChangeSource::User,
        ) {
            return Err(RpcError::internal(format!(
                "Failed to save dictionary: {}",
                vault.error_string()
            )));
        }
        Ok(self.config_snapshot())
    }

    pub fn ignore_word(&mut self, raw_word: &str) -> Result<SpellConfigResult, RpcError> {
        let word = normalized_word(raw_word.trim());
        if word.is_empty() {
            return Err(RpcError::invalid_params("Word must not be empty"));
        }
        if !self.ignored.iter().any(|w| w == &word) {
            self.ignored.push(word);
        }
        self.forget_suggestions();
        Ok(self.config_snapshot())
    }

    pub fn set_config(
        &mut self,
        params: &SpellSetConfigParams,
        vault: Option<&mut Vault>,
    ) -> Result<SpellConfigResult, RpcError> {
        self.forget_suggestions();
        if let Some(enabled) = params.enabled {
            self.enabled_override = Some(enabled);
        }
        if let Some(langs) = &params.languages {
            let cleaned = self.sanitize_languages(langs);
            if !cleaned.is_empty() {
                self.languages = cleaned;
                self.languages_explicit = true;
            }
        }
        if let Some(words) = &params.dictionary_words {
            let mut next = Vec::new();
            for raw in words {
                let w = normalized_word(raw.trim());
                if !w.is_empty() && !next.iter().any(|x| x == &w) {
                    next.push(w);
                }
            }
            next.sort();
            if let Some(vault) = vault {
                // The list is an edit of the words this state knew: the words it adds or takes
                // out are applied to the file as it is now, so words another program added to
                // the file meanwhile (a sync, a restored backup) are not lost.
                let known = std::mem::take(&mut self.dictionary);
                let on_disk = read_dictionary(vault).unwrap_or_else(|| known.clone());
                let mut merged: Vec<String> = on_disk
                    .into_iter()
                    .filter(|w| next.contains(w) || !known.contains(w))
                    .collect();
                for w in next {
                    if !merged.contains(&w) {
                        merged.push(w);
                    }
                }
                merged.sort();
                self.dictionary = merged;
                if !vault.write_text(
                    DICTIONARY_REL_PATH,
                    &dictionary_body(&self.dictionary),
                    ChangeSource::User,
                ) {
                    return Err(RpcError::internal(format!(
                        "Failed to save dictionary: {}",
                        vault.error_string()
                    )));
                }
            } else {
                self.dictionary = next;
            }
        }
        self.evict_unused_dictionaries();
        Ok(self.config_snapshot())
    }

    pub fn config_snapshot(&self) -> SpellConfigResult {
        let mut reported_langs: Vec<String> = SUPPORTED_UI_SPELL_LANGUAGES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        for (lang, slot) in &self.real_dictionaries {
            if slot.is_available() && !reported_langs.contains(lang) {
                reported_langs.push(lang.clone());
            }
        }

        let dictionaries: Vec<SpellDictionaryStatusDto> = reported_langs
            .into_iter()
            .map(|language| {
                let slot = self.real_dictionaries.get(&language);
                let available = slot.is_some_and(DictionarySlot::is_available);
                let dictionary_name = slot
                    .filter(|s| s.is_available())
                    .and_then(DictionarySlot::dictionary_name)
                    .map(str::to_owned);
                SpellDictionaryStatusDto {
                    language,
                    available,
                    dictionary_name,
                }
            })
            .collect();

        let available = dictionaries.iter().any(|d| d.available);

        SpellConfigResult {
            enabled: self.is_enabled(),
            languages: self.languages.clone(),
            dictionary_words: self.dictionary.clone(),
            available,
            dictionaries,
        }
    }

    /// The languages a request names (cleaned, without repeats), or the spelling languages.
    fn request_languages(&self, requested: Option<&Vec<String>>) -> Vec<String> {
        match requested {
            Some(list) if !list.is_empty() => {
                let mut out = Vec::new();
                for raw in list {
                    if let Some(tag) = clean_language_tag(raw)
                        && !out.contains(&tag)
                    {
                        out.push(tag);
                    }
                }
                out
            }
            _ => self.languages.clone(),
        }
    }

    /// The compiled dictionaries of `langs` that are there, in order.
    fn loaded_dictionaries(&mut self, langs: &[String]) -> Vec<Arc<HunspellDictionary>> {
        langs
            .iter()
            .filter_map(|lang| self.ensure_loaded_dictionary(lang))
            .collect()
    }

    /// The personal dictionary and the notebook's titles and tags as one normalised list, built
    /// again only when the index or the word lists changed since.
    fn personal_words(&mut self, index: &VaultIndex) -> WordList {
        if let Some(cached) = &self.personal
            && cached.index_serial == index.serial()
            && cached.index_version == index.version()
            && cached.generation == self.generation
        {
            return cached.list.clone();
        }
        let vocabulary = notebook_vocabulary(index);
        let words: Vec<&str> = self
            .dictionary
            .iter()
            .chain(&vocabulary)
            .map(String::as_str)
            .collect();
        let list = WordList::new(&words);
        #[cfg(test)]
        {
            self.personal_builds += 1;
        }
        self.personal = Some(PersonalWords {
            index_serial: index.serial(),
            index_version: index.version(),
            generation: self.generation,
            list: list.clone(),
        });
        list
    }

    /// Builds one [`SpellChecker`] backed by `langs`, cached [`Self::personal_words`], and
    /// session-ignored words, returning `None` when no real Hunspell dictionary is available.
    fn build_checker(&mut self, langs: &[String], index: &VaultIndex) -> Option<SpellChecker> {
        let backends: Vec<Box<dyn SpellBackend>> = self
            .loaded_dictionaries(langs)
            .into_iter()
            .map(|dict| Box::new(HunspellBackend::new(dict)) as Box<dyn SpellBackend>)
            .collect();

        if backends.is_empty() {
            return None;
        }

        let mut checker = SpellChecker::new();
        checker.set_backends(backends);
        // Treat vault page titles and tags as known notebook vocabulary in addition to personal words.
        checker.set_personal_list(self.personal_words(index));
        let ignored_refs: Vec<&str> = self.ignored.iter().map(String::as_str).collect();
        checker.set_ignored_words(&ignored_refs);
        Some(checker)
    }

    /// Check `params.text` using real Hunspell dictionaries (via `brulion_spell::SpellChecker`),
    /// vault vocabulary, personal dictionary (`.brulion/dictionary.txt`), and ignore list.
    ///
    /// Never marks words as misspelled without a real dictionary loaded for at least one requested
    /// language. Only looks words up (each distinct word once); their corrections are
    /// `spell.suggest`'s ([`Self::plan_suggest`]).
    pub fn check_text(
        &mut self,
        params: &SpellCheckParams,
        index: &VaultIndex,
    ) -> SpellCheckResult {
        let langs = self.request_languages(params.languages.as_ref());

        let enabled = self.is_enabled();
        if !enabled || params.text.trim().is_empty() {
            return SpellCheckResult {
                enabled,
                languages: langs,
                marks: Vec::new(),
                dictionary_words: self.dictionary.clone(),
            };
        }

        let Some(mut checker) = self.build_checker(&langs, index) else {
            // Without any real dictionary loaded for the requested languages, report zero marks.
            return SpellCheckResult {
                enabled,
                languages: langs,
                marks: Vec::new(),
                dictionary_words: self.dictionary.clone(),
            };
        };

        SpellCheckResult {
            enabled,
            languages: langs,
            marks: misspelling_marks(&params.text, &mut checker),
            dictionary_words: self.dictionary.clone(),
        }
    }

    /// Check a batch of texts in one call, constructing one [`SpellChecker`] and sharing
    /// per-word lookup verdicts across all items in the batch.
    pub fn check_batch(
        &mut self,
        params: &SpellCheckBatchParams,
        index: &VaultIndex,
    ) -> Result<SpellCheckBatchResult, RpcError> {
        if params.texts.len() > MAX_SPELL_CHECK_BATCH_ITEMS {
            return Err(RpcError::invalid_params(format!(
                "Spellcheck batch exceeds maximum of {MAX_SPELL_CHECK_BATCH_ITEMS} texts"
            )));
        }
        let total_bytes = params
            .texts
            .iter()
            .try_fold(0usize, |acc, text| acc.checked_add(text.len()))
            .unwrap_or(usize::MAX);
        if total_bytes > MAX_SPELL_CHECK_BATCH_BYTES {
            return Err(RpcError::invalid_params(format!(
                "Spellcheck batch exceeds maximum size of {MAX_SPELL_CHECK_BATCH_BYTES} bytes"
            )));
        }

        let langs = self.request_languages(params.languages.as_ref());
        let enabled = self.is_enabled();
        if !enabled || params.texts.is_empty() || params.texts.iter().all(|t| t.trim().is_empty()) {
            return Ok(SpellCheckBatchResult {
                enabled,
                languages: langs,
                results: vec![Vec::new(); params.texts.len()],
                dictionary_words: self.dictionary.clone(),
            });
        }

        let Some(mut checker) = self.build_checker(&langs, index) else {
            return Ok(SpellCheckBatchResult {
                enabled,
                languages: langs,
                results: vec![Vec::new(); params.texts.len()],
                dictionary_words: self.dictionary.clone(),
            });
        };

        let mut verdicts: HashMap<&str, bool> = HashMap::new();
        let results = params
            .texts
            .iter()
            .map(|text| {
                if text.trim().is_empty() {
                    Vec::new()
                } else {
                    misspelling_marks_with_verdicts(text, &mut checker, &mut verdicts)
                }
            })
            .collect();

        Ok(SpellCheckBatchResult {
            enabled,
            languages: langs,
            results,
            dictionary_words: self.dictionary.clone(),
        })
    }

    /// Plans `spell.suggest`: a remembered answer, an empty one (spell checking off, no word worth
    /// correcting, no dictionary for the languages), or a [`SpellSuggestJob`] to run.
    pub fn plan_suggest(
        &mut self,
        params: &SpellSuggestParams,
    ) -> Result<SpellSuggestPlan, RpcError> {
        let word = params.word.trim();
        if word.is_empty() {
            return Err(RpcError::invalid_params("Word must not be empty"));
        }
        let none = || {
            Ok(SpellSuggestPlan::Ready(SpellSuggestResult {
                word: word.to_owned(),
                suggestions: Vec::new(),
            }))
        };
        if !self.is_enabled() || word.chars().count() > MAX_SUGGEST_WORD_CHARS {
            return none();
        }
        let languages = self.request_languages(params.languages.as_ref());
        let key = SuggestKey {
            word: word.to_owned(),
            languages,
        };
        if let Some(suggestions) = self.suggestions.get(&key) {
            return Ok(SpellSuggestPlan::Ready(SpellSuggestResult {
                word: key.word,
                suggestions,
            }));
        }
        let dictionaries = self.loaded_dictionaries(&key.languages);
        if dictionaries.is_empty() {
            return none();
        }
        Ok(SpellSuggestPlan::Compute(SpellSuggestJob {
            key,
            generation: self.generation,
            dictionaries,
        }))
    }

    /// Takes the corrections a [`SpellSuggestJob`] computed: remembered unless the dictionaries,
    /// languages or word lists changed while it ran.
    pub fn finish_suggest(
        &mut self,
        job: SpellSuggestJob,
        suggestions: Vec<String>,
    ) -> SpellSuggestResult {
        if job.generation == self.generation {
            self.suggestions
                .insert(job.key.clone(), suggestions.clone());
        }
        SpellSuggestResult {
            word: job.key.word,
            suggestions,
        }
    }
}

/// The misspelled words of `text` as marks (UTF-16 offsets, lines joined by `\n`): each distinct
/// word is decided once, however often it is written, and no corrections are computed.
fn misspelling_marks(text: &str, checker: &mut SpellChecker) -> Vec<SpellMarkDto> {
    let mut verdicts = HashMap::new();
    misspelling_marks_with_verdicts(text, checker, &mut verdicts)
}

/// The misspelled words of `text` as marks (UTF-16 offsets, lines joined by `\n`), reusing
/// per-word lookup `verdicts` across multiple texts in a batch.
fn misspelling_marks_with_verdicts<'a>(
    text: &'a str,
    checker: &mut SpellChecker,
    verdicts: &mut HashMap<&'a str, bool>,
) -> Vec<SpellMarkDto> {
    let mut marks = Vec::new();
    let mut line_utf16_start = 0usize;
    for (line_start, line_str) in line_spans(text) {
        for span in find_words(line_str, true) {
            let word = &line_str[span.from..span.to];
            let correct = *verdicts
                .entry(word)
                .or_insert_with(|| checker.is_correct(word));
            if !correct {
                marks.push(SpellMarkDto {
                    from: line_utf16_start + byte_to_utf16_offset(line_str, span.from),
                    to: line_utf16_start + byte_to_utf16_offset(line_str, span.to),
                    word: word.to_string(),
                });
            }
        }
        line_utf16_start += byte_to_utf16_offset(line_str, line_str.len());
        if line_start + line_str.len() < text.len() {
            line_utf16_start += 1;
        }
    }
    marks
}

/// Every page title's and tag's words of two or more characters, normalised: the notebook's own
/// names are never misspellings.
fn notebook_vocabulary(index: &VaultIndex) -> Vec<String> {
    let mut words = Vec::new();
    for path in index.paths().iter() {
        let Some(note) = index.note(path.as_ref()) else {
            continue;
        };
        for tok in note
            .title
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
        {
            let norm = normalized_word(tok);
            if norm.chars().count() >= 2 {
                words.push(norm);
            }
        }
        for tag in &note.tags {
            for seg in tag.split('/') {
                let norm = normalized_word(seg);
                if norm.chars().count() >= 2 {
                    words.push(norm);
                }
            }
        }
    }
    words
}

/// The personal dictionary as `.brulion/dictionary.txt` holds it: normalised, sorted words
/// without repeats. `Some(empty)` when there is no such file, `None` when the file is there but
/// cannot be read (the words known so far are then kept rather than lost).
fn read_dictionary(vault: &mut Vault) -> Option<Vec<String>> {
    let Some(raw) = vault.read_text(DICTIONARY_REL_PATH) else {
        let absolute = vault.absolute_path(DICTIONARY_REL_PATH);
        return vault.fs().metadata(&absolute).is_none().then(Vec::new);
    };
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    for line in raw.lines() {
        let w = normalized_word(line.trim());
        if !w.is_empty() && seen.insert(w.clone()) {
            words.push(w);
        }
    }
    words.sort();
    Some(words)
}

/// The text of `.brulion/dictionary.txt` for `words`: one a line, ending with a newline.
fn dictionary_body(words: &[String]) -> String {
    if words.is_empty() {
        String::new()
    } else {
        format!("{}\n", words.join("\n"))
    }
}

fn line_spans(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            out.push((start, &text[start..idx]));
            start = idx + 1;
        }
    }
    if start <= text.len() {
        out.push((start, &text[start..]));
    }
    out
}

/// Returns the built-in `brulion-writing` presets and limits.
pub fn get_writing_presets() -> WritingPresetsResult {
    let list = presets()
        .into_iter()
        .map(|id| WritingPresetDto {
            id: id.to_string(),
            instruction: preset_instruction(id),
        })
        .collect();
    WritingPresetsResult {
        presets: list,
        max_text: MAX_TEXT,
        max_context: MAX_CONTEXT,
    }
}

/// The writing assistant's input for a run: for a rewrite the preset, its target language and
/// the user's own words all told to the model (`instruction_for`, the one place that builds it);
/// Continue and Summarize take the user's words alone.
fn writing_input(params: &WritingRunParams) -> Input {
    let action = action_from(&params.action);
    Input {
        action,
        instruction: instruction_for(
            action,
            &params.preset,
            &params.target_language,
            &params.instruction,
        ),
        text: params.text.clone(),
        before: params.before.clone(),
        after: params.after.clone(),
        page: params.page.clone(),
        inline: params.inline,
    }
}

/// `writing.request`: what the model is told for a run, for a shell that sends it itself (the
/// browser edition; the desktop app's `ai_writing_run` does it in Rust). A request that cannot be
/// sent says why and builds nothing.
pub fn writing_request(params: &WritingRunParams) -> WritingRequestResult {
    let input = writing_input(params);
    let problem = problem(&input);
    if !problem.is_empty() {
        return WritingRequestResult {
            problem,
            system: String::new(),
            message: String::new(),
            max_tokens: 0,
            effort: String::new(),
        };
    }
    let built = request(&input);
    let message = built
        .messages
        .first()
        .map(|m| m.content.clone())
        .unwrap_or_default();
    WritingRequestResult {
        problem,
        system: built.system,
        message,
        // (1000..=16000 for a rewrite, 800 and 600 for the others: always in range.)
        max_tokens: u32::try_from(built.max_tokens).unwrap_or(0),
        effort: built.effort,
    }
}

/// More than `MAX_ANSWER` UTF-16 units? (Bytes first: a text of four times as many bytes may
/// still fit, one of fewer bytes always does.)
fn over_answer_limit(text: &str) -> bool {
    text.len() > MAX_ANSWER && text.encode_utf16().count() > MAX_ANSWER
}

/// `writing.finish`: the model's answer cleaned for the note, and its diff against the text. An
/// answer or a text over `MAX_ANSWER` is refused, so that nothing a caller sends can make the
/// cleaning or the comparison work on more than a model could have answered.
pub fn writing_finish(params: &WritingRunParams) -> WritingFinishResult {
    if over_answer_limit(&params.answer) || over_answer_limit(&params.text) {
        return WritingFinishResult {
            problem: format!(
                "the answer or the text is too long (at most {MAX_ANSWER} characters)"
            ),
            result: String::new(),
            replacement: String::new(),
            diff: Vec::new(),
        };
    }
    let input = writing_input(params);
    let result = clean(&params.answer, &input, false);
    let replaced = replacement(&input.text, &result, input.action);
    let diff = compute_writing_diff(&WritingDiffParams {
        before: input.text,
        after: result.clone(),
    })
    .changes;
    WritingFinishResult {
        problem: String::new(),
        result,
        replacement: replaced,
        diff,
    }
}

/// Computes the word-by-word diff between `before` and `after` using `brulion-writing::diff`.
pub fn compute_writing_diff(params: &WritingDiffParams) -> WritingDiffResult {
    let changes = writing_word_diff(&params.before, &params.after)
        .into_iter()
        .map(|ch| WritingDiffChangeDto {
            kind: match ch.kind {
                ChangeKind::Same => "same",
                ChangeKind::Removed => "removed",
                ChangeKind::Added => "added",
            }
            .to_string(),
            text: ch.text,
        })
        .collect();
    WritingDiffResult { changes }
}

/// Built-in smart typographic input rules evaluated through `brulion-app-editor::inputrules`.
fn default_input_rules() -> Vec<InputRule> {
    vec![
        InputRule::new("<->", "↔"),
        InputRule::new("->", "→"),
        InputRule::new("<-", "←"),
        InputRule::new("=>", "⇒"),
        InputRule::new("!=", "≠"),
        InputRule::new("<=", "≤"),
        InputRule::new(">=", "≥"),
        InputRule::new("...", "…"),
        InputRule::new("--", "—"),
    ]
}

/// Evaluates built-in smart input rules at `cursor` (UTF-16 code-unit offset), skipping code
/// spans, math formulas, URLs, and frontmatter via `brulion-app-editor::inputrules`.
///
/// Returned `from`/`to` offsets are in UTF-16 code units of `params.text`.
#[cfg(test)]
pub fn evaluate_input_rule(params: &EditorInputRuleParams) -> EditorInputRuleResult {
    evaluate_input_rule_with_extensions(params, &[])
}

/// Evaluates built-in smart input rules together with active extension `brulion.app.inputRule`
/// declarations at `cursor` (UTF-16 code-unit offset). Extension rules are appended after the
/// built-in rules, so longest match wins (in UTF-16 units) and an equally long extension rule
/// overrides a built-in rule or an earlier extension rule.
pub fn evaluate_input_rule_with_extensions(
    params: &EditorInputRuleParams,
    ext_rules: &[crate::protocol::ExtensionInputRuleDto],
) -> EditorInputRuleResult {
    let cursor_byte = utf16_to_byte_offset(&params.text, params.cursor);
    if params.source_mode.unwrap_or(false) && source_input_rule_protected(&params.text, cursor_byte)
    {
        return EditorInputRuleResult {
            matched: false,
            from: 0,
            to: 0,
            replace: String::new(),
        };
    }
    let mut rules = default_input_rules();
    rules.extend(
        ext_rules
            .iter()
            .filter(|r| !r.r#match.is_empty())
            .map(|r| InputRule {
                r#match: r.r#match.clone(),
                replace: r.replace.clone(),
                word: r.word,
            }),
    );
    let typed_utf16 = params.typed.unwrap_or(1);
    let cursor_utf16 = byte_to_utf16_offset(&params.text, cursor_byte);
    let typed_bytes = if typed_utf16 == 0 || cursor_utf16 < typed_utf16 {
        0
    } else {
        let start_byte = utf16_to_byte_offset(&params.text, cursor_utf16 - typed_utf16);
        cursor_byte.saturating_sub(start_byte)
    };
    if let Some(hit) = input_rule_hit(&params.text, cursor_byte, typed_bytes, &rules) {
        EditorInputRuleResult {
            matched: true,
            from: byte_to_utf16_offset(&params.text, hit.from),
            to: byte_to_utf16_offset(&params.text, hit.to),
            replace: hit.replace,
        }
    } else {
        EditorInputRuleResult {
            matched: false,
            from: 0,
            to: 0,
            replace: String::new(),
        }
    }
}

/// Lists blocks across the vault (or a single page) for `((` block reference autocomplete.
pub fn list_vault_block_refs(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &EditorBlocksParams,
) -> EditorBlocksResult {
    let query = params.query.as_deref().unwrap_or("").trim().to_lowercase();
    let limit = params.limit.unwrap_or(24).clamp(1, 100);
    let mut items = Vec::new();

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        if let Some(filter_page) = params.page_id.as_deref()
            && path_str != filter_page
        {
            continue;
        }
        let page_title = index
            .note(path_str)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| path_str.to_string());
        let Some(content) = vault.read_text(path_str) else {
            continue;
        };
        let doc = BlockDocument::new(&content);
        for i in 0..doc.count() {
            let entry = doc.at(i);
            if entry.kind == BlockKind::Frontmatter {
                continue;
            }
            let text = entry.body.trim();
            if text.is_empty() {
                continue;
            }
            if !query.is_empty()
                && !text.to_lowercase().contains(&query)
                && !page_title.to_lowercase().contains(&query)
                && !entry.block_id.to_lowercase().contains(&query)
            {
                continue;
            }
            items.push(EditorBlockRefDto {
                page_id: path_str.to_string(),
                page_title: page_title.clone(),
                block_id: format!("blk-{}", entry.uid),
                explicit_id: (!entry.block_id.is_empty()).then(|| entry.block_id.clone()),
                text: text.chars().take(160).collect(),
                line: entry.line,
            });
            if items.len() >= limit {
                return EditorBlocksResult { items };
            }
        }
    }

    EditorBlocksResult { items }
}

/// Lists headings and aliases across the vault (or for a specific page) for `[[Page#Heading]]`
/// autocomplete.
pub fn list_vault_headings(
    _vault: &Vault,
    index: &VaultIndex,
    params: &EditorHeadingsParams,
) -> EditorHeadingsResult {
    let page_filter = params
        .page_title
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let query = params.query.as_deref().unwrap_or("").trim().to_lowercase();
    let mut items = Vec::new();

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        let Some(note) = index.note(path_str) else {
            continue;
        };
        if !page_filter.is_empty()
            && note.title.to_lowercase() != page_filter
            && !note.title.to_lowercase().contains(&page_filter)
            && !note
                .aliases
                .iter()
                .any(|a| a.to_lowercase().contains(&page_filter))
        {
            continue;
        }
        let first_alias = note.aliases.first().cloned();

        for heading in &note.headings {
            let text = heading.text.trim();
            if text.is_empty() {
                continue;
            }
            if !query.is_empty() && !text.to_lowercase().contains(&query) {
                continue;
            }
            items.push(EditorHeadingRefDto {
                page_id: path_str.to_string(),
                page_title: note.title.clone(),
                heading: text.to_string(),
                level: u8::try_from(heading.level.clamp(1, 6)).unwrap_or(2),
                alias: first_alias.clone(),
            });
            if items.len() >= 40 {
                return EditorHeadingsResult { items };
            }
        }
    }

    EditorHeadingsResult { items }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use brulion_spell::encode_dictionary_text;
    use brulion_vault::{MemFs, SystemClock, Vault, VaultFs};

    /// Tiny ISO8859-2 Polish Hunspell dictionary with affix rules to exercise 8-bit decoding,
    /// Polish diacritics, inflection rules, suggestions, and personal/ignored word handling.
    fn polish_iso8859_2_hunspell() -> Arc<HunspellDictionary> {
        let aff_utf8 = "\
SET ISO8859-2
TRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż

SFX R Y 2
SFX R 0 ze r
SFX R 0 y r

SFX P Y 1
SFX P 0 ą c

SFX W Y 1
SFX W ek ki ek

SFX A Y 2
SFX A y e y
SFX A y ego y

SFX B Y 1
SFX B ąd ędu ąd
";
        let dic_utf8 = "\
8
komputer/R
pomoc/P
wydatek/W
dzisiejszy/A
Konspekt
błąd/B
zażółć
gęślą
";
        let aff_bytes = encode_dictionary_text(aff_utf8, b"ISO8859-2").expect("ISO8859-2 aff");
        let dic_bytes = encode_dictionary_text(dic_utf8, b"ISO8859-2").expect("ISO8859-2 dic");
        Arc::new(
            HunspellDictionary::from_bytes("pl", "pl_PL", &aff_bytes, &dic_bytes)
                .expect("compile Polish ISO8859-2 dictionary"),
        )
    }

    fn english_utf8_hunspell() -> Arc<HunspellDictionary> {
        let aff = "\
SET UTF-8
TRY esianrtolcdugmphbyfvkwz

SFX S Y 1
SFX S 0 s .
";
        let dic = "\
4
hello
world/S
from
note/S
";
        Arc::new(
            HunspellDictionary::from_bytes("en", "en_US", aff.as_bytes(), dic.as_bytes())
                .expect("compile English UTF-8 dictionary"),
        )
    }

    /// `spell.suggest` start to end, as the shell's dispatcher runs it.
    fn suggest(spell: &mut SpellState, word: &str, languages: Option<&[&str]>) -> Vec<String> {
        let params = SpellSuggestParams {
            word: word.to_owned(),
            languages: languages.map(|l| l.iter().map(|s| (*s).to_owned()).collect()),
        };
        match spell.plan_suggest(&params).expect("plan suggest") {
            SpellSuggestPlan::Ready(result) => result.suggestions,
            SpellSuggestPlan::Compute(job) => {
                let found = job.run();
                spell.finish_suggest(job, found).suggestions
            }
        }
    }

    /// A backend that counts what it is asked: the check must never ask for corrections.
    struct CountingBackend {
        words: HashSet<String>,
        checks: Arc<std::sync::atomic::AtomicUsize>,
        suggests: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl SpellBackend for CountingBackend {
        fn language(&self) -> String {
            "pl".to_owned()
        }

        fn check(&mut self, word: &str) -> bool {
            self.checks
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            brulion_spell::matches_word_list(&self.words, word)
        }

        fn suggest(&mut self, _word: &str, _max: usize) -> Vec<String> {
            self.suggests
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            vec!["błąd".to_owned()]
        }
    }

    #[test]
    fn marks_never_ask_for_corrections_and_check_each_distinct_word_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let checks = Arc::new(AtomicUsize::new(0));
        let suggests = Arc::new(AtomicUsize::new(0));
        let mut checker = SpellChecker::new();
        checker.set_backends(vec![Box::new(CountingBackend {
            words: ["zażółć", "gęślą", "jaźń", "w", "głąb"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            checks: Arc::clone(&checks),
            suggests: Arc::clone(&suggests),
        })]);
        checker.set_personal_words(&["Syncthing"]);
        checker.set_ignored_words(&["Nextcloud"]);

        // 49 copies of one unknown word, 40 different unknown words, known words, a personal and
        // an ignored word, over two lines (the second after a CR LF and an emoji: UTF-16 units).
        let repeated = vec!["ąćęłńóśźż"; 49].join(" ");
        let varied: Vec<String> = (0u8..40)
            .map(|i| {
                format!(
                    "obce{}{}",
                    char::from(b'a' + i / 26),
                    char::from(b'a' + i % 26)
                )
            })
            .collect();
        let text = format!(
            "zażółć {repeated} Syncthing Nextcloud\r\n🙂 gęślą {} w głąb jaźń",
            varied.join(" ")
        );
        let marks = misspelling_marks(&text, &mut checker);

        assert_eq!(
            suggests.load(Ordering::Relaxed),
            0,
            "no corrections computed"
        );
        // One look-up per distinct word, however often it is written (lists decide some alone).
        let distinct = 1 + 1 + 1 + 40 + 1 + 1 + 1;
        assert!(
            checks.load(Ordering::Relaxed) <= distinct,
            "{} look-ups for {distinct} distinct words",
            checks.load(Ordering::Relaxed)
        );
        assert_eq!(marks.len(), 49 + 40);
        let utf16 = |s: &str| s.encode_utf16().count();
        // The first copy follows "zażółć ".
        assert_eq!(marks[0].word, "ąćęłńóśźż");
        assert_eq!(marks[0].from, utf16("zażółć "));
        assert_eq!(marks[0].to, utf16("zażółć ąćęłńóśźż"));
        assert_eq!(
            marks[48].from,
            utf16(&format!("zażółć {}", vec!["ąćęłńóśźż"; 48].join(" "))) + 1
        );
        // The second line starts after the line's `\r` and the `\n` (one unit each).
        let line_one = format!("zażółć {repeated} Syncthing Nextcloud\r");
        let second_line_from = utf16(&line_one) + 1;
        assert_eq!(marks[49].word, "obceaa");
        assert_eq!(marks[49].from, second_line_from + utf16("🙂 gęślą "));
        assert_eq!(marks[88].word, "obcebn");
        assert!(
            marks
                .iter()
                .all(|m| m.word != "Syncthing" && m.word != "Nextcloud")
        );
    }

    #[test]
    fn suggestions_are_computed_once_per_word_and_forgotten_when_the_setup_changes() {
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");
        let mut spell = SpellState::default();
        spell.insert_dictionary(polish_iso8859_2_hunspell());
        spell.load_from_vault(&mut vault, UiLanguage::Pl);

        let params = |word: &str| SpellSuggestParams {
            word: word.to_owned(),
            languages: Some(vec!["pl".to_owned()]),
        };
        // First time: a job to run; its answer is remembered.
        let SpellSuggestPlan::Compute(job) = spell.plan_suggest(&params(" bląd ")).unwrap() else {
            panic!("the first request computes");
        };
        assert_eq!(job.word(), "bląd");
        let found = job.run();
        assert_eq!(found.first().map(String::as_str), Some("błąd"));
        let result = spell.finish_suggest(job, found.clone());
        assert_eq!(result.word, "bląd");
        assert_eq!(spell.suggestions.len(), 1);
        // Second time: answered at once.
        match spell.plan_suggest(&params("bląd")).unwrap() {
            SpellSuggestPlan::Ready(again) => assert_eq!(again.suggestions, found),
            SpellSuggestPlan::Compute(_) => panic!("a remembered word is not computed again"),
        }
        // Another language list is another question.
        assert!(matches!(
            spell
                .plan_suggest(&SpellSuggestParams {
                    word: "bląd".to_owned(),
                    languages: Some(vec!["pl".to_owned(), "en".to_owned()]),
                })
                .unwrap(),
            SpellSuggestPlan::Compute(_)
        ));

        // A job planned before the word lists changed is answered but not remembered.
        let SpellSuggestPlan::Compute(job) = spell.plan_suggest(&params("zażułć")).unwrap()
        else {
            panic!("not remembered yet");
        };
        spell.ignore_word("Syncthing").unwrap();
        assert_eq!(
            spell.suggestions.len(),
            0,
            "a change forgets the corrections"
        );
        let found = job.run();
        assert!(found.contains(&"zażółć".to_owned()), "{found:?}");
        let late = spell.finish_suggest(job, found.clone());
        assert_eq!(late.suggestions, found);
        assert_eq!(spell.suggestions.len(), 0, "a stale job is not remembered");

        // The cache stays bounded.
        for i in 0..(SUGGESTION_CACHE_CAPACITY + 20) {
            spell.suggestions.insert(
                SuggestKey {
                    word: format!("słowo{i}"),
                    languages: vec!["pl".to_owned()],
                },
                Vec::new(),
            );
        }
        assert_eq!(spell.suggestions.len(), SUGGESTION_CACHE_CAPACITY);
    }

    #[test]
    fn suggest_edge_cases_empty_long_unknown_language_and_spelling_off() {
        let mut spell = SpellState::default();
        spell.insert_dictionary(polish_iso8859_2_hunspell());
        spell.sync_ui_language(UiLanguage::Pl);

        // An empty word is a malformed request.
        for empty in ["", "   ", "\n"] {
            let err = spell
                .plan_suggest(&SpellSuggestParams {
                    word: empty.to_owned(),
                    languages: None,
                })
                .unwrap_err();
            assert_eq!(err.code, RpcError::invalid_params("").code);
        }
        // A very long word gets no corrections and no search.
        let long = "ż".repeat(MAX_SUGGEST_WORD_CHARS + 1);
        match spell
            .plan_suggest(&SpellSuggestParams {
                word: long.clone(),
                languages: None,
            })
            .unwrap()
        {
            SpellSuggestPlan::Ready(r) => {
                assert_eq!(r.word, long);
                assert!(r.suggestions.is_empty());
            }
            SpellSuggestPlan::Compute(_) => panic!("a 101-character word is not searched"),
        }
        // A language without a dictionary (or a tag that is no language) has nothing to offer.
        for langs in [vec!["xx".to_owned()], vec!["de".to_owned()]] {
            assert!(
                suggest(
                    &mut spell,
                    "bląd",
                    Some(&langs.iter().map(String::as_str).collect::<Vec<_>>())
                )
                .is_empty()
            );
        }
        // The spelling languages when the request names none.
        assert!(suggest(&mut spell, "bląd", None).contains(&"błąd".to_owned()));
        // Spelling turned off: no corrections.
        spell
            .set_config(
                &SpellSetConfigParams {
                    enabled: Some(false),
                    languages: None,
                    dictionary_words: None,
                },
                None,
            )
            .unwrap();
        assert!(suggest(&mut spell, "bląd", Some(&["pl"])).is_empty());
    }

    #[test]
    fn notebook_vocabulary_is_built_again_only_when_the_index_changes() {
        let mut index = VaultIndex::new(brulion_notebook::dialect_config(
            &brulion_vault::config::VaultConfig::default(),
        ));
        index.update("Kwiatkowski.md", "- o nim\n");
        let mut spell = SpellState::default();
        spell.insert_dictionary(polish_iso8859_2_hunspell());
        spell.sync_ui_language(UiLanguage::Pl);
        let check = |spell: &mut SpellState, index: &VaultIndex| -> Vec<String> {
            spell
                .check_text(
                    &SpellCheckParams {
                        text: "Kwiatkowski Wiśniewski".to_owned(),
                        languages: Some(vec!["pl".to_owned()]),
                    },
                    index,
                )
                .marks
                .into_iter()
                .map(|m| m.word)
                .collect()
        };
        assert_eq!(check(&mut spell, &index), vec!["Wiśniewski"]);
        let built = spell.personal.as_ref().map(|p| p.list.clone()).unwrap();
        assert_eq!(check(&mut spell, &index), vec!["Wiśniewski"]);
        let again = spell.personal.as_ref().map(|p| p.list.clone()).unwrap();
        assert!(built.shares(&again), "the same list, not built again");
        // A new page's title is known at the next check.
        index.update("Wiśniewski.md", "- o niej\n");
        assert_eq!(check(&mut spell, &index), Vec::<String>::new());
        let after_page = spell.personal.as_ref().map(|p| p.list.clone()).unwrap();
        assert!(!built.shares(&after_page));
        // A word added to the personal dictionary is known at the next check too.
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");
        spell
            .set_config(
                &SpellSetConfigParams {
                    enabled: None,
                    languages: None,
                    dictionary_words: Some(vec!["Nowakowa".to_owned()]),
                },
                Some(&mut vault),
            )
            .unwrap();
        let check_new = spell.check_text(
            &SpellCheckParams {
                text: "Nowakowa Kwiatkowski".to_owned(),
                languages: Some(vec!["pl".to_owned()]),
            },
            &index,
        );
        assert!(check_new.marks.is_empty(), "{:?}", check_new.marks);
    }

    #[test]
    fn no_marks_without_real_dictionary_even_when_explicitly_enabled() {
        let index = VaultIndex::new(brulion_notebook::dialect_config(
            &brulion_vault::config::VaultConfig::default(),
        ));
        let mut spell = SpellState::default();

        // Default is disabled when no real dictionary exists.
        let cfg = spell.config_snapshot();
        assert!(!cfg.enabled);
        assert!(!cfg.available);
        assert!(cfg.dictionaries.iter().all(|d| !d.available));

        // Even after explicitly enabling, no marks are reported without a real dictionary.
        let after_enable = spell
            .set_config(
                &SpellSetConfigParams {
                    enabled: Some(true),
                    languages: None,
                    dictionary_words: None,
                },
                None,
            )
            .expect("setConfig");
        assert!(after_enable.enabled);
        assert!(!after_enable.available);

        let checked = spell.check_text(
            &SpellCheckParams {
                text: "Na komputerze napisałem dzisiejszy Konspekt za pomocą Wydatki i bląd"
                    .to_string(),
                languages: Some(vec!["pl".to_string()]),
            },
            &index,
        );
        assert!(
            checked.marks.is_empty(),
            "Expected zero marks without a real dictionary, got: {:?}",
            checked.marks.iter().map(|m| &m.word).collect::<Vec<_>>()
        );
    }

    #[test]
    fn polish_iso8859_2_hunspell_marks_real_misspellings_and_accepts_inflected_forms() {
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");
        let index = VaultIndex::new(brulion_notebook::dialect_config(vault.config()));

        let mut spell = SpellState::default();
        spell.insert_dictionary(polish_iso8859_2_hunspell());
        spell.load_from_vault(&mut vault, UiLanguage::Pl);

        // With a real Polish dictionary available, default enabled is true and config reports it.
        let cfg = spell.config_snapshot();
        assert!(cfg.enabled);
        assert!(cfg.available);
        let pl_status = cfg
            .dictionaries
            .iter()
            .find(|d| d.language == "pl")
            .expect("pl status");
        assert!(pl_status.available);
        assert_eq!(pl_status.dictionary_name.as_deref(), Some("pl_PL"));
        let en_status = cfg
            .dictionaries
            .iter()
            .find(|d| d.language == "en")
            .expect("en status");
        assert!(!en_status.available);

        // Inflected Polish words + diacritics pass; real typos ("bląd", "zażułć") are marked.
        let checked = spell.check_text(
            &SpellCheckParams {
                text: "komputerze Konspekt Wydatki dzisiejszy pomocą błędu zażółć bląd zażułć Syncthing"
                    .to_string(),
                languages: Some(vec!["pl".to_string()]),
            },
            &index,
        );
        let flagged: Vec<&str> = checked.marks.iter().map(|m| m.word.as_str()).collect();
        assert_eq!(flagged, vec!["bląd", "zażułć", "Syncthing"]);

        let blad = suggest(&mut spell, "bląd", Some(&["pl"]));
        assert!(
            blad.iter().any(|s| s == "błąd"),
            "Expected 'błąd' suggestion for 'bląd', got {blad:?}"
        );
        let zazulc = suggest(&mut spell, "zażułć", Some(&["pl"]));
        assert!(
            zazulc.iter().any(|s| s == "zażółć"),
            "Expected 'zażółć' suggestion for 'zażułć', got {zazulc:?}"
        );

        // Adding Syncthing to the notebook dictionary persists `.brulion/dictionary.txt` and clears it.
        spell.add_word(&mut vault, "Syncthing").expect("add word");
        assert!(
            vault
                .read_text(DICTIONARY_REL_PATH)
                .unwrap()
                .contains("Syncthing")
        );

        // Ignoring "bląd" clears it for the session without writing to the file.
        spell.ignore_word("bląd").expect("ignore word");

        let after = spell.check_text(
            &SpellCheckParams {
                text: "komputerze bląd zażułć Syncthing".to_string(),
                languages: Some(vec!["pl".to_string()]),
            },
            &index,
        );
        let after_flagged: Vec<&str> = after.marks.iter().map(|m| m.word.as_str()).collect();
        assert_eq!(after_flagged, vec!["zażułć"]);

        // Requesting a language with no dictionary loaded ("de") yields zero marks.
        let de_checked = spell.check_text(
            &SpellCheckParams {
                text: "Feler ohne Wörterbuch".to_string(),
                languages: Some(vec!["de".to_string()]),
            },
            &index,
        );
        assert!(de_checked.marks.is_empty());
    }

    #[test]
    fn config_defaults_and_explicit_user_choice_are_respected() {
        // Fresh state with no dictionaries -> enabled defaults to false.
        let empty = SpellState::from_config(&[], UiLanguage::Pl, None, None);
        assert!(!empty.is_enabled());
        assert_eq!(empty.explicit_enabled(), None);

        // Explicit user choice `enabled: true` stays respected even without dictionaries.
        let forced_on = SpellState::from_config(&[], UiLanguage::Pl, Some(true), None);
        assert!(forced_on.is_enabled());
        assert_eq!(forced_on.explicit_enabled(), Some(true));

        // Real dictionary loaded for "en" only:
        // - UI language EN (configured: ["en"]) -> default enabled = true.
        let mut with_en = SpellState::from_config(&[], UiLanguage::En, None, None);
        with_en.insert_dictionary(english_utf8_hunspell());
        assert!(with_en.is_enabled());

        // - Explicit user disable stays false even when a real dictionary exists.
        with_en
            .set_config(
                &SpellSetConfigParams {
                    enabled: Some(false),
                    languages: None,
                    dictionary_words: None,
                },
                None,
            )
            .expect("disable");
        assert!(!with_en.is_enabled());
        assert_eq!(with_en.explicit_enabled(), Some(false));

        // - Configured language ["de"] with only "en" dictionary available and no explicit enabled
        //   choice -> no real dictionary exists for any configured language -> enabled = false.
        let mut mismatch =
            SpellState::from_config(&[], UiLanguage::De, None, Some(vec!["de".to_string()]));
        mismatch.insert_dictionary(english_utf8_hunspell());
        assert!(!mismatch.is_enabled());
        assert!(mismatch.config_snapshot().available);
    }

    #[test]
    fn polish_ui_does_not_auto_enable_with_only_english_dictionary() {
        // Polish UI defaults to ["pl", "en"] (implicit). With only en_US installed on disk,
        // spellcheck must stay disabled by default so Polish prose is not underlined in red.
        let mut pl_with_only_en = SpellState::from_config(&[], UiLanguage::Pl, None, None);
        pl_with_only_en.insert_dictionary(english_utf8_hunspell());
        assert!(!pl_with_only_en.is_enabled());
        assert!(pl_with_only_en.config_snapshot().available);

        // English UI defaults to ["en"]. With en_US installed, primary UI language has a
        // dictionary so spellcheck auto-enables.
        let mut en_with_en = SpellState::from_config(&[], UiLanguage::En, None, None);
        en_with_en.insert_dictionary(english_utf8_hunspell());
        assert!(en_with_en.is_enabled());

        // Explicit `enabled_override = Some(true)` still enables spellcheck for Polish UI.
        let mut pl_explicit_on = SpellState::from_config(&[], UiLanguage::Pl, Some(true), None);
        pl_explicit_on.insert_dictionary(english_utf8_hunspell());
        assert!(pl_explicit_on.is_enabled());

        // Explicit language list ["pl", "en"] with en_US available uses `has_any_dictionary_for`.
        let mut pl_explicit_langs = SpellState::from_config(
            &[],
            UiLanguage::Pl,
            None,
            Some(vec!["pl".to_string(), "en".to_string()]),
        );
        pl_explicit_langs.insert_dictionary(english_utf8_hunspell());
        assert!(pl_explicit_langs.is_enabled());
    }

    #[test]
    fn spell_checker_detects_typos_and_learns_notebook_dictionary_words() {
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");
        assert!(vault.write_text("notes.md", "- Hello wrold\n", ChangeSource::User));
        let mut index = VaultIndex::new(brulion_notebook::dialect_config(vault.config()));
        index.update("notes.md", "- Hello wrold\n");

        let mut spell = SpellState::default();
        spell.insert_dictionary(english_utf8_hunspell());
        spell.load_from_vault(&mut vault, UiLanguage::En);

        let checked = spell.check_text(
            &SpellCheckParams {
                text: "Hello wrold from Brulion".to_string(),
                languages: Some(vec!["en".to_string()]),
            },
            &index,
        );
        assert!(checked.marks.iter().any(|m| m.word == "wrold"));
        assert!(!checked.marks.iter().any(|m| m.word == "Hello"));
        assert!(!checked.marks.iter().any(|m| m.word == "Brulion"));
        assert!(suggest(&mut spell, "wrold", Some(&["en"])).contains(&"world".to_owned()));

        // Persist into `.brulion/dictionary.txt` and verify it clears the mark.
        spell.add_word(&mut vault, "wrold").expect("add word");
        let after = spell.check_text(
            &SpellCheckParams {
                text: "Hello wrold".to_string(),
                languages: Some(vec!["en".to_string()]),
            },
            &index,
        );
        assert!(after.marks.is_empty());
        assert!(
            vault
                .read_text(DICTIONARY_REL_PATH)
                .unwrap()
                .contains("wrold")
        );
    }

    fn run(json: &str) -> WritingRunParams {
        serde_json::from_str(json).expect("the params the web app sends")
    }

    #[test]
    fn writing_request_builds_the_prompt_from_preset_language_and_instruction() {
        let built = writing_request(&run(
            r#"{"action":"rewrite","preset":"translate","targetLanguage":"German",
                "instruction":"Użyj oficjalnego rejestru","text":"Zażółć gęślą jaźń.","page":"Notatka"}"#,
        ));
        assert_eq!(built.problem, "");
        assert_eq!(built.effort, "low");
        assert!(built.max_tokens >= 1000);
        assert!(built.system.contains("writing assistant"));
        assert!(
            built.message.contains("Translate it into German."),
            "{}",
            built.message
        );
        assert!(built.message.contains("Użyj oficjalnego rejestru"));
        assert!(
            built
                .message
                .contains("<text>\nZażółć gęślą jaźń.\n</text>")
        );
        assert!(built.message.contains("The note: Notatka"));
    }

    #[test]
    fn continue_and_summarize_take_the_users_words_alone_once() {
        for action in ["continue", "summarize"] {
            let built = writing_request(&run(&format!(
                r#"{{"action":"{action}","preset":"translate","targetLanguage":"German",
                    "instruction":"po niemiecku","text":"Ala ma kota."}}"#
            )));
            assert_eq!(built.problem, "");
            assert!(
                !built.message.contains("Translate it into"),
                "{action}: {}",
                built.message
            );
            assert_eq!(
                built.message.matches("The user also asks:").count(),
                1,
                "{action}"
            );
            assert!(built.message.contains("The user also asks: po niemiecku"));
        }
        // A preset alone, no words of the user's: nothing is asked for beyond the task.
        let none = writing_request(&run(
            r#"{"action":"summarize","preset":"shorter","text":"Ala ma kota."}"#,
        ));
        assert!(!none.message.contains("The user also asks"));
        assert!(!none.message.contains("shorter"));
    }

    #[test]
    fn a_request_that_cannot_be_sent_builds_no_prompt() {
        let none = writing_request(&run(r#"{"action":"rewrite","text":"tekst"}"#));
        assert_eq!(none.problem, "say how to rewrite it");
        assert_eq!(
            (
                none.system.as_str(),
                none.message.as_str(),
                none.max_tokens,
                none.effort.as_str()
            ),
            ("", "", 0, "")
        );
        let long = format!(
            r#"{{"action":"rewrite","preset":"shorter","text":"{}"}}"#,
            "a".repeat(MAX_TEXT + 1)
        );
        let too_long = writing_request(&run(&long));
        assert!(
            too_long.problem.starts_with("the text is too long"),
            "{}",
            too_long.problem
        );
        assert!(too_long.message.is_empty() && too_long.system.is_empty());
    }

    #[test]
    fn writing_finish_returns_the_text_replace_writes() {
        let cont = |text: &str, answer: &str| {
            writing_finish(&WritingRunParams {
                action: "continue".into(),
                text: text.into(),
                answer: answer.into(),
                ..WritingRunParams::default()
            })
        };
        assert_eq!(
            cont("- Buy milk", "- Buy eggs").replacement,
            "- Buy milk\n- Buy eggs"
        );
        assert_eq!(
            cont("Ala ma kota", ", który śpi.").replacement,
            "Ala ma kota, który śpi."
        );
        // A selection's trailing blank stays behind the fragment.
        assert_eq!(cont("foo ", "baz").replacement, "foo baz ");
        // The assistant had nothing to add: no fragment, the text untouched.
        let none = cont("Ala ma kota", "   ");
        assert_eq!(
            (none.result.as_str(), none.replacement.as_str()),
            ("", "Ala ma kota")
        );
        let rewrite = writing_finish(&run(
            r#"{"action":"rewrite","preset":"shorter","text":"foo ","answer":"Bar"}"#,
        ));
        assert_eq!(rewrite.replacement, "Bar ");
    }

    #[test]
    fn writing_finish_refuses_an_answer_or_a_text_over_the_limit() {
        let at_limit = "ż".repeat(MAX_ANSWER);
        let ok = writing_finish(&WritingRunParams {
            action: "rewrite".into(),
            text: "krótki".into(),
            answer: at_limit.clone(),
            ..WritingRunParams::default()
        });
        assert_eq!(ok.problem, "");
        assert_eq!(ok.result.chars().count(), MAX_ANSWER);

        for (text, answer) in [
            ("krótki".to_string(), format!("{at_limit}ż")),
            (format!("{at_limit}ż"), "krótki".to_string()),
        ] {
            let over = writing_finish(&WritingRunParams {
                action: "rewrite".into(),
                text,
                answer,
                ..WritingRunParams::default()
            });
            assert!(over.problem.contains("too long"), "{}", over.problem);
            assert!(over.result.is_empty() && over.diff.is_empty());
        }
        // Many bytes but not many UTF-16 units is under the limit only by units: 3-byte letters.
        let wide = "€".repeat(MAX_ANSWER);
        assert_eq!(
            writing_finish(&WritingRunParams {
                action: "summarize".into(),
                text: "x".into(),
                answer: wide,
                ..WritingRunParams::default()
            })
            .problem,
            ""
        );
    }

    #[test]
    fn writing_request_names_what_cannot_be_sent() {
        assert_eq!(
            writing_request(&run(r#"{"action":"rewrite","text":"tekst"}"#)).problem,
            "say how to rewrite it"
        );
        assert_eq!(
            writing_request(&run(
                r#"{"action":"rewrite","preset":"shorter","text":"  "}"#
            ))
            .problem,
            "there is no text to work on"
        );
        // Continue and Summarize need no instruction, and take the user's words when given.
        let cont = writing_request(&run(
            r#"{"action":"continue","instruction":"po niemiecku","text":"Ala ma"}"#,
        ));
        assert_eq!(cont.problem, "");
        assert!(cont.message.contains("The user also asks: po niemiecku"));
    }

    #[test]
    fn writing_finish_cleans_the_answer_and_diffs_it() {
        let done = writing_finish(&run(
            r#"{"action":"rewrite","preset":"shorter","text":"Zażółć gęślą jaźń.",
                "answer":"Here is the rewritten text:\n„Zażółć jaźń.”"}"#,
        ));
        assert_eq!(done.problem, "");
        assert_eq!(done.result, "Zażółć jaźń.");
        assert_eq!(done.replacement, "Zażółć jaźń.");
        assert!(
            done.diff
                .iter()
                .any(|c| c.kind == "removed" && c.text.contains("gęślą"))
        );
    }

    #[test]
    fn writing_presets_diff_and_input_rules_work() {
        let presets = get_writing_presets();
        assert!(presets.presets.iter().any(|p| p.id == "shorter"));
        assert!(presets.presets.iter().any(|p| p.id == "grammar"));

        let diff = compute_writing_diff(&WritingDiffParams {
            before: "The quick brown fox".to_string(),
            after: "The fast brown fox".to_string(),
        });
        assert!(
            diff.changes
                .iter()
                .any(|c| c.kind == "removed" && c.text.contains("quick"))
        );
        assert!(
            diff.changes
                .iter()
                .any(|c| c.kind == "added" && c.text.contains("fast"))
        );

        let hit = evaluate_input_rule(&EditorInputRuleParams {
            text: "a ->".to_string(),
            cursor: 4,
            typed: Some(1),
            source_mode: Some(false),
        });
        assert!(hit.matched);
        assert_eq!(hit.replace, "→");

        let ignored = evaluate_input_rule(&EditorInputRuleParams {
            text: "`a ->".to_string(),
            cursor: 5,
            typed: Some(1),
            source_mode: Some(false),
        });
        assert!(!ignored.matched);
    }

    struct TempDictDir(std::path::PathBuf);

    impl TempDictDir {
        fn new(label: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "brulion-spell-mem-{label}-{}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create dictionary dir");
            Self(path)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDictDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_test_dictionaries(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).expect("create dictionary dir");
        let pl_aff = encode_dictionary_text(
            "SET ISO8859-2\nTRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż\n",
            b"ISO8859-2",
        )
        .expect("encode pl aff");
        let pl_dic = encode_dictionary_text("3\nzażółć\ngęślą\njaźń\n", b"ISO8859-2")
            .expect("encode pl dic");
        std::fs::write(dir.join("pl_PL.aff"), pl_aff).expect("write pl_PL.aff");
        std::fs::write(dir.join("pl_PL.dic"), pl_dic).expect("write pl_PL.dic");

        let en_aff = b"SET UTF-8\nTRY esianrtolcdugmphbyfvkwz\n";
        let en_dic = b"2\nhello\nworld\n";
        std::fs::write(dir.join("en_US.aff"), en_aff).expect("write en_US.aff");
        std::fs::write(dir.join("en_US.dic"), en_dic).expect("write en_US.dic");
    }

    #[test]
    fn disk_backed_dictionary_unloads_and_reloads_transparently_with_polish_diacritics() {
        let dir = TempDictDir::new("reload");
        write_test_dictionaries(dir.path());
        let mut spell = SpellState::from_config(
            &[dir.path().to_path_buf()],
            UiLanguage::Pl,
            Some(true),
            Some(vec!["pl".to_owned()]),
        );
        let index = VaultIndex::new(Default::default());

        // Lazy: discovered on disk, not compiled yet.
        assert!(spell.has_dictionary("pl"));
        assert!(!spell.is_dictionary_loaded("pl"));

        let first = spell.check_text(
            &SpellCheckParams {
                text: "zażółć gęślą jaźń błedne".to_owned(),
                languages: Some(vec!["pl".to_owned()]),
            },
            &index,
        );
        assert!(spell.is_dictionary_loaded("pl"));
        assert_eq!(
            first
                .marks
                .iter()
                .map(|m| m.word.as_str())
                .collect::<Vec<_>>(),
            vec!["błedne"]
        );

        // Release unloads compiled dictionary back to OnDisk while keeping availability `true`.
        assert_eq!(spell.release_memory(), 1);
        assert!(spell.has_dictionary("pl"));
        assert!(!spell.is_dictionary_loaded("pl"));
        assert!(spell.personal.is_none());
        assert_eq!(spell.suggestions.len(), 0);
        // Second release is a no-op.
        assert_eq!(spell.release_memory(), 0);

        // Next check transparently reloads from disk and validates Polish diacritics identically.
        let reloaded = spell.check_text(
            &SpellCheckParams {
                text: "zażółć gęślą jaźń błedne".to_owned(),
                languages: Some(vec!["pl".to_owned()]),
            },
            &index,
        );
        assert!(spell.is_dictionary_loaded("pl"));
        assert_eq!(
            reloaded
                .marks
                .iter()
                .map(|m| m.word.as_str())
                .collect::<Vec<_>>(),
            vec!["błedne"]
        );
    }

    #[test]
    fn switching_languages_or_disabling_evicts_unused_disk_dictionaries() {
        let dir = TempDictDir::new("evict");
        write_test_dictionaries(dir.path());
        let mut spell = SpellState::from_config(
            &[dir.path().to_path_buf()],
            UiLanguage::Pl,
            Some(true),
            Some(vec!["pl".to_owned(), "en".to_owned()]),
        );
        let index = VaultIndex::new(Default::default());

        // Compile both pl and en.
        let _ = spell.check_text(
            &SpellCheckParams {
                text: "zażółć hello".to_owned(),
                languages: None,
            },
            &index,
        );
        assert!(spell.is_dictionary_loaded("pl"));
        assert!(spell.is_dictionary_loaded("en"));

        // Switching to en-only evicts pl back to OnDisk while keeping en loaded and pl available.
        spell
            .set_config(
                &SpellSetConfigParams {
                    enabled: None,
                    languages: Some(vec!["en".to_owned()]),
                    dictionary_words: None,
                },
                None,
            )
            .expect("switch to en");
        assert!(!spell.is_dictionary_loaded("pl"));
        assert!(spell.has_dictionary("pl"));
        assert!(spell.is_dictionary_loaded("en"));

        // Disabling evicts en too and clears cached personal vocabulary.
        spell
            .set_config(
                &SpellSetConfigParams {
                    enabled: Some(false),
                    languages: None,
                    dictionary_words: None,
                },
                None,
            )
            .expect("disable spellcheck");
        assert!(!spell.is_dictionary_loaded("en"));
        assert!(spell.has_dictionary("en"));
        assert!(spell.personal.is_none());

        // restore_preferences & sync_ui_language also evict inactive dictionaries.
        spell.restore_preferences(Some(true), Some(vec!["pl".to_owned(), "en".to_owned()]));
        let _ = spell.check_text(
            &SpellCheckParams {
                text: "zażółć hello".to_owned(),
                languages: None,
            },
            &index,
        );
        assert!(spell.is_dictionary_loaded("pl"));
        assert!(spell.is_dictionary_loaded("en"));
        spell.restore_preferences(Some(false), None);
        assert!(!spell.is_dictionary_loaded("pl"));
        assert!(!spell.is_dictionary_loaded("en"));

        // UI language sync (when languages are not explicit) evicts previously active language.
        let mut auto_spell =
            SpellState::from_config(&[dir.path().to_path_buf()], UiLanguage::Pl, None, None);
        let _ = auto_spell.check_text(
            &SpellCheckParams {
                text: "zażółć hello".to_owned(),
                languages: None,
            },
            &index,
        );
        assert!(auto_spell.is_dictionary_loaded("pl"));
        auto_spell.sync_ui_language(UiLanguage::En);
        assert!(!auto_spell.is_dictionary_loaded("pl"));
        assert!(auto_spell.has_dictionary("pl"));
    }

    #[test]
    fn release_memory_keeps_injected_dictionaries_without_disk_source() {
        let mut spell = SpellState::default();
        spell.insert_dictionary(polish_iso8859_2_hunspell());
        assert!(spell.is_dictionary_loaded("pl"));
        assert_eq!(spell.release_memory(), 0);
        assert!(spell.is_dictionary_loaded("pl"));
    }

    #[test]
    fn personal_words_cache_avoids_rebuild_on_repeated_checks_and_invalidates_on_index_dict_vault_and_lock()
     {
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");
        let mut index = VaultIndex::new(brulion_notebook::dialect_config(vault.config()));
        index.update("Zażółćalfa.md", "# Zażółćalfa\n\n- #gęślątag\n");

        let mut spell = SpellState::default();
        spell.insert_dictionary(polish_iso8859_2_hunspell());
        spell.load_from_vault(&mut vault, UiLanguage::Pl);
        assert_eq!(spell.personal_builds, 0);
        assert!(spell.personal.is_none());

        // First check builds `personal_words` once.
        let r1 = spell
            .check_batch(
                &SpellCheckBatchParams {
                    texts: vec![
                        "Zażółćalfa gęślątag".to_owned(),
                        "bląd Zażółćalfa".to_owned(),
                    ],
                    languages: Some(vec!["pl".to_owned()]),
                },
                &index,
            )
            .expect("first batch");
        assert_eq!(spell.personal_builds, 1);
        assert!(r1.results[0].is_empty());
        assert_eq!(r1.results[1].len(), 1);
        assert_eq!(r1.results[1][0].word, "bląd");

        // Repeated checks on the unchanged index MUST NOT rebuild `personal_words`.
        for _ in 0..5 {
            let _ = spell
                .check_batch(
                    &SpellCheckBatchParams {
                        texts: vec!["Zażółćalfa bląd".to_owned()],
                        languages: Some(vec!["pl".to_owned()]),
                    },
                    &index,
                )
                .expect("repeat batch");
        }
        assert_eq!(
            spell.personal_builds, 1,
            "personal_words must stay cached across repeated checks"
        );

        // Index change (page/tag update) invalidates and rebuilds once.
        index.remove("Zażółćalfa.md");
        index.update("Źdźbłobeta.md", "# Źdźbłobeta\n\n- #jaźńtag\n");
        let r2 = spell
            .check_batch(
                &SpellCheckBatchParams {
                    texts: vec!["Zażółćalfa Źdźbłobeta jaźńtag".to_owned()],
                    languages: Some(vec!["pl".to_owned()]),
                },
                &index,
            )
            .expect("post-rename batch");
        assert_eq!(spell.personal_builds, 2);
        assert_eq!(
            r2.results[0]
                .iter()
                .map(|m| m.word.as_str())
                .collect::<Vec<_>>(),
            vec!["Zażółćalfa"]
        );

        // Personal dictionary edit invalidates cache and rebuilds once.
        spell.add_word(&mut vault, "Nowesłowo").expect("add_word");
        let r3 = spell
            .check_batch(
                &SpellCheckBatchParams {
                    texts: vec!["Nowesłowo".to_owned()],
                    languages: Some(vec!["pl".to_owned()]),
                },
                &index,
            )
            .expect("post-addWord batch");
        assert_eq!(spell.personal_builds, 3);
        assert!(r3.results[0].is_empty());

        // Populate ignored word + suggestions, then lock secrets -> cache, suggestions, and
        // session-ignored words MUST be cleared immediately so nothing leaks across lock.
        spell.ignore_word("sekretne").expect("ignore_word");
        let _ = suggest(&mut spell, "bląd", Some(&["pl"]));
        assert!(spell.personal.is_some());
        assert!(spell.suggestions.len() > 0);
        assert!(!spell.ignored.is_empty());

        spell.on_secrets_locked();
        assert!(spell.personal.is_none());
        assert_eq!(spell.suggestions.len(), 0);
        assert!(spell.ignored.is_empty());

        // After unlock, next check rebuilds personal_words cleanly and no longer ignores `sekretne`.
        let r4 = spell
            .check_batch(
                &SpellCheckBatchParams {
                    texts: vec!["sekretne".to_owned()],
                    languages: Some(vec!["pl".to_owned()]),
                },
                &index,
            )
            .expect("post-lock batch");
        assert_eq!(spell.personal_builds, 4);
        assert_eq!(r4.results[0].len(), 1);
        assert_eq!(r4.results[0][0].word, "sekretne");

        // Vault switch (`on_vault_closed` / `load_from_vault`) immediately drops `personal`.
        spell.on_vault_closed();
        assert!(spell.personal.is_none());
    }
}
