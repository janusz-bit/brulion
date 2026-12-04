//! FNV-1a 64: a stable, non-cryptographic content hash.

/// FNV-1a 64 of bytes that come piece by piece: [`Fnv1a64::add`] each piece in order;
/// [`Fnv1a64::value`] / [`Fnv1a64::hex`] equal [`fnv1a64`] / [`fnv1a64_hex`] of them all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fnv1a64 {
    hash: u64,
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Fnv1a64 {
            hash: 0xcbf2_9ce4_8422_2325,
        }
    }
}

impl Fnv1a64 {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, piece: &[u8]) {
        const PRIME: u64 = 0x0100_0000_01b3;
        for &byte in piece {
            self.hash ^= u64::from(byte);
            self.hash = self.hash.wrapping_mul(PRIME);
        }
    }

    pub fn value(&self) -> u64 {
        self.hash
    }

    /// 16 lower-case hex digits.
    pub fn hex(&self) -> String {
        format!("{:016x}", self.hash)
    }
}

/// FNV-1a 64 of raw bytes.
pub fn fnv1a64(data: &[u8]) -> u64 {
    let mut hash = Fnv1a64::new();
    hash.add(data);
    hash.value()
}

/// [`fnv1a64`] as 16 lower-case hex digits ("cbf29ce484222325" for no bytes).
pub fn fnv1a64_hex(data: &[u8]) -> String {
    format!("{:016x}", fnv1a64(data))
}

/// The hash of a text over its UTF-8 bytes.
pub fn content_hash(text: &str) -> String {
    fnv1a64_hex(text.as_bytes())
}
