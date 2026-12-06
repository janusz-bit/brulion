//! `ZipWriter` (`zipwriter_p.h`) — a ZIP archive written entry by entry, a file's bytes handed
//! over in pieces and deflated in pieces, so that no step needs more than one piece: the writer of
//! a backup can stop between two pieces of a large file and let the host run (the browser has no
//! threads), and neither the file nor its compressed bytes are ever in memory whole.
//!
//! The format written, byte for byte as the C++ writes it: UTF-8 names (bit 11), the sizes of a
//! file in its local header (the header of a deflated entry is written again once they are known,
//! which needs a seekable device — the archive's temporary file —, so that a streaming reader
//! such as Android's `ZipInputStream` takes stored entries too), ZIP64 records only where a size
//! or an offset needs them (an entry of 4 GiB and more, an archive of 4 GiB and more, 65 535
//! entries and more), and a comment after the end-of-directory record (the backup's manifest).
//!
//! The deflater is `flate2`'s `miniz_oxide`, the port of the miniz the C++ uses: the same levels
//! (1 … 10) and the same parameters (`tdefl_create_comp_flags_from_zip_params(level, -15, 0)`).

use std::io::{Seek, SeekFrom, Write};

use flate2::{Compress, Compression, Crc, FlushCompress, Status};
use jiff::tz::TimeZone;

const LOCAL_HEADER_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_HEADER_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;
const ZIP64_END_SIGNATURE: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const ZIP64_EXTRA_ID: u16 = 0x0001;
const UTF8_NAMES_FLAG: u16 = 0x0800;
const VERSION_NEEDED: u16 = 20;
const VERSION_NEEDED_ZIP64: u16 = 45;
/// (MS-DOS as the host: the attributes below are DOS's.)
const VERSION_MADE_BY: u16 = 45;
const DOS_FOLDER_ATTRIBUTE: u32 = 0x10;
const MAX32: u64 = 0xFFFF_FFFF;
const MAX16: u64 = 0xFFFF;
const DEFLATED: u16 = 8;
/// miniz's `MZ_UBER_COMPRESSION`.
const UBER_COMPRESSION: i32 = 10;
/// A size that needs the ZIP64 records, with room for what deflate adds to bytes it cannot
/// shrink (5 bytes per 65 535 stored in a block).
const ZIP64_SIZE: i64 = (MAX32 as i64) - (1 << 20);
const MAX_ENTRIES: i64 = 0x7FFF_FFFF;
/// The output buffer of one deflate call.
const OUT_BUFFER: usize = 32 << 10;

/// Why the writer stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZipError {
    #[default]
    None,
    /// The device refused a write or a seek.
    WriteFailed,
    /// The archive would grow above [`ZipOptions::max_bytes`].
    TooLarge,
    /// The compressor failed (never with a working miniz).
    Compression,
    /// A size that is not the file's, a name too long, an entry in the wrong state.
    Misuse,
}

/// How an archive is written.
#[derive(Debug, Clone)]
pub struct ZipOptions {
    /// The archive may not grow above this; 0: no limit.
    pub max_bytes: i64,
    /// Tests: ZIP64 records everywhere, as for a huge archive.
    pub force_zip64: bool,
    /// The zone the entries' DOS times are written in (ZIP records local time).
    pub time_zone: TimeZone,
}

impl Default for ZipOptions {
    fn default() -> Self {
        Self {
            max_bytes: 0,
            force_zip64: false,
            time_zone: TimeZone::system(),
        }
    }
}

fn put16(to: &mut Vec<u8>, value: u16) {
    to.extend_from_slice(&value.to_le_bytes());
}

fn put32(to: &mut Vec<u8>, value: u32) {
    to.extend_from_slice(&value.to_le_bytes());
}

fn put64(to: &mut Vec<u8>, value: u64) {
    to.extend_from_slice(&value.to_le_bytes());
}

/// The seconds since the epoch of a day's midnight in `zone`, `fallback` when it has none.
fn midnight_secs(zone: &TimeZone, year: i16, month: i8, day: i8, fallback: i64) -> i64 {
    zone.to_zoned_datetime(jiff::civil::date(year, month, day).at(0, 0, 0, 0))
        .map(|z| z.timestamp().as_second())
        .unwrap_or(fallback)
}

/// DOS time and date (local time, as ZIP records them) of `mtime_ms`: 1980 … 2107 only.
fn dos_time(zone: &TimeZone, mtime_ms: i64) -> (u16, u16) {
    let earliest = midnight_secs(zone, 1980, 1, 2, 315_619_200);
    let latest = midnight_secs(zone, 2107, 12, 30, 4_354_646_400);
    let secs = (mtime_ms / 1000).clamp(earliest, latest);
    let local = jiff::Timestamp::from_millisecond(secs * 1000)
        .map(|ts| zone.to_datetime(ts))
        .unwrap_or_else(|_| jiff::civil::date(1980, 1, 2).at(0, 0, 0, 0));
    let time = (u16::try_from(local.hour()).unwrap_or(0) << 11)
        | (u16::try_from(local.minute()).unwrap_or(0) << 5)
        | u16::try_from(local.second() / 2).unwrap_or(0);
    let date = (u16::try_from(i32::from(local.year()) - 1980).unwrap_or(0) << 9)
        | (u16::try_from(local.month()).unwrap_or(1) << 5)
        | u16::try_from(local.day()).unwrap_or(1);
    (time, date)
}

struct Entry {
    name: Vec<u8>,
    time: u16,
    date: u16,
    folder: bool,
    deflate: bool,
    /// Its sizes are in a ZIP64 record.
    zip64: bool,
    /// The uncompressed size: promised by `begin_file`.
    size: i64,
    header_offset: i64,
    /// Uncompressed bytes handed over.
    written: i64,
    compressed: i64,
    crc: Crc,
    compressor: Option<Compress>,
}

/// A ZIP archive written to `W` (open for writing, seekable; written from its start).
#[derive(Debug)]
pub struct ZipWriter<W: Write + Seek> {
    out: W,
    options: ZipOptions,
    error: ZipError,
    /// Where the archive ends: the next byte goes here.
    offset: i64,
    /// Where the device is.
    position: i64,
    open: bool,
    finished: bool,
    entry: Option<Entry>,
    /// The central directory so far.
    directory: Vec<u8>,
    entries: i64,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("name", &String::from_utf8_lossy(&self.name))
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl<W: Write + Seek> ZipWriter<W> {
    /// `out` is open for writing and seekable; it is written from its start.
    pub fn new(out: W, options: ZipOptions) -> Self {
        Self {
            out,
            options,
            error: ZipError::None,
            offset: 0,
            position: 0,
            open: false,
            finished: false,
            entry: None,
            directory: Vec::new(),
            entries: 0,
        }
    }

    pub fn error(&self) -> ZipError {
        self.error
    }

    /// Bytes of the archive written so far (after `finish`: its size).
    pub fn offset(&self) -> i64 {
        self.offset
    }

    /// The device back (a device that held more than [`Self::offset`] is to be shortened to it).
    pub fn into_inner(self) -> W {
        self.out
    }

    /// The device, to shorten or flush it.
    pub fn device(&mut self) -> &mut W {
        &mut self.out
    }

    /// A file is in progress.
    pub fn in_file(&self) -> bool {
        self.open
    }

    fn fail(&mut self, error: ZipError) -> bool {
        if self.error == ZipError::None {
            self.error = error;
        }
        false
    }

    fn put(&mut self, data: &[u8]) -> bool {
        if self.error != ZipError::None {
            return false;
        }
        let n = i64::try_from(data.len()).unwrap_or(i64::MAX);
        if self.options.max_bytes > 0 && self.offset + n > self.options.max_bytes {
            return self.fail(ZipError::TooLarge);
        }
        if self.position != self.offset && !self.seek(self.offset) {
            return self.fail(ZipError::WriteFailed);
        }
        if self.out.write_all(data).is_err() {
            return self.fail(ZipError::WriteFailed);
        }
        self.offset += n;
        self.position += n;
        true
    }

    fn seek(&mut self, offset: i64) -> bool {
        let Ok(at) = u64::try_from(offset) else {
            return false;
        };
        if self.out.seek(SeekFrom::Start(at)).is_err() {
            return false;
        }
        self.position = offset;
        true
    }

    fn put_at(&mut self, offset: i64, data: &[u8]) -> bool {
        if self.error != ZipError::None {
            return false;
        }
        if !self.seek(offset) || self.out.write_all(data).is_err() {
            return self.fail(ZipError::WriteFailed);
        }
        self.position += i64::try_from(data.len()).unwrap_or(0);
        true
    }

    fn local_header(&self, is_final: bool) -> Vec<u8> {
        let Some(e) = self.entry.as_ref() else {
            return Vec::new();
        };
        // The first version of a deflated entry's header cannot hold its sizes yet; a stored
        // entry's sizes are known, its checksum is not. The final version is written when the
        // entry ends.
        let uncompressed: u64 = if e.deflate && !is_final {
            0
        } else {
            e.size as u64
        };
        let compressed: u64 = if e.deflate {
            if is_final { e.compressed as u64 } else { 0 }
        } else {
            e.size as u64
        };
        let mut extra = Vec::new();
        if e.zip64 {
            put16(&mut extra, ZIP64_EXTRA_ID);
            put16(&mut extra, 16);
            put64(&mut extra, uncompressed);
            put64(&mut extra, compressed);
        }
        let mut header = Vec::new();
        put32(&mut header, LOCAL_HEADER_SIGNATURE);
        put16(
            &mut header,
            if e.zip64 {
                VERSION_NEEDED_ZIP64
            } else {
                VERSION_NEEDED
            },
        );
        put16(&mut header, UTF8_NAMES_FLAG);
        put16(&mut header, if e.deflate { DEFLATED } else { 0 });
        put16(&mut header, e.time);
        put16(&mut header, e.date);
        put32(&mut header, if is_final { e.crc.sum() } else { 0 });
        put32(
            &mut header,
            if e.zip64 {
                MAX32 as u32
            } else {
                compressed as u32
            },
        );
        put32(
            &mut header,
            if e.zip64 {
                MAX32 as u32
            } else {
                uncompressed as u32
            },
        );
        put16(&mut header, e.name.len() as u16);
        put16(&mut header, extra.len() as u16);
        header.extend_from_slice(&e.name);
        header.extend_from_slice(&extra);
        header
    }

    fn begin(&mut self, name: &[u8], mtime_ms: i64, size: i64, level: i32, folder: bool) -> bool {
        if self.error != ZipError::None {
            return false;
        }
        if self.open
            || self.finished
            || name.is_empty()
            || name.len() as u64 > MAX16
            || size < 0
            || self.entries >= MAX_ENTRIES
            || !(0..=UBER_COMPRESSION).contains(&level)
        {
            return self.fail(ZipError::Misuse);
        }
        let deflate = !folder && level > 0 && size > 3;
        let (time, date) = dos_time(&self.options.time_zone, mtime_ms);
        self.entry = Some(Entry {
            name: name.to_vec(),
            time,
            date,
            folder,
            deflate,
            zip64: self.options.force_zip64 || size >= ZIP64_SIZE,
            size,
            header_offset: self.offset,
            written: 0,
            compressed: 0,
            crc: Crc::new(),
            compressor: deflate
                .then(|| Compress::new(Compression::new(u32::try_from(level).unwrap_or(6)), false)),
        });
        let header = self.local_header(false);
        self.open = true;
        self.put(&header)
    }

    /// An empty folder ("a/b": the name's "/" is added). `mtime_ms`: since the epoch.
    pub fn add_folder(&mut self, utf8_name: &[u8], mtime_ms: i64) -> bool {
        let mut name = utf8_name.to_vec();
        if !name.ends_with(b"/") {
            name.push(b'/');
        }
        if !self.begin(&name, mtime_ms, 0, 0, true) {
            return false;
        }
        self.end_file()
    }

    /// Start a file of exactly `size` bytes: handed over with [`Self::write`], deflated at
    /// `level` (1 … 10) unless it is stored (`level` 0, or a file of no use to deflate: up to 3
    /// bytes).
    pub fn begin_file(&mut self, utf8_name: &[u8], mtime_ms: i64, size: i64, level: i32) -> bool {
        self.begin(utf8_name, mtime_ms, size, level, false)
    }

    /// Deflates `data` (with `flush`) and writes what comes out.
    fn deflate(&mut self, mut data: &[u8], flush: FlushCompress) -> bool {
        let mut buffer = vec![0u8; OUT_BUFFER];
        loop {
            let Some(compressor) = self
                .entry
                .as_mut()
                .and_then(|entry| entry.compressor.as_mut())
            else {
                return self.fail(ZipError::Compression);
            };
            let in_before = compressor.total_in();
            let out_before = compressor.total_out();
            let status = compressor.compress(data, &mut buffer, flush);
            let consumed = (compressor.total_in() - in_before) as usize;
            let produced = (compressor.total_out() - out_before) as usize;
            let Ok(status) = status else {
                return self.fail(ZipError::Compression);
            };
            data = &data[consumed..];
            if produced > 0 {
                if let Some(entry) = self.entry.as_mut() {
                    entry.compressed += produced as i64;
                }
                if !self.put(&buffer[..produced]) {
                    return false;
                }
            }
            match status {
                Status::StreamEnd => return true,
                Status::Ok | Status::BufError => {
                    if flush == FlushCompress::Finish {
                        if consumed == 0 && produced == 0 {
                            return self.fail(ZipError::Compression);
                        }
                    } else if data.is_empty() && produced < buffer.len() {
                        return true;
                    } else if consumed == 0 && produced == 0 {
                        return true;
                    }
                }
            }
        }
    }

    /// The next bytes of the file in progress: its checksum and size grow, the compressed bytes
    /// that come out go to the device. At most `size` bytes in all.
    pub fn write(&mut self, data: &[u8]) -> bool {
        if !self.open || self.error != ZipError::None {
            return false;
        }
        let n = i64::try_from(data.len()).unwrap_or(i64::MAX);
        let Some(entry) = self.entry.as_mut() else {
            return false;
        };
        if entry.written + n > entry.size {
            return self.fail(ZipError::Misuse);
        }
        if data.is_empty() {
            return true;
        }
        entry.crc.update(data);
        entry.written += n;
        if !entry.deflate {
            entry.compressed += n;
            return self.put(data);
        }
        self.deflate(data, FlushCompress::None)
    }

    /// Finish the file in progress: the compressor flushed, the entry recorded. All `size`
    /// bytes must have been written.
    pub fn end_file(&mut self) -> bool {
        if !self.open || self.error != ZipError::None {
            return false;
        }
        let Some(entry) = self.entry.as_ref() else {
            return false;
        };
        if entry.written != entry.size {
            return self.fail(ZipError::Misuse);
        }
        if entry.deflate {
            if !self.deflate(&[], FlushCompress::Finish) {
                return false;
            }
            if let Some(entry) = self.entry.as_mut() {
                entry.compressor = None;
            }
            // (A compressed size above 4 GiB has its ZIP64 record from the start: see begin().)
            let too_big = self
                .entry
                .as_ref()
                .is_some_and(|e| !e.zip64 && e.compressed as u64 > MAX32);
            if too_big {
                return self.fail(ZipError::TooLarge);
            }
        }
        let (size, header_offset) = self
            .entry
            .as_ref()
            .map_or((0, 0), |e| (e.size, e.header_offset));
        if size > 0 {
            let header = self.local_header(true);
            if !self.put_at(header_offset, &header) {
                return false;
            }
        }
        self.record_entry();
        self.open = false;
        self.entry = None;
        true
    }

    /// Give the file in progress up: the next entry starts where it began and overwrites what it
    /// wrote (a device that is not shortened afterwards keeps those bytes behind the end).
    pub fn abandon_file(&mut self) {
        if !self.open {
            return;
        }
        if let Some(entry) = self.entry.as_ref() {
            self.offset = entry.header_offset;
        }
        self.open = false;
        self.entry = None;
    }

    fn record_entry(&mut self) {
        let Some(e) = self.entry.as_ref() else {
            return;
        };
        let big_offset = e.header_offset as u64 >= MAX32;
        let mut extra = Vec::new();
        if e.zip64 || big_offset {
            let mut fields = Vec::new();
            if e.zip64 {
                put64(&mut fields, e.size as u64);
                put64(&mut fields, e.compressed as u64);
            }
            if big_offset {
                put64(&mut fields, e.header_offset as u64);
            }
            put16(&mut extra, ZIP64_EXTRA_ID);
            put16(&mut extra, fields.len() as u16);
            extra.extend_from_slice(&fields);
        }
        let d = &mut self.directory;
        put32(d, CENTRAL_HEADER_SIGNATURE);
        put16(d, VERSION_MADE_BY);
        put16(
            d,
            if e.zip64 || big_offset {
                VERSION_NEEDED_ZIP64
            } else {
                VERSION_NEEDED
            },
        );
        put16(d, UTF8_NAMES_FLAG);
        put16(d, if e.deflate { DEFLATED } else { 0 });
        put16(d, e.time);
        put16(d, e.date);
        put32(d, e.crc.sum());
        put32(
            d,
            if e.zip64 {
                MAX32 as u32
            } else {
                e.compressed as u32
            },
        );
        put32(d, if e.zip64 { MAX32 as u32 } else { e.size as u32 });
        put16(d, e.name.len() as u16);
        put16(d, extra.len() as u16);
        put16(d, 0); // no comment
        put16(d, 0); // the disk
        put16(d, 0); // internal attributes
        put32(d, if e.folder { DOS_FOLDER_ATTRIBUTE } else { 0 });
        put32(
            d,
            if big_offset {
                MAX32 as u32
            } else {
                e.header_offset as u32
            },
        );
        d.extend_from_slice(&e.name);
        d.extend_from_slice(&extra);
        self.entries += 1;
    }

    /// The central directory and the end record with `comment` (at most 65 535 bytes). The
    /// archive ends at [`Self::offset`]; a device that held more is to be shortened to it.
    pub fn finish(&mut self, comment: &[u8]) -> bool {
        if self.open
            || self.finished
            || self.error != ZipError::None
            || comment.len() as u64 > MAX16
        {
            return self.fail(ZipError::Misuse);
        }
        let directory_offset = self.offset;
        let directory = std::mem::take(&mut self.directory);
        let directory_size = directory.len() as i64;
        if !self.put(&directory) {
            return false;
        }
        let zip64 = self.options.force_zip64
            || self.entries as u64 >= MAX16
            || directory_offset as u64 >= MAX32
            || directory_size as u64 >= MAX32;
        if zip64 {
            let record_offset = self.offset;
            let mut record = Vec::new();
            put32(&mut record, ZIP64_END_SIGNATURE);
            put64(&mut record, 44); // the rest of this record
            put16(&mut record, VERSION_MADE_BY);
            put16(&mut record, VERSION_NEEDED_ZIP64);
            put32(&mut record, 0);
            put32(&mut record, 0);
            put64(&mut record, self.entries as u64);
            put64(&mut record, self.entries as u64);
            put64(&mut record, directory_size as u64);
            put64(&mut record, directory_offset as u64);
            put32(&mut record, ZIP64_LOCATOR_SIGNATURE);
            put32(&mut record, 0);
            put64(&mut record, record_offset as u64);
            put32(&mut record, 1);
            if !self.put(&record) {
                return false;
            }
        }
        let mut end = Vec::new();
        put32(&mut end, END_SIGNATURE);
        put16(&mut end, 0);
        put16(&mut end, 0);
        put16(
            &mut end,
            if zip64 {
                MAX16 as u16
            } else {
                self.entries as u16
            },
        );
        put16(
            &mut end,
            if zip64 {
                MAX16 as u16
            } else {
                self.entries as u16
            },
        );
        put32(
            &mut end,
            if zip64 {
                MAX32 as u32
            } else {
                directory_size as u32
            },
        );
        put32(
            &mut end,
            if zip64 {
                MAX32 as u32
            } else {
                directory_offset as u32
            },
        );
        put16(&mut end, comment.len() as u16);
        end.extend_from_slice(comment);
        if !self.put(&end) {
            return false;
        }
        self.finished = true;
        true
    }
}
