//! ZIP archives (`zip.h`, `zip.cpp`) with a friendly API: archives in memory or read from a file
//! piece by piece, large entries unpacked into files of a staging folder, UTF-8 entry names,
//! nested archives, defensive limits; gzip and zlib streams.
//!
//! The C++ wraps the vendored miniz; here the container format is read and written by this module
//! over `flate2`'s raw deflate (no `zip` crate: the limits, the staging and the CP437 names are
//! all decisions made entry by entry). What the readers check as miniz does: the end-of-central-
//! directory record is found from the end of the data; the central directory must fit in the data;
//! a stored entry has equal sizes; an entry's local header must be where the central directory
//! says and its data inside the archive; an entry's size and CRC-32 must match what is unpacked.
//!
//! Differences from the C++ (pinned by tests): ZIP64 archives (sizes or offsets of 4 GB, 65 535
//! entries) are not read or written; an encrypted or otherwise unsupported entry is reported as
//! the C++ reports it; the bytes of a written archive differ from miniz's (the deflate encoder is
//! `miniz_oxide`'s Rust one, and "version made by" is 20), but are read back to the same entries.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::rc::Rc;

use brulion_tr::tr;
use brulion_util::unicode::{is_letter, nfc, to_lower};
use flate2::Compression;
use flate2::Crc;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use jiff::civil::{DateTime, date, datetime};

use crate::files::FileEntry;
use crate::staging::{StagedFile, is_staged_kind};

const MAX_DEFLATE_RATIO: u64 = 1100;
const UTF8_NAME_FLAG: u16 = 1 << 11;
const ENCRYPTED_FLAGS: u16 = 1 | (1 << 6) | (1 << 5);
const PIECE: usize = 64 * 1024;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;

/// Code page 437 (the ZIP default for names without the UTF-8 flag), bytes 0x80–0xFF.
const CP437_HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

/// What the readers are allowed (`ZipReadOptions`).
#[derive(Clone)]
pub struct ZipReadOptions {
    /// Entries ending in ".zip" are unpacked in place: their files appear in the folder of the
    /// nested archive (the nested .zip itself is dropped). Notion exports nest their parts so.
    pub expand_nested: bool,
    /// Deepest nesting unpacked (deeper archives stay plain entries).
    pub max_nesting_depth: i32,
    /// Entries larger than this (uncompressed) are skipped with a warning.
    pub max_entry_size: i64,
    /// Reading stops (with a warning) once this many uncompressed bytes were read.
    pub max_total_size: i64,
    /// Reading stops (with a warning) after this many entries.
    pub max_entries: i32,
    /// A folder (existing; its owner removes it after the import) for the large entries: a
    /// picture, audio, video, PDF or archive — what importers pass on without reading it, or
    /// `prepare_import_files` unpacks — larger than `stage_above` is unpacked into a new file
    /// there piece by piece (some 64 KB in memory, whatever its size) and comes back with
    /// [`FileEntry::file`] set and no data. "": every entry in memory.
    pub staging_folder: String,
    pub stage_above: i64,
    /// Tests: the size of each piece written to a staged file.
    pub on_staged_piece: Option<Rc<dyn Fn(i64)>>,
}

impl Default for ZipReadOptions {
    fn default() -> Self {
        ZipReadOptions {
            expand_nested: true,
            max_nesting_depth: 3,
            max_entry_size: 512 << 20,
            max_total_size: 1536 << 20,
            max_entries: 200_000,
            staging_folder: String::new(),
            stage_above: 1 << 20,
            on_staged_piece: None,
        }
    }
}

impl std::fmt::Debug for ZipReadOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZipReadOptions")
            .field("expand_nested", &self.expand_nested)
            .field("max_nesting_depth", &self.max_nesting_depth)
            .field("max_entry_size", &self.max_entry_size)
            .field("max_total_size", &self.max_total_size)
            .field("max_entries", &self.max_entries)
            .field("staging_folder", &self.staging_folder)
            .field("stage_above", &self.stage_above)
            .field("on_staged_piece", &self.on_staged_piece.is_some())
            .finish()
    }
}

/// One entry of [`list_zip_file`]: its path ([`sanitize_archive_path`]), its size unpacked and
/// packed, and whether it is encrypted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZipListEntry {
    pub path: String,
    pub size: i64,
    pub packed_size: i64,
    pub encrypted: bool,
}

/// The files of a ZIP archive listed, nothing unpacked: `ok` false when the file is no readable
/// archive; at most `max_entries` of them (`cut` when there are more). Directories are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZipListing {
    pub ok: bool,
    pub cut: bool,
    pub entries: Vec<ZipListEntry>,
}

/// How an archive is written (`ZipWriteOptions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipWriteOptions {
    /// Deflate level 0 (store) … 9; 6 is zlib's default.
    pub compression_level: i32,
    /// Store files that are already compressed (images, archives, audio, video, PDF)
    /// uncompressed.
    pub store_compressed_formats: bool,
    /// Modification time written for every entry (local wall-clock time). `None`: 1980-01-01
    /// 00:00, the earliest ZIP date, so archives are byte-for-byte reproducible.
    pub modified: Option<DateTime>,
}

impl Default for ZipWriteOptions {
    fn default() -> Self {
        ZipWriteOptions {
            compression_level: 6,
            store_compressed_formats: true,
            modified: None,
        }
    }
}

/// True when `data` starts like a ZIP archive (local file header or empty-archive marker).
pub fn is_zip(data: &[u8]) -> bool {
    data.len() >= 4
        && data[0] == b'P'
        && data[1] == b'K'
        && ((data[2] == 3 && data[3] == 4) || (data[2] == 5 && data[3] == 6))
}

/// The first `bytes` of a file ("" when it cannot be read): enough for [`is_zip`] / `is_tar`.
pub fn file_head(file: &str, bytes: usize) -> Vec<u8> {
    let Ok(mut input) = File::open(file) else {
        return Vec::new();
    };
    let mut head = Vec::new();
    let _ = (&mut input).take(bytes as u64).read_to_end(&mut head);
    head
}

/// A relative, safe path from an archive entry name: "\\" → "/", drive letters and leading "/"
/// removed, "." and empty segments dropped, ".." resolved inside the archive (never above it),
/// control characters removed, NFC. "" when nothing usable is left.
pub fn sanitize_archive_path(name: &str) -> String {
    let normalized = nfc(name);
    let mut s: String = normalized.replace('\\', "/");
    let mut chars = s.chars();
    if let (Some(first), Some(':')) = (chars.next(), chars.next())
        && first.len_utf16() == 1
        && is_letter(first)
    {
        s.replace_range(..first.len_utf8() + 1, "");
    }
    s.retain(|c| (c as u32) >= 0x20 && c as u32 != 0x7f);
    let mut parts: Vec<&str> = Vec::new();
    for segment in s.split('/').filter(|part| !part.is_empty()) {
        match segment {
            ".." => {
                parts.pop();
            }
            "." => {}
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// All files of a ZIP archive in archive order. Directories are skipped; entry names are decoded
/// as UTF-8 (when flagged or valid) or else as CP437, and made safe with
/// [`sanitize_archive_path`]; entries whose name becomes empty are skipped. Encrypted, unsupported
/// or corrupt entries are skipped with a warning; an invalid archive gives an empty list and a
/// warning. Never panics on malformed input.
pub fn read_zip(
    zip: &[u8],
    warnings: &mut Vec<String>,
    options: &ZipReadOptions,
) -> Vec<FileEntry> {
    let mut out = Vec::new();
    let mut state = ReadState::default();
    if !read_into(
        Source::Mem(zip),
        "",
        0,
        options,
        &mut state,
        &mut out,
        warnings,
    ) {
        warnings.push(tr!("IoMessages", "The file is not a valid ZIP archive."));
    }
    out
}

/// [`read_zip`] of the archive in the file `file`, read piece by piece (never loaded whole).
pub fn read_zip_file(
    file: &str,
    warnings: &mut Vec<String>,
    options: &ZipReadOptions,
) -> Vec<FileEntry> {
    let mut out = Vec::new();
    let mut state = ReadState::default();
    let ok = match Source::open_file(file) {
        Some(source) => read_into(source, "", 0, options, &mut state, &mut out, warnings),
        None => false,
    };
    if !ok {
        warnings.push(tr!("IoMessages", "The file is not a valid ZIP archive."));
    }
    out
}

/// The files of the archive in `file` listed, nothing unpacked.
pub fn list_zip_file(file: &str, max_entries: usize) -> ZipListing {
    let mut out = ZipListing::default();
    if file.is_empty() {
        return out;
    }
    let Some(source) = Source::open_file(file) else {
        return out;
    };
    let Some(archive) = Archive::open(source) else {
        return out;
    };
    out.ok = true;
    for entry in &archive.entries {
        if entry.is_directory() {
            continue;
        }
        let path = sanitize_archive_path(&entry.name());
        if path.is_empty() {
            continue;
        }
        if out.entries.len() >= max_entries {
            out.cut = true;
            break;
        }
        out.entries.push(ZipListEntry {
            path,
            size: entry.uncomp as i64,
            packed_size: entry.comp as i64,
            encrypted: entry.flags & 1 != 0,
        });
    }
    out
}

#[derive(Default)]
struct ReadState {
    total: i64,
    count: i32,
    stopped: bool,
}

/// Where an archive is read from: memory, or a file read piece by piece (never loaded whole).
enum Source<'a> {
    Mem(&'a [u8]),
    File(File, u64),
}

impl Source<'static> {
    /// `None` when the file cannot be opened or is empty.
    fn open_file(path: &str) -> Option<Source<'static>> {
        let file = File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        if len == 0 {
            return None;
        }
        Some(Source::File(file, len))
    }
}

impl Source<'_> {
    fn len(&self) -> u64 {
        match self {
            Source::Mem(bytes) => bytes.len() as u64,
            Source::File(_, len) => *len,
        }
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> bool {
        let end = offset.checked_add(buf.len() as u64);
        if end.is_none_or(|end| end > self.len()) {
            return false;
        }
        match self {
            Source::Mem(bytes) => {
                buf.copy_from_slice(&bytes[offset as usize..offset as usize + buf.len()]);
                true
            }
            Source::File(file, _) => {
                file.seek(SeekFrom::Start(offset)).is_ok() && file.read_exact(buf).is_ok()
            }
        }
    }
}

/// A byte range of a [`Source`] as a reader (what the inflater reads).
struct RangeReader<'s, 'a> {
    source: &'s mut Source<'a>,
    pos: u64,
    end: u64,
}

impl Read for RangeReader<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = (buf.len() as u64).min(self.end - self.pos) as usize;
        if n == 0 {
            return Ok(0);
        }
        if !self.source.read_at(self.pos, &mut buf[..n]) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "short read",
            ));
        }
        self.pos += n as u64;
        Ok(n)
    }
}

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// One record of the central directory.
struct Central {
    name: Vec<u8>,
    flags: u16,
    method: u16,
    crc: u32,
    comp: u64,
    uncomp: u64,
    local_offset: u64,
}

impl Central {
    fn is_directory(&self) -> bool {
        self.name.last() == Some(&b'/')
    }

    fn supported(&self) -> bool {
        (self.method == 0 || self.method == 8) && self.flags & ENCRYPTED_FLAGS == 0
    }

    /// The name decoded: UTF-8 when flagged (or valid), else CP437.
    fn name(&self) -> String {
        decode_name(&self.name, self.flags & UTF8_NAME_FLAG != 0)
    }
}

fn decode_name(raw: &[u8], utf8_flag: bool) -> String {
    if utf8_flag {
        return brulion_qt::from_utf8(raw);
    }
    match std::str::from_utf8(raw) {
        Ok(text) => text.to_owned(),
        Err(_) => decode_cp437(raw),
    }
}

fn decode_cp437(raw: &[u8]) -> String {
    let high: Vec<char> = CP437_HIGH.chars().collect();
    raw.iter()
        .map(|&b| {
            if b < 0x80 {
                char::from(b)
            } else {
                high[usize::from(b - 0x80)]
            }
        })
        .collect()
}

/// A ZIP archive open for reading: its central directory (what miniz reads at init).
struct Archive<'a> {
    source: Source<'a>,
    entries: Vec<Central>,
}

impl<'a> Archive<'a> {
    /// `None` when the data is no (supported) ZIP archive.
    fn open(mut source: Source<'a>) -> Option<Archive<'a>> {
        let size = source.len();
        if size < 22 {
            return None;
        }
        // The end-of-central-directory record: the last "PK\5\6" in the final 64 KB.
        let tail_len = size.min(22 + 65535);
        let tail_start = size - tail_len;
        let mut tail = vec![0u8; tail_len as usize];
        if !source.read_at(tail_start, &mut tail) {
            return None;
        }
        let end_at = (0..=tail.len() - 22)
            .rev()
            .find(|&i| le32(&tail, i) == END_SIGNATURE)?;
        let record = &tail[end_at..];
        let (disk, directory_disk) = (le16(record, 4), le16(record, 6));
        let (on_this_disk, total) = (le16(record, 8), le16(record, 10));
        let (directory_size, directory_offset) = (le32(record, 12), le32(record, 16));
        if disk != 0 || directory_disk != 0 || on_this_disk != total {
            return None;
        }
        let (directory_size, directory_offset) =
            (u64::from(directory_size), u64::from(directory_offset));
        if directory_size < u64::from(total) * 46 || directory_offset + directory_size > size {
            return None;
        }
        let mut directory = vec![0u8; directory_size as usize];
        if !source.read_at(directory_offset, &mut directory) {
            return None;
        }
        let mut entries = Vec::with_capacity(usize::from(total));
        let mut at = 0usize;
        for _ in 0..total {
            if directory.len() - at < 46 || le32(&directory, at) != CENTRAL_SIGNATURE {
                return None;
            }
            let h = &directory[at..];
            let (name_len, extra_len, comment_len) = (
                usize::from(le16(h, 28)),
                usize::from(le16(h, 30)),
                usize::from(le16(h, 32)),
            );
            if h.len() < 46 + name_len + extra_len + comment_len || le16(h, 34) != 0 {
                return None;
            }
            let entry = Central {
                name: h[46..46 + name_len].to_vec(),
                flags: le16(h, 8),
                method: le16(h, 10),
                crc: le32(h, 16),
                comp: u64::from(le32(h, 20)),
                uncomp: u64::from(le32(h, 24)),
                local_offset: u64::from(le32(h, 42)),
            };
            // A stored entry is as long as it is; its local header and data lie inside the
            // archive.
            if entry.method == 0 && entry.comp != entry.uncomp {
                return None;
            }
            if entry.local_offset + 30 + entry.comp > size {
                return None;
            }
            entries.push(entry);
            at += 46 + name_len + extra_len + comment_len;
        }
        Some(Archive { source, entries })
    }

    /// Unpacks entry `entry` piece by piece into `sink` (false from it stops); true when it all
    /// unpacked to the size and the CRC-32 the directory gives.
    fn extract(&mut self, index: usize, sink: &mut dyn FnMut(&[u8]) -> bool) -> bool {
        let entry = &self.entries[index];
        let mut local = [0u8; 30];
        if !self.source.read_at(entry.local_offset, &mut local)
            || le32(&local, 0) != LOCAL_SIGNATURE
        {
            return false;
        }
        let start =
            entry.local_offset + 30 + u64::from(le16(&local, 26)) + u64::from(le16(&local, 28));
        let end = start + entry.comp;
        if end > self.source.len() {
            return false;
        }
        let (method, expected_crc, uncomp) = (entry.method, entry.crc, entry.uncomp);
        let mut crc = Crc::new();
        let mut total = 0u64;
        let mut buffer = vec![0u8; PIECE];
        if method == 0 {
            let mut at = start;
            while at < end {
                let n = (PIECE as u64).min(end - at) as usize;
                if !self.source.read_at(at, &mut buffer[..n]) {
                    return false;
                }
                crc.update(&buffer[..n]);
                total += n as u64;
                if total > uncomp || !sink(&buffer[..n]) {
                    return false;
                }
                at += n as u64;
            }
        } else {
            let reader = RangeReader {
                source: &mut self.source,
                pos: start,
                end,
            };
            let mut inflater = DeflateDecoder::new(reader);
            loop {
                let n = match inflater.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(_) => return false,
                };
                crc.update(&buffer[..n]);
                total += n as u64;
                if total > uncomp || !sink(&buffer[..n]) {
                    return false;
                }
            }
        }
        total == uncomp && crc.sum() == expected_crc
    }
}

fn parent_folder(path: &str) -> &str {
    match path.rfind('/') {
        Some(slash) => &path[..slash],
        None => "",
    }
}

/// Unpack entry `index` (`size` bytes) into a new file of the staging folder, piece by piece: its
/// absolute path, or `None` when it is damaged or cannot be written (nothing left behind);
/// `write_failed` says which.
fn stage_entry(
    archive: &mut Archive<'_>,
    index: usize,
    size: i64,
    options: &ZipReadOptions,
    write_failed: &mut bool,
) -> Option<String> {
    let Some(mut staged) = StagedFile::create(&options.staging_folder) else {
        *write_failed = true;
        return None;
    };
    let mut left = size;
    let mut failed = false;
    let ok = archive.extract(index, &mut |piece| {
        let n = piece.len() as i64;
        if n > left {
            return false;
        }
        if !staged.write(piece) {
            failed = true;
            return false;
        }
        if let Some(on_piece) = &options.on_staged_piece {
            on_piece(n);
        }
        left -= n;
        true
    });
    *write_failed = failed;
    if !ok || left != 0 {
        return None;
    }
    Some(staged.keep())
}

/// Read the archive into `out` (paths prefixed with `prefix`). False when it is not a ZIP archive.
fn read_into(
    source: Source<'_>,
    prefix: &str,
    depth: i32,
    options: &ZipReadOptions,
    state: &mut ReadState,
    out: &mut Vec<FileEntry>,
    warnings: &mut Vec<String>,
) -> bool {
    if source.len() == 0 {
        return false;
    }
    let Some(mut archive) = Archive::open(source) else {
        return false;
    };
    for index in 0..archive.entries.len() {
        if state.stopped {
            break;
        }
        let entry = &archive.entries[index];
        let name = entry.name();
        if entry.is_directory() || name.ends_with('/') || name.ends_with('\\') {
            continue;
        }
        let relative = sanitize_archive_path(&name);
        if relative.is_empty() {
            continue;
        }
        let path = if prefix.is_empty() {
            relative
        } else {
            format!("{prefix}/{relative}")
        };
        if entry.flags & 1 != 0 {
            warnings.push(tr!(
                "IoMessages",
                "“%1” is encrypted and was skipped.",
                path
            ));
            continue;
        }
        if !entry.supported() {
            warnings.push(tr!(
                "IoMessages",
                "“%1” uses an unsupported compression method and was skipped.",
                path
            ));
            continue;
        }
        if entry.uncomp > options.max_entry_size.max(0) as u64 {
            warnings.push(tr!(
                "IoMessages",
                "“%1” is too large and was skipped.",
                path
            ));
            continue;
        }
        // A size its compressed bytes cannot give (a forged header: a stored entry is as long as
        // it is, deflate has its limit): no memory is set aside and cleared for it.
        if entry.method != 0 && entry.uncomp > (entry.comp + 1) * MAX_DEFLATE_RATIO {
            warnings.push(tr!("IoMessages", "“%1” is damaged and was skipped.", path));
            continue;
        }
        let size = entry.uncomp as i64;
        if state.total + size > options.max_total_size || state.count >= options.max_entries {
            warnings.push(tr!(
                "IoMessages",
                "The archive is too large; only a part of it was read."
            ));
            state.stopped = true;
            break;
        }
        let mut kept = FileEntry {
            path: path.clone(),
            ..FileEntry::default()
        };
        if !options.staging_folder.is_empty() && size > options.stage_above && is_staged_kind(&path)
        {
            let mut write_failed = false;
            match stage_entry(&mut archive, index, size, options, &mut write_failed) {
                Some(file) => {
                    kept.file = file;
                    kept.file_size = size;
                }
                None => {
                    warnings.push(if write_failed {
                        tr!(
                            "IoMessages",
                            "“%1” could not be unpacked: the disk may be full.",
                            path
                        )
                    } else {
                        tr!("IoMessages", "“%1” is damaged and was skipped.", path)
                    });
                    continue;
                }
            }
        } else if size > 0 {
            let mut data = Vec::new();
            if !archive.extract(index, &mut |piece| {
                data.extend_from_slice(piece);
                true
            }) {
                warnings.push(tr!("IoMessages", "“%1” is damaged and was skipped.", path));
                continue;
            }
            kept.data = data;
        }
        state.total += size;
        state.count += 1;
        if options.expand_nested
            && depth < options.max_nesting_depth
            && path.len() >= 4
            && to_lower(&path[path.len() - 4..]) == ".zip"
        {
            let head = if kept.on_disk() {
                file_head(&kept.file, 512)
            } else {
                kept.data.clone()
            };
            if is_zip(&head) {
                let nested_source = if kept.on_disk() {
                    Source::open_file(&kept.file)
                } else {
                    Some(Source::Mem(&kept.data))
                };
                let folder = parent_folder(&path).to_owned();
                let nested = match nested_source {
                    Some(nested_source) => read_into(
                        nested_source,
                        &folder,
                        depth + 1,
                        options,
                        state,
                        out,
                        warnings,
                    ),
                    None => false,
                };
                if nested {
                    if kept.on_disk() {
                        let _ = std::fs::remove_file(&kept.file); // (its files are what is left of it)
                    }
                    continue;
                }
                warnings.push(tr!("IoMessages", "“%1” is not a valid ZIP archive.", path));
            }
        }
        out.push(kept);
    }
    true
}

fn is_compressed_format(path: &str) -> bool {
    const EXTENSIONS: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "heic", "avif", "zip", "gz", "bz2", "xz", "7z", "rar",
        "mp3", "m4a", "aac", "ogg", "opus", "mp4", "m4v", "mov", "webm", "mkv", "pdf", "docx",
        "xlsx", "pptx", "odt", "ods", "epub", "woff", "woff2", "3gp",
    ];
    match path.rfind('.') {
        Some(dot) => EXTENSIONS.contains(&to_lower(&path[dot + 1..]).as_str()),
        None => false,
    }
}

/// The DOS date and time fields of `stamp` (clamped to 1980-01-01 00:00 … 2107-12-31 23:59:58).
fn dos_time(stamp: Option<DateTime>) -> (u16, u16) {
    let earliest = date(1980, 1, 1).at(0, 0, 0, 0);
    let latest = datetime(2107, 12, 31, 23, 59, 58, 0);
    let stamp = stamp.map_or(earliest, |s| s.clamp(earliest, latest));
    let date_field = (((stamp.year() - 1980) as u16) << 9)
        | ((stamp.month() as u16) << 5)
        | (stamp.day() as u16);
    let time_field = ((stamp.hour() as u16) << 11)
        | ((stamp.minute() as u16) << 5)
        | ((stamp.second() / 2) as u16);
    (date_field, time_field)
}

/// A ZIP archive (UTF-8 names) with `entries` in the given order. Paths are made safe with
/// [`sanitize_archive_path`]; entries whose path is empty after that are skipped. Later entries
/// with the same path are skipped too (an archive never contains duplicates). Empty when the
/// archive would need ZIP64.
pub fn write_zip(entries: &[FileEntry], options: &ZipWriteOptions) -> Vec<u8> {
    let (dos_date, dos_clock) = dos_time(options.modified);
    let level = options.compression_level.clamp(0, 9) as u32;
    let mut seen = std::collections::HashSet::new();
    let mut body: Vec<u8> = Vec::new();
    let mut directory: Vec<u8> = Vec::new();
    let mut count = 0usize;
    for entry in entries {
        let path = sanitize_archive_path(&entry.path);
        if path.is_empty() || !seen.insert(path.clone()) {
            continue;
        }
        let name = path.as_bytes();
        let entry_level = if options.store_compressed_formats && is_compressed_format(&path) {
            0
        } else {
            level
        };
        let data = &entry.data;
        let mut crc = Crc::new();
        crc.update(data);
        let crc = crc.sum();
        // Deflate unless the level says store, the data is tiny or does not shrink.
        let packed = if entry_level > 0 && data.len() > 3 {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(entry_level));
            if std::io::Write::write_all(&mut encoder, data).is_err() {
                return Vec::new();
            }
            encoder
                .finish()
                .ok()
                .filter(|packed| packed.len() < data.len())
        } else {
            None
        };
        let (method, payload): (u16, &[u8]) = match &packed {
            Some(packed) => (8, packed.as_slice()),
            None => (0, data.as_slice()),
        };
        let (Ok(size), Ok(packed_size), Ok(offset), Ok(name_len)) = (
            u32::try_from(data.len()),
            u32::try_from(payload.len()),
            u32::try_from(body.len()),
            u16::try_from(name.len()),
        ) else {
            return Vec::new();
        };
        let needed: u16 = if method == 0 { 10 } else { 20 };
        // The local header.
        body.extend_from_slice(&LOCAL_SIGNATURE.to_le_bytes());
        body.extend_from_slice(&needed.to_le_bytes());
        body.extend_from_slice(&UTF8_NAME_FLAG.to_le_bytes());
        body.extend_from_slice(&method.to_le_bytes());
        body.extend_from_slice(&dos_clock.to_le_bytes());
        body.extend_from_slice(&dos_date.to_le_bytes());
        body.extend_from_slice(&crc.to_le_bytes());
        body.extend_from_slice(&packed_size.to_le_bytes());
        body.extend_from_slice(&size.to_le_bytes());
        body.extend_from_slice(&name_len.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(name);
        body.extend_from_slice(payload);
        // Its record of the central directory.
        directory.extend_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
        directory.extend_from_slice(&20u16.to_le_bytes());
        directory.extend_from_slice(&needed.to_le_bytes());
        directory.extend_from_slice(&UTF8_NAME_FLAG.to_le_bytes());
        directory.extend_from_slice(&method.to_le_bytes());
        directory.extend_from_slice(&dos_clock.to_le_bytes());
        directory.extend_from_slice(&dos_date.to_le_bytes());
        directory.extend_from_slice(&crc.to_le_bytes());
        directory.extend_from_slice(&packed_size.to_le_bytes());
        directory.extend_from_slice(&size.to_le_bytes());
        directory.extend_from_slice(&name_len.to_le_bytes());
        directory.extend_from_slice(&[0u8; 8]); // extra, comment, disk, internal attributes
        directory.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name);
        count += 1;
    }
    let (Ok(count), Ok(directory_offset), Ok(directory_size)) = (
        u16::try_from(count),
        u32::try_from(body.len()),
        u32::try_from(directory.len()),
    ) else {
        return Vec::new();
    };
    if u32::try_from(body.len() + directory.len() + 22).is_err() {
        return Vec::new();
    }
    let mut out = body;
    out.extend_from_slice(&directory);
    out.extend_from_slice(&END_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]); // disk numbers
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&directory_size.to_le_bytes());
    out.extend_from_slice(&directory_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// The data of a gzip member (RFC 1952: Apple Notes' note data, `.gz` files) or a zlib stream
/// (RFC 1950); `None` when it is neither, is damaged, or unpacks to more than `max_size` bytes
/// (a "zip bomb").
pub fn gunzip(data: &[u8], max_size: i64) -> Option<Vec<u8>> {
    let byte = |i: usize| usize::from(data[i]);
    let mut start = 0usize;
    let zlib;
    if data.len() >= 18 && data[0] == 0x1F && data[1] == 0x8B && data[2] == 8 {
        // gzip: a 10-byte header, optional extra field, name, comment and header CRC.
        let flg = byte(3);
        start = 10;
        if flg & 0x04 != 0 {
            if start + 2 > data.len() {
                return None;
            }
            start += 2 + (byte(start) | (byte(start + 1) << 8));
        }
        for bit in [0x08, 0x10] {
            if flg & bit == 0 {
                continue;
            }
            while start < data.len() && data[start] != 0 {
                start += 1;
            }
            start += 1;
        }
        if flg & 0x02 != 0 {
            start += 2;
        }
        if start >= data.len() {
            return None;
        }
        zlib = false;
    } else if data.len() >= 2 && (byte(0) & 0x0F) == 8 && ((byte(0) << 8) | byte(1)) % 31 == 0 {
        zlib = true;
    } else {
        return None;
    }
    if max_size <= 0 {
        return None;
    }
    let limit = max_size as u64 + 1;
    let mut out = Vec::new();
    let read = if zlib {
        flate2::read::ZlibDecoder::new(data)
            .take(limit)
            .read_to_end(&mut out)
    } else {
        DeflateDecoder::new(&data[start..])
            .take(limit)
            .read_to_end(&mut out)
    };
    if read.is_err() || out.len() as u64 > max_size as u64 {
        return None;
    }
    Some(out)
}
