//! A page of a scan: what the scanner's thumbnail shows and what its PDF keeps.

use brulion_app_scan::page::{MAX_INPUT_SIDE, find_corners};
use brulion_app_scan::{
    PageError, PageLook, PageSettings, RenderedPage, render_page, render_sample_photo, rgb_to_rgba,
};
use brulion_docscan::{Point, Rgb, Size, jpeg_info, rgb};
use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageFormat};

/// A sheet lying askew, in shares of the photo.
const ASKEW: [Point; 4] = [
    Point::new(0.22, 0.12),
    Point::new(0.86, 0.2),
    Point::new(0.78, 0.9),
    Point::new(0.1, 0.8),
];

const AS_IT_IS: PageSettings = PageSettings {
    corners: Some(ASKEW),
    look: PageLook::Original,
    quarter_turns: 0,
    brightness: 0,
    contrast: 0,
    max_side: 1200,
};

fn jpeg_of(photo: &Rgb) -> Vec<u8> {
    let bytes: Vec<u8> = rgb_to_rgba(photo)
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|c| [c[0], c[1], c[2]])
        .collect();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 95)
        .encode(
            &bytes,
            photo.width as u32,
            photo.height as u32,
            ExtendedColorType::Rgb8,
        )
        .expect("jpeg");
    out
}

/// A sheet with "text" on a brown desk; `tint` colours the paper, its light falls off to the right.
fn askew_photo(tint: bool) -> Vec<u8> {
    let size = Size::new(900, 1200);
    let corners = ASKEW.map(|p| Point::new(p.x * 900.0, p.y * 1200.0));
    let mut photo = render_sample_photo(size, &corners).expect("photo");
    if tint {
        for (i, p) in photo.pixels.iter_mut().enumerate() {
            let light = 1.0 - 0.35 * (i % 900) as f64 / 900.0;
            let channel =
                |shift: u32, by: f64| (f64::from((*p >> shift) & 0xff) * light * by) as i32;
            *p = rgb(channel(16, 1.0), channel(8, 0.86), channel(0, 0.6));
        }
    }
    jpeg_of(&photo)
}

struct Pixels {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl Pixels {
    fn of(page: &RenderedPage) -> Self {
        let picture = image::load_from_memory_with_format(&page.jpeg, ImageFormat::Jpeg)
            .expect("the page is a JPEG")
            .to_rgb8();
        assert_eq!(
            (picture.width(), picture.height()),
            (page.width, page.height)
        );
        Self {
            width: page.width,
            height: page.height,
            rgb: picture.into_raw(),
        }
    }

    /// The colour at shares of the page.
    fn at(&self, x: f64, y: f64) -> [u8; 3] {
        let px = (x * f64::from(self.width - 1)).round() as usize;
        let py = (y * f64::from(self.height - 1)).round() as usize;
        let i = (py * self.width as usize + px) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    fn mean(&self) -> f64 {
        self.rgb.iter().map(|&v| f64::from(v)).sum::<f64>() / self.rgb.len() as f64
    }
}

const NEAR_CORNERS: [(f64, f64); 4] = [
    (0.012, 0.012),
    (0.988, 0.012),
    (0.988, 0.988),
    (0.012, 0.988),
];

#[test]
fn every_look_keeps_the_sheet_alone_straightened() {
    let photo = askew_photo(true);
    for look in [
        PageLook::Original,
        PageLook::Color,
        PageLook::Document,
        PageLook::BlackWhite,
    ] {
        let page = render_page(&photo, &PageSettings { look, ..AS_IT_IS }).expect("page");
        let pixels = Pixels::of(&page);
        for (x, y) in NEAR_CORNERS {
            let [r, _, _] = pixels.at(x, y);
            // The desk is darker than 75 there; the sheet's paper is not.
            assert!(
                r > 130,
                "{look:?}: the page's corner {x},{y} is {:?}",
                pixels.at(x, y)
            );
        }
        // The sheet's four dark marks stand where they are on the sheet (210 × 297).
        for (x, y) in [(20.0, 20.0), (190.0, 20.0), (190.0, 277.0), (20.0, 277.0)] {
            let [r, _, _] = pixels.at(x / 210.0, y / 297.0);
            assert!(
                r < 60,
                "{look:?}: the mark at {x},{y} is {:?}",
                pixels.at(x / 210.0, y / 297.0)
            );
        }
    }
}

#[test]
fn the_gray_looks_are_gray_pictures_with_white_paper() {
    let photo = askew_photo(true);
    for (look, components) in [
        (PageLook::Original, 3),
        (PageLook::Color, 3),
        (PageLook::Document, 1),
        (PageLook::BlackWhite, 1),
    ] {
        let page = render_page(&photo, &PageSettings { look, ..AS_IT_IS }).expect("page");
        let info = jpeg_info(&page.jpeg).expect("jpeg");
        assert_eq!(info.components, components, "{look:?}");
        if components == 1 {
            // However the light falls off: white at both sides.
            for (x, y) in NEAR_CORNERS {
                assert!(Pixels::of(&page).at(x, y)[0] > 235, "{look:?} at {x},{y}");
            }
        }
    }
}

#[test]
fn black_and_white_has_ink_and_paper_only_at_any_brightness_and_contrast() {
    let photo = askew_photo(true);
    let page = |brightness, contrast| {
        let settings = PageSettings {
            look: PageLook::BlackWhite,
            brightness,
            contrast,
            ..AS_IT_IS
        };
        Pixels::of(&render_page(&photo, &settings).expect("page"))
    };
    for (brightness, contrast) in [
        (0, 0),
        (-50, 0),
        (50, 0),
        (0, -50),
        (0, 50),
        (-50, -50),
        (50, 50),
        (-100, -100),
        (100, 100),
    ] {
        let label = format!("brightness {brightness}, contrast {contrast}");
        let pixels = page(brightness, contrast);
        let between = pixels.rgb.iter().filter(|v| (80..176).contains(*v)).count();
        // (A JPEG rings a little around an edge.)
        assert!(
            between * 100 < pixels.rgb.len(),
            "{label}: {between} between"
        );
        // Neither all ink nor all paper.
        for (x, y) in NEAR_CORNERS {
            assert!(pixels.at(x, y)[0] > 235, "{label}: the paper at {x},{y}");
        }
        assert!(
            pixels.at(20.0 / 210.0, 20.0 / 297.0)[0] < 60,
            "{label}: a mark"
        );
    }
    assert!(
        page(40, 0).mean() > page(-40, 0).mean(),
        "a lighter page has less ink"
    );
}

/// A sheet in a light that falls off by a third, with the grain of a camera (`grain` levels up and
/// down), a few lines of ink of the lightness `ink` on it: well under a percent of the page.
fn sparse_sheet(grain: i32, ink: f64) -> Vec<u8> {
    let (width, height) = (900, 1200);
    let mut photo = Rgb::filled(width, height, 0);
    let mut seed = 7u32;
    for y in 0..height {
        for x in 0..width {
            let light = 235.0 * (1.0 - 0.33 * f64::from(x) / f64::from(width));
            let written = (200..=209).contains(&(y % 400)) && y < 400 && (100..400).contains(&x);
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 16) as i32 % (2 * grain + 1) - grain;
            let v = (light * if written { ink } else { 1.0 }) as i32 + noise;
            photo.set(x, y, rgb(v, v, v));
        }
    }
    jpeg_of(&photo)
}

#[test]
fn a_page_with_hardly_any_ink_keeps_its_paper_white() {
    for grain in [1, 3, 8] {
        for (name, ink) in [("a pen", 0.2), ("a pencil", 0.62)] {
            let photo = sparse_sheet(grain, ink);
            for look in [PageLook::Document, PageLook::BlackWhite] {
                let label = format!("{look:?}, {name}, grain {grain}");
                let settings = PageSettings {
                    corners: None,
                    look,
                    ..AS_IT_IS
                };
                let page = Pixels::of(&render_page(&photo, &settings).expect("page"));
                let written = page.at(250.0 / 900.0, 205.0 / 1200.0)[0];
                assert!(written < 130, "{label}: the ink is {written}");
                let dark = page.rgb.iter().filter(|v| **v < 160).count() as f64;
                let share = dark / page.rgb.len() as f64;
                // The ink is 0.28 % of the page.
                assert!(share < 0.005, "{label}: {:.1} % is dark", share * 100.0);
                assert!(page.mean() > 225.0, "{label}: the page is {}", page.mean());
            }
        }
    }
}

/// The ink of a full page is dark in "Gray" and there in "B&W", be it a pencil's.
#[test]
fn faint_ink_on_a_full_page_is_made_dark() {
    let (width, height) = (900, 1200);
    for ink in [0.2, 0.6, 0.75, 0.85] {
        let mut photo = Rgb::filled(width, height, 0);
        for y in 0..height {
            for x in 0..width {
                let light = 235.0 * (1.0 - 0.33 * f64::from(x) / f64::from(width));
                let written = y % 50 < 4 && (80..820).contains(&x);
                let grain = (x * 7 + y * 13) % 5 - 2;
                let v = (light * if written { ink } else { 1.0 }) as i32 + grain;
                photo.set(x, y, rgb(v, v, v));
            }
        }
        let photo = jpeg_of(&photo);
        for (look, darkest) in [(PageLook::Document, 60), (PageLook::BlackWhite, 40)] {
            let settings = PageSettings {
                corners: None,
                look,
                ..AS_IT_IS
            };
            let page = Pixels::of(&render_page(&photo, &settings).expect("page"));
            for x in [0.2, 0.5, 0.8] {
                let written = page.at(x, 602.0 / 1200.0)[0];
                assert!(written < darkest, "{look:?}, ink {ink}, at {x}: {written}");
                let paper = page.at(x, 625.0 / 1200.0)[0];
                assert!(paper > 200, "{look:?}, ink {ink}, at {x}: paper {paper}");
            }
        }
    }
}

/// However little or much is written, only the writing is dark: strokes with soft edges, as a
/// camera sees letters, in a light that falls off by two fifths, from half a percent of the page to
/// two.
#[test]
fn no_amount_of_writing_turns_the_paper_dark() {
    let (width, height) = (900, 1200);
    for written in (600..=1500).step_by(50) {
        let mut photo = Rgb::filled(width, height, 0);
        let mut seed = 11u32;
        let mut inked = 0;
        for y in 0..height {
            for x in 0..width {
                // Lines of 600 px, 10 px high, 60 px apart; the last one shorter.
                let (line, row) = ((y - 100).div_euclid(60), (y - 100).rem_euclid(60));
                let here = line >= 0 && (100..700).contains(&x) && line * 600 + x - 100 < written;
                let depth = if here { row.min(9 - row) } else { -1 };
                let ink = [1.0, 0.8, 0.55, 0.35, 0.25, 0.2][(depth + 1).clamp(0, 5) as usize];
                inked += i32::from(depth >= 0);
                let light = 235.0 * (1.0 - 0.4 * f64::from(x) / f64::from(width));
                // (The sum of three is near enough a camera's grain, about 3.5 levels.)
                let mut grain = 0;
                for _ in 0..3 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    grain += (seed >> 16) as i32 % 8;
                }
                let v = (light * ink) as i32 + grain - 10;
                photo.set(x, y, rgb(v, v, v));
            }
        }
        let share = f64::from(inked) / f64::from(width * height);
        let photo = jpeg_of(&photo);
        for look in [PageLook::Document, PageLook::BlackWhite] {
            let settings = PageSettings {
                corners: None,
                look,
                ..AS_IT_IS
            };
            let page = Pixels::of(&render_page(&photo, &settings).expect("page"));
            let dark = page.rgb.iter().filter(|v| **v < 128).count() as f64 / page.rgb.len() as f64;
            assert!(
                dark < share + 0.002,
                "{look:?}, {:.2} % written: {:.2} % is dark",
                share * 100.0,
                dark * 100.0
            );
        }
    }
}

#[test]
fn a_blank_page_stays_blank() {
    let mut photo = Rgb::filled(900, 1200, rgb(225, 222, 214));
    for (i, p) in photo.pixels.iter_mut().enumerate() {
        let v = 222 + (i * 7 % 11) as i32 - 5;
        *p = rgb(v, v, v);
    }
    // One speck, a pinhole.
    for i in 0..9 {
        photo.set(400 + i % 3, 500 + i / 3, rgb(30, 30, 30));
    }
    let photo = jpeg_of(&photo);
    for look in [PageLook::Document, PageLook::BlackWhite] {
        let settings = PageSettings {
            corners: None,
            look,
            ..AS_IT_IS
        };
        let page = Pixels::of(&render_page(&photo, &settings).expect("page"));
        let dark = page.rgb.iter().filter(|v| **v < 200).count();
        assert!(dark < 600, "{look:?}: {dark} dark");
    }
}

/// The numbers are CSS's: `brightness(b) contrast(c)`, for the look "color" after `saturate(118%)`,
/// each step kept within 0 … 255. The stage draws the photo with those.
#[test]
fn colours_are_toned_as_the_stage_tones_them() {
    let flat = Rgb::filled(64, 64, rgb(180, 120, 90));
    let photo = jpeg_of(&flat);
    let colour = |look, brightness, contrast| {
        let settings = PageSettings {
            corners: None,
            look,
            brightness,
            contrast,
            ..AS_IT_IS
        };
        Pixels::of(&render_page(&photo, &settings).expect("page")).at(0.5, 0.5)
    };
    let near = |got: [u8; 3], want: [i32; 3], label: &str| {
        for (g, w) in got.into_iter().zip(want) {
            assert!(
                (i32::from(g) - w).abs() <= 3,
                "{label}: {got:?}, not {want:?}"
            );
        }
    };
    near(colour(PageLook::Original, 0, 0), [180, 120, 90], "original");
    near(
        colour(PageLook::Original, 20, 0),
        [216, 144, 108],
        "lighter",
    );
    near(
        colour(PageLook::Original, 0, 50),
        [206, 116, 71],
        "more contrast",
    );
    near(colour(PageLook::Original, 50, -50), [191, 154, 131], "both");
    // saturate: gray 130.6 → 188.9, 118.1, 82.7; × 1.06; contrast 116 %.
    near(colour(PageLook::Color, 0, 0), [212, 125, 81], "color");
}

#[test]
fn a_thumbnail_is_the_same_picture_as_the_page() {
    let photo = askew_photo(true);
    for look in [
        PageLook::Original,
        PageLook::Color,
        PageLook::Document,
        PageLook::BlackWhite,
    ] {
        let settings = PageSettings {
            look,
            brightness: 10,
            contrast: -10,
            quarter_turns: 1,
            ..AS_IT_IS
        };
        let large = Pixels::of(&render_page(&photo, &settings).expect("page"));
        let small = PageSettings {
            max_side: 300,
            ..settings
        };
        let small = Pixels::of(&render_page(&photo, &small).expect("thumbnail"));
        assert_eq!(small.width.max(small.height), 300);
        let shape = |p: &Pixels| f64::from(p.width) / f64::from(p.height);
        assert!((shape(&large) / shape(&small) - 1.0).abs() < 0.02);
        assert!(
            (large.mean() - small.mean()).abs() < 8.0,
            "{look:?}: {} and {}",
            large.mean(),
            small.mean()
        );
        for (x, y) in NEAR_CORNERS {
            let (a, b) = (large.at(x, y)[0], small.at(x, y)[0]);
            assert!(a.abs_diff(b) < 25, "{look:?} at {x},{y}: {a} and {b}");
        }
    }
}

#[test]
fn a_page_is_turned_after_it_is_straightened() {
    // Red, green, blue and white quarters, clockwise from the top left.
    let mut photo = Rgb::filled(120, 80, rgb(255, 255, 255));
    for y in 0..80 {
        for x in 0..120 {
            let c = match (x < 60, y < 40) {
                (true, true) => rgb(220, 0, 0),
                (false, true) => rgb(0, 200, 0),
                (false, false) => rgb(0, 0, 220),
                (true, false) => rgb(255, 255, 255),
            };
            photo.set(x, y, c);
        }
    }
    let photo = jpeg_of(&photo);
    let brightest = |c: [u8; 3]| match c {
        [r, g, b] if r > 200 && g > 200 && b > 200 => 'w',
        [r, g, b] if r > g && r > b => 'r',
        [_, g, b] if g > b => 'g',
        _ => 'b',
    };
    for (turns, expected) in [
        (0, "rgbw"),
        (1, "wrgb"),
        (2, "bwrg"),
        (3, "gbwr"),
        (-1, "gbwr"),
        (5, "wrgb"),
    ] {
        let settings = PageSettings {
            corners: None,
            quarter_turns: turns,
            ..AS_IT_IS
        };
        let page = render_page(&photo, &settings).expect("page");
        let sides = if turns.rem_euclid(2) == 1 {
            (80, 120)
        } else {
            (120, 80)
        };
        assert_eq!((page.width, page.height), sides, "{turns}");
        let pixels = Pixels::of(&page);
        let seen: String = [(0.2, 0.2), (0.8, 0.2), (0.8, 0.8), (0.2, 0.8)]
            .into_iter()
            .map(|(x, y)| brightest(pixels.at(x, y)))
            .collect();
        assert_eq!(seen, expected, "{turns} quarter turns");
    }
}

#[test]
fn the_sheet_is_found_or_said_not_to_be() {
    let (found, corners) = find_corners(&askew_photo(false)).expect("photo");
    assert!(found);
    for (got, want) in corners.into_iter().zip(ASKEW) {
        assert!((got - want).length() < 0.02, "{got:?}, not {want:?}");
    }
    let empty = jpeg_of(&Rgb::filled(200, 100, rgb(90, 90, 90)));
    let (found, corners) = find_corners(&empty).expect("photo");
    assert!(!found);
    assert!((corners[0] - Point::new(0.06, 0.06)).length() < 1e-9);
    assert!((corners[2] - Point::new(0.94, 0.94)).length() < 1e-9);
}

#[test]
fn what_is_no_page_is_refused_not_saved_as_something_else() {
    let photo = askew_photo(false);
    let with = |corners| {
        render_page(
            &photo,
            &PageSettings {
                corners: Some(corners),
                ..AS_IT_IS
            },
        )
    };
    let [tl, tr, br, bl] = ASKEW;
    let nan = Point::new(f64::NAN, 0.5);
    for corners in [
        [tr, tl, br, bl],
        [tl, tr, bl, br],
        [tl, tl, br, bl],
        [tl; 4],
        [nan, tr, br, bl],
    ] {
        assert_eq!(with(corners), Err(PageError::NoPage), "{corners:?}");
    }
    // One too far out is at the photo's edge.
    assert!(with([Point::new(-3.0, -1.0), tr, br, bl]).is_ok());

    let polish = "to nie jest zdjęcie: zażółć gęślą jaźń".as_bytes();
    for bytes in [&[][..], polish, &photo[..40]] {
        assert_eq!(render_page(bytes, &AS_IT_IS), Err(PageError::Unreadable));
        assert_eq!(find_corners(bytes), Err(PageError::Unreadable));
    }
    // A picture that says it is enormous takes no memory.
    let mut enormous = photo.clone();
    let frame = enormous
        .windows(2)
        .position(|w| w == [0xff, 0xc0])
        .expect("frame");
    enormous[frame + 5..frame + 9].copy_from_slice(&[0xff, 0xf0, 0xff, 0xf0]);
    assert!(u32::from(u16::MAX) > MAX_INPUT_SIDE);
    assert_eq!(render_page(&enormous, &AS_IT_IS), Err(PageError::TooLarge));
    // Nor one whose sides are allowed, but not both at once.
    enormous[frame + 5..frame + 9].copy_from_slice(&[0x20, 0x00, 0x20, 0x00]);
    assert_eq!(render_page(&enormous, &AS_IT_IS), Err(PageError::TooLarge));
    assert_eq!(find_corners(&enormous), Err(PageError::TooLarge));
}

#[test]
fn looks_are_known_by_their_names() {
    for (name, look) in [
        ("original", Some(PageLook::Original)),
        (" Color ", Some(PageLook::Color)),
        ("document", Some(PageLook::Document)),
        ("gray", Some(PageLook::Document)),
        ("bw", Some(PageLook::BlackWhite)),
        ("sepia", None),
        ("", None),
    ] {
        assert_eq!(PageLook::named(name), look, "{name}");
    }
}
