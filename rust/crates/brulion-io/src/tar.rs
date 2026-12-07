//! A minimal tar reader (POSIX ustar, old v7, GNU long names, PAX path records) — enough for
//! Joplin JEX exports and other tar archives of notes (`tar.h`, `tar.cpp`).

use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};

use brulion_qt::{bytes_to_i64, from_utf8};
use brulion_tr::tr;

use crate::files::FileEntry;
use crate::staging::{StagedFile, is_staged_kind};
use crate::zip::{ZipReadOptions, sanitize_archive_path};

const BLOCK: usize = 512;

// Header field offsets / sizes (POSIX ustar).
const NAME_OFFSET: usize = 0;
const NAME_SIZE: usize = 100;
const SIZE_OFFSET: usize = 124;
const SIZE_SIZE: usize = 12;
const CHECKSUM_OFFSET: usize = 148;
const CHECKSUM_SIZE: usize = 8;
const TYPE_OFFSET: usize = 156;
const MAGIC_OFFSET: usize = 257;
const PREFIX_OFFSET: usize = 345;
const PREFIX_SIZE: usize = 155;
const PIECE_BYTES: i64 = 256 * 1024;

/// A NUL-terminated field.
fn field(header: &[u8], offset: usize, size: usize) -> &[u8] {
    let f = &header[offset..offset + size];
    match f.iter().position(|&b| b == 0) {
        Some(nul) => &f[..nul],
        None => f,
    }
}

/// Octal number field (spaces / NULs around it allowed) or GNU base-256 (high bit set).
fn number(header: &[u8], offset: usize, size: usize) -> Option<i64> {
    let f = &header[offset..offset + size];
    if f[0] & 0x80 != 0 {
        let mut value: i64 = 0;
        for &b in &f[1..] {
            if value > (1i64 << 47) {
                return None;
            }
            value = (value << 8) | i64::from(b);
        }
        return Some(value);
    }
    let mut value: i64 = 0;
    let mut digits = false;
    for &c in f {
        match c {
            b'0'..=b'7' => {
                if value > (1i64 << 55) {
                    return None;
                }
                value = value * 8 + i64::from(c - b'0');
                digits = true;
            }
            b' ' | 0 => {
                if digits {
                    break;
                }
            }
            _ => return None,
        }
    }
    Some(value)
}

fn checksum_ok(header: &[u8]) -> bool {
    let Some(stored) = number(header, CHECKSUM_OFFSET, CHECKSUM_SIZE) else {
        return false;
    };
    let mut unsigned_sum = 0i64;
    let mut signed_sum = 0i64;
    for (i, &byte) in header.iter().enumerate().take(BLOCK) {
        let in_field = (CHECKSUM_OFFSET..CHECKSUM_OFFSET + CHECKSUM_SIZE).contains(&i);
        let c = if in_field { b' ' } else { byte };
        unsigned_sum += i64::from(c);
        signed_sum += i64::from(c as i8);
    }
    stored == unsigned_sum || stored == signed_sum
}

fn is_zero_block(block: &[u8]) -> bool {
    block.iter().all(|&b| b == 0)
}

/// The "path" record of a PAX extended header ("<len> path=<value>\n" records).
fn pax_path(data: &[u8]) -> String {
    let mut pos = 0usize;
    let mut path = String::new();
    while pos < data.len() {
        let Some(space) = data[pos..].iter().position(|&b| b == b' ').map(|i| pos + i) else {
            break;
        };
        let Some(length) = bytes_to_i64(&data[pos..space]) else {
            break;
        };
        let head = (space - pos) as i64;
        if length <= head || pos as i64 + length > data.len() as i64 {
            break;
        }
        let record = &data[space + 1..space + 1 + (length - head - 1) as usize];
        let body = record.strip_suffix(b"\n").unwrap_or(record);
        if let Some(value) = body.strip_prefix(b"path=") {
            path = from_utf8(value);
        }
        pos += length as usize;
    }
    path
}

fn header_name(header: &[u8]) -> String {
    let mut name = field(header, NAME_OFFSET, NAME_SIZE).to_vec();
    if header[MAGIC_OFFSET..MAGIC_OFFSET + 5] == *b"ustar" {
        let prefix = field(header, PREFIX_OFFSET, PREFIX_SIZE);
        if !prefix.is_empty() {
            let mut joined = prefix.to_vec();
            joined.push(b'/');
            joined.extend_from_slice(&name);
            name = joined;
        }
    }
    from_utf8(&name)
}

/// True when `data` starts with a tar header (valid checksum; ustar magic or a plausible v7
/// header).
pub fn is_tar(data: &[u8]) -> bool {
    if data.len() < BLOCK {
        return false;
    }
    let header = &data[..BLOCK];
    if is_zero_block(header) || !checksum_ok(header) {
        return false;
    }
    header[MAGIC_OFFSET..MAGIC_OFFSET + 5] == *b"ustar"
        || !field(header, NAME_OFFSET, NAME_SIZE).is_empty()
}

/// Regular files of a tar archive in archive order; paths are made safe with
/// [`sanitize_archive_path`]. Directories, links and special files are skipped. Reading stops with
/// a warning at the first damaged header or truncated entry; the files read so far are returned.
/// `limits` bound it as they bound [`crate::zip::read_zip`]: files larger than `max_entry_size`
/// are skipped with a warning, reading stops with one before `max_total_size` bytes or
/// `max_entries` files are exceeded (archives inside are never unpacked). Never panics on
/// malformed input.
pub fn read_tar(tar: &[u8], warnings: &mut Vec<String>, limits: &ZipReadOptions) -> Vec<FileEntry> {
    let mut in_memory = limits.clone();
    in_memory.staging_folder.clear(); // (an archive in memory: its entries too, as before)
    TarReader::new(Cursor::new(tar), tar.len() as u64, warnings, &in_memory).read()
}

/// [`read_tar`] of a tar archive on disk, read header by header — never whole: an entry larger
/// than `limits.stage_above` of a kind that is passed on unread (a picture, audio, video, a PDF,
/// an archive) is copied into a new file of `limits.staging_folder` in pieces and comes back with
/// [`FileEntry::file`] set; one too large is skipped unread. A file that cannot be opened gives a
/// warning.
pub fn read_tar_file(
    file: &str,
    warnings: &mut Vec<String>,
    limits: &ZipReadOptions,
) -> Vec<FileEntry> {
    let Ok(input) = File::open(file) else {
        warnings.push(tr!("IoMessages", "The tar archive could not be read."));
        return Vec::new();
    };
    let len = input.metadata().map(|m| m.len()).unwrap_or(0);
    TarReader::new(input, len, warnings, limits).read()
}

/// The tar reader over a device (an archive in memory, or on disk), header by header — an entry's
/// data is read only when it is kept, into memory or a staged file.
struct TarReader<'a, R: Read + Seek> {
    input: R,
    len: u64,
    pos: u64,
    warnings: &'a mut Vec<String>,
    limits: &'a ZipReadOptions,
    out: Vec<FileEntry>,
    total: i64,
}

enum Limit {
    Within,
    Skip,
    Stop,
}

impl<'a, R: Read + Seek> TarReader<'a, R> {
    fn new(input: R, len: u64, warnings: &'a mut Vec<String>, limits: &'a ZipReadOptions) -> Self {
        TarReader {
            input,
            len,
            pos: 0,
            warnings,
            limits,
            out: Vec::new(),
            total: 0,
        }
    }

    /// Up to `n` bytes at the position (fewer at the end of the device).
    fn read_bytes(&mut self, n: u64) -> Vec<u8> {
        let n = n.min(self.len - self.pos);
        let mut piece = vec![0u8; n as usize];
        let mut got = 0usize;
        while got < piece.len() {
            match self.input.read(&mut piece[got..]) {
                Ok(0) | Err(_) => break,
                Ok(k) => got += k,
            }
        }
        piece.truncate(got);
        self.pos += got as u64;
        piece
    }

    fn seek(&mut self, to: u64) -> bool {
        if to > self.len || self.input.seek(SeekFrom::Start(to)).is_err() {
            return false;
        }
        self.pos = to;
        true
    }

    fn read(mut self) -> Vec<FileEntry> {
        let mut long_name = String::new();
        while self.len - self.pos >= BLOCK as u64 {
            let header = self.read_bytes(BLOCK as u64);
            if header.len() != BLOCK || is_zero_block(&header) {
                break;
            }
            let Some(size) = self.size_of(&header) else {
                break;
            };
            let blocks = (size as u64).div_ceil(BLOCK as u64);
            let next = self.pos + blocks * BLOCK as u64;
            if !self.entry(&header, size, &mut long_name) || !self.seek(next) {
                break;
            }
        }
        self.out
    }

    /// The data size a header gives, `None` (with a warning) for a damaged or cut archive.
    fn size_of(&mut self, header: &[u8]) -> Option<i64> {
        if !checksum_ok(header) {
            self.warnings.push(tr!(
                "IoMessages",
                "The tar archive is damaged; only a part of it was read."
            ));
            return None;
        }
        let size = number(header, SIZE_OFFSET, SIZE_SIZE);
        let remaining = (self.len - self.pos) as i64;
        match size {
            Some(size) if (0..=remaining).contains(&size) => Some(size),
            _ => {
                self.warnings.push(tr!(
                    "IoMessages",
                    "The tar archive is truncated; only a part of it was read."
                ));
                None
            }
        }
    }

    /// One member (`size` bytes of data at the device's position); false: stop reading.
    fn entry(&mut self, header: &[u8], size: i64, long_name: &mut String) -> bool {
        let kind = header[TYPE_OFFSET];
        if kind == b'L' || kind == b'x' {
            self.name_of_next(kind, size, long_name);
            return true;
        }
        let path = file_path(header, kind, long_name);
        if path.is_empty() {
            return true;
        }
        match self.limit_for(&path, size) {
            Limit::Skip => true,
            Limit::Stop => false,
            Limit::Within => self.keep(path, size),
        }
    }

    /// A GNU long name ('L') or a PAX header ('x') of the next entry (small: read whole).
    fn name_of_next(&mut self, kind: u8, size: i64, long_name: &mut String) {
        let data = self.read_bytes(size.min(1 << 20) as u64);
        let name = if kind == b'L' {
            from_utf8(field(&data, 0, data.len()))
        } else {
            pax_path(&data)
        };
        if !name.is_empty() {
            *long_name = name;
        }
    }

    /// The limits as `read_zip` applies them (and with its messages).
    fn limit_for(&mut self, path: &str, size: i64) -> Limit {
        if size > self.limits.max_entry_size {
            self.warnings.push(tr!(
                "IoMessages",
                "“%1” is too large and was skipped.",
                path
            ));
            return Limit::Skip;
        }
        if self.total + size > self.limits.max_total_size
            || self.out.len() as i64 >= i64::from(self.limits.max_entries)
        {
            self.warnings.push(tr!(
                "IoMessages",
                "The archive is too large; only a part of it was read."
            ));
            return Limit::Stop;
        }
        Limit::Within
    }

    /// The entry's data kept: staged (a large attachment) or in memory; false: stop reading.
    fn keep(&mut self, path: String, size: i64) -> bool {
        let mut kept = FileEntry {
            path: path.clone(),
            ..FileEntry::default()
        };
        if !self.limits.staging_folder.is_empty()
            && size > self.limits.stage_above
            && is_staged_kind(&path)
        {
            match self.stage(size) {
                Some(file) => {
                    kept.file = file;
                    kept.file_size = size;
                }
                None => {
                    self.warnings.push(tr!(
                        "IoMessages",
                        "“%1” could not be unpacked: the disk may be full.",
                        path
                    ));
                    return false;
                }
            }
        } else {
            kept.data = self.read_bytes(size as u64);
            if kept.data.len() as i64 != size {
                self.warnings.push(tr!(
                    "IoMessages",
                    "The tar archive is truncated; only a part of it was read."
                ));
                return false;
            }
        }
        self.total += size;
        self.out.push(kept);
        true
    }

    /// `size` bytes of the device copied into a new file of the staging folder in pieces: its
    /// absolute path, or `None` (nothing left behind) when it cannot be written.
    fn stage(&mut self, size: i64) -> Option<String> {
        let mut file = StagedFile::create(&self.limits.staging_folder)?;
        let mut left = size;
        while left > 0 {
            let piece = self.read_bytes(left.min(PIECE_BYTES) as u64);
            if piece.is_empty() || !file.write(&piece) {
                return None;
            }
            if let Some(on_piece) = &self.limits.on_staged_piece {
                on_piece(piece.len() as i64);
            }
            left -= piece.len() as i64;
        }
        Some(file.keep())
    }
}

/// The path of a regular file's member ("" for directories, links, devices, global PAX headers, a
/// name that is no path); the long name of the member is used up.
fn file_path(header: &[u8], kind: u8, long_name: &mut String) -> String {
    let name = if long_name.is_empty() {
        header_name(header)
    } else {
        std::mem::take(long_name)
    };
    long_name.clear();
    let is_file = kind == b'0' || kind == 0 || kind == b'7';
    if is_file && !name.ends_with('/') {
        sanitize_archive_path(&name)
    } else {
        String::new()
    }
}
