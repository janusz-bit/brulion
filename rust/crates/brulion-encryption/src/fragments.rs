//! Encrypted fragments of a note's text (C++ `encryption/fragments.h`): the pure edits behind the
//! editor's "Encrypt selection", the unlocked fragment's "Save", "Decrypt permanently" and "Change
//! password". Content in → content out; the rest of the text is never touched. Ranges are byte
//! offsets (R5), as `brulion_markdown::EncryptedSpan`'s.

use brulion_crypto::{RandomSource, SecureBytes};
use brulion_markdown::{
    EncryptedSpan, EncryptedVersion, encrypted_fragment_text, is_valid_encrypted_hint,
};

use crate::meld::{DEFAULT_ITERATIONS, Decrypted, Failure, decrypt_payload, encrypt_payload};

/// A new fragment (always v3, γ) holding `plaintext` under `password`: hidden `%%🔐γ … 🔐%%` (an
/// Obsidian comment) or visible `🔐γ … 🔐`, with the public `hint` when it is not empty. `None`
/// when the hint is not allowed (`is_valid_encrypted_hint`; the C++ gives "").
pub fn encrypt_fragment(
    plaintext: &str,
    password: &SecureBytes,
    hint: &str,
    hidden: bool,
    random: Option<RandomSource<'_>>,
) -> Option<String> {
    if !is_valid_encrypted_hint(hint) {
        return None;
    }
    Some(encrypted_fragment_text(
        EncryptedVersion::Gamma,
        hidden,
        hint,
        &encrypt_payload(plaintext, password, random, DEFAULT_ITERATIONS),
    ))
}

/// The plaintext of fragment `span` of `text`; `Malformed` for a span that is not in the text (or
/// does not stand on character boundaries).
pub fn decrypt_fragment(text: &str, span: &EncryptedSpan, password: &SecureBytes) -> Decrypted {
    if span.payload_from > span.payload_to {
        return Err(Failure::Malformed);
    }
    let payload = text
        .get(span.payload_from..span.payload_to)
        .ok_or(Failure::Malformed)?;
    decrypt_payload(span.version, payload, password)
}

/// The fragment `span` again with `plaintext` under the same `password`: its hint and visibility
/// kept, its version made γ (an old one is upgraded, as the plugin does when its dialog saves).
pub fn reencrypt_fragment(
    span: &EncryptedSpan,
    plaintext: &str,
    password: &SecureBytes,
    random: Option<RandomSource<'_>>,
) -> Option<String> {
    encrypt_fragment(plaintext, password, &span.hint, span.hidden, random)
}

/// The largest character boundary of `text` not after `at`.
fn floor_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// `text` with `[from, to)` replaced by `replacement` — the edits' common last step. The range is
/// clamped to the text (as the C++'s `qBound`) and a position inside a character moves to its
/// start.
pub fn replace_range(text: &str, from: usize, to: usize, replacement: &str) -> String {
    let from = floor_boundary(text, from);
    let to = floor_boundary(text, to.max(from));
    let mut out = String::with_capacity(text.len() - (to - from) + replacement.len());
    out.push_str(&text[..from]);
    out.push_str(replacement);
    out.push_str(&text[to..]);
    out
}

/// Fragment `span` of `text` under a new password (and hint): the text with that fragment
/// replaced, or why not (`oldPassword` does not open it; a hint the markers forbid is
/// `Malformed`).
pub fn change_fragment_password(
    text: &str,
    span: &EncryptedSpan,
    old_password: &SecureBytes,
    new_password: &SecureBytes,
    new_hint: &str,
    random: Option<RandomSource<'_>>,
) -> Result<String, Failure> {
    let plain = decrypt_fragment(text, span, old_password)?;
    let fragment = encrypt_fragment(&plain, new_password, new_hint, span.hidden, random)
        .ok_or(Failure::Malformed)?;
    Ok(replace_range(text, span.from, span.to, &fragment))
}

/// Fragment `span` of `text` decrypted in place ("Decrypt permanently"): the text with the
/// plaintext where the fragment was, or why not.
pub fn decrypt_in_place(
    text: &str,
    span: &EncryptedSpan,
    password: &SecureBytes,
) -> Result<String, Failure> {
    let plain = decrypt_fragment(text, span, password)?;
    Ok(replace_range(text, span.from, span.to, &plain))
}
