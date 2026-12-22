//! Whether a word is spelled right in any of the chosen languages, and what to write instead (C++
//! `spell/spellchecker.h`). The dictionaries are the host's ([`SpellBackend`]: Hunspell,
//! Android's spell checker); [`WordListBackend`] is a list of words for tests and the
//! playground.
//!
//! The rules:
//!  * a word is right when one backend knows it — Polish and English at once;
//!  * the personal list and the ignored words match exactly, capitalised ("Kot" for "kot") and in
//!    capitals ("KOT"); "Brulion" in the list does not make "brulion" right; the app's name
//!    ("Brulion", German "Brulions") is always listed, and a listed word's English possessive
//!    ("Brulion's", "Brulion’s") is right too;
//!  * a hyphenated word is right when the whole is known, or every part is (a part in capitals —
//!    an acronym, "PDF-y" — counts as right);
//!  * a word followed by '.' ("np.") is right when the word alone or with its dot is known;
//!  * without backends every word is right (nothing to check against).

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use crate::qchar;
use crate::words::{hyphen_parts, normalized_word};

/// One language's dictionary, lent by the host (R7: the dictionaries' files and the platform's
/// checker are not the core's).
pub trait SpellBackend {
    /// The language it checks: a primary language subtag ("pl", "en").
    fn language(&self) -> String;
    /// True when `word` ([`normalized_word`]) is spelled right.
    fn check(&mut self, word: &str) -> bool;
    /// Up to `max` corrections of `word`, the best first.
    fn suggest(&mut self, word: &str, max: usize) -> Vec<String>;
    /// `check` of every word, in order (one request for backends that pay per call: Android).
    fn check_all(&mut self, words: &[String]) -> Vec<bool> {
        words.iter().map(|w| self.check(w)).collect()
    }
}

/// `QString::toLower()` of the first UTF-16 unit and the rest as it is: a character above U+FFFF
/// (whose first unit is a surrogate) stays.
fn lower_first(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(c) if c.len_utf16() == 1 => {
            brulion_util::unicode::to_lower(&c.to_string()) + chars.as_str()
        }
        _ => word.to_owned(),
    }
}

/// "kot" → "Kot": the first character in capitals (`QString::toUpper`, full mapping).
fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(c) => brulion_util::unicode::to_upper(&c.to_string()) + chars.as_str(),
        None => String::new(),
    }
}

/// A small letter in it (`QChar::isLower` of each UTF-16 unit).
fn has_lower(word: &str) -> bool {
    word.chars().any(qchar::unit_is_lower)
}

/// An acronym: two or more letters, none of them small ("PDF", "NASA").
fn is_acronym(word: &str) -> bool {
    word.chars().filter(|&c| qchar::unit_is_letter(c)).count() >= 2 && !has_lower(word)
}

fn without_dot(word: &str) -> &str {
    word.strip_suffix('.').unwrap_or(word)
}

/// The words trimmed and normalised, empty ones left out.
fn normalized_set(words: &[&str]) -> HashSet<String> {
    words
        .iter()
        .map(|w| normalized_word(w.trim()))
        .filter(|n| !n.is_empty())
        .collect()
}

/// True when `word` matches one of `list` by the personal list's letter-case rules: exactly,
/// capitalised ("Kot" for "kot") or in capitals ("KOT" for "kot" and for "Kot").
pub fn matches_word_list(list: &HashSet<String>, word: &str) -> bool {
    if word.is_empty() || list.is_empty() {
        return false;
    }
    if list.contains(word) {
        return true;
    }
    // "Kot" at the start of a sentence for "kot".
    let first_unit_lower = word.chars().next().is_some_and(qchar::unit_is_lower);
    let lowered = lower_first(word);
    if lowered != word && !first_unit_lower && list.contains(&lowered) {
        return true;
    }
    // "KOT" for "kot" and "Kot".
    if has_lower(word) {
        return false;
    }
    let lower = brulion_util::unicode::to_lower(word);
    list.contains(&lower) || list.contains(&capitalised(&lower))
}

/// Damerau–Levenshtein distance (optimal string alignment) of `a` and `b` in UTF-16 units (as
/// the C++ counts a `QString`), at most `limit` + 1.
pub fn edit_distance(a: &str, b: &str, limit: usize) -> usize {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    let (n, m) = (a.len(), b.len());
    if n.abs_diff(m) > limit {
        return limit + 1;
    }
    // Optimal string alignment: three rows.
    let mut before = vec![0usize; m + 1];
    let mut previous: Vec<usize> = (0..=m).collect();
    let mut current = vec![0usize; m + 1];
    for i in 1..=n {
        current[0] = i;
        let mut best = current[0];
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (previous[j] + 1)
                .min(current[j - 1] + 1)
                .min(previous[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(before[j - 2] + 1);
            }
            current[j] = d;
            best = best.min(d);
        }
        if best > limit {
            return limit + 1;
        }
        std::mem::swap(&mut before, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[m].min(limit + 1)
}

/// A backend knowing a fixed list of words — for tests and the editor playground. Matching
/// follows the personal list's letter-case rules; suggestions are the known words nearest by
/// edit distance (at most 2 edits; a transposition is one).
#[derive(Debug, Clone)]
pub struct WordListBackend {
    language: String,
    words: HashSet<String>,
    ordered: Vec<String>,
    asked: Vec<String>,
}

impl WordListBackend {
    pub fn new(language: impl Into<String>, words: &[&str]) -> Self {
        let mut backend = Self {
            language: language.into(),
            words: HashSet::new(),
            ordered: Vec::new(),
            asked: Vec::new(),
        };
        for w in words {
            let n = normalized_word(w);
            if !n.is_empty() && backend.words.insert(n.clone()) {
                backend.ordered.push(n);
            }
        }
        backend
    }

    /// Words checked or suggested for so far (tests: what reached the backend).
    pub fn asked(&self) -> &[String] {
        &self.asked
    }
}

impl SpellBackend for WordListBackend {
    fn language(&self) -> String {
        self.language.clone()
    }

    fn check(&mut self, word: &str) -> bool {
        self.asked.push(word.to_owned());
        matches_word_list(&self.words, word)
    }

    fn suggest(&mut self, word: &str, max: usize) -> Vec<String> {
        self.asked.push(word.to_owned());
        let lower = brulion_util::unicode::to_lower(word);
        let mut found: Vec<(usize, &String)> = self
            .ordered
            .iter()
            .map(|known| {
                (
                    edit_distance(&lower, &brulion_util::unicode::to_lower(known), 2),
                    known,
                )
            })
            .filter(|(d, _)| *d <= 2)
            .collect();
        // Stable: words as near keep the list's order.
        found.sort_by_key(|(d, _)| *d);
        // Hunspell's habit: a capitalised word gets capitalised suggestions.
        let capital = word.chars().next().is_some_and(qchar::unit_is_upper);
        found
            .into_iter()
            .take(max)
            .map(|(_, w)| if capital { capitalised(w) } else { w.clone() })
            .collect()
    }
}

/// A word list normalised once ([`normalized_word`], empty entries left out) that checkers can
/// share without normalising it again: a notebook's page titles and tags are thousands of words,
/// and the editor checks one block at a time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WordList(Arc<HashSet<String>>);

impl WordList {
    pub fn new(words: &[&str]) -> Self {
        Self(Arc::new(normalized_set(words)))
    }

    /// The distinct words.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// True when both are the same list (a clone), not merely equal words.
    pub fn shares(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Several backends at once with the personal word list and the ignored words (see the module's
/// rules). Not thread-safe; backends may be slow: the app runs one on a worker thread.
#[derive(Default)]
pub struct SpellChecker {
    backends: Vec<Box<dyn SpellBackend>>,
    personal: WordList,
    ignored: HashSet<String>,
}

impl std::fmt::Debug for SpellChecker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpellChecker")
            .field("languages", &self.languages())
            .field("personal", &self.personal.len())
            .field("ignored", &self.ignored.len())
            .finish()
    }
}

impl SpellChecker {
    pub fn new() -> Self {
        Self::default()
    }

    /// One backend per language, the first one's suggestions first.
    pub fn set_backends(&mut self, backends: Vec<Box<dyn SpellBackend>>) {
        self.backends = backends;
    }

    /// The languages of the backends, in order.
    pub fn languages(&self) -> Vec<String> {
        self.backends.iter().map(|b| b.language()).collect()
    }

    pub fn has_backends(&self) -> bool {
        !self.backends.is_empty()
    }

    /// The personal word list (replaces the previous one).
    pub fn set_personal_words(&mut self, words: &[&str]) {
        self.personal = WordList::new(words);
    }

    /// The personal word list, normalised already (replaces the previous one).
    pub fn set_personal_list(&mut self, list: WordList) {
        self.personal = list;
    }

    /// Words ignored until the app quits ("Ignore").
    pub fn set_ignored_words(&mut self, words: &[&str]) {
        self.ignored = normalized_set(words);
    }

    fn listed(&self, word: &str) -> bool {
        // The app's own name is never a misspelling (UX benchmark round 5: "Brulion's" underlined
        // in the sample's journal), German's genitive with it.
        static APP_NAME: LazyLock<HashSet<String>> =
            LazyLock::new(|| ["Brulion", "Brulions"].map(str::to_owned).into());
        if matches_word_list(&self.personal.0, word)
            || matches_word_list(&self.ignored, word)
            || matches_word_list(&APP_NAME, word)
        {
            return true;
        }
        // A possessive of a listed word ("Brulion's"; typographic apostrophes are ASCII by now).
        // (`word.chopped(2)`: its last two characters, "'" and an "s" — "S" and "ſ" fold to it.)
        let mut ends = word.char_indices().rev();
        let last = ends.next();
        let apostrophe = ends.next();
        match (last, apostrophe) {
            (Some((_, 's' | 'S' | '\u{17f}')), Some((at, '\''))) if at > 0 => {
                self.listed(&word[..at])
            }
            _ => false,
        }
    }

    fn known_by_backends(&mut self, word: &str) -> bool {
        self.backends.iter_mut().any(|b| b.check(word))
    }

    fn parts_correct(&mut self, word: &str) -> bool {
        let parts = hyphen_parts(word);
        parts.len() >= 2
            && parts
                .iter()
                .all(|part| is_acronym(part) || self.listed(part) || self.known_by_backends(part))
    }

    /// Whether `word` is spelled right (the module's rules). `word` as `checked_text` gives it.
    pub fn is_correct(&mut self, input: &str) -> bool {
        if self.backends.is_empty() {
            return true;
        }
        let dotted = normalized_word(input);
        let word = without_dot(&dotted);
        if word.is_empty() {
            return true;
        }
        if self.listed(word) || (dotted != word && self.listed(&dotted)) {
            return true;
        }
        if self.known_by_backends(word) || (dotted != word && self.known_by_backends(&dotted)) {
            return true;
        }
        self.parts_correct(word)
    }

    /// [`is_correct`](Self::is_correct) of every word; words the backends decide are asked in
    /// one `check_all` each.
    pub fn check_all(&mut self, words: &[&str]) -> Vec<bool> {
        let mut result = vec![true; words.len()];
        if self.backends.is_empty() {
            return result;
        }
        // Every word the lists do not decide goes to each backend in one request; what is left
        // (dots, hyphens) is decided word by word.
        let mut open = Vec::new();
        let mut asked = Vec::new();
        for (i, w) in words.iter().enumerate() {
            let dotted = normalized_word(w);
            let word = without_dot(&dotted);
            if word.is_empty() || self.listed(word) || (dotted != word && self.listed(&dotted)) {
                continue;
            }
            open.push(i);
            asked.push(word.to_owned());
        }
        let mut known = vec![false; asked.len()];
        for b in &mut self.backends {
            let (still, where_): (Vec<String>, Vec<usize>) = asked
                .iter()
                .enumerate()
                .filter(|(k, _)| !known[*k])
                .map(|(k, w)| (w.clone(), k))
                .unzip();
            if still.is_empty() {
                break;
            }
            let answers = b.check_all(&still);
            for (&k, &answer) in where_.iter().zip(&answers) {
                if answer {
                    known[k] = true;
                }
            }
        }
        for (k, &i) in open.iter().enumerate() {
            if known[k] {
                continue;
            }
            let dotted = normalized_word(words[i]);
            let word = without_dot(&dotted).to_owned();
            result[i] =
                (dotted != word && self.known_by_backends(&dotted)) || self.parts_correct(&word);
        }
        result
    }

    /// Corrections of `word`: the backends' suggestions taken in turn (the first backend's best,
    /// the second's best, …), without duplicates and without the word itself, at most `max`.
    pub fn suggestions(&mut self, input: &str, max: usize) -> Vec<String> {
        let normalized = normalized_word(input);
        let word = without_dot(&normalized);
        if word.is_empty() || max == 0 {
            return Vec::new();
        }
        let lists: Vec<Vec<String>> = self
            .backends
            .iter_mut()
            .map(|b| b.suggest(word, max))
            .collect();
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::from([word.to_owned()]);
        let mut rank = 0;
        while out.len() < max {
            let mut any = false;
            for list in &lists {
                let Some(s) = list.get(rank) else { continue };
                any = true;
                if !s.is_empty() && seen.insert(s.clone()) {
                    out.push(s.clone());
                    if out.len() >= max {
                        break;
                    }
                }
            }
            if !any {
                break;
            }
            rank += 1;
        }
        out
    }
}
