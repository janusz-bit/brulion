//! Picture headers (`tests/core/util/tst_pictureheader.cpp`). The C++ test holds
//! `readPictureHeader` to QImageReader on pictures Qt writes; `tests/pictures/` holds such pictures
//! (written by Qt 6.12's writers, 2026-12-04; QImageReader said 37 × 19, 1 × 1, 6 × 3, 5 × 4 of
//! them, no transformation), and the EXIF segments are added here as there: Qt's reader turns a
//! JPEG with EXIF orientation n by `exif2Qt(n)`, so the header must say n.

use brulion_util::pictureheader::{
    MAX_PICTURE_HEADER_BYTES, PictureFormat, PictureHeader, read_picture_header,
};

fn picture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/pictures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// An APP1 segment of EXIF with IFD0's orientation (a SHORT), the TIFF structure in either byte
/// order, after `before` other entries of IFD0 (a camera's make and model come first).
fn exif_segment(orientation: u16, little_endian: bool, before: u16) -> Vec<u8> {
    let mut tiff = Vec::new();
    let u16_ = |tiff: &mut Vec<u8>, v: u16| {
        tiff.extend_from_slice(&if little_endian {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        })
    };
    let u32_ = |tiff: &mut Vec<u8>, v: u32| {
        tiff.extend_from_slice(&if little_endian {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        })
    };
    tiff.extend_from_slice(if little_endian { b"II" } else { b"MM" });
    u16_(&mut tiff, 42);
    u32_(&mut tiff, 8); // IFD0 right after the header
    u16_(&mut tiff, before + 1);
    for k in 0..before {
        // (tags below 0x0112: ImageDescription, Make — ASCII, empty)
        u16_(&mut tiff, 0x010e + k);
        u16_(&mut tiff, 2);
        u32_(&mut tiff, 1);
        u32_(&mut tiff, 0);
    }
    u16_(&mut tiff, 0x0112);
    u16_(&mut tiff, 3);
    u32_(&mut tiff, 1);
    u16_(&mut tiff, orientation);
    u16_(&mut tiff, 0);
    u32_(&mut tiff, 0); // no next IFD
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(&tiff);
    let length = (payload.len() + 2) as u16;
    let mut segment = vec![0xff, 0xe1];
    segment.extend_from_slice(&length.to_be_bytes());
    segment.extend_from_slice(&payload);
    segment
}

/// `bytes` with `segment` right after the JPEG's SOI.
fn with_segment(bytes: &[u8], at: usize, segment: &[u8]) -> Vec<u8> {
    let mut out = bytes[..at].to_vec();
    out.extend_from_slice(segment);
    out.extend_from_slice(&bytes[at..]);
    out
}

/// A JPEG of another orientation, as the C++ test makes one: an EXIF segment after its SOI
/// (little-endian for odd orientations).
fn oriented_jpeg(name: &str, orientation: u16) -> Vec<u8> {
    let bytes = picture(name);
    if orientation == 1 {
        bytes
    } else {
        with_segment(
            &bytes,
            2,
            &exif_segment(orientation, orientation % 2 == 1, 2),
        )
    }
}

/// The frame after a long comment (as Qt's writer writes a text: a COM segment after APP0) and
/// the EXIF segment.
fn long_jpeg() -> Vec<u8> {
    let bytes = picture("wide.jpg");
    assert_eq!(&bytes[2..4], &[0xff, 0xe0]); // APP0 (JFIF), 16 bytes
    let text = format!("Description: {}", "ż".repeat(30000));
    let mut com = vec![0xff, 0xfe];
    com.extend_from_slice(&((text.len() + 2) as u16).to_be_bytes());
    com.extend_from_slice(text.as_bytes());
    with_segment(
        &with_segment(&bytes, 20, &com),
        2,
        &exif_segment(6, false, 2),
    )
}

/// A 1 × 1 GIF89a (a white pixel), its logical screen `width` × `height`.
fn gif(width: u16, height: u16) -> Vec<u8> {
    let mut b = b"GIF89a".to_vec();
    b.extend_from_slice(&width.to_le_bytes());
    b.extend_from_slice(&height.to_le_bytes());
    b.extend_from_slice(&[0x80, 0, 0, 0xff, 0xff, 0xff, 0, 0, 0]); // global table of two colours
    b.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]); // the image: at 0,0, 1 × 1
    b.extend_from_slice(&[0x02, 0x02, 0x44, 0x01, 0x00, 0x3b]); // LZW data, the trailer
    b
}

/// A BMP's file header and a DIB header of `dib_size` bytes with these sides (no pixels).
fn bmp_header(dib_size: u32, width: i32, height: i32) -> Vec<u8> {
    let mut b = b"BM".to_vec();
    b.extend_from_slice(&[0; 12]);
    b.extend_from_slice(&dib_size.to_le_bytes());
    if dib_size == 12 {
        b.extend_from_slice(&(width as u16).to_le_bytes());
        b.extend_from_slice(&(height as u16).to_le_bytes());
    } else {
        b.extend_from_slice(&width.to_le_bytes());
        b.extend_from_slice(&height.to_le_bytes());
    }
    b.resize(
        b.len() + dib_size as usize - if dib_size == 12 { 8 } else { 12 } + 16,
        0,
    );
    b
}

fn sides(h: &PictureHeader) -> (u32, u32) {
    (h.width, h.height)
}

/// name, bytes, format, sides as stored, orientation
type Row = (String, Vec<u8>, PictureFormat, (u32, u32), u8);

#[test]
fn as_qt_reads_it() {
    let mut rows: Vec<Row> = vec![
        (
            "png".into(),
            picture("wide.png"),
            PictureFormat::Png,
            (37, 19),
            1,
        ),
        (
            "png 1 × 1".into(),
            picture("one.png"),
            PictureFormat::Png,
            (1, 1),
            1,
        ),
        (
            "bmp".into(),
            picture("wide.bmp"),
            PictureFormat::Bmp,
            (37, 19),
            1,
        ),
        (
            "jpeg after long segments".into(),
            long_jpeg(),
            PictureFormat::Jpeg,
            (37, 19),
            6,
        ),
        ("gif".into(), gif(1, 1), PictureFormat::Gif, (1, 1), 1),
        (
            "webp".into(),
            picture("wide.webp"),
            PictureFormat::Webp,
            (37, 19),
            1,
        ),
        (
            "webp with alpha".into(),
            picture("translucent.webp"),
            PictureFormat::Webp,
            (37, 19),
            1,
        ),
    ];
    for orientation in 1..=8u8 {
        let bytes = oriented_jpeg("wide.jpg", orientation.into());
        rows.push((
            format!("jpeg, orientation {orientation}"),
            bytes,
            PictureFormat::Jpeg,
            (37, 19),
            orientation,
        ));
    }
    for (name, bytes, format, size, orientation) in rows {
        let mine = read_picture_header(&bytes);
        assert!(mine.is_valid(), "{name}");
        assert_eq!(mine.format, format, "{name}");
        assert_eq!(sides(&mine), size, "{name}");
        assert_eq!(mine.orientation, orientation, "{name}");
        let sideways = (5..=8).contains(&orientation);
        let shown = if sideways { (size.1, size.0) } else { size };
        assert_eq!((mine.shown_width(), mine.shown_height()), shown, "{name}");
    }
}

// Every prefix of a picture: nothing, or (once its header is whole) what the whole says.
#[test]
fn truncated_never_crashes() {
    for whole in [
        picture("wide.png"),
        oriented_jpeg("wide.jpg", 6),
        picture("wide.bmp"),
        gif(3, 2),
        long_jpeg(),
    ] {
        let full = read_picture_header(&whole);
        assert!(full.is_valid());
        for n in 0..whole.len().min(2048) {
            let part = read_picture_header(&whole[..n]);
            if part.is_valid() {
                assert_eq!(sides(&part), sides(&full));
            }
        }
    }
}

#[test]
fn broken_is_invalid() {
    let rows: [(&str, Vec<u8>); 11] = [
        ("empty", Vec::new()),
        ("text", "zażółć gęślą jaźń".as_bytes().to_vec()),
        (
            "png without IHDR",
            b"\x89PNG\r\n\x1a\n\0\0\0\x0dIDAT\0\0\0\x01\0\0\0\x01".to_vec(),
        ),
        (
            "png of width 0",
            b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\0\0\0\0\x01".to_vec(),
        ),
        ("jpeg, only SOI", b"\xff\xd8".to_vec()),
        ("jpeg, the scan first", b"\xff\xd8\xff\xda\x00\x02".to_vec()),
        (
            "jpeg, a length of 1",
            b"\xff\xd8\xff\xe0\x00\x01xxxx".to_vec(),
        ),
        (
            "jpeg, garbage between segments",
            b"\xff\xd8\xff\xe0\x00\x02zz\xff\xc0".to_vec(),
        ),
        (
            "webp, unknown chunk",
            b"RIFF\x20\0\0\0WEBPABCD\x10\0\0\0xxxxxxxxxxxxxxxx".to_vec(),
        ),
        (
            "webp VP8 without its start code",
            b"RIFF\x20\0\0\0WEBPVP8 \x10\0\0\0\0\0\0\0\0\0\x10\0\x10\0xxxxxx".to_vec(),
        ),
        ("bmp, DIB of 20 bytes", bmp_header(20, 5, 5)[..40].to_vec()),
    ];
    for (name, bytes) in rows {
        assert!(!read_picture_header(&bytes).is_valid(), "{name}");
    }
}

// EXIF's orientation outside 1–8, or an IFD0 beyond its segment: as stored, as Qt takes it.
#[test]
fn exif_beyond_its_rules() {
    let jpeg = picture("small.jpg");
    let nine = with_segment(&jpeg, 2, &exif_segment(9, true, 2));
    assert_eq!(read_picture_header(&nine).orientation, 1);
    let mut segment = exif_segment(6, false, 2);
    segment[4 + 6 + 7] = 0x7f; // IFD0's offset (big-endian, its last byte): past the end
    let far = with_segment(&jpeg, 2, &segment);
    let h = read_picture_header(&far);
    assert!(h.is_valid());
    assert_eq!(h.orientation, 1);
    assert_eq!(sides(&h), (6, 3));
}

#[test]
fn bmp_headers() {
    let core = read_picture_header(&bmp_header(12, 640, 480));
    assert_eq!(core.format, PictureFormat::Bmp);
    assert_eq!(sides(&core), (640, 480));
    assert_eq!(
        sides(&read_picture_header(&bmp_header(40, 33, -21))),
        (33, 21)
    );
    assert_eq!(sides(&read_picture_header(&bmp_header(124, 7, 9))), (7, 9));
    assert!(!read_picture_header(&bmp_header(40, -3, 9)).is_valid());
}

// GIF: the logical screen's size, as Qt's reader gives it.
#[test]
fn gif_screen() {
    assert_eq!(sides(&read_picture_header(&gif(300, 200))), (300, 200));
}

// The C++ reads from a device and puts its position back; here the caller passes the bytes from
// where the picture starts.
#[test]
fn from_where_the_picture_starts() {
    let mut bytes = b"xyz".to_vec();
    bytes.extend_from_slice(&oriented_jpeg("five.jpg", 8));
    assert!(!read_picture_header(&bytes).is_valid());
    let h = read_picture_header(&bytes[3..]);
    assert!(h.is_valid());
    assert_eq!(h.orientation, 8);
    assert_eq!((h.shown_width(), h.shown_height()), (4, 5));
}

// WebP's lossless kind (VP8L), and a JPEG frame beyond the bound.
#[test]
fn vp8l_and_far_frames() {
    let mut vp8l = b"RIFF\x20\0\0\0WEBPVP8L\x10\0\0\0\x2f".to_vec();
    let bits: u32 = (299 & 0x3fff) | ((199 & 0x3fff) << 14);
    vp8l.extend_from_slice(&bits.to_le_bytes());
    vp8l.resize(32, 0);
    assert_eq!(
        read_picture_header(&vp8l),
        PictureHeader {
            format: PictureFormat::Webp,
            width: 300,
            height: 200,
            orientation: 1
        }
    );
    let jpeg = picture("small.jpg");
    let mut far = jpeg[..2].to_vec();
    let filler = [0xff, 0xe2, 0xff, 0xff]; // APP2 segments of 65 535 bytes
    while far.len() < MAX_PICTURE_HEADER_BYTES {
        far.extend_from_slice(&filler);
        far.resize(far.len() + 0xffff - 2, 0);
    }
    far.extend_from_slice(&jpeg[2..]);
    assert!(!read_picture_header(&far).is_valid());
}
