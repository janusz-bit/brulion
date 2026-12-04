//! `tests/atrament/freedesktop/tst_atrament_imagedecode.cpp`, ported: pictures decoded in Rust
//! against what libpng, libjpeg-turbo and libwebp give (the C++ compared with QImage, which reads
//! through the same libraries; here Pillow's decoding through them, `data/make-fixtures.py`):
//! PNG of every kind exactly, JPEG in each EXIF orientation and fitted, WebP lossy and lossless,
//! fitted to a side; broken, truncated and huge-claiming bytes; several threads at once; the pure
//! parts; a platform's decoder is this.

use std::path::PathBuf;
use std::sync::Arc;

use atrament_image::*;
use atrament_ui::{DecodedImage, ImageDecoder};

fn data(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A reference: the RGBA bytes of a PNG as stored (premultiplied already).
fn reference(name: &str) -> DecodedImage {
    let bytes = data(name);
    let mut decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut buffer).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Rgba, "{name}");
    buffer.truncate(frame.buffer_size());
    DecodedImage {
        width: frame.width as i32,
        height: frame.height as i32,
        pixels: buffer,
    }
}

/// How many channels differ by more than `slack`, and the largest difference.
fn compare(mine: &DecodedImage, theirs: &DecodedImage, slack: i32) -> (usize, i32) {
    assert_eq!(
        (mine.width, mine.height),
        (theirs.width, theirs.height),
        "the sides"
    );
    let mut over = 0;
    let mut largest = 0;
    for (a, b) in mine.pixels.iter().zip(&theirs.pixels) {
        let d = (*a as i32 - *b as i32).abs();
        largest = largest.max(d);
        over += (d > slack) as usize;
    }
    eprintln!("{over} over {slack}, largest {largest}");
    (over, largest)
}

#[test]
fn png_exactly() {
    for name in ["opaque", "translucent", "grey", "16bit", "palette", "one"] {
        let mine = decode(&data(&format!("png-{name}.png")), 0).expect(name);
        let (over, largest) = compare(&mine, &reference(&format!("ref-png-{name}.png")), 1);
        assert_eq!(over, 0, "{name}: {over} over, largest {largest}");
    }
}

#[test]
fn jpeg_as_libjpeg() {
    for o in 1..=8 {
        let name = format!("jpeg-o{o}");
        let mine = decode(&data(&format!("{name}.jpg")), 0).expect(&name);
        let want = reference(&format!("ref-{name}.png"));
        // (The C++ used libjpeg on both sides: 2 levels, at most a fiftieth over. zune-jpeg's IDCT
        // and upsampling are libjpeg-turbo's within that.)
        let (over, largest) = compare(&mine, &want, 2);
        assert!(
            over <= mine.pixels.len() / 50,
            "{name}: {over} over, largest {largest}"
        );
    }
    for (o, side, size) in [(1, 50, (50, 30)), (6, 70, (42, 70)), (1, 333, (333, 199))] {
        let name = format!("jpeg-o{o}-{side}");
        let mine = decode(&data(&format!("jpeg-o{o}.jpg")), side).expect(&name);
        assert_eq!((mine.width, mine.height), size, "{name}");
        let (over, largest) = compare(&mine, &reference(&format!("ref-{name}.png")), 24);
        assert!(
            over <= mine.pixels.len() / 50,
            "{name}: {over} over, largest {largest}"
        );
    }
}

#[test]
fn jpeg_kinds() {
    let grey = decode(&data("jpeg-grey.jpg"), 0).expect("grey");
    let (over, largest) = compare(&grey, &reference("ref-jpeg-grey.png"), 2);
    assert_eq!(over, 0, "grey: largest {largest}");
    // Adobe's inverted CMYK (what Photoshop writes, what Pillow writes).
    let cmyk = decode(&data("jpeg-cmyk.jpg"), 0).expect("cmyk");
    let (over, largest) = compare(&cmyk, &reference("ref-jpeg-cmyk.png"), 3);
    assert!(
        over <= cmyk.pixels.len() / 50,
        "cmyk: {over} over, largest {largest}"
    );
}

#[test]
fn webp_as_libwebp() {
    let lossless = decode(&data("webp-lossless.webp"), 0).expect("lossless");
    let (over, largest) = compare(&lossless, &reference("ref-webp-lossless.png"), 1);
    assert_eq!(over, 0, "lossless: largest {largest}");
    let lossy = decode(&data("webp-lossy.webp"), 0).expect("lossy");
    let (over, largest) = compare(&lossy, &reference("ref-webp-lossy.png"), 2);
    assert!(
        over <= lossy.pixels.len() / 100,
        "lossy: {over} over, largest {largest}"
    );
    let fitted = decode(&data("webp-lossy.webp"), 30).expect("fitted");
    assert_eq!((fitted.width, fitted.height), (30, 20));
}

#[test]
fn png_fitted() {
    let bytes = data("png-fit.png");
    let mine = decode(&bytes, 16).expect("fitted");
    assert_eq!((mine.width, mine.height), (16, 10));
    let (over, largest) = compare(&mine, &reference("ref-png-fit-16.png"), 6);
    assert!(
        over <= mine.pixels.len() / 20,
        "{over} over, largest {largest}"
    );
    // Never enlarged.
    let big = decode(&bytes, 1000).expect("as it is");
    assert_eq!((big.width, big.height), (64, 40));
}

#[test]
fn broken_truncated_huge() {
    for bytes in [
        "zażółć gęślą jaźń, nie obrazek".as_bytes(),
        &[0xff; 4],
        b"\x89PNG\r\n\x1a\nxxxxxxxxxxxxxxxxxxxxxxxxx",
        b"RIFF\0\0\0\0WEBPVP8 garbage",
        &[0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ] {
        assert!(decode(bytes, 0).is_none());
    }
    // Every prefix of a PNG, a JPEG and a WebP: nothing, or a picture of the right size; never a
    // panic.
    for name in [
        "png-translucent.png",
        "jpeg-small.jpg",
        "webp-lossless.webp",
        "webp-lossy.webp",
    ] {
        let whole = data(name);
        let step = (whole.len() / 97).max(1);
        for n in (0..whole.len()).step_by(step) {
            if let Some(part) = decode(&whole[..n], 0) {
                assert!(part.width > 0 && part.height > 0, "{name} at {n}");
                assert_eq!(
                    part.pixels.len(),
                    part.width as usize * part.height as usize * 4,
                    "{name} at {n}"
                );
            }
        }
    }
    // A PNG whose header claims 100 000 × 100 000: not decoded (nothing allocated for it).
    let mut huge = data("png-opaque.png");
    huge[16..24].copy_from_slice(&[0, 1, 0x86, 0xa0, 0, 1, 0x86, 0xa0]);
    assert!(decode(&huge, 0).is_none());
    // A JPEG whose frame claims 65 535 × 65 535 (4.3 G pixels): over the limit.
    let mut jpeg = data("jpeg-small.jpg");
    let sof = jpeg
        .windows(2)
        .position(|w| w == [0xff, 0xc0])
        .expect("a baseline frame");
    jpeg[sof + 5..sof + 9].copy_from_slice(&[0xff, 0xff, 0xff, 0xff]);
    assert!(decode(&jpeg, 0).is_none());
}

#[test]
fn several_threads_at_once() {
    let jpeg = Arc::new(data("jpeg-threads.jpg"));
    let png = Arc::new(data("png-fit.png"));
    let j0 = Arc::new(decode(&jpeg, 64).expect("jpeg"));
    let p0 = Arc::new(decode(&png, 0).expect("png"));
    assert_eq!((j0.width, j0.height), (42, 64)); // (turned: orientation 6)
    let threads: Vec<_> = (0..8)
        .map(|t| {
            let (jpeg, png, j0, p0) = (jpeg.clone(), png.clone(), j0.clone(), p0.clone());
            std::thread::spawn(move || {
                (0..10)
                    .filter(|k| {
                        let odd = (t + k) % 2 == 1;
                        let d = Decoder
                            .decode(if odd { &jpeg } else { &png }, if odd { 64 } else { 0 });
                        d.is_some_and(|d| d == *if odd { &*j0 } else { &*p0 })
                    })
                    .count()
            })
        })
        .collect();
    let same: usize = threads.into_iter().map(|t| t.join().unwrap()).sum();
    assert_eq!(same, 80);
}

#[test]
fn pure_parts() {
    // QSize(4000, 3000).scaled(1024, 1024, Qt::KeepAspectRatio) is 1024 × 768.
    assert_eq!(fit_sides(4000, 3000, 1024), (1024, 768));
    assert_eq!(fit_sides(3000, 4000, 0), (3000, 4000));
    assert_eq!(fit_sides(10_000, 3, 100), (100, 1)); // (at least 1)
    let flat = DecodedImage {
        width: 9,
        height: 5,
        pixels: [90, 60, 30, 200].repeat(45),
    };
    let small = scaled_down(&flat, 4, 2);
    assert_eq!(small.pixels.len(), 4 * 2 * 4);
    assert!(small.pixels.chunks(4).all(|p| p == [90, 60, 30, 200]));
    assert!(scaled_down(&flat, 10, 5).pixels.is_empty()); // (never enlarged)
    let row = DecodedImage {
        width: 3,
        height: 1,
        pixels: vec![1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255],
    };
    let turned = turned_upright(row.clone(), 6);
    assert_eq!((turned.width, turned.height), (1, 3));
    assert_eq!(turned.pixels[0], 1);
    assert_eq!(turned_upright(row.clone(), 2).pixels[0], 3);
    assert_eq!(turned_upright(row.clone(), 9), row); // (no such orientation)
    // An APP1 payload as with_exif makes it, orientation 8; big-endian with nothing after.
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x08\0\0\0\0\0\0\0");
    assert_eq!(exif_orientation(&app1), 8);
    assert_eq!(exif_orientation(b"Exif\0\0MM"), 1);
    let mut out_of_range = app1.clone();
    out_of_range[6 + 18] = 9;
    assert_eq!(exif_orientation(&out_of_range), 1);
}

#[test]
fn a_platforms_decoder_is_this() {
    let decoder: Arc<dyn ImageDecoder> = Arc::new(Decoder);
    let d = decoder
        .decode(&data("png-translucent.png"), 0)
        .expect("decoded");
    assert_eq!((d.width, d.height), (33, 21));
    for f in ["png", "jpeg", "jpg", "webp"] {
        assert!(decoder.decodes_format(f), "{f}");
    }
    for f in ["gif", "heic", "svg", ""] {
        assert!(!decoder.decodes_format(f), "{f}");
    }
}
