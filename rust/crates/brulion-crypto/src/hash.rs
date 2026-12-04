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

impl Hash {
    /// Bytes of a digest: 32 or 64.
    pub const fn digest_size(self) -> usize {
        match self {
            Hash::Sha256 => 32,
            Hash::Sha512 => 64,
        }
    }
}

/// Bytes of a digest: 32 or 64 (C++ `crypto::digestSize`).
pub fn digest_size(hash: Hash) -> usize {
    hash.digest_size()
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

    /// The hash function it computes.
    pub fn hash(&self) -> Hash {
        match self.state {
            HasherState::Sha256(_) => Hash::Sha256,
            HasherState::Sha512(_) => Hash::Sha512,
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    // The rows of tests/core/crypto/tst_crypto.cpp's sha_data (FIPS 180-4's examples), plus Polish
    // text; every value checked against `sha256sum` / `sha512sum`.
    const ROWS: &[(Hash, &[u8], &str)] = &[
        (
            Hash::Sha256,
            b"",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            Hash::Sha256,
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            Hash::Sha256,
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
        (
            Hash::Sha256,
            "Zażółć gęślą jaźń".as_bytes(),
            "bc5348fd7c2dd8bbf411f0b9268265f7c2e0d31ebf314695882b8170c7e1e9d7",
        ),
        (
            Hash::Sha512,
            b"",
            "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce\
             47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e",
        ),
        (
            Hash::Sha512,
            b"abc",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ),
        (
            Hash::Sha512,
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
            "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018\
             501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909",
        ),
    ];

    #[test]
    fn vectors() {
        for &(hash, data, want) in ROWS {
            let got = digest(hash, data);
            assert_eq!(got.len(), hash.digest_size());
            assert_eq!(
                hex(&got),
                want,
                "{hash:?} of {:?}",
                String::from_utf8_lossy(data)
            );
        }
    }

    #[test]
    fn million_a() {
        let data = vec![b'a'; 1_000_000];
        assert_eq!(
            hex(&digest(Hash::Sha256, &data)),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
        assert_eq!(
            hex(&digest(Hash::Sha512, &data)),
            "e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973eb\
             de0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b"
        );
    }

    #[test]
    fn in_pieces_across_block_boundaries() {
        // Pieces across block boundaries give the one-shot digest; result() can be read twice.
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 + 3) as u8).collect();
        for hash in [Hash::Sha256, Hash::Sha512] {
            for piece in [1, 3, 55, 56, 63, 64, 65, 111, 112, 127, 128, 129, 999] {
                let mut hasher = Hasher::new(hash);
                assert_eq!(hasher.hash(), hash);
                for chunk in data.chunks(piece) {
                    hasher.add(chunk);
                }
                assert_eq!(hasher.result(), digest(hash, &data), "{hash:?} by {piece}");
                assert_eq!(hasher.result(), digest(hash, &data), "read twice");
            }
            // Adding goes on after a result.
            let mut hasher = Hasher::new(hash);
            hasher.add(b"ab");
            let _ = hasher.result();
            hasher.add(b"c");
            assert_eq!(hasher.result(), digest(hash, b"abc"));
            // Nothing added: the empty digest; an empty piece changes nothing.
            let mut empty = Hasher::new(hash);
            empty.add(b"");
            assert_eq!(empty.result(), digest(hash, b""));
        }
    }
}
