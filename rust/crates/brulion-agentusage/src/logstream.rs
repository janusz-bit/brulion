//! `logstream_p.h`, `logstream.cpp`: `LogStream` — the text of one session log, read in pieces:
//! the file itself, or — a Codex rollout Codex compressed ("rollout-….jsonl.zst": zstd frames,
//! Codex's codex-rs/rollout/src/compression.rs) — what its frames hold, decompressed while it is
//! read (never the whole file in memory).
//!
//! ```text
//! let mut text = LogStream::new(path, compressed, MAX_UNPACKED_BYTES);
//! if !text.open() { … }                 // not readable now
//! let head = text.read(4096);           // at most that much, less only at the end
//! text.skip_to(offset);                 // a plain file seeks; frames are decoded and dropped
//! while !(piece = text.read(chunk)).is_empty() { … }
//! if text.failed() { … }                // the rest could not be read
//! ```
//!
//! Bounded for files from anywhere: a frame's window at most 2^[`MAX_WINDOW_LOG`] bytes (Codex
//! writes level 3: 2^21 at most), at most `max_bytes` of a compressed file's text (more is a
//! "zip bomb": the text ends there), a broken or cut frame, one that asks for a larger window or
//! anything that is no zstd ends the text with [`LogStream::failed`] set — what came before it
//! stays read.
//!
//! The decoder is `ruzstd` (pure Rust) where the C++ has the vendored libzstd. Differences: a
//! frame's checksum is not verified; the text of a frame broken in the middle is released up to
//! what the decoder lets go of (all but its last window), where libzstd gives all the blocks
//! decoded before the broken one.

use std::fs::File;
use std::io::{BufReader, Chain, Cursor, Read, Seek, SeekFrom};

use ruzstd::decoding::{FrameDecoder, StreamingDecoder};

/// The largest window a frame may ask for (2^24 bytes = 16 MiB of the decoder's memory).
pub const MAX_WINDOW_LOG: u32 = 24;

/// zstd's frame magic number, and the range of skippable frames' ones.
const MAGIC: u32 = 0xFD2F_B528;
const SKIPPABLE: std::ops::RangeInclusive<u32> = 0x184D_2A50..=0x184D_2A5F;
/// The compressed bytes read from the file at a time (libzstd's `ZSTD_DStreamInSize`).
const IN_SIZE: usize = 128 * 1024;

type Frame = StreamingDecoder<Chain<Cursor<Vec<u8>>, BufReader<File>>, FrameDecoder>;

enum Frames {
    /// Between two frames.
    Boundary(BufReader<File>),
    Inside(Box<Frame>),
    /// A frame broke: what the decoder can still let go of.
    Broken(Box<Frame>),
    Done,
}

enum Source {
    Closed,
    Plain(File),
    Compressed(Frames),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    More,
    End,
    Failed,
}

enum Begin {
    /// The file ended where a frame would begin.
    End,
    Failed,
    /// The header's bytes, read already.
    Header(Vec<u8>),
}

/// The text of one session log, read in pieces.
pub struct LogStream {
    path: String,
    compressed: bool,
    max_bytes: u64,
    position: u64,
    failed: bool,
    ended: bool,
    /// A frame (or a skippable one) has ended: the file's end after it is the text's end; a file
    /// with no frame at all is no zstd.
    frames_done: bool,
    source: Source,
}

impl std::fmt::Debug for LogStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogStream")
            .field("path", &self.path)
            .field("compressed", &self.compressed)
            .field("position", &self.position)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

/// Reads until `buf` is full or the source has no more; how many bytes came.
fn read_up_to(reader: &mut impl Read, buf: &mut [u8]) -> usize {
    let mut got = 0;
    while got < buf.len() {
        match reader.read(&mut buf[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    got
}

/// The next frame's header (skippable frames passed over); a frame asking for a window beyond
/// [`MAX_WINDOW_LOG`] is refused here, before anything of it is decoded.
fn begin_frame(reader: &mut BufReader<File>, passed: &mut bool) -> Begin {
    loop {
        let mut magic = [0u8; 4];
        let got = read_up_to(reader, &mut magic);
        if got == 0 {
            return Begin::End;
        }
        if got < 4 {
            return Begin::Failed;
        }
        let number = u32::from_le_bytes(magic);
        if SKIPPABLE.contains(&number) {
            let mut size = [0u8; 4];
            if read_up_to(reader, &mut size) < 4 {
                return Begin::Failed;
            }
            let length = u64::from(u32::from_le_bytes(size));
            match std::io::copy(&mut reader.by_ref().take(length), &mut std::io::sink()) {
                Ok(copied) if copied == length => {
                    *passed = true;
                    continue;
                }
                _ => return Begin::Failed,
            }
        }
        if number != MAGIC {
            return Begin::Failed;
        }
        let mut header = magic.to_vec();
        let mut descriptor = [0u8; 1];
        if read_up_to(reader, &mut descriptor) < 1 {
            return Begin::Failed;
        }
        let d = descriptor[0];
        // (The reserved bit must be zero: the pure decoder does not check it.)
        if d & 0x08 != 0 {
            return Begin::Failed;
        }
        header.push(d);
        let single = d & 0x20 != 0;
        let dictionary = [0usize, 1, 2, 4][usize::from(d & 3)];
        let content = match d >> 6 {
            0 => usize::from(single),
            1 => 2,
            2 => 4,
            _ => 8,
        };
        let window_byte = usize::from(!single);
        let mut rest = vec![0u8; window_byte + dictionary + content];
        if read_up_to(reader, &mut rest) < rest.len() {
            return Begin::Failed;
        }
        let window = if single {
            let size = &rest[dictionary..];
            let mut value = size
                .iter()
                .rev()
                .fold(0u64, |acc, &byte| (acc << 8) | u64::from(byte));
            if size.len() == 2 {
                value += 256;
            }
            value
        } else {
            let descriptor = rest[0];
            let base = 1u64 << (10 + u32::from(descriptor >> 3));
            base + base / 8 * u64::from(descriptor & 7)
        };
        if window > 1u64 << MAX_WINDOW_LOG {
            return Begin::Failed;
        }
        header.extend_from_slice(&rest);
        return Begin::Header(header);
    }
}

impl LogStream {
    pub fn new(path: &str, compressed: bool, max_bytes: i64) -> Self {
        Self {
            path: path.to_owned(),
            compressed,
            max_bytes: u64::try_from(max_bytes).unwrap_or(0),
            position: 0,
            failed: false,
            ended: false,
            frames_done: false,
            source: Source::Closed,
        }
    }

    /// False when the file cannot be opened.
    pub fn open(&mut self) -> bool {
        let Ok(file) = File::open(&self.path) else {
            return false;
        };
        if file.metadata().is_ok_and(|m| m.is_dir()) {
            return false;
        }
        self.source = if self.compressed {
            Source::Compressed(Frames::Boundary(BufReader::with_capacity(IN_SIZE, file)))
        } else {
            Source::Plain(file)
        };
        true
    }

    /// Where the text stands: the bytes read or skipped so far.
    pub fn position(&self) -> u64 {
        self.position
    }

    /// The text ended early: a broken, cut or too large frame, or no zstd at all.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Up to `max` bytes of the text from where it stands — fewer only at its end; empty there
    /// (and after it ended early: [`Self::failed`]).
    pub fn read(&mut self, max: usize) -> Vec<u8> {
        if max == 0 || self.ended || matches!(self.source, Source::Closed) {
            return Vec::new();
        }
        let out = if self.compressed {
            self.read_frames(max)
        } else if let Source::Plain(file) = &mut self.source {
            let mut out = Vec::new();
            // (A read error ends the text there, as a short read does.)
            let _ = file.by_ref().take(max as u64).read_to_end(&mut out);
            out
        } else {
            Vec::new()
        };
        self.position += out.len() as u64;
        out
    }

    /// On to `position` bytes from the text's start (never back); false when the text ends
    /// before.
    pub fn skip_to(&mut self, position: u64) -> bool {
        if position < self.position || matches!(self.source, Source::Closed) {
            return false;
        }
        if let Source::Plain(file) = &mut self.source {
            let size = file.metadata().map_or(0, |m| m.len());
            if position > size || file.seek(SeekFrom::Start(position)).is_err() {
                return false;
            }
            self.position = position;
            return true;
        }
        const PIECE: u64 = 256 * 1024;
        while self.position < position {
            let piece = (position - self.position).min(PIECE) as usize;
            if self.read(piece).is_empty() {
                return false;
            }
        }
        true
    }

    fn read_frames(&mut self, max: usize) -> Vec<u8> {
        // (One byte more than the text may still hold shows that it holds more: a "zip bomb".)
        let room = self.max_bytes.saturating_sub(self.position);
        let want = (max as u64).min(room.saturating_add(1)) as usize;
        let mut out = vec![0u8; want];
        let mut filled = 0;
        let mut step = Step::More;
        while filled < want && step == Step::More {
            let (n, next) = self.step(&mut out[filled..]);
            filled += n;
            step = next;
        }
        out.truncate(filled);
        self.failed = step == Step::Failed || out.len() as u64 > room;
        self.ended = self.failed || step == Step::End;
        out.truncate((out.len() as u64).min(room) as usize);
        out
    }

    /// One step of decoding into `buf`: how much came, and whether it goes on.
    fn step(&mut self, buf: &mut [u8]) -> (usize, Step) {
        let Source::Compressed(frames) = &mut self.source else {
            return (0, Step::End);
        };
        loop {
            match std::mem::replace(frames, Frames::Done) {
                Frames::Done => return (0, Step::End),
                Frames::Boundary(mut reader) => {
                    match begin_frame(&mut reader, &mut self.frames_done) {
                        Begin::End if self.frames_done => return (0, Step::End),
                        Begin::End => return (0, Step::Failed),
                        Begin::Failed => return (0, Step::Failed),
                        Begin::Header(header) => {
                            match StreamingDecoder::new(Cursor::new(header).chain(reader)) {
                                Ok(decoder) => *frames = Frames::Inside(Box::new(decoder)),
                                Err(_) => return (0, Step::Failed),
                            }
                        }
                    }
                }
                Frames::Inside(mut decoder) => match decoder.read(buf) {
                    Ok(0) => {
                        // The frame's end: on to the next one.
                        let (_, reader) = (*decoder).into_inner().into_inner();
                        self.frames_done = true;
                        *frames = Frames::Boundary(reader);
                    }
                    Ok(n) => {
                        *frames = Frames::Inside(decoder);
                        return (n, Step::More);
                    }
                    Err(_) => *frames = Frames::Broken(decoder),
                },
                Frames::Broken(mut decoder) => match decoder.decoder.read(buf) {
                    Ok(n) if n > 0 => {
                        *frames = Frames::Broken(decoder);
                        return (n, Step::More);
                    }
                    _ => return (0, Step::Failed),
                },
            }
        }
    }
}
