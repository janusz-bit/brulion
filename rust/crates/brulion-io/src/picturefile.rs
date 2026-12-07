//! What a PNG's or a JPEG's headers say, read without decoding it (`picturefile_p.h`,
//! `picturefile.cpp`): the paper documents' pictures when no preparer is set are embedded as they
//! are.

/// What the headers of a picture say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureFileInfo {
    /// "png" | "jpeg".
    pub format: &'static str,
    /// As stored (before the orientation turns it): width and height.
    pub pixels: (i64, i64),
    /// EXIF's (1–8; a PNG's: 1).
    pub orientation: i32,
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn be16(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

fn read_png(b: &[u8]) -> Option<PictureFileInfo> {
    // The signature, then the IHDR chunk first: its width and height.
    if b.len() < 24 || &b[12..16] != b"IHDR" {
        return None;
    }
    let width = be32(b, 16);
    let height = be32(b, 20);
    if width == 0 || height == 0 || width > 0x7fff_ffff || height > 0x7fff_ffff {
        return None;
    }
    Some(PictureFileInfo {
        format: "png",
        pixels: (i64::from(width), i64::from(height)),
        orientation: 1,
    })
}

/// TIFF data's numbers in its byte order ("II": little-endian, "MM": big).
struct Tiff<'a> {
    bytes: &'a [u8],
    little: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> u16 {
        if self.little {
            u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]])
        } else {
            be16(self.bytes, at)
        }
    }

    fn u32(&self, at: usize) -> u32 {
        if self.little {
            u32::from(self.u16(at)) | (u32::from(self.u16(at + 2)) << 16)
        } else {
            be32(self.bytes, at)
        }
    }
}

/// The Orientation tag (0x0112) among the IFD at `ifd`; 1 when it has none or is cut short.
fn orientation_in(t: &Tiff, ifd: u32) -> i32 {
    let ifd = ifd as usize;
    if ifd + 2 > t.bytes.len() {
        return 1;
    }
    let count = usize::from(t.u16(ifd));
    for i in 0..count {
        let entry = ifd + 2 + i * 12;
        if entry + 12 > t.bytes.len() {
            return 1;
        }
        if t.u16(entry) == 0x0112 {
            let value = i32::from(t.u16(entry + 8)); // (a SHORT: in the value field's first two bytes)
            return if (1..=8).contains(&value) { value } else { 1 };
        }
    }
    1
}

/// The Orientation of IFD0 of an APP1 segment's TIFF data (after "Exif\0\0"); 1 when it has none
/// or cannot be read.
fn exif_orientation(tiff: &[u8]) -> i32 {
    let order = &tiff[..tiff.len().min(2)];
    if tiff.len() < 8 || (order != b"II" && order != b"MM") {
        return 1;
    }
    let t = Tiff {
        bytes: tiff,
        little: order == b"II",
    };
    orientation_in(&t, t.u32(4))
}

/// A JPEG segment: its marker, its data (after the length) and where the next one starts.
struct Segment<'a> {
    marker: u8,
    data: &'a [u8],
    next: usize,
}

/// Past the fill bytes (FF FF…) before a marker.
fn skip_fill(b: &[u8], mut at: usize) -> usize {
    while at + 1 < b.len() && b[at] == 0xff && b[at + 1] == 0xff {
        at += 1;
    }
    at
}

/// The segment at `at` (fill bytes before it skipped); `None` at the scan, the end or bytes cut
/// short — a frame header comes before the scan.
fn segment_at(b: &[u8], at: usize) -> Option<Segment<'_>> {
    let at = skip_fill(b, at);
    if at + 4 > b.len() || b[at] != 0xff {
        return None;
    }
    let marker = b[at + 1];
    let length = usize::from(be16(b, at + 2));
    if marker == 0xd9 || marker == 0xda || length < 2 || at + 2 + length > b.len() {
        return None;
    }
    Some(Segment {
        marker,
        data: &b[at + 4..at + 2 + length],
        next: at + 2 + length,
    })
}

/// A frame header: SOF0–SOF15 but DHT (C4), JPG (C8) and DAC (CC).
fn is_frame(marker: u8) -> bool {
    (0xc0..=0xcf).contains(&marker) && marker != 0xc4 && marker != 0xc8 && marker != 0xcc
}

fn read_jpeg(b: &[u8]) -> Option<PictureFileInfo> {
    let mut orientation = 1;
    let mut segment = segment_at(b, 2);
    while let Some(s) = segment {
        if s.marker == 0xe1 && s.data.starts_with(b"Exif\0\0") {
            orientation = exif_orientation(&s.data[6..]);
        }
        if is_frame(s.marker) {
            // Its precision, then its height and width.
            if s.data.len() < 5 {
                return None;
            }
            let width = i64::from(be16(s.data, 3));
            let height = i64::from(be16(s.data, 1));
            if width <= 0 || height <= 0 {
                return None;
            }
            return Some(PictureFileInfo {
                format: "jpeg",
                pixels: (width, height),
                orientation,
            });
        }
        segment = segment_at(b, s.next);
    }
    None
}

/// A PNG (its IHDR) or a JPEG (its first frame header; an APP1 Exif's Orientation) of a size above
/// zero; `None` for anything else or headers cut short. Bounded by the bytes given.
pub fn read_picture_file_info(bytes: &[u8]) -> Option<PictureFileInfo> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return read_png(bytes);
    }
    if bytes.starts_with(b"\xff\xd8") {
        return read_jpeg(bytes);
    }
    None
}

/// How EXIF's orientation shows the stored picture, as DrawingML turns a shape: mirrored
/// left-right first (`flip`), then turned clockwise by `degrees` (0, 90, 180, 270).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PictureTurn {
    pub degrees: i32,
    pub flip: bool,
}

impl PictureTurn {
    pub fn sideways(&self) -> bool {
        self.degrees == 90 || self.degrees == 270
    }
}

pub fn picture_turn(orientation: i32) -> PictureTurn {
    let (degrees, flip) = match orientation {
        2 => (0, true),
        3 => (180, false),
        4 => (180, true),
        5 => (270, true),
        6 => (90, false),
        7 => (90, true),
        8 => (270, false),
        _ => (0, false),
    };
    PictureTurn { degrees, flip }
}
