//! Stored hashes of short secrets: the app lock's PIN (C++ `crypto/secrethash.h`).
//!
//! The format is persisted (R8): `pbkdf2-sha512$<iterations>$<salt, Base64>$<hash, Base64>`, in
//! the app's settings (`QSettings`' INI) and read by the CLI.

use crate::base64::{Base64Mode, decode_base64, encode_base64};
use crate::hash::{Hash, pbkdf2};
use crate::random::{RandomSource, random_bytes};
use crate::secure::{SecureBytes, constant_time_equals};

/// Rounds of PBKDF2-HMAC-SHA512 for a new hash: about 0.1 s on a laptop, 0.3–0.5 s on a phone.
pub const DEFAULT_SECRET_ITERATIONS: u32 = 210_000;
/// The fewest rounds a stored hash may name ([`verify_secret`] refuses others: a forged setting
/// must neither weaken the hash nor stall the app).
pub const MIN_SECRET_ITERATIONS: u32 = 10_000;
/// The most rounds a stored hash may name.
pub const MAX_SECRET_ITERATIONS: u32 = 10_000_000;

const SCHEME: &str = "pbkdf2-sha512";
const SALT_SIZE: usize = 16;
const HASH_SIZE: usize = 32;

/// A stored hash taken apart.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SecretHash {
    pub iterations: u32,
    /// 16 bytes.
    pub salt: Vec<u8>,
    /// 32 bytes.
    pub hash: Vec<u8>,
}

/// A salted slow hash of `secret` (its UTF-8; NFC is the caller's business) as one printable
/// string: `pbkdf2-sha512$<iterations>$<salt, Base64>$<hash, Base64>` — 16 random bytes of salt
/// (`random`, `None`: the system's), 32 bytes of PBKDF2-HMAC-SHA512. Empty for an empty secret or
/// iterations outside [`MIN_SECRET_ITERATIONS`]…[`MAX_SECRET_ITERATIONS`].
pub fn hash_secret(secret: &str, random: Option<RandomSource<'_>>, iterations: u32) -> String {
    if secret.is_empty() || !(MIN_SECRET_ITERATIONS..=MAX_SECRET_ITERATIONS).contains(&iterations) {
        return String::new();
    }
    let salt = random_bytes(SALT_SIZE, random);
    let password = SecureBytes::from_utf8(secret);
    let key = pbkdf2(
        Hash::Sha512,
        password.as_slice(),
        &salt,
        iterations,
        HASH_SIZE,
    );
    format!(
        "{SCHEME}${iterations}${}${}",
        encode_base64(&salt),
        encode_base64(key.as_slice())
    )
}

/// The parts of a string [`hash_secret`] made; `None` for anything else (another scheme, Base64
/// that is not canonical, other lengths, rounds out of bounds).
pub fn parse_secret_hash(stored: &str) -> Option<SecretHash> {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 4 || parts[0] != SCHEME {
        return None;
    }
    // Digits only: no sign, no spaces, no leading zero.
    let rounds = parts[1];
    if rounds.is_empty()
        || rounds.len() > 9
        || rounds.starts_with('0')
        || !rounds.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let iterations: u32 = rounds.parse().ok()?;
    if !(MIN_SECRET_ITERATIONS..=MAX_SECRET_ITERATIONS).contains(&iterations) {
        return None;
    }
    let salt = decode_base64(parts[2], Base64Mode::Strict)?;
    let hash = decode_base64(parts[3], Base64Mode::Strict)?;
    if salt.len() != SALT_SIZE || hash.len() != HASH_SIZE {
        return None;
    }
    Some(SecretHash {
        iterations,
        salt,
        hash,
    })
}

/// Does `secret` match `stored` ([`hash_secret`]'s string)? The hashes are compared in constant
/// time; a malformed `stored` matches nothing.
pub fn verify_secret(stored: &str, secret: &str) -> bool {
    let Some(parsed) = parse_secret_hash(stored) else {
        return false;
    };
    if secret.is_empty() {
        return false;
    }
    let password = SecureBytes::from_utf8(secret);
    let key = pbkdf2(
        Hash::Sha512,
        password.as_slice(),
        &parsed.salt,
        parsed.iterations,
        HASH_SIZE,
    );
    constant_time_equals(key.as_slice(), &parsed.hash)
}
