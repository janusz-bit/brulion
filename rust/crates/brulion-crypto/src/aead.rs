//! Authenticated encryption: AES-GCM (C++ `crypto/aead.h`).

/// AES-GCM (NIST SP 800-38D), composed from RustCrypto's constant-time AES and GHASH so that the
/// IV's length is free at run time.
pub mod aesgcm {
    use crate::secure::SecureBytes;
    use aes::cipher::{BlockEncrypt, KeyInit, generic_array::GenericArray};
    use aes::{Aes128, Aes192, Aes256};
    use ghash::GHash;
    use ghash::universal_hash::UniversalHash as _;
    use subtle::ConstantTimeEq as _;
    use zeroize::Zeroize as _;

    /// Bytes of the authentication tag sealed after the ciphertext (128 bits, the full tag).
    pub const TAG_SIZE: usize = 16;
    /// The IV length GCM is made for (96 bits): any other is hashed into one first (NIST SP
    /// 800-38D), which Meld Encrypt's older formats use (16 bytes).
    pub const STANDARD_IV_SIZE: usize = 12;

    /// Is `size` a key size of AES: 16, 24 or 32 bytes.
    pub fn is_key_size(size: usize) -> bool {
        matches!(size, 16 | 24 | 32)
    }

    type Block = [u8; 16];

    /// AES under one key, its schedule zeroed when it goes (`aes`'s `zeroize` feature).
    enum Aes {
        A128(Box<Aes128>),
        A192(Box<Aes192>),
        A256(Box<Aes256>),
    }

    impl Aes {
        fn new(key: &[u8]) -> Option<Self> {
            Some(match key.len() {
                16 => Self::A128(Box::new(Aes128::new_from_slice(key).ok()?)),
                24 => Self::A192(Box::new(Aes192::new_from_slice(key).ok()?)),
                32 => Self::A256(Box::new(Aes256::new_from_slice(key).ok()?)),
                _ => return None,
            })
        }

        fn encrypt_blocks(&self, blocks: &mut [GenericArray<u8, aes::cipher::consts::U16>]) {
            match self {
                Self::A128(aes) => aes.encrypt_blocks(blocks),
                Self::A192(aes) => aes.encrypt_blocks(blocks),
                Self::A256(aes) => aes.encrypt_blocks(blocks),
            }
        }

        fn encrypt(&self, block: &Block) -> Block {
            let mut b = [GenericArray::clone_from_slice(block)];
            self.encrypt_blocks(&mut b);
            b[0].into()
        }
    }

    /// One GCM run: the key, the hash key H and the pre-counter block J0.
    struct Gcm {
        aes: Aes,
        h: Block,
        j0: Block,
    }

    impl Drop for Gcm {
        fn drop(&mut self) {
            self.h.zeroize();
            self.j0.zeroize();
        }
    }

    impl Gcm {
        fn new(key: &[u8], iv: &[u8]) -> Option<Self> {
            if iv.is_empty() {
                return None;
            }
            let aes = Aes::new(key)?;
            let h = aes.encrypt(&[0; 16]);
            let mut j0 = [0; 16];
            if iv.len() == STANDARD_IV_SIZE {
                j0[..12].copy_from_slice(iv);
                j0[15] = 1;
            } else {
                // J0 = GHASH(IV ‖ 0^(s+64) ‖ [len(IV)]64).
                let mut ghash = GHash::new(&h.into());
                ghash.update_padded(iv);
                let mut lengths = [0u8; 16];
                lengths[8..].copy_from_slice(&(iv.len() as u64 * 8).to_be_bytes());
                ghash.update(&[lengths.into()]);
                j0 = ghash.finalize().into();
            }
            Some(Self { aes, h, j0 })
        }

        /// XOR `data` with the key stream of GCTR from inc32(J0).
        fn ctr(&self, data: &mut [u8]) {
            const PARALLEL: usize = 8;
            let mut counter =
                u32::from_be_bytes([self.j0[12], self.j0[13], self.j0[14], self.j0[15]]);
            let mut stream = [GenericArray::default(); PARALLEL];
            for chunk in data.chunks_mut(16 * PARALLEL) {
                let blocks = chunk.len().div_ceil(16);
                for block in stream.iter_mut().take(blocks) {
                    counter = counter.wrapping_add(1);
                    block[..12].copy_from_slice(&self.j0[..12]);
                    block[12..].copy_from_slice(&counter.to_be_bytes());
                }
                self.aes.encrypt_blocks(&mut stream[..blocks]);
                for (bytes, key) in chunk.chunks_mut(16).zip(stream.iter()) {
                    for (b, k) in bytes.iter_mut().zip(key.iter()) {
                        *b ^= k;
                    }
                }
            }
            for block in &mut stream {
                block.as_mut_slice().zeroize();
            }
        }

        /// The tag over `aad` and `ciphertext`.
        fn tag(&self, aad: &[u8], ciphertext: &[u8]) -> Block {
            let mut ghash = GHash::new(&self.h.into());
            ghash.update_padded(aad);
            ghash.update_padded(ciphertext);
            let mut lengths = [0u8; 16];
            lengths[..8].copy_from_slice(&(aad.len() as u64 * 8).to_be_bytes());
            lengths[8..].copy_from_slice(&(ciphertext.len() as u64 * 8).to_be_bytes());
            ghash.update(&[lengths.into()]);
            let s: Block = ghash.finalize().into();
            let mut tag = self.aes.encrypt(&self.j0);
            for (t, x) in tag.iter_mut().zip(s.iter()) {
                *t ^= x;
            }
            tag
        }
    }

    /// AES-GCM encryption (NIST SP 800-38D) of `plaintext` with `key` (16, 24 or 32 bytes:
    /// AES-128, -192, -256) and `iv` (not empty; never use one twice with a key), authenticating
    /// `aad` too: the ciphertext followed by the 16-byte tag — WebCrypto's and Meld Encrypt's
    /// layout. Empty for a wrong key size or an empty IV (an empty plaintext still gives the
    /// 16-byte tag).
    pub fn seal(key: &[u8], iv: &[u8], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
        let Some(gcm) = Gcm::new(key, iv) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(plaintext.len() + TAG_SIZE);
        out.extend_from_slice(plaintext);
        gcm.ctr(&mut out);
        let tag = gcm.tag(aad, &out);
        out.extend_from_slice(&tag);
        out
    }

    /// The plaintext of `sealed` (ciphertext + tag, as [`seal`] makes it), `None` when the tag
    /// does not match — a wrong key, another IV or AAD, any changed byte — (checked in constant
    /// time before any plaintext is made), when `sealed` is shorter than a tag, or for a wrong key
    /// size or IV.
    pub fn open(key: &[u8], iv: &[u8], aad: &[u8], sealed: &[u8]) -> Option<SecureBytes> {
        if sealed.len() < TAG_SIZE {
            return None;
        }
        let gcm = Gcm::new(key, iv)?;
        let (ciphertext, tag) = sealed.split_at(sealed.len() - TAG_SIZE);
        let expected = gcm.tag(aad, ciphertext);
        if !bool::from(expected.ct_eq(tag)) {
            return None;
        }
        let mut plain = SecureBytes::from_slice(ciphertext);
        gcm.ctr(plain.as_mut_slice());
        Some(plain)
    }
}
