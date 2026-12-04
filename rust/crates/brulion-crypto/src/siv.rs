//! AES-CMAC and AES-SIV (C++ `crypto/siv.h`).
//!
//! AES-SIV (RFC 5297) is deterministic authenticated encryption: the same key, associated data and
//! plaintext always give the same ciphertext, and any change is refused. For what must be found
//! again by its encrypted form — a file's name on a sync server (docs/SYNC-ENCRYPTION.md) —, as
//! Cryptomator and Syncthing's untrusted devices encrypt names. It hides everything but equality
//! (and the length); data that may repeat without that leaking anything goes through AES-GCM with
//! a random IV instead ([`crate::aesgcm`]).

/// AES-CMAC (RFC 4493, NIST SP 800-38B).
pub mod aescmac {
    use aes::{Aes128, Aes192, Aes256};
    use cmac::{Cmac, Mac};

    /// Bytes of a CMAC: one AES block.
    pub const MAC_SIZE: usize = 16;

    /// AES-CMAC of `message` under `key` (16, 24 or 32 bytes). Empty for another key size.
    pub fn mac(key: &[u8], message: &[u8]) -> Vec<u8> {
        fn run<M: Mac + cmac::digest::KeyInit>(key: &[u8], message: &[u8]) -> Vec<u8> {
            match <M as cmac::digest::KeyInit>::new_from_slice(key) {
                Ok(mut mac) => {
                    mac.update(message);
                    mac.finalize().into_bytes().to_vec()
                }
                Err(_) => Vec::new(),
            }
        }
        match key.len() {
            16 => run::<Cmac<Aes128>>(key, message),
            24 => run::<Cmac<Aes192>>(key, message),
            32 => run::<Cmac<Aes256>>(key, message),
            _ => Vec::new(),
        }
    }
}

/// AES-SIV (RFC 5297) with CMAC, over two AES keys of 128, 192 or 256 bits.
pub mod aessiv {
    use crate::secure::SecureBytes;
    use aes::{Aes128, Aes192, Aes256};
    use aes_siv::KeyInit;
    use aes_siv::siv::CmacSiv;

    /// Bytes of the synthetic IV in front of the ciphertext.
    pub const IV_SIZE: usize = 16;
    /// The most associated data RFC 5297 takes (its S2V ends after 126 strings and the plaintext).
    pub const MAX_ASSOCIATED_DATA: usize = 126;

    /// Is `size` a key size of AES-SIV: 32, 48 or 64 bytes (two AES keys: CMAC's, then CTR's).
    pub fn is_key_size(size: usize) -> bool {
        matches!(size, 32 | 48 | 64)
    }

    /// AES-SIV encryption of `plaintext` with `key`, authenticating each of `ad` (in order): the
    /// 16-byte synthetic IV followed by the ciphertext, as long as the plaintext. Empty for a
    /// wrong key size or more than [`MAX_ASSOCIATED_DATA`].
    pub fn seal(key: &[u8], ad: &[&[u8]], plaintext: &[u8]) -> Vec<u8> {
        fn run<C>(key: &[u8], ad: &[&[u8]], plaintext: &[u8]) -> Option<Vec<u8>>
        where
            CmacSiv<C>: KeyInit,
            C: aes::cipher::BlockCipher<BlockSize = aes::cipher::consts::U16>
                + aes::cipher::BlockEncryptMut
                + KeyInit
                + aes::cipher::KeySizeUser
                + Clone,
        {
            let mut siv = <CmacSiv<C> as KeyInit>::new_from_slice(key).ok()?;
            siv.encrypt(ad, plaintext).ok()
        }
        if !is_key_size(key.len()) || ad.len() > MAX_ASSOCIATED_DATA {
            return Vec::new();
        }
        match key.len() {
            32 => run::<Aes128>(key, ad, plaintext),
            48 => run::<Aes192>(key, ad, plaintext),
            _ => run::<Aes256>(key, ad, plaintext),
        }
        .unwrap_or_default()
    }

    /// The plaintext of `sealed` (as [`seal`] makes it), `None` when it was not sealed with this
    /// key and these associated data — any changed byte —, when it is shorter than the IV, or for
    /// a wrong key size. The IV is compared in constant time.
    pub fn open(key: &[u8], ad: &[&[u8]], sealed: &[u8]) -> Option<SecureBytes> {
        fn run<C>(key: &[u8], ad: &[&[u8]], sealed: &[u8]) -> Option<SecureBytes>
        where
            CmacSiv<C>: KeyInit,
            C: aes::cipher::BlockCipher<BlockSize = aes::cipher::consts::U16>
                + aes::cipher::BlockEncryptMut
                + KeyInit
                + aes::cipher::KeySizeUser
                + Clone,
        {
            let mut siv = <CmacSiv<C> as KeyInit>::new_from_slice(key).ok()?;
            siv.decrypt(ad, sealed).ok().map(SecureBytes::from_vec)
        }
        if !is_key_size(key.len()) || ad.len() > MAX_ASSOCIATED_DATA || sealed.len() < IV_SIZE {
            return None;
        }
        match key.len() {
            32 => run::<Aes128>(key, ad, sealed),
            48 => run::<Aes192>(key, ad, sealed),
            _ => run::<Aes256>(key, ad, sealed),
        }
    }
}
