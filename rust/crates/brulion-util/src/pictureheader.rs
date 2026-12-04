//! What a picture's first bytes say of it (`util/pictureheader.h`): its format, size and EXIF
//! orientation, read as Qt's own readers read them (`QImageReader::size()`, `transformation()`)
//! without decoding it — the editor sizes its pictures without an image codec (docs/ATRAMENT.md,
//! E5's cut 3, step 1).
//!
//! Pure: the caller hands over the bytes (R7). A JPEG's frame is looked for in the first
//! [`MAX_PICTURE_HEADER_BYTES`]; the other formats need their first 32 bytes.

/// A picture's format, as its signature says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PictureFormat {
    #[default]
    Unknown,
    Png,
    Jpeg,
    Gif,
    Bmp,
    Webp,
}

/// What [`read_picture_header`] read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PictureHeader {
    pub format: PictureFormat,
    /// As stored (0: unknown; at most `i32::MAX`, as Qt's sizes).
    pub width: u32,
    pub height: u32,
    /// EXIF's 1–8 (a JPEG's; 1: as stored).
    pub orientation: u8,
}

impl Default for PictureHeader {
    fn default() -> Self {
        PictureHeader {
            format: PictureFormat::Unknown,
            width: 0,
            height: 0,
            orientation: 1,
        }
    }
}

impl PictureHeader {
    pub fn is_valid(&self) -> bool {
        self.format != PictureFormat::Unknown && self.width > 0 && self.height > 0
    }

    /// A quarter turn (orientations 5–8): the picture is shown with its sides swapped.
    pub fn turns_sideways(&self) -> bool {
        (5..=8).contains(&self.orientation)
    }

    pub fn shown_width(&self) -> u32 {
        if self.turns_sideways() {
            self.height
        } else {
            self.width
        }
    }

    pub fn shown_height(&self) -> u32 {
        if self.turns_sideways() {
            self.width
        } else {
            self.height
        }
    }
}

/// How far into a JPEG its frame is looked for (its EXIF, colour profile and thumbnails come
/// first: a few hundred KB at most from cameras and phones).
pub const MAX_PICTURE_HEADER_BYTES: usize = 1024 * 1024;

fn be16(p: &[u8]) -> u32 {
    (u32::from(p[0]) << 8) | u32::from(p[1])
}

fn be32(p: &[u8]) -> u32 {
    (be16(p) << 16) | be16(&p[2..])
}

fn le16(p: &[u8]) -> u32 {
    (u32::from(p[1]) << 8) | u32::from(p[0])
}

fn le24(p: &[u8]) -> u32 {
    le16(p) | (u32::from(p[2]) << 16)
}

fn le32(p: &[u8]) -> u32 {
    le16(p) | (le16(&p[2..]) << 16)
}

/// A picture's side as read: within `i32` and not zero, else 0.
fn side(v: u64) -> u32 {
    if v > 0 && v <= 0x7fff_ffff {
        v as u32
    } else {
        0
    }
}

fn header(format: PictureFormat, width: u32, height: u32, orientation: u8) -> PictureHeader {
    PictureHeader {
        format,
        width,
        height,
        orientation,
    }
}

fn png(head: &[u8]) -> PictureHeader {
    // The signature, then the IHDR chunk: its length (13), "IHDR", width, height.
    if head.len() < 24 || &head[12..16] != b"IHDR" {
        return PictureHeader::default();
    }
    header(
        PictureFormat::Png,
        side(be32(&head[16..]).into()),
        side(be32(&head[20..]).into()),
        1,
    )
}

fn gif(head: &[u8]) -> PictureHeader {
    if head.len() < 10 {
        return PictureHeader::default();
    }
    header(
        PictureFormat::Gif,
        side(le16(&head[6..]).into()),
        side(le16(&head[8..]).into()),
        1,
    )
}

fn bmp(head: &[u8]) -> PictureHeader {
    // BITMAPFILEHEADER (14 bytes), then a DIB header that starts with its own size: the OS/2 core
    // header's 16-bit sides, the others' 32-bit (a negative height: rows from the top).
    if head.len() < 26 {
        return PictureHeader::default();
    }
    let dib = &head[14..];
    let size = le32(dib);
    if size == 12 {
        return header(
            PictureFormat::Bmp,
            side(le16(&dib[4..]).into()),
            side(le16(&dib[6..]).into()),
            1,
        );
    }
    if size < 40 {
        return PictureHeader::default();
    }
    let width = i64::from(le32(&dib[4..]) as i32);
    let height = i64::from(le32(&dib[8..]) as i32);
    let width = if width > 0 {
        side(width.unsigned_abs())
    } else {
        0
    };
    header(PictureFormat::Bmp, width, side(height.unsigned_abs()), 1)
}

fn webp(head: &[u8]) -> PictureHeader {
    // RIFF, the size, "WEBP", the first chunk's fourcc and size, its data.
    if head.len() < 30 {
        return PictureHeader::default();
    }
    let d = &head[20..];
    match &head[12..16] {
        b"VP8 " => {
            // A key frame: its 3-byte tag, the start code 9d 01 2a, 14-bit sides (2 bits of scale).
            if d[3..6] != [0x9d, 0x01, 0x2a] {
                return PictureHeader::default();
            }
            header(
                PictureFormat::Webp,
                side((le16(&d[6..]) & 0x3fff).into()),
                side((le16(&d[8..]) & 0x3fff).into()),
                1,
            )
        }
        b"VP8L" => {
            // The signature 0x2f, then width − 1 and height − 1 in 14 bits each.
            if d[0] != 0x2f {
                return PictureHeader::default();
            }
            let bits = le32(&d[1..]);
            header(
                PictureFormat::Webp,
                side(u64::from(bits & 0x3fff) + 1),
                side(u64::from((bits >> 14) & 0x3fff) + 1),
                1,
            )
        }
        // Flags (4 bytes), then the canvas's width − 1 and height − 1 in 24 bits.
        b"VP8X" => header(
            PictureFormat::Webp,
            side(u64::from(le24(&d[4..])) + 1),
            side(u64::from(le24(&d[7..])) + 1),
            1,
        ),
        _ => PictureHeader::default(),
    }
}

const EXIF: &[u8] = b"Exif\0\0";

/// EXIF's orientation in an APP1 segment's payload ("Exif\0\0" and a TIFF structure), as Qt's JPEG
/// reader takes it: IFD0's tag 0x0112; 1 when there is none or it is not 1–8.
fn exif_orientation(app1: &[u8]) -> u8 {
    if !app1.starts_with(EXIF) || app1.len() < EXIF.len() + 8 {
        return 1;
    }
    let tiff = &app1[EXIF.len()..];
    let little = tiff.starts_with(b"II");
    if !little && !tiff.starts_with(b"MM") {
        return 1;
    }
    let u16_at = |at: usize| {
        if little {
            le16(&tiff[at..])
        } else {
            be16(&tiff[at..])
        }
    };
    let u32_at = |at: usize| {
        if little {
            le32(&tiff[at..])
        } else {
            be32(&tiff[at..])
        }
    };
    if u16_at(2) != 42 {
        return 1;
    }
    let ifd = u32_at(4) as usize;
    if ifd < 8 || ifd + 2 > tiff.len() {
        return 1;
    }
    for k in 0..u16_at(ifd) as usize {
        let entry = ifd + 2 + k * 12;
        if entry + 12 > tiff.len() {
            return 1;
        }
        if u16_at(entry) == 0x0112 {
            let value = u16_at(entry + 8); // a SHORT, at the value field's start
            return if (1..=8).contains(&value) {
                value as u8
            } else {
                1
            };
        }
    }
    1
}

/// The JPEG's segments from after its SOI, up to the frame (SOF0–15 but DHT, JPG and DAC).
fn jpeg(bytes: &[u8]) -> PictureHeader {
    let mut orientation = 1;
    let mut exif_seen = false;
    let mut pos = 2;
    let byte = |pos: &mut usize| {
        let b = bytes.get(*pos).copied();
        *pos += 1;
        b
    };
    while pos < MAX_PICTURE_HEADER_BYTES {
        // A marker: 0xFF (fill bytes of 0xFF may repeat) and its code.
        if byte(&mut pos) != Some(0xff) {
            return PictureHeader::default();
        }
        let mut code = 0xff;
        while code == 0xff {
            let Some(b) = byte(&mut pos) else {
                return PictureHeader::default();
            };
            code = b;
        }
        if code == 0xd8 || code == 0x01 || (0xd0..=0xd7).contains(&code) {
            continue; // no length
        }
        if code == 0xd9 || code == 0xda {
            return PictureHeader::default(); // the end or the scan before any frame
        }
        let Some(length) = bytes.get(pos..pos + 2) else {
            return PictureHeader::default();
        };
        pos += 2;
        let length = be16(length) as usize;
        if length < 2 {
            return PictureHeader::default();
        }
        let payload = length - 2;
        let frame = (0xc0..=0xcf).contains(&code) && code != 0xc4 && code != 0xc8 && code != 0xcc;
        if frame {
            let Some(sof) = bytes.get(pos..pos + 5) else {
                return PictureHeader::default();
            };
            return header(
                PictureFormat::Jpeg,
                side(be16(&sof[3..]).into()),
                side(be16(&sof[1..]).into()),
                orientation,
            );
        }
        let Some(segment) = bytes.get(pos..pos + payload) else {
            return PictureHeader::default();
        };
        pos += payload;
        if code == 0xe1 && !exif_seen && segment.starts_with(EXIF) {
            exif_seen = true;
            orientation = exif_orientation(segment);
        }
    }
    PictureHeader::default()
}

/// The header of the picture `bytes` start with: PNG (IHDR), JPEG (the frame's SOF; the
/// orientation of its first EXIF segment before it), GIF (the logical screen), BMP (any DIB
/// header; a top-down one's height made positive), WebP (VP8, VP8L, VP8X). Invalid for any other
/// format, a broken or truncated header, or a JPEG whose frame lies beyond
/// [`MAX_PICTURE_HEADER_BYTES`].
pub fn read_picture_header(bytes: &[u8]) -> PictureHeader {
    let head = &bytes[..bytes.len().min(32)];
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(head)
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        gif(head)
    } else if head.starts_with(b"BM") {
        bmp(head)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        webp(head)
    } else if head.starts_with(b"\xff\xd8") {
        jpeg(bytes)
    } else {
        PictureHeader::default()
    }
}
