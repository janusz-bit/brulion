//! The core module crypto's hashes (brulion-crypto): `crypto::digest` and `crypto::Hasher` in
//! src/core/crypto/hash.cpp are facades over these — Phase 0's first function in Rust.

use brulion_crypto as crypto;

#[cxx::bridge(namespace = "brulion::rs::crypto")]
mod ffi {
    /// The hash functions: SHA-256 and SHA-512.
    #[derive(Debug)]
    #[repr(u8)]
    enum Hash {
        Sha256 = 0,
        Sha512 = 1,
    }

    extern "Rust" {
        /// Bytes of a digest (32 or 64; 0 for an unknown function).
        fn digest_size(hash: Hash) -> usize;
        /// Writes the digest of `data` into `out`, which holds exactly digest_size(hash) bytes;
        /// false (nothing written) for another size or an unknown function.
        fn digest(hash: Hash, data: &[u8], out: &mut [u8]) -> bool;

        /// A digest over data in pieces; wiped when it goes.
        type Hasher;
        /// A hasher for `hash` (SHA-256 for an unknown function).
        fn hasher_new(hash: Hash) -> Box<Hasher>;
        fn add(self: &mut Hasher, data: &[u8]);
        /// The digest of everything added so far, into `out` as digest() (adding may go on).
        fn result(self: &Hasher, out: &mut [u8]) -> bool;
    }
}

/// Wraps brulion-crypto's hasher for C++.
#[derive(Debug)]
pub struct Hasher(crypto::Hasher);

fn hash_of(hash: ffi::Hash) -> Option<crypto::Hash> {
    match hash {
        ffi::Hash::Sha256 => Some(crypto::Hash::Sha256),
        ffi::Hash::Sha512 => Some(crypto::Hash::Sha512),
        _ => None,
    }
}

fn digest_size(hash: ffi::Hash) -> usize {
    hash_of(hash).map_or(0, crypto::Hash::digest_size)
}

fn digest(hash: ffi::Hash, data: &[u8], out: &mut [u8]) -> bool {
    let Some(hash) = hash_of(hash) else {
        return false;
    };
    if out.len() != hash.digest_size() {
        return false;
    }
    out.copy_from_slice(&crypto::digest(hash, data));
    true
}

fn hasher_new(hash: ffi::Hash) -> Box<Hasher> {
    Box::new(Hasher(crypto::Hasher::new(
        hash_of(hash).unwrap_or(crypto::Hash::Sha256),
    )))
}

impl Hasher {
    fn add(&mut self, data: &[u8]) {
        self.0.add(data);
    }

    fn result(&self, out: &mut [u8]) -> bool {
        if out.len() != self.0.hash().digest_size() {
            return false;
        }
        out.copy_from_slice(&self.0.result());
        true
    }
}
