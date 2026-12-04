//! SHA-256 and SHA-512 (FIPS 180-4), one-shot and over data given in pieces.

use sha2::{Digest, Sha256, Sha512};

/// The hash functions offered: SHA-256 and SHA-512.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

/// The digest of `data`.
pub fn digest(hash: Hash, data: &[u8]) -> Vec<u8> {
    match hash {
        Hash::Sha256 => Sha256::digest(data).to_vec(),
        Hash::Sha512 => Sha512::digest(data).to_vec(),
    }
}

/// A digest over data given in pieces. Its state (which holds the data's last block) is wiped
/// when it goes, as is every copy `result` makes of it.
#[derive(Debug, Clone)]
pub struct Hasher {
    state: State,
}

#[derive(Debug, Clone)]
enum State {
    Sha256(Sha256),
    Sha512(Sha512),
}

impl Hasher {
    pub fn new(hash: Hash) -> Self {
        let state = match hash {
            Hash::Sha256 => State::Sha256(Sha256::new()),
            Hash::Sha512 => State::Sha512(Sha512::new()),
        };
        Self { state }
    }

    pub fn hash(&self) -> Hash {
        match self.state {
            State::Sha256(_) => Hash::Sha256,
            State::Sha512(_) => Hash::Sha512,
        }
    }

    pub fn add(&mut self, data: &[u8]) {
        match &mut self.state {
            State::Sha256(state) => state.update(data),
            State::Sha512(state) => state.update(data),
        }
    }

    /// The digest of everything added so far (adding may go on).
    pub fn result(&self) -> Vec<u8> {
        match &self.state {
            State::Sha256(state) => state.clone().finalize().to_vec(),
            State::Sha512(state) => state.clone().finalize().to_vec(),
        }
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
