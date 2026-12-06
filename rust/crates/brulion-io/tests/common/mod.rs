//! Shared helpers of the tests (`iotest.h`): input files built in code, a tiny tar writer, a
//! temporary folder.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_io::FileEntry;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A folder under the system's temporary folder, removed when dropped (`QTemporaryDir`).
#[derive(Debug)]
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("brulion-io-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        TempDir(dir)
    }

    pub fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }

    pub fn file_path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    /// The files (hidden ones too) in the folder.
    pub fn files(&self) -> usize {
        std::fs::read_dir(&self.0)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .count()
            })
            .unwrap_or(0)
    }
}

impl Default for TempDir {
    fn default() -> Self {
        TempDir::new()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `bytes` saved as `name` in `dir`: its path.
pub fn saved(dir: &TempDir, name: &str, bytes: &[u8]) -> String {
    let path = dir.file_path(name);
    std::fs::write(&path, bytes).expect("a file written");
    path
}

/// `size` bytes of a pattern (`seed` makes another).
pub fn pattern(size: i64, seed: i64) -> Vec<u8> {
    (0..size)
        .map(|i| ((i * 7919 + 13 + seed) & 0xff) as u8)
        .collect()
}

/// Replace every occurrence of `from` by `to` (same length) in `data`.
pub fn patched(mut data: Vec<u8>, from: &[u8], to: &[u8]) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let mut pos = 0;
    while let Some(found) = find(&data, from, pos) {
        data[found..found + to.len()].copy_from_slice(to);
        pos = found + to.len();
    }
    data
}

/// The first position of `needle` in `data` from `from`.
pub fn find(data: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || data.len() < needle.len() || from > data.len() - needle.len() {
        return None;
    }
    (from..=data.len() - needle.len()).find(|&i| &data[i..i + needle.len()] == needle)
}

pub fn entry_paths(entries: &[FileEntry]) -> Vec<String> {
    let mut out: Vec<String> = entries.iter().map(|e| e.path.clone()).collect();
    out.sort();
    out
}

pub fn entry_data(entries: &[FileEntry], path: &str) -> Vec<u8> {
    entries
        .iter()
        .find(|e| e.path == path)
        .map_or_else(|| b"<missing>".to_vec(), |e| e.data.clone())
}

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// One member of a tar archive written by [`tar_archive`].
#[derive(Debug, Clone)]
pub struct TarMember {
    pub name: Vec<u8>,
    pub data: Vec<u8>,
    pub kind: u8,
    /// The ustar prefix field.
    pub prefix: Vec<u8>,
}

pub fn member(name: &str, data: &[u8], kind: u8, prefix: &str) -> TarMember {
    TarMember {
        name: name.as_bytes().to_vec(),
        data: data.to_vec(),
        kind,
        prefix: prefix.as_bytes().to_vec(),
    }
}

pub fn tar_header(m: &TarMember) -> Vec<u8> {
    let mut h = vec![0u8; 512];
    fn put(h: &mut [u8], offset: usize, value: &[u8]) {
        h[offset..offset + value.len()].copy_from_slice(value);
    }
    put(&mut h, 0, &m.name[..m.name.len().min(100)]);
    put(&mut h, 100, b"0000644");
    put(&mut h, 108, b"0001750");
    put(&mut h, 116, b"0001750");
    put(&mut h, 124, format!("{:011o}", m.data.len()).as_bytes());
    put(&mut h, 136, b"15000000000");
    put(&mut h, 148, b"        ");
    h[156] = m.kind;
    put(&mut h, 257, b"ustar\0");
    put(&mut h, 263, b"00");
    put(&mut h, 345, &m.prefix[..m.prefix.len().min(155)]);
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    put(&mut h, 148, format!("{sum:06o}\0 ").as_bytes());
    h
}

/// A ustar archive of `members` (with the two terminating zero blocks).
pub fn tar_archive(members: &[TarMember]) -> Vec<u8> {
    let mut out = Vec::new();
    for m in members {
        out.extend(tar_header(m));
        out.extend_from_slice(&m.data);
        if m.data.len() % 512 != 0 {
            out.extend(vec![0u8; 512 - m.data.len() % 512]);
        }
    }
    out.extend(vec![0u8; 1024]);
    out
}
