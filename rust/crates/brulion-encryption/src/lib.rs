//! Encrypted notes — the port of the C++ core module `encryption` (`src/core/encryption`;
//! docs/SYNTAX.md §11 "Encrypted text", docs/UI.md "Encrypted notes"): the formats of Obsidian's
//! Meld Encrypt plugin, read in every version it ever wrote and written in its current one, so
//! one notebook opens in both apps. UI-free and pure (randomness and time are given), any
//! thread; the cryptography is `brulion-crypto`'s, the syntax of fragments
//! `brulion_markdown::encrypted`'s. The formats are persisted and synced: written byte for byte
//! as the C++ (and the plugin) writes them (R8).
//!
//! | Module | C++ header | Holds |
//! |---|---|---|
//! | [`meld`] | `meld.h` | [`decrypt_payload`] / [`encrypt_payload`] (an inline fragment's Base64: v0 "obsolete", v1 α, v2 β read; v3 γ read and written), [`payload_iterations`], [`read_note_file`] / [`decrypt_note`] / [`write_note_file`] (a whole `.mdenc` note: JSON 1.0, 2.0 read, 3.0 read and written as the plugin's `JSON.stringify(…, null, 2)`), [`NoteKey`], [`open_note`], [`open_note_with_key`], [`write_note_file_with_key`], [`Failure`], [`failure_message`] |
//! | [`fragments`] | `fragments.h` | [`encrypt_fragment`], [`decrypt_fragment`], [`reencrypt_fragment`], [`replace_range`], [`change_fragment_password`], [`decrypt_in_place`] |
//! | [`keyring`] | `keyring.h` | [`Keyring`]: the passwords of this session, each remembered for the page it unlocked, all forgotten after a time without use |
//!
//! Security rules every caller keeps (docs/ARCHITECTURE.md "Security"): decrypted text lives only
//! in memory — never written to a file, the index, a log, the history or a cache —, and nothing
//! decrypts by itself: only a user's action tries remembered passwords, at most two per fragment
//! (each try costs a key derivation of up to two million rounds, which a hostile synced note could
//! ask for).
//!
//! # Where it matches Qt on purpose
//!
//! * A `.mdenc` file is read by `brulion-qtjson` (`QJsonDocument::fromJson`: a byte order mark
//!   skipped, the last of keys written twice wins, `220000.0` an integer, numbers out of range
//!   refused), so the same files are notes, malformed or unsupported as in the C++.
//! * Sizes are counted in UTF-16 code units, as `QString::size()` ([`MAX_ENCODED_SIZE`]).
//! * The plaintext is decoded as `QStringDecoder(Utf8)` (one U+FFFD per bad byte, a leading BOM
//!   dropped, a character cut short at the end left out): `SecureBytes::to_utf8_string`.
//!
//! # Differences from the C++
//!
//! * Results are `Result`s: [`Decrypted`] is `Result<Plaintext, Failure>` (the C++'s
//!   `Failure::None` is `Ok`), the text a `Zeroizing<String>` wiped when it goes (the C++ leaves
//!   wiping to the caller); [`read_note_file`], [`change_fragment_password`] and
//!   [`decrypt_in_place`] return `Result` instead of an optional with an out-parameter;
//!   [`OpenedNote::failure`] is an `Option`.
//! * [`encrypt_fragment`], [`reencrypt_fragment`] and [`write_note_file_with_key`] give `None`
//!   where the C++ gives an empty string; [`Keyring::expires_at`] `None` where it gives -1;
//!   [`Keyring::candidates`] takes its limit (the C++'s default 2) and a `usize`.
//! * Ranges are byte offsets (R5); a span outside the text or off a character boundary is
//!   `Malformed`; [`replace_range`] moves a position inside a character to its start.
//! * Text is UTF-8: a lone surrogate cannot reach a `&str` (a facade gives U+FFFD, which the
//!   C++'s `toUtf8()` writes for one too), so `JSON.stringify`'s `\uD800` for a hint's lone
//!   surrogate has no counterpart.
//! * [`failure_message`] gives the English source text; the bridge translates it.

#![forbid(unsafe_code)]

pub mod fragments;
pub mod keyring;
pub mod meld;

pub use fragments::{
    change_fragment_password, decrypt_fragment, decrypt_in_place, encrypt_fragment,
    reencrypt_fragment, replace_range,
};
pub use keyring::Keyring;
pub use meld::{
    DEFAULT_ITERATIONS, Decrypted, Failure, MAX_ENCODED_SIZE, MAX_ITERATIONS, MIN_ITERATIONS,
    NoteFile, NoteKey, OpenedNote, Plaintext, decrypt_note, decrypt_payload, derive_note_key,
    encrypt_payload, failure_message, open_note, open_note_with_key, payload_iterations,
    read_note_file, write_note_file, write_note_file_with_key,
};
