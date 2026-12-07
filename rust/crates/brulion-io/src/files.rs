//! A file given by path and content — the unit exchanged by the io module: archive entries,
//! importer input and exporter input (`files.h`).

use std::fs::File;
use std::io::Read;

/// A file: a relative POSIX path ("folder/Note.md") and its bytes — in memory, or (`file` set) in
/// a file on disk: a large attachment unpacked from an archive into a staging folder
/// ([`ZipReadOptions::staging_folder`](crate::zip::ZipReadOptions)), or a picked archive not read
/// in. Such an entry's `data` is empty; importers pass it on as it is and never read it, and the
/// import's writer copies the file into the notebook in pieces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub data: Vec<u8>,
    /// Absolute path of the bytes on disk; "" = they are `data`.
    pub file: String,
    /// The size of `file`.
    pub file_size: i64,
}

impl FileEntry {
    /// An entry in memory.
    pub fn new(path: impl Into<String>, data: impl Into<Vec<u8>>) -> FileEntry {
        FileEntry {
            path: path.into(),
            data: data.into(),
            file: String::new(),
            file_size: 0,
        }
    }

    /// An entry whose bytes are in a file on disk.
    pub fn on_disk_file(path: impl Into<String>, file: impl Into<String>, size: i64) -> FileEntry {
        FileEntry {
            path: path.into(),
            data: Vec::new(),
            file: file.into(),
            file_size: size,
        }
    }

    /// The size of the content, in memory or on disk.
    pub fn size(&self) -> i64 {
        if self.file.is_empty() {
            self.data.len() as i64
        } else {
            self.file_size
        }
    }

    pub fn on_disk(&self) -> bool {
        !self.file.is_empty()
    }
}

/// A file handed to an importer (picked by the user or unpacked from an archive).
pub type InputFile = FileEntry;

/// The bytes of `entry`: its data, or its file read whole (for the rare reader of an entry on
/// disk; empty when it cannot be read).
pub fn bytes_of(entry: &FileEntry) -> Vec<u8> {
    if !entry.on_disk() {
        return entry.data.clone();
    }
    std::fs::read(&entry.file).unwrap_or_default()
}

/// The same content: equal data, or the bytes of their files compared in pieces.
pub fn same_content(a: &FileEntry, b: &FileEntry) -> bool {
    if a.size() != b.size() {
        return false;
    }
    if !a.on_disk() && !b.on_disk() {
        return a.data == b.data;
    }
    if a.on_disk() && b.on_disk() && a.file == b.file {
        return true;
    }
    // In pieces: an entry on disk is a large one.
    const PIECE: usize = 256 * 1024;
    let open = |entry: &FileEntry| -> Option<Option<File>> {
        if entry.on_disk() {
            File::open(&entry.file).ok().map(Some)
        } else {
            Some(None)
        }
    };
    let (Some(mut fa), Some(mut fb)) = (open(a), open(b)) else {
        return false;
    };
    let total = a.size() as usize;
    let mut at = 0usize;
    while at < total {
        let want = PIECE.min(total - at);
        let pa = read_piece(&mut fa, &a.data, at, want);
        let pb = read_piece(&mut fb, &b.data, at, want);
        if pa.is_empty() || pa != pb {
            return false;
        }
        at += PIECE;
    }
    true
}

/// `want` bytes at `at` of an entry: read from its file (the next piece), or sliced from its data;
/// shorter (or empty) at the end of a file or on a read error.
fn read_piece(file: &mut Option<File>, data: &[u8], at: usize, want: usize) -> Vec<u8> {
    match file {
        Some(file) => {
            // `Read::read` may return less than asked: fill like QFile::read does.
            let mut piece = vec![0u8; want];
            let mut got = 0;
            while got < want {
                match file.read(&mut piece[got..]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got += n,
                }
            }
            piece.truncate(got);
            piece
        }
        None => data[at.min(data.len())..(at + want).min(data.len())].to_vec(),
    }
}
