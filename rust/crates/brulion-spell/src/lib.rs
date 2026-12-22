//! Spell checking of notes — the port of the C++ core module `spell` (`src/core/spell`;
//! docs/UI.md "Spell checking"), GUI-free. The dictionaries come from the host (R7): Hunspell and
//! Android's spell checker are [`SpellBackend`]s the platform implements.
//!
//! | Module | C++ header | Holds |
//! |---|---|---|
//! | [`words`] | `spellwords.h` | [`find_words`] / [`word_at`] ([`WordSpan`]): the words of one line of Markdown worth checking; [`checked_text`], [`normalized_word`], [`hyphen_parts`] |
//! | [`checker`] | `spellchecker.h` | [`SpellBackend`], [`WordListBackend`], [`SpellChecker`] (several languages at once, the personal word list and the ignored words, hyphenated words, "np."), [`WordList`] (a personal list normalised once), [`matches_word_list`], [`edit_distance`] |
//! | [`languages`] | `languages.h` | [`resolve_languages`], [`primary_language`] |
//! | [`encoding`] | `dictencoding.h` | [`encode_dictionary_text`] / [`decode_dictionary_text`] / [`is_known_dictionary_encoding`]: UTF-8, ISO8859-1, -2, -15 |
//!
//! # Where it matches Qt on purpose
//!
//! * Characters are classed as `QChar` classes them (`isLetter`, `isNumber`, `isLower`,
//!   `isUpper`, `isTitleCase`, marks: by general category); where the C++ looks at one UTF-16
//!   unit of a `QString` (the letter-case rules of word lists, acronyms, a suggestion's capital)
//!   a character above U+FFFF is no letter, as its surrogates are none to Qt.
//! * The patterns were PCRE2's without Unicode properties: `\s` and `\d` are ASCII, `$` also
//!   before a final line break; the lookahead after a task keyword is checked by hand.
//!   The shortcut and key-name patterns were compiled with Unicode properties (`\s` is Unicode's,
//!   look-arounds): they go through `brulion_text::unicode_regex`.
//! * `tests/qt_oracle.txt.gz` was written before the C++ listed the app's name ("Brulion" is right,
//!   so is its possessive): its 68 checks of the words "Brulion" and "BRULION" are dropped until the
//!   oracle is written again by a machine that builds the C++ (`tests/oracle/generate.py`).
//! * Upper and lower case are `QString::toUpper`/`toLower`'s full mappings; edit distances are
//!   counted in UTF-16 units; invalid UTF-8 in a dictionary is read as `QString::fromUtf8` reads
//!   it.
//!
//! # Differences from the C++
//!
//! * Word spans are byte offsets (R5); the syntax masked out is one space per byte (the C++: per
//!   UTF-16 unit), so the prose keeps its byte length.
//! * Text is UTF-8: a lone surrogate cannot reach Rust.
//! * `SpellBackend` is a trait whose methods take `&mut self` (the C++'s virtual class);
//!   `max` counts are `usize`; lists are slices of `&str`.

#![forbid(unsafe_code)]

pub mod checker;
pub mod dictionaries;
pub mod encoding;
pub mod hunspell;
pub mod languages;
mod qchar;
pub mod words;

pub use checker::{
    SpellBackend, SpellChecker, WordList, WordListBackend, edit_distance, matches_word_list,
};
pub use dictionaries::{
    BUNDLED_DICTIONARY_FOLDER, BUNDLED_ONLY_ENV, SpellDictionary, bundled_dictionary_dirs,
    dictionary_dirs, expand_libreoffice_extension_dirs, find_dictionaries, system_dictionary_dirs,
};
pub use encoding::{decode_dictionary_text, encode_dictionary_text, is_known_dictionary_encoding};
pub use hunspell::{
    HunspellBackend, HunspellDictionary, HunspellError, decode_hunspell_files, detect_aff_encoding,
};
pub use languages::{primary_language, resolve_languages};
pub use words::{WordSpan, checked_text, find_words, hyphen_parts, normalized_word, word_at};
