//! Hashes, HMAC, PBKDF2 and HKDF (C++ `crypto/hash.h`).

use crate::secure::SecureBytes;
use hmac::Hmac;
use sha2::{Digest as _, Sha256, Sha512};

/// The hash functions offered: SHA-256 and SHA-512 (FIPS 180-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hash {
    Sha256,
    Sha512,
}

/// Bytes of a digest: 32 or 64.
pub fn digest_size(hash: Hash) -> usize {
    match hash {
        Hash::Sha256 => 32,
        Hash::Sha512 => 64,
    }
}

/// The digest of `data`.
pub fn digest(hash: Hash, data: &[u8]) -> Vec<u8> {
    match hash {
        Hash::Sha256 => Sha256::digest(data).to_vec(),
        Hash::Sha512 => Sha512::digest(data).to_vec(),
    }
}

/// A digest over data given in pieces.
#[derive(Clone, Debug)]
pub struct Hasher {
    state: HasherState,
}

#[derive(Clone, Debug)]
enum HasherState {
    Sha256(Sha256),
    Sha512(Sha512),
}

impl Hasher {
    pub fn new(hash: Hash) -> Self {
        let state = match hash {
            Hash::Sha256 => HasherState::Sha256(Sha256::new()),
            Hash::Sha512 => HasherState::Sha512(Sha512::new()),
        };
        Self { state }
    }

    pub fn add(&mut self, data: &[u8]) {
        match &mut self.state {
            HasherState::Sha256(h) => h.update(data),
            HasherState::Sha512(h) => h.update(data),
        }
    }

    /// The digest of everything added so far (adding may go on).
    pub fn result(&self) -> Vec<u8> {
        match &self.state {
            HasherState::Sha256(h) => h.clone().finalize().to_vec(),
            HasherState::Sha512(h) => h.clone().finalize().to_vec(),
        }
    }
}

/// HMAC (RFC 2104) of `data` under `key` (any length).
pub fn hmac(hash: Hash, key: &[u8], data: &[u8]) -> Vec<u8> {
    hmac_parts(hash, key, &[data])
}

/// HMAC-`hash` of `parts` (in order) under `key`.
fn hmac_parts(hash: Hash, key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    fn run<M: hmac::Mac + hmac::digest::KeyInit>(key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
        let mut mac = <M as hmac::digest::KeyInit>::new_from_slice(key)
            .expect("HMAC takes keys of any length");
        for part in parts {
            mac.update(part);
        }
        mac.finalize().into_bytes().to_vec()
    }
    match hash {
        Hash::Sha256 => run::<Hmac<Sha256>>(key, parts),
        Hash::Sha512 => run::<Hmac<Sha512>>(key, parts),
    }
}

/// PBKDF2 (RFC 8018 §5.2) with HMAC-`hash`: `length` bytes of key derived from `password` and
/// `salt` with `iterations` rounds (at least 1). Empty for iterations 0 or length 0. Costs
/// `iterations` × the blocks of the key: run it off the interface's thread.
pub fn pbkdf2(
    hash: Hash,
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> SecureBytes {
    if iterations == 0 || length == 0 {
        return SecureBytes::new();
    }
    let mut out = SecureBytes::zeroed(length);
    match hash {
        Hash::Sha256 => {
            pbkdf2::pbkdf2_hmac::<Sha256>(password, salt, iterations, out.as_mut_slice())
        }
        Hash::Sha512 => {
            pbkdf2::pbkdf2_hmac::<Sha512>(password, salt, iterations, out.as_mut_slice())
        }
    }
    out
}

/// HKDF (RFC 5869) with HMAC-`hash`: `length` bytes of key from the input key material `ikm`,
/// `salt` (empty: a block of zeros) and `info`, which tells the keys of one secret apart. Empty
/// for length 0 or more than 255 digests. For keys from a key that is random already (a file's key
/// from the notebook's: docs/SYNC-ENCRYPTION.md) — not from a password ([`pbkdf2`]).
pub fn hkdf(hash: Hash, ikm: &[u8], salt: &[u8], info: &[u8], length: usize) -> SecureBytes {
    if length == 0 || length > 255 * digest_size(hash) {
        return SecureBytes::new();
    }
    let salt = (!salt.is_empty()).then_some(salt);
    let mut out = SecureBytes::zeroed(length);
    let expanded = match hash {
        Hash::Sha256 => hkdf::Hkdf::<Sha256>::new(salt, ikm).expand(info, out.as_mut_slice()),
        Hash::Sha512 => hkdf::Hkdf::<Sha512>::new(salt, ikm).expand(info, out.as_mut_slice()),
    };
    match expanded {
        Ok(()) => out,
        Err(_) => SecureBytes::new(),
    }
}
