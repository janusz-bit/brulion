//! Native messaging frames (`nativemessaging.h`, docs/CLIPPER.md "The host"): how a browser and
//! its native messaging host talk over the host's standard input and output — each message is
//! UTF-8 JSON preceded by its length in bytes as a 32-bit unsigned integer in the machine's byte
//! order (Chrome, Chromium, Brave, Edge and Firefox alike). Pure: no I/O here.

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

/// The largest message the host reads (its JSON's bytes): a whole page's HTML with a screenshot
/// of the visible part. Chrome sends at most 64 MiB to a host, too.
pub const MAX_INCOMING_BYTES: u32 = 64 * 1024 * 1024;
/// The largest message a host may send: browsers drop a host that sends more than 1 MiB.
pub const MAX_OUTGOING_BYTES: usize = 1024 * 1024;

const HEADER_BYTES: usize = 4;

/// What is wrong with a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    None,
    /// The length is over the limit: the stream cannot go on (the bytes are never read).
    TooLarge,
    /// The input ended inside a frame.
    Truncated,
    /// The frame's bytes are no JSON (also invalid UTF-8, an empty frame).
    InvalidJson,
    /// JSON, but not an object.
    NotObject,
}

/// A stable snake_case name of `error` ("too_large", "invalid_json", …) for error replies.
pub fn frame_error_code(error: FrameError) -> &'static str {
    match error {
        FrameError::None => "none",
        FrameError::TooLarge => "too_large",
        FrameError::Truncated => "truncated",
        FrameError::InvalidJson => "invalid_json",
        FrameError::NotObject => "not_object",
    }
}

/// The length a frame header announces (the first 4 bytes of `header`, machine order); 0 for a
/// shorter one.
pub fn frame_length(header: &[u8]) -> u32 {
    match header.first_chunk::<HEADER_BYTES>() {
        Some(bytes) => u32::from_ne_bytes(*bytes),
        None => 0,
    }
}

/// One message read from the stream.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// Empty unless `error` is [`FrameError::None`].
    pub message: Object,
    /// `InvalidJson` / `NotObject`: this frame only; `TooLarge`: the end.
    pub error: FrameError,
    /// The length the frame announced.
    pub length: u32,
}

/// Messages from a byte stream that arrives in pieces of any size.
#[derive(Debug, Clone)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
    offset: usize,
    max: u32,
    broken: bool,
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self::new(MAX_INCOMING_BYTES)
    }
}

impl FrameDecoder {
    pub fn new(max_bytes: u32) -> Self {
        FrameDecoder {
            buffer: Vec::new(),
            offset: 0,
            max: max_bytes,
            broken: false,
        }
    }

    /// Append bytes as they arrive (nothing is kept once [`Self::broken`]).
    pub fn feed(&mut self, bytes: &[u8]) {
        if self.broken || bytes.is_empty() {
            return;
        }
        // Drop what next() has taken before growing the buffer: a long session keeps one frame
        // at most.
        if self.offset > 0 && self.offset == self.buffer.len() {
            self.buffer.clear();
            self.offset = 0;
        } else if self.offset > 64 * 1024 && self.offset * 2 > self.buffer.len() {
            self.buffer.drain(..self.offset);
            self.offset = 0;
        }
        self.buffer.extend_from_slice(bytes);
    }

    /// The next frame complete in what was fed, or `None` when more bytes are needed. After a
    /// `TooLarge` frame there is none ([`Self::broken`]).
    pub fn next_frame(&mut self) -> Option<Frame> {
        if self.broken || self.buffered() < HEADER_BYTES {
            return None;
        }
        let length = frame_length(&self.buffer[self.offset..]);
        let mut frame = Frame {
            message: Object::new(),
            error: FrameError::None,
            length,
        };
        if length > self.max {
            // Never wait for (or allocate) what the length announces: it may be anything, e.g.
            // the first four letters of text typed at a terminal.
            self.broken = true;
            self.buffer = Vec::new();
            self.offset = 0;
            frame.error = FrameError::TooLarge;
            return Some(frame);
        }
        let length = length as usize;
        if self.buffered() - HEADER_BYTES < length {
            return None;
        }
        let start = self.offset + HEADER_BYTES;
        let parsed = parse(&self.buffer[start..start + length]);
        self.offset = start + length;
        match parsed {
            Ok(Value::Object(object)) => frame.message = object,
            Ok(_) => frame.error = FrameError::NotObject,
            Err(_) => frame.error = FrameError::InvalidJson,
        }
        Some(frame)
    }

    /// A frame announced more than the limit: nothing more can be read from this stream.
    pub fn broken(&self) -> bool {
        self.broken
    }

    /// The input ended: `Truncated` when a frame (or its length) was started and not finished.
    pub fn finish(&self) -> FrameError {
        if !self.broken && self.buffered() > 0 {
            FrameError::Truncated
        } else {
            FrameError::None
        }
    }

    /// Bytes fed and not yet taken by [`Self::next_frame`].
    pub fn buffered(&self) -> usize {
        self.buffer.len() - self.offset
    }
}

impl Iterator for FrameDecoder {
    type Item = Frame;

    fn next(&mut self) -> Option<Frame> {
        self.next_frame()
    }
}

/// The bytes of one frame: the length (4 bytes, the machine's byte order) and the compact JSON.
/// Empty when the JSON would be longer than `max_bytes` (send a smaller answer instead).
pub fn encode_frame(message: &Object, max_bytes: usize) -> Vec<u8> {
    let json = to_json(&Value::Object(message.clone()), JsonFormat::Compact);
    if json.len() > max_bytes || u32::try_from(json.len()).is_err() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(HEADER_BYTES + json.len());
    out.extend_from_slice(&(json.len() as u32).to_ne_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}
