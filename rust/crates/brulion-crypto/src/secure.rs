//! Memory for secrets (C++ `crypto/secure.h`).

use subtle::ConstantTimeEq as _;
use zeroize::Zeroize as _;

/// Overwrite `data` with zeros in a way the compiler does not drop as a dead store.
pub fn wipe(data: &mut [u8]) {
    data.zeroize();
}

/// Equal bytes, in time that depends on the lengths only (which are public): for MACs, tags and
/// hashes of secrets. Different lengths are unequal at once.
pub fn constant_time_equals(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

/// The bytes at the end of `bytes` a stateful UTF-8 decoder keeps for more input: a lead byte
/// C2–F4 followed by fewer continuation bytes (80–BF) than its character needs.
fn held_back(bytes: &[u8]) -> usize {
    let continuation = |b: u8| (0x80..=0xbf).contains(&b);
    let tail = bytes.iter().rev().take_while(|&&b| continuation(b)).count();
    if tail >= 3 || tail == bytes.len() {
        return 0;
    }
    let lead = bytes[bytes.len() - tail - 1];
    let needs = match lead {
        0xc2..=0xdf => 1,
        0xe0..=0xef => 2,
        0xf0..=0xf4 => 3,
        _ => return 0,
    };
    if tail < needs { tail + 1 } else { 0 }
}

/// An owned byte buffer whose bytes are zeroed when it is dropped, resized or cleared: keys,
/// passwords as UTF-8, decrypted text. Clones are deep (each wipes its own). Growing never leaves
/// a copy behind: the old buffer is wiped before it is freed.
///
/// `==` compares in constant time (see [`constant_time_equals`]).
#[derive(Default)]
pub struct SecureBytes {
    data: Vec<u8>,
}

impl SecureBytes {
    /// An empty buffer.
    pub const fn new() -> Self {
        Self { data: Vec::new() }
    }

    /// `size` zero bytes.
    pub fn zeroed(size: usize) -> Self {
        Self {
            data: vec![0; size],
        }
    }

    /// A copy of `bytes`.
    pub fn from_slice(bytes: &[u8]) -> Self {
        Self {
            data: bytes.to_vec(),
        }
    }

    /// Takes `bytes` over (they are wiped when this goes).
    pub fn from_vec(bytes: Vec<u8>) -> Self {
        Self { data: bytes }
    }

    /// `text` as UTF-8.
    pub fn from_utf8(text: &str) -> Self {
        Self::from_slice(text.as_bytes())
    }

    /// The bytes read as UTF-8 as a `QStringDecoder` (`Flag::Default`, stateful) reads them in
    /// one go: a leading byte order mark skipped, every byte that is no part of a whole, valid
    /// character one U+FFFD — but a character cut short at the end (a lead byte C2–F4 and fewer
    /// continuation bytes than it needs) left out, as the decoder keeps it for more input. The
    /// `String` is the caller's to wipe.
    pub fn to_utf8_string(&self) -> String {
        let bytes = self
            .data
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(&self.data);
        let bytes = &bytes[..bytes.len() - held_back(bytes)];
        let mut out = String::with_capacity(bytes.len());
        for chunk in bytes.utf8_chunks() {
            out.push_str(chunk.valid());
            out.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
        }
        out
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.data
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.data
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// A plain copy — NOT wiped by this type: only for bytes that are no secret any more
    /// (ciphertext) or that the caller wipes itself.
    pub fn to_vec(&self) -> Vec<u8> {
        self.data.clone()
    }

    /// Zero and drop the bytes.
    pub fn clear(&mut self) {
        self.data.zeroize();
        self.data = Vec::new();
    }

    /// New size: kept bytes stay, new ones are zero; a buffer that has to move is wiped first.
    pub fn resize(&mut self, size: usize) {
        if size == self.data.len() {
            return;
        }
        if size == 0 {
            self.clear();
            return;
        }
        if size < self.data.len() {
            self.data[size..].zeroize();
            self.data.truncate(size);
            return;
        }
        if size <= self.data.capacity() {
            self.data.resize(size, 0);
            return;
        }
        let mut fresh = Vec::with_capacity(size);
        fresh.extend_from_slice(&self.data);
        fresh.resize(size, 0);
        self.data.zeroize();
        self.data = fresh;
    }

    /// Append bytes (a buffer that has to move is wiped first).
    pub fn append(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let old = self.data.len();
        self.resize(old + bytes.len());
        self.data[old..].copy_from_slice(bytes);
    }
}

impl Drop for SecureBytes {
    fn drop(&mut self) {
        self.data.zeroize();
    }
}

impl Clone for SecureBytes {
    fn clone(&self) -> Self {
        Self::from_slice(&self.data)
    }
}

impl PartialEq for SecureBytes {
    fn eq(&self, other: &Self) -> bool {
        constant_time_equals(&self.data, &other.data)
    }
}

impl Eq for SecureBytes {}

impl AsRef<[u8]> for SecureBytes {
    fn as_ref(&self) -> &[u8] {
        &self.data
    }
}

/// Never prints the bytes, only their count.
impl std::fmt::Debug for SecureBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SecureBytes({} bytes)", self.data.len())
    }
}
