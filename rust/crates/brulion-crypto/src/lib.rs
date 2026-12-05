//! The cryptographic primitives of Brulion — the port of the C++ core module `crypto`
//! (`src/core/crypto`, docs/ARCHITECTURE.md "Security").
//!
//! Small, UI-free and pure, for any module that needs them (encrypted notes: `encryption`; the app
//! lock's PIN: `applock`; the end-to-end encrypted sync: docs/SYNC-ENCRYPTION.md). Nothing here
//! keeps state between calls or reads the clock; randomness comes from a [`RandomSource`] the caller
//! may give (tests pass a fixed one), else from the system's generator. Any thread.
//!
//! The C++ calls it already for SHA-2: `crypto::digest`, `crypto::digestSize` and `crypto::Hasher`
//! are facades over [`digest`], [`Hash::digest_size`] and [`Hasher`] through brulion-bridge
//! (docs/RUST.md, Phase 0's first function in Rust; `tst_crypto_differential` checks them against
//! BearSSL). The rest follows with the module's move (Phase 1).
//!
//! The algorithms are RustCrypto's, constant-time and without C: AES (`aes`, bitsliced without
//! tables, or the CPU's AES instructions), GHASH (`ghash`), SHA-256 / SHA-512 (`sha2`), HMAC,
//! PBKDF2, HKDF, CMAC and AES-SIV (`aes-siv`). GCM itself is composed here from AES and GHASH, as
//! the C++ composes BearSSL's, because GCM must take an IV of any length at run time (Meld
//! Encrypt's older 16-byte IVs; the `aes-gcm` crate fixes the IV's length in its type).
//!
//! | Module | C++ header | Holds |
//! |---|---|---|
//! | [`secure`] | `secure.h` | [`SecureBytes`] (a buffer wiped when it goes), [`wipe`], [`constant_time_equals`] |
//! | [`random`] | `random.h` | [`RandomSource`], [`system_random`], [`random_bytes`] |
//! | [`base64`] | `base64.h` | [`encode_base64`], [`decode_base64`] (strict or as `atob()`), base32 |
//! | [`hash`] | `hash.h` | [`Hash`], [`digest`], [`Hasher`], [`hmac`], [`pbkdf2`], [`hkdf`] |
//! | [`aesgcm`] | `aead.h` | [`aesgcm::seal`] / [`aesgcm::open`]: AES-128/192/256-GCM, any IV length |
//! | [`aescmac`], [`aessiv`] | `siv.h` | AES-CMAC (RFC 4493), AES-SIV (RFC 5297) |
//! | [`secrethash`] | `secrethash.h` | [`hash_secret`] / [`verify_secret`]: `pbkdf2-sha512$<iterations>$<salt>$<hash>` |
//!
//! What a caller must know (as for the C++):
//!  * Secrets travel as [`SecureBytes`]: keys, passwords as UTF-8, decrypted bytes.
//!  * Comparisons of secrets (tags, hashes) are constant-time; only lengths, which are public, end
//!    a comparison early.
//!  * Nothing here logs. Callers never put a secret, a key or decrypted text into a log message.
//!
//! # Differences from the C++ (known, deliberate)
//!
//!  * Text is UTF-8 (`&str`), never UTF-16: [`SecureBytes::from_utf8`] cannot meet a lone
//!    surrogate (the C++ writes U+FFFD for one, as the browser's `TextEncoder` does); a facade
//!    converting a `QString` with a lone surrogate gives U+FFFD in the same place
//!    (`String::from_utf16_lossy`), so the bytes agree.
//!  * The intermediate states of SHA-2 and HMAC inside `sha2`, `hmac`, `pbkdf2` and `hkdf` are not
//!    wiped when they go (RustCrypto's `sha2` 0.10 has no `zeroize`); the C++ wipes BearSSL's
//!    contexts. Keys, AES key schedules, GHASH keys, PBKDF2's and HKDF's outputs and every
//!    [`SecureBytes`] are wiped.
//!  * `wipe(QString &)` and `wipe(QByteArray &)` (Qt's implicitly shared buffers) have no
//!    counterpart: Rust owns its buffers, so [`wipe`] on the slice and dropping a [`SecureBytes`]
//!    or a `Zeroizing` value cover them.

#![forbid(unsafe_code)]

pub mod base64;
pub mod hash;
pub mod random;
pub mod secrethash;
pub mod secure;

mod aead;
mod siv;

pub use aead::aesgcm;
pub use base64::{Base64Mode, decode_base32, decode_base64, encode_base32, encode_base64};
pub use hash::{Hash, Hasher, digest, digest_size, hkdf, hmac, pbkdf2};
pub use random::{RandomSource, random_bytes, system_random};
pub use secrethash::{
    DEFAULT_SECRET_ITERATIONS, MAX_SECRET_ITERATIONS, MIN_SECRET_ITERATIONS, SecretHash,
    hash_secret, parse_secret_hash, verify_secret,
};
pub use secure::{SecureBytes, constant_time_equals, wipe};
pub use siv::{aescmac, aessiv};

/// The SHA-256 digest of `data` (FIPS 180-4): the plain form for callers that need one hash.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    use sha2::Digest as _;
    sha2::Sha256::digest(data).into()
}

/// The SHA-256 digest of `data` in lowercase hexadecimal (64 characters).
pub fn sha256_hex(data: &[u8]) -> String {
    to_hex(&sha256(data))
}

/// `bytes` in lowercase hexadecimal, two digits a byte (`QByteArray::toHex()`).
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 15)]));
    }
    out
}

/// The bytes of hexadecimal `text` (either case, an even number of digits), `None` for anything
/// else. Stricter than `QByteArray::fromHex()`, which skips what is not a digit.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    pairs
        .iter()
        .map(|&[high, low]| Some(value(high)? << 4 | value(low)?))
        .collect()
}
