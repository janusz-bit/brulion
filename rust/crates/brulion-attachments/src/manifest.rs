//! The notebook's attachments as the device's text cache knows them (`manifest.h`): by path, the
//! size and modification time a file had when its content hash was taken. The format
//! (little-endian): "BRAM" u32 version u32 count, count × { u32 path's length + UTF-8, i64 size,
//! i64 mtime (ms), 32 bytes SHA-256 }, u32 FNV-1a 32 of everything before it.

use std::collections::HashMap;
use std::io::Read;

use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::codec::*;

pub const MANIFEST_FORMAT_VERSION: u32 = 1;
/// The most entries a manifest file holds.
pub const MAX_MANIFEST_ENTRIES: u32 = 1_000_000;

const MAGIC: &[u8; 4] = b"BRAM";
const HASH_BYTES: usize = 32;
const MAX_PATH_BYTES: u32 = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ManifestEntry {
    pub size: i64,
    /// Modification time, ms since the epoch.
    pub mtime: i64,
    /// SHA-256 of the file's bytes (32 bytes).
    pub hash: Vec<u8>,
}

/// Vault path → entry.
pub type Manifest = HashMap<String, ManifestEntry>;

pub fn encode_manifest(manifest: &Manifest) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    put_u32(&mut out, MANIFEST_FORMAT_VERSION);
    // In path order (QString's): the same manifest gives the same bytes.
    let mut paths: Vec<&String> = manifest.keys().collect();
    paths.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
    let mut entries = Vec::new();
    let mut written = 0u32;
    for path in paths {
        let e = &manifest[path];
        if e.hash.len() != HASH_BYTES || path.is_empty() || path.len() > MAX_PATH_BYTES as usize {
            continue;
        }
        put_u32(&mut entries, path.len() as u32);
        entries.extend_from_slice(path.as_bytes());
        put_u64(&mut entries, e.size as u64);
        put_u64(&mut entries, e.mtime as u64);
        entries.extend_from_slice(&e.hash);
        written += 1;
    }
    put_u32(&mut out, written);
    out.extend(entries);
    let sum = fnv1a32(&out);
    put_u32(&mut out, sum);
    out
}

/// `None` for anything malformed (the cache then starts empty).
pub fn decode_manifest(bytes: &[u8]) -> Option<Manifest> {
    if bytes.len() < 16 || &bytes[..4] != MAGIC {
        return None;
    }
    let (body, tail) = bytes.split_at(bytes.len() - 4);
    if Reader::new(tail).u32() != fnv1a32(body) {
        return None;
    }
    let mut r = Reader::new(&body[4..]);
    if r.u32() != MANIFEST_FORMAT_VERSION {
        return None;
    }
    let count = r.u32();
    if !r.ok() || count > MAX_MANIFEST_ENTRIES || count as usize * 53 > r.remaining() {
        return None;
    }
    let mut out = Manifest::with_capacity(count as usize);
    for _ in 0..count {
        let length = r.u32();
        if !r.ok() || length == 0 || length > MAX_PATH_BYTES {
            return None;
        }
        let path = brulion_qt::from_utf8(r.bytes(length as usize));
        let size = r.u64() as i64;
        let mtime = r.u64() as i64;
        let hash = r.bytes(HASH_BYTES).to_vec();
        if !r.ok() || size < 0 {
            return None;
        }
        out.insert(path, ManifestEntry { size, mtime, hash });
    }
    if r.remaining() != 0 {
        return None;
    }
    Some(out)
}

/// SHA-256 of what `reader` holds to its end, read in 1 MiB chunks; `None` when reading fails or
/// `cancelled` (asked between chunks) says so.
pub fn hash_file<R: Read>(reader: &mut R, cancelled: &mut dyn FnMut() -> bool) -> Option<Vec<u8>> {
    let mut hash = Sha256::new();
    let mut chunk = vec![0u8; 1 << 20];
    loop {
        if cancelled() {
            return None;
        }
        // A whole chunk at a time where the reader gives it (as QIODevice::read does).
        let mut n = 0;
        while n < chunk.len() {
            match reader.read(&mut chunk[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        if n == 0 {
            break;
        }
        hash.update(&chunk[..n]);
    }
    Some(hash.finalize().to_vec())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The record file's name for a hash: its hexadecimal digits and ".bat".
pub fn record_file_name(hash: &[u8]) -> String {
    format!("{}.bat", hex(hash))
}

/// The manifest's file of the notebook `vault_id`: "notebooks/<20 hex digits of its SHA-1>.manifest".
pub fn manifest_file_name(vault_id: &str) -> String {
    let digest = Sha1::digest(vault_id.as_bytes());
    format!("notebooks/{}.manifest", &hex(&digest)[..20])
}
