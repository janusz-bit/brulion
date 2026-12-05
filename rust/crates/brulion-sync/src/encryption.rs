//! The formats of the end-to-end encrypted sync (`encryption.h`, docs/SYNC-ENCRYPTION.md): the
//! keys made from a notebook key, names of files and folders (AES-256-SIV, lowercase base32 —
//! the same name always gives the same encrypted name), and file contents (a 32-byte header, then
//! AES-256-GCM in chunks of 64 KiB with the STREAM construction's counter and last-chunk flag in
//! the nonce, under a key of the file's own). Pure functions and two small state machines for
//! contents in pieces, on `brulion-crypto`; byte for byte as the C++ (R8).

use brulion_crypto::hash::{Hash, hkdf};
use brulion_crypto::random::{RandomSource, random_bytes};
use brulion_crypto::secure::SecureBytes;
use brulion_crypto::{aesgcm, aessiv, decode_base32, encode_base32};

/// Bytes of a notebook key.
pub const NOTEBOOK_KEY_SIZE: usize = 32;
/// Bytes of an encrypted file's header: "BRLN", version, chunk size's log2, two zeros, the nonce.
pub const HEADER_SIZE: usize = 32;
/// Bytes of plaintext per chunk (every chunk but the last is full).
pub const CHUNK_SIZE: usize = 64 * 1024;
/// Bytes a chunk grows by: GCM's tag.
pub const TAG_SIZE: usize = 16;
/// The longest encrypted name.
pub const MAX_ENCRYPTED_NAME: usize = 255;

const MAGIC: &[u8; 4] = b"BRLN";
const VERSION: u8 = 1;
const CHUNK_LOG2: u8 = 16;
const NONCE_SIZE: usize = HEADER_SIZE - 8;
const SEALED_CHUNK: usize = CHUNK_SIZE + TAG_SIZE;

/// The keys of a notebook's encrypted sync, made from its notebook key (HKDF-SHA-256).
#[derive(Debug, Clone, Default)]
pub struct Keys {
    /// 64 bytes: AES-256-SIV.
    pub names: SecureBytes,
    /// 32 bytes: the files' keys are made from it.
    pub content: SecureBytes,
}

impl Keys {
    /// Empty keys (not valid) for a notebook key that is not [`NOTEBOOK_KEY_SIZE`] bytes.
    pub fn from_notebook_key(notebook_key: &[u8]) -> Keys {
        if notebook_key.len() != NOTEBOOK_KEY_SIZE {
            return Keys::default();
        }
        Keys {
            names: hkdf(
                Hash::Sha256,
                notebook_key,
                &[],
                b"brulion-sync names v1",
                64,
            ),
            content: hkdf(
                Hash::Sha256,
                notebook_key,
                &[],
                b"brulion-sync content v1",
                32,
            ),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.names.len() == 64 && self.content.len() == 32
    }
}

/// The nonce of chunk `index`: the index as 11 bytes big-endian, then 1 for the last chunk.
fn chunk_nonce(index: u64, last: bool) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[3..11].copy_from_slice(&index.to_be_bytes());
    nonce[11] = u8::from(last);
    nonce
}

fn file_key(content: &SecureBytes, header: &[u8]) -> SecureBytes {
    hkdf(
        Hash::Sha256,
        content.as_slice(),
        &header[8..8 + NONCE_SIZE],
        b"brulion-sync file v1",
        32,
    )
}

/// The encrypted form of one name (a segment of a path, not empty): `None` when it is empty or
/// its encrypted form would be longer than [`MAX_ENCRYPTED_NAME`].
pub fn encrypt_name(keys: &Keys, name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let encrypted = encode_base32(&aessiv::seal(keys.names.as_slice(), &[], name.as_bytes()));
    (!encrypted.is_empty() && encrypted.len() <= MAX_ENCRYPTED_NAME).then_some(encrypted)
}

/// The name `encrypted` stands for; `None` for a name not encrypted with these keys (a plain
/// file's, one changed or made up on the server) — only canonical lowercase base32 is taken.
pub fn decrypt_name(keys: &Keys, encrypted: &str) -> Option<String> {
    if encrypted.is_empty() || encrypted.encode_utf16().count() > MAX_ENCRYPTED_NAME {
        return None;
    }
    let sealed = decode_base32(encrypted)?;
    let name = aessiv::open(keys.names.as_slice(), &[], &sealed)?;
    (!name.is_empty()).then(|| name.to_utf8_string())
}

fn map_segments(path: &str, map: impl Fn(&str) -> Option<String>) -> Option<String> {
    if path.is_empty() {
        return Some(String::new());
    }
    let out: Option<Vec<String>> = path.split('/').map(map).collect();
    Some(out?.join("/"))
}

/// Every segment of a '/'-separated path encrypted ("" stays ""): `None` when one cannot be.
pub fn encrypt_path(keys: &Keys, path: &str) -> Option<String> {
    map_segments(path, |s| encrypt_name(keys, s))
}

/// Every segment decrypted: `None` when one does not decrypt.
pub fn decrypt_path(keys: &Keys, path: &str) -> Option<String> {
    map_segments(path, |s| decrypt_name(keys, s))
}

/// The size of a file of `plain_size` bytes once encrypted.
pub fn encrypted_size(plain_size: i64) -> i64 {
    let chunk = CHUNK_SIZE as i64;
    let chunks = ((plain_size + chunk - 1) / chunk).max(1);
    HEADER_SIZE as i64 + plain_size + chunks * TAG_SIZE as i64
}

/// The plain size of an encrypted file of `encrypted` bytes; `None` for a size no encrypted
/// file has.
pub fn plain_size(encrypted: i64) -> Option<i64> {
    if encrypted < (HEADER_SIZE + TAG_SIZE) as i64 {
        return None;
    }
    let body = encrypted - HEADER_SIZE as i64;
    let sealed = SEALED_CHUNK as i64;
    let chunks = (body + sealed - 1) / sealed;
    let plain = body - chunks * TAG_SIZE as i64;
    (plain >= 0 && encrypted_size(plain) == encrypted).then_some(plain)
}

/// A file's contents encrypted as they come: [`Self::header`] first, then what [`Self::add`]
/// and [`Self::finish`] give, in order. Holds at most a chunk of plaintext (wiped memory).
#[derive(Debug)]
pub struct Encryptor {
    header: Vec<u8>,
    key: SecureBytes,
    pending: SecureBytes,
    pending_size: usize,
    index: u64,
}

impl Encryptor {
    /// `random` makes the file's nonce (`None`: the system's generator).
    pub fn new(keys: &Keys, random: Option<RandomSource<'_>>) -> Self {
        let mut header = MAGIC.to_vec();
        header.extend_from_slice(&[VERSION, CHUNK_LOG2, 0, 0]);
        header.extend(random_bytes(NONCE_SIZE, random));
        let key = file_key(&keys.content, &header);
        Self {
            header,
            key,
            pending: SecureBytes::zeroed(CHUNK_SIZE),
            pending_size: 0,
            index: 0,
        }
    }

    pub fn header(&self) -> &[u8] {
        &self.header
    }

    fn seal_chunk(&mut self, last: bool) -> Vec<u8> {
        let sealed = aesgcm::seal(
            self.key.as_slice(),
            &chunk_nonce(self.index, last),
            &self.header,
            &self.pending.as_slice()[..self.pending_size],
        );
        self.index += 1;
        sealed
    }

    /// The chunks completed by `plain` (a full chunk waits until it is known not to be the last).
    pub fn add(&mut self, mut plain: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while !plain.is_empty() {
            if self.pending_size == CHUNK_SIZE {
                // More is coming: the full chunk waiting is not the last.
                out.extend(self.seal_chunk(false));
                self.pending_size = 0;
            }
            let n = plain.len().min(CHUNK_SIZE - self.pending_size);
            self.pending.as_mut_slice()[self.pending_size..self.pending_size + n]
                .copy_from_slice(&plain[..n]);
            self.pending_size += n;
            plain = &plain[n..];
        }
        out
    }

    /// The last chunk (possibly empty: an empty file). Call once.
    pub fn finish(&mut self) -> Vec<u8> {
        let last = self.seal_chunk(true);
        self.pending.clear();
        self.pending_size = 0;
        last
    }
}

/// An encrypted file's contents decrypted as they come, each chunk checked before its plaintext
/// is handed out. Holds at most two chunks. After a refusal every call is refused.
#[derive(Debug)]
pub struct Decryptor {
    content: SecureBytes,
    buffer: Vec<u8>,
    header: Vec<u8>,
    key: SecureBytes,
    index: u64,
    failed: bool,
}

impl Decryptor {
    pub fn new(keys: &Keys) -> Self {
        Self {
            content: keys.content.clone(),
            buffer: Vec::new(),
            header: Vec::new(),
            key: SecureBytes::default(),
            index: 0,
            failed: false,
        }
    }

    fn read_header(&mut self) -> bool {
        let header = &self.buffer[..HEADER_SIZE];
        // (The two reserved bytes need no check: the header is every chunk's associated data.)
        if &header[..4] != MAGIC || header[4] != VERSION || header[5] != CHUNK_LOG2 {
            return false;
        }
        self.header = header.to_vec();
        self.key = file_key(&self.content, &self.header);
        self.buffer.drain(..HEADER_SIZE);
        true
    }

    fn open_chunk(&mut self, from: usize, to: usize, last: bool) -> Option<SecureBytes> {
        let plain = aesgcm::open(
            self.key.as_slice(),
            &chunk_nonce(self.index, last),
            &self.header,
            &self.buffer[from..to],
        );
        // (Only the first chunk may be empty: an empty file. A later empty one is a file extended.)
        match plain {
            Some(p) if !(last && p.is_empty() && self.index > 0) => {
                self.index += 1;
                Some(p)
            }
            _ => {
                self.failed = true;
                None
            }
        }
    }

    /// The plaintext of the chunks `sealed` completes (a full chunk waits until it is known not
    /// to be the last); `None` when the file is not one of these keys' or was changed.
    pub fn add(&mut self, sealed: &[u8]) -> Option<SecureBytes> {
        if self.failed {
            return None;
        }
        self.buffer.extend_from_slice(sealed);
        if self.header.is_empty() {
            if self.buffer.len() < HEADER_SIZE {
                return Some(SecureBytes::default());
            }
            if !self.read_header() {
                self.failed = true;
                return None;
            }
        }
        let mut out = SecureBytes::default();
        let mut used = 0;
        // A full chunk with more after it is not the last.
        while self.buffer.len() - used > SEALED_CHUNK {
            let plain = self.open_chunk(used, used + SEALED_CHUNK, false)?;
            out.append(plain.as_slice());
            used += SEALED_CHUNK;
        }
        self.buffer.drain(..used);
        Some(out)
    }

    /// The last chunk's plaintext; `None` when the file ended early (no last chunk), was changed
    /// or extended.
    pub fn finish(&mut self) -> Option<SecureBytes> {
        if self.failed || self.header.is_empty() || self.buffer.len() < TAG_SIZE {
            self.failed = true;
            return None;
        }
        let last = self.open_chunk(0, self.buffer.len(), true);
        self.failed = true; // (nothing may follow the last chunk)
        last
    }
}

/// A whole file encrypted (header and chunks).
pub fn seal(keys: &Keys, plain: &[u8], random: Option<RandomSource<'_>>) -> Vec<u8> {
    let mut encryptor = Encryptor::new(keys, random);
    let mut out = encryptor.header().to_vec();
    out.extend(encryptor.add(plain));
    out.extend(encryptor.finish());
    out
}

/// A whole file decrypted; `None` as [`Decryptor`] refuses.
pub fn open(keys: &Keys, sealed: &[u8]) -> Option<SecureBytes> {
    let mut decryptor = Decryptor::new(keys);
    let mut body = decryptor.add(sealed)?;
    let last = decryptor.finish()?;
    body.append(last.as_slice());
    Some(body)
}
