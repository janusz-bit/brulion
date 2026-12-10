//! Pure-Rust Hunspell `.aff`/`.dic` reader over [`spellbook`] with Brulion's 8-bit dictionary
//! encoding support ([`crate::encoding`]: UTF-8, ISO8859-1, ISO8859-2, ISO8859-15).
//!
//! Real desktop dictionaries — notably Polish (`pl_PL`, `SET ISO8859-2`) and older German/English
//! dictionaries (`SET ISO8859-1`) — are encoded in 8-bit character sets, while `spellbook`
//! operates on UTF-8 `&str`. This module inspects the `.aff` `SET` directive, decodes both files
//! into UTF-8 through [`crate::encoding::decode_dictionary_text`], and wraps the compiled
//! [`spellbook::Dictionary`] in a thread-safe [`HunspellDictionary`] and [`HunspellBackend`].

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use crate::checker::SpellBackend;
use crate::encoding::{decode_dictionary_text, is_known_dictionary_encoding};
use crate::languages::primary_language;

/// Longer "words" are skipped (matching the legacy Hunspell wrapper: suggestions grow rapidly with
/// length and 100+ character tokens are almost never natural-language prose).
const MAX_WORD_LENGTH: usize = 100;

/// Failure while reading, decoding, or compiling a Hunspell `.aff`/`.dic` dictionary pair.
#[derive(Debug)]
pub enum HunspellError {
    /// Failed to read the `.aff` or `.dic` file from disk.
    Io(std::io::Error),
    /// The `.aff` `SET` directive names an encoding outside [`crate::encoding`].
    UnsupportedEncoding(String),
    /// `spellbook` rejected the `.aff` or `.dic` syntax.
    Parse(spellbook::ParseDictionaryError),
}

impl fmt::Display for HunspellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "failed to read Hunspell dictionary: {err}"),
            Self::UnsupportedEncoding(enc) => {
                write!(f, "unsupported Hunspell dictionary encoding: {enc}")
            }
            Self::Parse(err) => write!(f, "failed to parse Hunspell dictionary: {err}"),
        }
    }
}

impl std::error::Error for HunspellError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::UnsupportedEncoding(_) | Self::Parse(_) => None,
        }
    }
}

/// Extracts the encoding token from the first `SET <encoding>` directive in raw `.aff` bytes.
pub fn detect_aff_encoding(aff_bytes: &[u8]) -> Option<Vec<u8>> {
    let bytes = aff_bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(aff_bytes);
    for raw_line in bytes.split(|&b| b == b'\n') {
        let line = trim_ascii_bytes(raw_line);
        if line.is_empty() || line.starts_with(b"#") {
            continue;
        }
        let mut tokens = line
            .split(u8::is_ascii_whitespace)
            .filter(|part| !part.is_empty());
        let Some(directive) = tokens.next() else {
            continue;
        };
        if directive.eq_ignore_ascii_case(b"SET")
            && let Some(encoding) = tokens.next()
        {
            return Some(encoding.to_vec());
        }
    }
    None
}

fn trim_ascii_bytes(mut bytes: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = bytes.split_first() {
        if first.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = bytes.split_last() {
        if last.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

/// Decodes raw `.aff` and `.dic` bytes into UTF-8 strings according to the `.aff` `SET` directive.
///
/// When no `SET` directive is present, valid UTF-8 files stay UTF-8 and non-UTF-8 files default to
/// `ISO8859-1` (Hunspell's legacy default).
pub fn decode_hunspell_files(
    aff_bytes: &[u8],
    dic_bytes: &[u8],
) -> Result<(String, String), HunspellError> {
    if let Some(enc) = detect_aff_encoding(aff_bytes) {
        if !is_known_dictionary_encoding(&enc) {
            return Err(HunspellError::UnsupportedEncoding(
                String::from_utf8_lossy(&enc).into_owned(),
            ));
        }
        let aff = decode_dictionary_text(aff_bytes, &enc);
        let dic = decode_dictionary_text(dic_bytes, &enc);
        return Ok((aff, dic));
    }

    if let (Ok(aff), Ok(dic)) = (
        std::str::from_utf8(aff_bytes),
        std::str::from_utf8(dic_bytes),
    ) {
        return Ok((aff.to_owned(), dic.to_owned()));
    }

    Ok((
        decode_dictionary_text(aff_bytes, b"ISO8859-1"),
        decode_dictionary_text(dic_bytes, b"ISO8859-1"),
    ))
}

/// Compiled, immutable Hunspell dictionary safe to share across [`HunspellBackend`] handles via
/// [`Arc`].
pub struct HunspellDictionary {
    language: String,
    name: String,
    dict: spellbook::Dictionary,
}

impl fmt::Debug for HunspellDictionary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HunspellDictionary")
            .field("language", &self.language)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl HunspellDictionary {
    /// Compiles a Hunspell dictionary from raw `.aff` and `.dic` file bytes.
    pub fn from_bytes(
        language: impl Into<String>,
        name: impl Into<String>,
        aff_bytes: &[u8],
        dic_bytes: &[u8],
    ) -> Result<Self, HunspellError> {
        let raw_lang = language.into();
        let lang = {
            let p = primary_language(&raw_lang);
            if p.is_empty() {
                raw_lang.trim().to_ascii_lowercase()
            } else {
                p
            }
        };
        let (aff_utf8, dic_utf8) = decode_hunspell_files(aff_bytes, dic_bytes)?;
        let dict =
            spellbook::Dictionary::new(&aff_utf8, &dic_utf8).map_err(HunspellError::Parse)?;
        Ok(Self {
            language: lang,
            name: name.into(),
            dict,
        })
    }

    /// Reads and compiles a Hunspell `.aff`/`.dic` pair from disk.
    pub fn from_paths(
        language: impl Into<String>,
        name: impl Into<String>,
        aff_path: &Path,
        dic_path: &Path,
    ) -> Result<Self, HunspellError> {
        let aff_bytes = std::fs::read(aff_path).map_err(HunspellError::Io)?;
        let dic_bytes = std::fs::read(dic_path).map_err(HunspellError::Io)?;
        Self::from_bytes(language, name, &aff_bytes, &dic_bytes)
    }

    /// Primary language subtag (e.g. `"pl"`, `"en"`, `"de"`).
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Dictionary identifier (e.g. `"pl_PL"`, `"en_US"`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns `true` when `word` is accepted by the Hunspell dictionary.
    pub fn check(&self, word: &str) -> bool {
        if word.chars().count() > MAX_WORD_LENGTH {
            return true;
        }
        self.dict.check(word)
    }

    /// Returns up to `max` spelling suggestions for `word`.
    pub fn suggest(&self, word: &str, max: usize) -> Vec<String> {
        if max == 0 || word.chars().count() > MAX_WORD_LENGTH {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.dict.suggest(word, &mut out);
        out.truncate(max);
        out
    }
}

/// [`SpellBackend`] backed by a shared [`HunspellDictionary`].
#[derive(Debug, Clone)]
pub struct HunspellBackend {
    dict: Arc<HunspellDictionary>,
}

impl HunspellBackend {
    /// Creates a backend borrowing a pre-compiled [`HunspellDictionary`].
    pub fn new(dict: Arc<HunspellDictionary>) -> Self {
        Self { dict }
    }

    /// Compiles a Hunspell dictionary from raw `.aff`/`.dic` bytes and wraps it as a backend.
    pub fn from_bytes(
        language: impl Into<String>,
        name: impl Into<String>,
        aff_bytes: &[u8],
        dic_bytes: &[u8],
    ) -> Result<Self, HunspellError> {
        HunspellDictionary::from_bytes(language, name, aff_bytes, dic_bytes)
            .map(|d| Self::new(Arc::new(d)))
    }

    /// Reads and compiles a Hunspell `.aff`/`.dic` pair from disk and wraps it as a backend.
    pub fn from_paths(
        language: impl Into<String>,
        name: impl Into<String>,
        aff_path: &Path,
        dic_path: &Path,
    ) -> Result<Self, HunspellError> {
        HunspellDictionary::from_paths(language, name, aff_path, dic_path)
            .map(|d| Self::new(Arc::new(d)))
    }

    /// Accesses the underlying shared dictionary.
    pub fn dictionary(&self) -> &Arc<HunspellDictionary> {
        &self.dict
    }
}

impl SpellBackend for HunspellBackend {
    fn language(&self) -> String {
        self.dict.language().to_owned()
    }

    fn check(&mut self, word: &str) -> bool {
        self.dict.check(word)
    }

    fn suggest(&mut self, word: &str, max: usize) -> Vec<String> {
        self.dict.suggest(word, max)
    }
}
