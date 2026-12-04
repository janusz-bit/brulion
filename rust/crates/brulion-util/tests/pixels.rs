//! Pixels (`tests/core/util/tst_pixels.cpp`). The C++ test holds `util/pixels.h` to QtGui
//! (QImage's smooth scaling within a few levels, Qt's JPEG reader's turns, QPainter over white,
//! Grayscale8, qPremultiply, Qt reading the PNG back); here the Rust gives the C++'s bytes exactly:
//! the hashes are FNV-1a 64 of the C++ build's outputs for the same input (an oracle program
//! linking `brulion_core_util`, 2026-12-04). What needs no Qt is checked as the C++ test does.

use brulion_util::pixels::{
    Pixels, encoded_png, fitted, fitted_sides, flattened, from_straight_rgba, grey, make_pixels,
    oriented, scaled, straight_rgba,
};
use std::io::Read;

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// A picture with soft gradients, a hard edge and translucency (the C++ test's `sample`).
fn sample(w: u32, h: u32) -> Pixels {
    let mut s = Vec::new();
    for y in 0..h {
        for x in 0..w {
            s.extend_from_slice(&[
                (x * 255 / (w - 1).max(1)) as u8,
                (y * 255 / (h - 1).max(1)) as u8,
                if x < w / 2 { 40 } else { 220 },
                (128 + (x + y) % 128) as u8,
            ]);
        }
    }
    from_straight_rgba(w, h, s)
}

/// Four quadrants of their own colours (red, green, blue, white) with a black mark at the top-left
/// corner: where each went says how the picture was turned.
fn quadrants(w: u32, h: u32) -> Pixels {
    let mut p = make_pixels(w, h);
    for y in 0..h {
        for x in 0..w {
            let (left, top) = (x < w / 2, y < h / 2);
            let mut c = match (top, left) {
                (true, true) => [255, 0, 0, 255],
                (true, false) => [0, 255, 0, 255],
                (false, true) => [0, 0, 255, 255],
                (false, false) => [255, 255, 255, 255],
            };
            if x < w / 8 && y < h / 8 {
                c = [0, 0, 0, 255];
            }
            let i = p.offset(x, y);
            p.rgba[i..i + 4].copy_from_slice(&c);
        }
    }
    p
}

#[test]
fn scaled_as_the_cpp() {
    let rows = [
        ("halved", (64, 48), (32, 24), 0x32be_b25f_312d_238e_u64),
        ("by 3.7", (185, 111), (50, 30), 0xedcb_2ecc_d867_b341),
        (
            "a photo fitted",
            (400, 300),
            (128, 96),
            0x3527_8ee5_778a_585f,
        ),
        ("narrower only", (90, 40), (31, 40), 0x4ae0_9958_2af1_6231),
        ("doubled", (20, 10), (40, 20), 0xa1f9_4e82_d675_fc9c),
    ];
    for (name, (fw, fh), (tw, th), hash) in rows {
        let out = scaled(&sample(fw, fh), tw, th);
        assert_eq!((out.width, out.height), (tw, th), "{name}");
        assert_eq!(fnv(&out.rgba), hash, "{name}");
    }
}

// A flat colour stays itself at any size; premultiplied colour never above its alpha.
#[test]
fn flat_stays_flat() {
    let mut p = make_pixels(17, 9);
    for px in p.rgba.as_chunks_mut::<4>().0 {
        *px = [100, 50, 0, 200];
    }
    for (w, h) in [(5, 3), (40, 21), (1, 1)] {
        let q = scaled(&p, w, h);
        assert!(
            q.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|px| *px == [100, 50, 0, 200]),
            "{w}×{h}"
        );
    }
}

/// `QSize::scaled(side, side, Qt::KeepAspectRatio)` as Qt computes it.
fn qsize_scaled(w: u32, h: u32, side: u32) -> (u32, u32) {
    let rw = u64::from(side) * u64::from(w) / u64::from(h);
    if rw <= u64::from(side) {
        (rw as u32, side)
    } else {
        (side, (u64::from(side) * u64::from(h) / u64::from(w)) as u32)
    }
}

#[test]
fn fitted_sides_as_qsize() {
    let rows = [
        ("landscape", (4000, 3000), 1024),
        ("portrait", (3000, 4000), 1024),
        ("square", (500, 500), 64),
        ("odd", (1001, 333), 100),
        ("already small", (20, 30), 1024),
    ];
    for (name, (w, h), side) in rows {
        let qt = if w.max(h) > side {
            qsize_scaled(w, h, side)
        } else {
            (w, h)
        };
        assert_eq!(fitted_sides(w, h, side), qt, "{name}");
        assert_eq!(fitted_sides(w, h, 0), (w, h), "{name}");
    }
}

// Each orientation as Qt's JPEG reader turns the picture (autoTransform).
#[test]
fn oriented_as_the_cpp() {
    let hashes = [
        0xb154_69be_1777_e865_u64,
        0xf8b1_860c_ff06_be65,
        0x2bae_7b01_5532_be65,
        0x8b40_53ca_8443_e865,
        0xb2ca_dd14_7dbb_3e65,
        0x6c58_1552_a0ce_9e65,
        0xdb15_710d_6d0a_9e65,
        0x2d1c_b0a8_b2b7_3e65,
    ];
    for (orientation, hash) in (1..=8u8).zip(hashes) {
        let out = oriented(&quadrants(64, 32), orientation);
        let sides = if orientation >= 5 { (32, 64) } else { (64, 32) };
        assert_eq!((out.width, out.height), sides, "{orientation}");
        assert_eq!(fnv(&out.rgba), hash, "{orientation}");
    }
    // Where the black mark (the top-left corner) went.
    let corner = |o: u8| {
        let p = oriented(&quadrants(64, 32), o);
        let (w, h) = (p.width - 1, p.height - 1);
        [(0, 0), (w, 0), (w, h), (0, h)]
            .into_iter()
            .position(|(x, y)| p.at(x, y)[..3] == [0, 0, 0])
            .unwrap()
    };
    assert_eq!(
        [1, 2, 3, 4, 5, 6, 7, 8].map(corner),
        [0, 1, 2, 3, 0, 1, 2, 3]
    );
}

#[test]
fn flattened_as_the_cpp() {
    let out = flattened(&sample(23, 17), 255, 255, 255);
    assert_eq!(fnv(&out.rgba), 0x5243_d12b_b61e_f50e);
    assert!(out.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}

#[test]
fn grey_as_the_cpp() {
    let mut p = sample(29, 13);
    // (Pure primaries and a dark, faint pixel: the luminance's ends.)
    for (x, c) in [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [3, 2, 1, 9],
    ]
    .into_iter()
    .enumerate()
    {
        let i = p.offset(x as u32, 0);
        p.rgba[i..i + 4].copy_from_slice(&c);
    }
    let g = grey(&p);
    assert_eq!(g.len(), 29 * 13);
    assert_eq!(fnv(&g), 0xf2ea_8ff5_e293_ed8c);
    assert_eq!(&g[..3], &[127, 220, 76]); // sRGB's luminance of red, green and blue
}

// Straight to premultiplied as qPremultiply, and back within a level where the alpha allows.
#[test]
fn premultiply_as_qt() {
    let mut straight = Vec::new();
    for a in (0..256).step_by(5) {
        for c in (0..256).step_by(17) {
            straight.extend_from_slice(&[c as u8, (255 - c) as u8, (c / 2) as u8, a as u8]);
        }
    }
    let n = (straight.len() / 4) as u32;
    let p = from_straight_rgba(n, 1, straight.clone());
    assert!(!p.is_null());
    assert_eq!(fnv(&p.rgba), 0x42dc_8e95_ce4f_de3b);
    // qPremultiply, as Qt writes it.
    for (s, m) in straight
        .as_chunks::<4>()
        .0
        .iter()
        .zip(p.rgba.as_chunks::<4>().0)
    {
        let a = u32::from(s[3]);
        let qt = |c: u8| {
            let t = u32::from(c) * a;
            ((t + (t >> 8) + 0x80) >> 8) as u8
        };
        assert_eq!(*m, [qt(s[0]), qt(s[1]), qt(s[2]), s[3]]);
    }
    let back = straight_rgba(&p);
    assert_eq!(fnv(&back), 0xa2e9_6f62_c927_0dce);
    for (b, s) in back
        .as_chunks::<4>()
        .0
        .iter()
        .zip(straight.as_chunks::<4>().0)
    {
        if s[3] < 64 {
            continue; // (few levels survive a small alpha)
        }
        for c in 0..3 {
            assert!(b[c].abs_diff(s[c]) <= 2);
        }
    }
    assert!(from_straight_rgba(2, 2, vec![0; 15]).is_null());
}

/// The pixel rows of a PNG `encoded_png` wrote (unfiltered rows), and its colour type.
fn decoded(png: &[u8]) -> (u32, u32, u8, Vec<u8>) {
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let (mut at, mut idat, mut ihdr) = (8, Vec::new(), Vec::new());
    while at < png.len() {
        let length = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind = &png[at + 4..at + 8];
        let data = &png[at + 8..at + 8 + length];
        match kind {
            b"IHDR" => ihdr = data.to_vec(),
            b"IDAT" => idat.extend_from_slice(data),
            _ => {}
        }
        at += 12 + length;
    }
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(idat.as_slice())
        .read_to_end(&mut raw)
        .unwrap();
    let w = u32::from_be_bytes(ihdr[0..4].try_into().unwrap());
    let h = u32::from_be_bytes(ihdr[4..8].try_into().unwrap());
    let channels = if ihdr[9] == 6 { 4 } else { 3 };
    let mut pixels = Vec::new();
    for row in raw.chunks_exact(w as usize * channels + 1) {
        assert_eq!(row[0], 0); // filter: none
        pixels.extend_from_slice(&row[1..]);
    }
    (w, h, ihdr[9], pixels)
}

// PNG: the translucent pixels with straight alpha, an opaque picture as RGB — byte for byte as the
// C++ writes them (miniz's writer; flate2's miniz_oxide deflates alike at level 6).
#[test]
fn png_as_the_cpp() {
    let translucent = sample(31, 7);
    let png = encoded_png(&translucent);
    assert_eq!((fnv(&png), png.len()), (0x96b2_d4cb_dfbe_3982, 784));
    let (w, h, colour, rgba) = decoded(&png);
    assert_eq!((w, h, colour), (31, 7, 6));
    assert_eq!(rgba, straight_rgba(&translucent));
    let opaque = quadrants(16, 10);
    let png = encoded_png(&opaque);
    assert_eq!((fnv(&png), png.len()), (0x8112_f553_62e2_87c9, 93));
    let (w, h, colour, rgb) = decoded(&png);
    assert_eq!((w, h, colour), (16, 10, 2));
    let expected: Vec<u8> = opaque
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    assert_eq!(rgb, expected);
    assert!(encoded_png(&Pixels::default()).is_empty());
}

#[test]
fn null_and_odd() {
    assert!(scaled(&Pixels::default(), 5, 5).is_null());
    assert!(scaled(&make_pixels(3, 3), 0, 5).is_null());
    assert!(grey(&Pixels::default()).is_empty());
    let mut broken = make_pixels(4, 4);
    broken.rgba.pop();
    assert!(broken.is_null());
    assert!(fitted(&broken, 2).is_null());
    let one = make_pixels(1, 1);
    assert_eq!(oriented(&one, 99).width, 1);
    assert_eq!(scaled(&make_pixels(1, 1), 1, 300).height, 300);
    assert_eq!(fitted(&make_pixels(3000, 2), 100).height, 1); // (never below 1 px)
    assert_eq!(
        (
            fitted(&sample(3000, 2), 100).width,
            fitted(&sample(3000, 2), 100).height
        ),
        (100, 1)
    );
}
