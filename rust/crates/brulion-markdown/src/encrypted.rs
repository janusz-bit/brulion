//! Encrypted text in notes (`encrypted.h`; docs/SYNTAX.md §11 "Encrypted text"): the markers of
//! Obsidian's Meld Encrypt plugin, as syntax only — where a fragment is, its version, its public
//! hint and its Base64 payload. Decrypting and encrypting are the `encryption` module's.
//!
//! ```text
//! %%🔐γ 💡hint💡<Base64> 🔐%%     hidden: an Obsidian comment (its reading view shows nothing)
//! 🔐γ 💡hint💡<Base64> 🔐         visible: Obsidian's reading view shows a 🔐 to click
//! ```
//!
//! γ (gamma) is the current format (Meld Encrypt 3.0), β (beta) and α (alpha) older ones, a bare
//! `🔐 ` the oldest. The hint (`💡…💡`) is optional. A fragment never spans lines.
//!
//! # Differences from the C++
//!
//! * Ranges are byte offsets; [`mask_encrypted_fragments`] writes one space per byte (the C++: per
//!   UTF-16 unit), so the masked text keeps its byte length.

use crate::lines::is_line_break;

/// The format of an encrypted fragment, by its marker (Meld Encrypt's `Decryptable.version`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EncryptedVersion {
    /// `%%🔐 ` / `🔐 `: AES-GCM with SHA-256(password) as key and a fixed IV (read only).
    Obsolete = 0,
    /// `%%🔐α `: PBKDF2-SHA256, 1000 rounds, a fixed salt (read only).
    Alpha = 1,
    /// `%%🔐β `: PBKDF2-SHA512, 210 000 rounds, random salt and 16-byte IV (read only).
    Beta = 2,
    /// `%%🔐γ `: v3 — suite, rounds, salt, IV and ciphertext in one payload (written).
    #[default]
    Gamma = 3,
}

/// One encrypted fragment of a text ([`find_encrypted_fragments`]). Ranges are byte offsets.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EncryptedSpan {
    /// The fragment with its markers: from the `%%` or the first 🔐 …
    pub from: usize,
    /// … to after the closing 🔐 (or `%%`).
    pub to: usize,
    /// The Base64 payload.
    pub payload_from: usize,
    pub payload_to: usize,
    pub version: EncryptedVersion,
    /// Written as an Obsidian comment `%%…%%`.
    pub hidden: bool,
    /// The public hint ("" none).
    pub hint: String,
}

/// The marker emoji (U+1F510).
pub const ENCRYPTED_ICON: &str = "\u{1F510}";
/// The hint's mark (U+1F4A1).
pub const ENCRYPTED_HINT_MARK: &str = "\u{1F4A1}";
/// The extension Brulion gives a new encrypted note ("mdenc").
pub const ENCRYPTED_NOTE_EXTENSION: &str = "mdenc";

struct Prefix {
    text: &'static str,
    version: EncryptedVersion,
    hidden: bool,
}

// In Meld Encrypt's order of evaluation (FeatureInplaceConstants._PREFIXES).
const PREFIXES: [Prefix; 8] = [
    Prefix {
        text: "%%\u{1F510}γ ",
        version: EncryptedVersion::Gamma,
        hidden: true,
    },
    Prefix {
        text: "\u{1F510}γ ",
        version: EncryptedVersion::Gamma,
        hidden: false,
    },
    Prefix {
        text: "%%\u{1F510}β ",
        version: EncryptedVersion::Beta,
        hidden: true,
    },
    Prefix {
        text: "\u{1F510}β ",
        version: EncryptedVersion::Beta,
        hidden: false,
    },
    Prefix {
        text: "%%\u{1F510}α ",
        version: EncryptedVersion::Alpha,
        hidden: true,
    },
    Prefix {
        text: "\u{1F510}α ",
        version: EncryptedVersion::Alpha,
        hidden: false,
    },
    Prefix {
        text: "%%\u{1F510} ",
        version: EncryptedVersion::Obsolete,
        hidden: true,
    },
    Prefix {
        text: "\u{1F510} ",
        version: EncryptedVersion::Obsolete,
        hidden: false,
    },
];

const HIDDEN_SUFFIX: &str = " \u{1F510}%%";
const VISIBLE_SUFFIX: &str = " \u{1F510}";

/// The fewest Base64 characters of a version's payload: its smallest ciphertext (an empty text:
/// the tag, plus the IV / salt / header the payload carries).
fn minimum_payload(version: EncryptedVersion) -> usize {
    match version {
        EncryptedVersion::Obsolete => 24, // 16-byte tag
        EncryptedVersion::Alpha => 44,    // 16-byte IV + tag
        EncryptedVersion::Beta => 64,     // 16-byte IV + 16-byte salt + tag
        EncryptedVersion::Gamma => 64,    // 32-byte header + tag
    }
}

fn is_base64_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'+' || c == b'/' || c == b'='
}

/// A fragment starting with `prefix` at `at` of `text` (the prefix matched there already).
fn fragment_at(text: &str, at: usize, prefix: &Prefix) -> Option<EncryptedSpan> {
    let b = text.as_bytes();
    let content_from = at + prefix.text.len();
    // The content ends at the first 🔐 after the prefix (no marker may be inside it), on this line.
    let rest = &text[content_from..];
    let icon_rel = rest.find(ENCRYPTED_ICON)?;
    if rest.as_bytes()[..icon_rel]
        .iter()
        .any(|&c| is_line_break(c))
    {
        return None;
    }
    let icon = content_from + icon_rel;
    if icon < 1 {
        return None;
    }
    let suffix = if prefix.hidden {
        HIDDEN_SUFFIX
    } else {
        VISIBLE_SUFFIX
    };
    let suffix_at = icon - 1; // the suffix's space
    if suffix_at < content_from || !b[suffix_at..].starts_with(suffix.as_bytes()) {
        return None;
    }
    let mut span = EncryptedSpan {
        from: at,
        to: suffix_at + suffix.len(),
        version: prefix.version,
        hidden: prefix.hidden,
        ..EncryptedSpan::default()
    };
    let mut payload_from = content_from;
    if text[content_from..suffix_at].starts_with(ENCRYPTED_HINT_MARK) {
        let hint_from = content_from + ENCRYPTED_HINT_MARK.len();
        // An unclosed hint: no fragment (Meld Encrypt: invalid format).
        let hint_end = hint_from + text[hint_from..suffix_at].find(ENCRYPTED_HINT_MARK)?;
        span.hint = text[hint_from..hint_end].to_string();
        payload_from = hint_end + ENCRYPTED_HINT_MARK.len();
    }
    span.payload_from = payload_from;
    span.payload_to = suffix_at;
    let payload = &b[payload_from..suffix_at];
    if payload.len() < minimum_payload(prefix.version)
        || !payload.iter().all(|&c| is_base64_char(c))
    {
        return None;
    }
    Some(span)
}

/// Does `text` hold a 🔐 at all (a cheap test before [`find_encrypted_fragments`])?
pub fn may_contain_encrypted(text: &str) -> bool {
    text.contains(ENCRYPTED_ICON)
}

/// The encrypted fragments of `text` in order, as Meld Encrypt reads them: a prefix — the hidden
/// one (`%%🔐γ `) before the visible one (`🔐γ `), γ, β, α, then the bare `🔐 ` —, an optional
/// `💡hint💡`, a payload of Base64 characters at least as long as that version's smallest
/// ciphertext (so "🔐 hello 🔐" is no fragment), and the matching suffix (` 🔐%%` after a hidden
/// prefix, ` 🔐` after a visible one), all on one line, with no 🔐 between them. Code spans and
/// fences are not looked at: a renderer masks them first. Linear time; malformed markers are text.
pub fn find_encrypted_fragments(text: &str) -> Vec<EncryptedSpan> {
    let mut out = Vec::new();
    if !may_contain_encrypted(text) {
        return out;
    }
    let mut i = 0;
    while i < text.len() {
        let Some(rel) = text[i..].find(ENCRYPTED_ICON) else {
            break;
        };
        let icon = i + rel;
        // A prefix starts at the icon or two characters before it (`%%`).
        let mut found = None;
        let candidates = [icon.checked_sub(2), Some(icon)];
        'outer: for at in candidates.into_iter().flatten() {
            if at < i || !text.is_char_boundary(at) {
                continue;
            }
            for p in &PREFIXES {
                if text[at..].starts_with(p.text)
                    && let Some(span) = fragment_at(text, at, p)
                {
                    found = Some(span);
                    break 'outer;
                }
            }
        }
        match found {
            Some(span) => {
                i = span.to;
                out.push(span);
            }
            None => i = icon + ENCRYPTED_ICON.len(),
        }
    }
    out
}

/// The fragment at exactly `[from, to)` of `text`, if there is one.
pub fn encrypted_fragment_at(text: &str, from: usize, to: usize) -> Option<EncryptedSpan> {
    if from >= to || to > text.len() {
        return None;
    }
    let part = text.get(from..to)?;
    find_encrypted_fragments(part)
        .into_iter()
        .find(|span| span.from == 0 && span.to == to - from)
        .map(|span| EncryptedSpan {
            from: span.from + from,
            to: span.to + from,
            payload_from: span.payload_from + from,
            payload_to: span.payload_to + from,
            ..span
        })
}

/// The text of a fragment: `version`'s prefix (hidden or visible), the hint between 💡 when there
/// is one, the payload, the suffix — Meld Encrypt's `encodeEncryption()`.
pub fn encrypted_fragment_text(
    version: EncryptedVersion,
    hidden: bool,
    hint: &str,
    payload: &str,
) -> String {
    let mut out = PREFIXES
        .iter()
        .find(|p| p.version == version && p.hidden == hidden)
        .map_or(String::new(), |p| p.text.to_string());
    if !hint.is_empty() {
        out.push_str(ENCRYPTED_HINT_MARK);
        out.push_str(hint);
        out.push_str(ENCRYPTED_HINT_MARK);
    }
    out.push_str(payload);
    out.push_str(if hidden {
        HIDDEN_SUFFIX
    } else {
        VISIBLE_SUFFIX
    });
    out
}

/// May `hint` be written into a fragment: no 🔐, no 💡 and no line break (Meld Encrypt refuses
/// the markers; a line break would end the fragment).
pub fn is_valid_encrypted_hint(hint: &str) -> bool {
    !hint.contains(ENCRYPTED_ICON)
        && !hint.contains(ENCRYPTED_HINT_MARK)
        && !hint.contains(['\n', '\r'])
}

/// `text` with every fragment blanked (spaces; line breaks kept, the byte length unchanged): what
/// the full-text index reads, so ciphertext makes no words.
pub fn mask_encrypted_fragments(text: &str) -> String {
    let spans = find_encrypted_fragments(text);
    if spans.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for span in &spans {
        out.push_str(&text[at..span.from]);
        out.extend(std::iter::repeat_n(' ', span.to - span.from));
        at = span.to;
    }
    out.push_str(&text[at..]);
    out
}

/// `text` with every fragment replaced by `replacement` (plain-text views: "🔒" where the
/// ciphertext was — notifications, copied plain text, link previews).
pub fn replace_encrypted_fragments(text: &str, replacement: &str) -> String {
    let spans = find_encrypted_fragments(text);
    if spans.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for span in &spans {
        out.push_str(&text[at..span.from]);
        out.push_str(replacement);
        at = span.to;
    }
    out.push_str(&text[at..]);
    out
}

/// A whole encrypted note of Meld Encrypt: `.mdenc` (also its older `.encrypted`), any letter case.
pub fn is_encrypted_note_path(path: &str) -> bool {
    [".mdenc", ".encrypted"].iter().any(|ext| {
        path.len() >= ext.len()
            && path.is_char_boundary(path.len() - ext.len())
            && path[path.len() - ext.len()..].eq_ignore_ascii_case(ext)
    })
}
