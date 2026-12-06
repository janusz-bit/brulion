//! The reading side of the ZIP format: the central directory of an archive (ZIP64 included) read
//! and checked as miniz's reader checks it, and one entry inflated a piece at a time.
//!
//! The C++ reads with miniz; this is the Rust port of what it asks of it. The archive may come
//! from anywhere: every size and offset is a claim until checked, nothing is allocated from a
//! claim before the file's own size has bounded it, and a hostile or damaged file gives an
//! error, never a panic.

use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use flate2::{Crc, Decompress, FlushDecompress, Status};

use crate::task::Clock;

const LOCAL_HEADER_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_HEADER_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;
const ZIP64_END_SIGNATURE: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const LOCAL_HEADER_SIZE: u64 = 30;
const CENTRAL_HEADER_SIZE: usize = 46;
const END_SIZE: usize = 22;
const ZIP64_LOCATOR_SIZE: u64 = 20;
const ZIP64_END_SIZE: usize = 56;
const MAX32: u64 = 0xFFFF_FFFF;
/// The comment of the end record is at most this long, so the record is in the last bytes.
const MAX_END_SEARCH: u64 = 0xFFFF + END_SIZE as u64;
/// A central directory above this is no archive of Brulion's (a million entries take ~150 MB).
const MAX_DIRECTORY_BYTES: u64 = 512 << 20;
/// The unit an entry is inflated in.
pub(crate) const PIECE_BYTES: usize = 64 << 10;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;

/// One entry of the central directory, as the archive claims it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawEntry {
    pub name: Vec<u8>,
    pub flags: u16,
    pub method: u16,
    pub crc32: u32,
    pub compressed_size: u64,
    pub size: u64,
    pub local_offset: u64,
}

impl RawEntry {
    pub fn encrypted(&self) -> bool {
        self.flags & 0x0001 != 0 || self.flags & 0x0040 != 0
    }

    /// The method is one miniz extracts (stored, deflated) and no patch data is used.
    pub fn supported(&self) -> bool {
        self.flags & 0x0020 == 0 && (self.method == STORED || self.method == DEFLATED)
    }
}

/// Why the directory could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirectoryError {
    /// The file cannot be read.
    Unreadable,
    /// Not a ZIP archive, or one with a damaged directory (or none: cut short).
    Corrupted,
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le64(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

fn read_at<R: Read + Seek>(file: &mut R, offset: u64, length: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0u8; length];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

/// The record's fields: (entries, directory size, directory offset).
struct Directory {
    entries: u64,
    size: u64,
    offset: u64,
}

/// The central directory of the archive in `file` (`size` bytes long).
pub(crate) fn read_directory<R: Read + Seek>(
    file: &mut R,
    size: u64,
) -> Result<Vec<RawEntry>, DirectoryError> {
    if size < END_SIZE as u64 {
        return Err(DirectoryError::Corrupted);
    }
    let tail_len = size.min(MAX_END_SEARCH);
    let tail_start = size - tail_len;
    let tail = read_at(file, tail_start, tail_len as usize).ok_or(DirectoryError::Unreadable)?;
    // The last end record whose fields fit the file.
    let at = (0..=tail.len() - END_SIZE)
        .rev()
        .find(|&i| le32(&tail, i) == END_SIGNATURE)
        .ok_or(DirectoryError::Corrupted)?;
    let end = &tail[at..];
    let record_offset = tail_start + at as u64;
    if le16(end, 4) != 0 || le16(end, 6) != 0 {
        // (miniz: "multi-disk archives are not supported")
        return Err(DirectoryError::Corrupted);
    }
    let on_this_disk = u64::from(le16(end, 8));
    let mut found = Directory {
        entries: u64::from(le16(end, 10)),
        size: u64::from(le32(end, 12)),
        offset: u64::from(le32(end, 16)),
    };
    if on_this_disk != found.entries {
        return Err(DirectoryError::Corrupted);
    }
    // ZIP64: a field that is saturated is in the record before the end record's locator.
    if found.entries == 0xFFFF || found.size == MAX32 || found.offset == MAX32 {
        if let Some(zip64) = read_zip64(file, record_offset, size) {
            found = zip64;
        }
    }
    let minimum = found
        .entries
        .checked_mul(CENTRAL_HEADER_SIZE as u64)
        .ok_or(DirectoryError::Corrupted)?;
    let end_of_directory = found
        .offset
        .checked_add(found.size)
        .ok_or(DirectoryError::Corrupted)?;
    if found.size < minimum || end_of_directory > size || found.size > MAX_DIRECTORY_BYTES {
        return Err(DirectoryError::Corrupted);
    }
    let directory =
        read_at(file, found.offset, found.size as usize).ok_or(DirectoryError::Unreadable)?;
    parse_entries(&directory, found.entries, size)
}

fn read_zip64<R: Read + Seek>(file: &mut R, end_offset: u64, size: u64) -> Option<Directory> {
    let locator_at = end_offset.checked_sub(ZIP64_LOCATOR_SIZE)?;
    let locator = read_at(file, locator_at, ZIP64_LOCATOR_SIZE as usize)?;
    if le32(&locator, 0) != ZIP64_LOCATOR_SIGNATURE || le32(&locator, 4) != 0 {
        return None;
    }
    let record_at = le64(&locator, 8);
    if record_at.checked_add(ZIP64_END_SIZE as u64)? > size {
        return None;
    }
    let record = read_at(file, record_at, ZIP64_END_SIZE)?;
    if le32(&record, 0) != ZIP64_END_SIGNATURE {
        return None;
    }
    if le32(&record, 16) != 0 || le32(&record, 20) != 0 || le64(&record, 24) != le64(&record, 32) {
        return None;
    }
    Some(Directory {
        entries: le64(&record, 32),
        size: le64(&record, 40),
        offset: le64(&record, 48),
    })
}

fn parse_entries(
    directory: &[u8],
    count: u64,
    archive_size: u64,
) -> Result<Vec<RawEntry>, DirectoryError> {
    let mut entries = Vec::with_capacity(usize::try_from(count).unwrap_or(0).min(1 << 20));
    let mut at = 0usize;
    for _ in 0..count {
        if at + CENTRAL_HEADER_SIZE > directory.len() {
            return Err(DirectoryError::Corrupted);
        }
        let h = &directory[at..];
        if le32(h, 0) != CENTRAL_HEADER_SIGNATURE {
            return Err(DirectoryError::Corrupted);
        }
        let flags = le16(h, 8);
        let method = le16(h, 10);
        let crc32 = le32(h, 16);
        let mut compressed = u64::from(le32(h, 20));
        let mut size = u64::from(le32(h, 24));
        let name_length = usize::from(le16(h, 28));
        let extra_length = usize::from(le16(h, 30));
        let comment_length = usize::from(le16(h, 32));
        let disk = le16(h, 34);
        let mut local_offset = u64::from(le32(h, 42));
        let total = CENTRAL_HEADER_SIZE + name_length + extra_length + comment_length;
        if at + total > directory.len() {
            return Err(DirectoryError::Corrupted);
        }
        let name = h[CENTRAL_HEADER_SIZE..CENTRAL_HEADER_SIZE + name_length].to_vec();
        let extra =
            &h[CENTRAL_HEADER_SIZE + name_length..CENTRAL_HEADER_SIZE + name_length + extra_length];
        // The ZIP64 extra field holds the fields that are saturated, in this order.
        let need_size = size == MAX32;
        let need_compressed = compressed == MAX32;
        let need_offset = local_offset == MAX32;
        if need_size || need_compressed || need_offset {
            let mut rest = extra;
            let mut field: Option<&[u8]> = None;
            while rest.len() >= 4 {
                let id = le16(rest, 0);
                let length = usize::from(le16(rest, 2));
                if rest.len() < 4 + length {
                    break;
                }
                if id == 1 {
                    field = Some(&rest[4..4 + length]);
                    break;
                }
                rest = &rest[4 + length..];
            }
            let Some(field) = field else {
                return Err(DirectoryError::Corrupted);
            };
            let mut used = 0usize;
            let mut take = |wanted: bool, out: &mut u64| -> bool {
                if !wanted {
                    return true;
                }
                if used + 8 > field.len() {
                    return false;
                }
                *out = le64(field, used);
                used += 8;
                true
            };
            if !take(need_size, &mut size)
                || !take(need_compressed, &mut compressed)
                || !take(need_offset, &mut local_offset)
            {
                return Err(DirectoryError::Corrupted);
            }
        }
        // What miniz checks of each entry's claims.
        if method == STORED && size != compressed {
            return Err(DirectoryError::Corrupted);
        }
        if size != 0 && compressed == 0 {
            return Err(DirectoryError::Corrupted);
        }
        if disk != 0 {
            return Err(DirectoryError::Corrupted);
        }
        let data_end = local_offset
            .checked_add(LOCAL_HEADER_SIZE)
            .and_then(|v| v.checked_add(compressed))
            .ok_or(DirectoryError::Corrupted)?;
        if data_end > archive_size {
            return Err(DirectoryError::Corrupted);
        }
        entries.push(RawEntry {
            name,
            flags,
            method,
            crc32,
            compressed_size: compressed,
            size,
            local_offset,
        });
        at += total;
    }
    Ok(entries)
}

/// What one [`Extraction::step`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Stopped at the budget: step again.
    More,
    /// The whole entry went out, its checksum matched.
    Done,
    /// Damaged, larger or smaller than it claimed, `out` refused a write, or cancelled.
    Failed,
}

/// One entry inflated a piece at a time, resumable: a step works for about a budget and stops
/// where it is, so that a thread-less caller (the browser) lets its host run between steps of a
/// large entry. From `ArchiveReader::begin_extract`; it owns its own handle on the archive.
#[derive(Debug)]
pub struct Extraction {
    state: State,
    finished: bool,
    failed: bool,
    size: u64,
    done: u64,
    expected_crc: u32,
    crc: Crc,
    piece: Vec<u8>,
}

#[derive(Debug)]
enum State {
    /// Nothing to read (an entry of no bytes).
    Empty,
    Stored {
        file: std::fs::File,
        left: u64,
    },
    Deflated {
        file: std::fs::File,
        inflater: Box<Decompress>,
        input: Vec<u8>,
        input_at: usize,
        input_end: usize,
        left: u64,
        stream_ended: bool,
    },
    /// Failed before it began (the archive has no such entry).
    Broken,
}

impl Extraction {
    /// An entry of `size` bytes whose data starts at `data_offset` of `file`.
    pub(crate) fn new(entry: &RawEntry, mut file: std::fs::File) -> Extraction {
        let mut extraction = Extraction {
            state: State::Broken,
            finished: false,
            failed: false,
            size: entry.size,
            done: 0,
            expected_crc: entry.crc32,
            crc: Crc::new(),
            piece: Vec::new(),
        };
        if entry.size == 0 {
            // An entry of no bytes has nothing to read from: it is done at once.
            extraction.state = State::Empty;
            extraction.finished = true;
            return extraction;
        }
        extraction.piece = vec![0u8; PIECE_BYTES];
        let Some(local) = read_at(&mut file, entry.local_offset, LOCAL_HEADER_SIZE as usize) else {
            extraction.failed = true;
            return extraction;
        };
        if le32(&local, 0) != LOCAL_HEADER_SIGNATURE {
            extraction.failed = true;
            return extraction;
        }
        let data_offset = entry.local_offset
            + LOCAL_HEADER_SIZE
            + u64::from(le16(&local, 26))
            + u64::from(le16(&local, 28));
        let end = data_offset.checked_add(entry.compressed_size);
        let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
        if end.is_none_or(|e| e > file_size) || file.seek(SeekFrom::Start(data_offset)).is_err() {
            extraction.failed = true;
            return extraction;
        }
        extraction.state = match entry.method {
            STORED => State::Stored {
                file,
                left: entry.compressed_size,
            },
            DEFLATED => State::Deflated {
                file,
                inflater: Box::new(Decompress::new(false)),
                input: vec![0u8; PIECE_BYTES],
                input_at: 0,
                input_end: 0,
                left: entry.compressed_size,
                stream_ended: false,
            },
            _ => {
                extraction.failed = true;
                State::Broken
            }
        };
        extraction
    }

    /// The next piece of the entry into `self.piece`: how many bytes (0: its end), or `None`
    /// when it is damaged.
    fn next_piece(&mut self) -> Option<usize> {
        match &mut self.state {
            State::Empty | State::Broken => Some(0),
            State::Stored { file, left } => {
                if *left == 0 {
                    return Some(0);
                }
                let want = usize::try_from((*left).min(PIECE_BYTES as u64)).unwrap_or(PIECE_BYTES);
                let got = read_some(file, &mut self.piece[..want])?;
                if got == 0 {
                    return None;
                }
                *left -= got as u64;
                Some(got)
            }
            State::Deflated {
                file,
                inflater,
                input,
                input_at,
                input_end,
                left,
                stream_ended,
            } => {
                let mut filled = 0usize;
                while filled < self.piece.len() && !*stream_ended {
                    if *input_at == *input_end && *left > 0 {
                        let want = usize::try_from((*left).min(input.len() as u64)).unwrap_or(0);
                        let got = read_some(file, &mut input[..want])?;
                        if got == 0 {
                            return None;
                        }
                        *left -= got as u64;
                        *input_at = 0;
                        *input_end = got;
                    }
                    let in_before = inflater.total_in();
                    let out_before = inflater.total_out();
                    let status = inflater
                        .decompress(
                            &input[*input_at..*input_end],
                            &mut self.piece[filled..],
                            FlushDecompress::None,
                        )
                        .ok()?;
                    let consumed = (inflater.total_in() - in_before) as usize;
                    let produced = (inflater.total_out() - out_before) as usize;
                    *input_at += consumed;
                    filled += produced;
                    match status {
                        Status::StreamEnd => *stream_ended = true,
                        Status::Ok | Status::BufError => {
                            if consumed == 0 && produced == 0 {
                                // No progress with input and room: the data ended before the
                                // stream did, or the stream is damaged.
                                return None;
                            }
                        }
                    }
                }
                Some(filled)
            }
        }
    }

    /// Inflate into `out` (`None`: keep nothing, a checksum run) for about `budget_ms`.
    pub fn step(
        &mut self,
        mut out: Option<&mut dyn Write>,
        budget_ms: u32,
        cancel: Option<&AtomicBool>,
    ) -> Step {
        if self.failed {
            return Step::Failed;
        }
        if self.finished {
            return Step::Done;
        }
        let clock = Clock::start();
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return self.fail();
            }
            let Some(got) = self.next_piece() else {
                return self.fail();
            };
            if got == 0 {
                // The end: the checksum and the size are asked at the end.
                if self.done != self.size || self.crc.sum() != self.expected_crc {
                    return self.fail();
                }
                self.finished = true;
                self.state = State::Empty;
                return Step::Done;
            }
            if got as u64 > self.size - self.done {
                return self.fail();
            }
            if let Some(sink) = out.as_deref_mut()
                && sink.write_all(&self.piece[..got]).is_err()
            {
                return self.fail();
            }
            self.crc.update(&self.piece[..got]);
            self.done += got as u64;
            if clock.over(budget_ms) {
                return Step::More;
            }
        }
    }

    fn fail(&mut self) -> Step {
        self.failed = true;
        self.state = State::Broken;
        Step::Failed
    }
}

/// One `read` that retries when interrupted; `None` on an error.
fn read_some(file: &mut std::fs::File, buffer: &mut [u8]) -> Option<usize> {
    loop {
        match file.read(buffer) {
            Ok(n) => return Some(n),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}
