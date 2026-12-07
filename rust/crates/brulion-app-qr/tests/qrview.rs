//! Port of `tests/app/qr/tst_qrview.cpp` (8/8 test functions, all `_data()` rows, plus extra edge
//! cases for fractional DPR, event ordering, and Polish diacritics).

mod qrdecode;

use std::rc::Rc;

use brulion_app_qr::{
    MapQrHost, QrCodeView, QrHost, QrPicture, QrShare, RgbaBuffer, ShareEvent, ShareState,
    ViewEvent, picture, pixels_per_module,
};
use brulion_qr::{Code, MAX_BYTES, MAX_CODES, QUIET_ZONE, encode};

/// Samples `modules × modules` centres from a grayscale `QrPicture`.
fn sampled_picture(pic: &QrPicture, modules: i32, pixels: f64) -> Vec<bool> {
    let mut out = Vec::with_capacity((modules as usize) * (modules as usize));
    for y in 0..modules {
        for x in 0..modules {
            let px = ((f64::from(QUIET_ZONE + x) + 0.5) * pixels).floor() as i32;
            let py = ((f64::from(QUIET_ZONE + y) + 0.5) * pixels).floor() as i32;
            out.push(pic.pixel(px, py) < 128);
        }
    }
    out
}

/// Samples `modules × modules` centres from an `RgbaBuffer` starting at `origin`.
fn sampled_rgba(canvas: &RgbaBuffer, origin: (i32, i32), modules: i32, pixels: f64) -> Vec<bool> {
    let mut out = Vec::with_capacity((modules as usize) * (modules as usize));
    for y in 0..modules {
        for x in 0..modules {
            let px = origin.0 + ((f64::from(QUIET_ZONE + x) + 0.5) * pixels).floor() as i32;
            let py = origin.1 + ((f64::from(QUIET_ZONE + y) + 0.5) * pixels).floor() as i32;
            let [r, g, b, _] = canvas.pixel(px, py);
            let gray = (u32::from(r) * 11 + u32::from(g) * 16 + u32::from(b) * 5) / 32;
            out.push(gray < 128);
        }
    }
    out
}

/// Top-left corner of the opaque white quiet-zone square in `canvas`; `None` if none.
fn light_square(canvas: &RgbaBuffer) -> Option<(i32, i32)> {
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let [r, g, b, a] = canvas.pixel(x, y);
            let gray = (u32::from(r) * 11 + u32::from(g) * 16 + u32::from(b) * 5) / 32;
            if a == 255 && gray > 250 {
                return Some((x, y));
            }
        }
    }
    None
}

// --- QrShare -------------------------------------------------------------------------------------

#[test]
fn share_formats() {
    let mut share = QrShare::new();
    share.set_title("Zakupy");
    share.set_markdown("- [ ] mleko\n- [x] chleb\n");
    assert_eq!(share.state(), ShareState::Ok);
    assert_eq!(share.state_str(), "ok");
    assert_eq!(share.count(), 1);
    assert_eq!(share.text(), "# Zakupy\n\n- [ ] mleko\n- [x] chleb");
    assert_eq!(share.part_text(), share.text());
    assert_eq!(share.bytes(), share.text().len());
    assert!(share.title_optional());
    let events = share.take_events();
    assert!(events.contains(&ShareEvent::TextChanged));

    share.set_plain_text(true);
    assert_eq!(share.text(), "Zakupy\n\n☐ mleko\n☑ chleb");
    share.set_with_title(false);
    assert_eq!(share.text(), "☐ mleko\n☑ chleb");
    share.set_plain_text(false);
    assert_eq!(share.text(), "- [ ] mleko\n- [x] chleb");

    // A note with a title of its own: the switch makes no difference.
    share.set_with_title(true);
    share.set_markdown("# Lista na sobotę\n- mleko\n");
    assert!(!share.title_optional());
    assert_eq!(share.text(), "# Lista na sobotę\n- mleko");

    // No title at all: neither.
    share.set_title("");
    share.set_markdown("- mleko\n");
    assert!(!share.title_optional());
}

#[test]
fn share_empty_and_too_long() {
    let mut share = QrShare::new();
    assert_eq!(share.state(), ShareState::Empty);
    assert_eq!(share.state_str(), "empty");

    share.set_title("Pusta");
    share.set_markdown("---\ntags: dom\n---\n");
    assert_eq!(share.state(), ShareState::Empty);
    assert_eq!(share.count(), 0);
    assert_eq!(share.part_text(), "");

    // 21 codes' worth: refused, never cut; the codes it would take are told.
    let too_many = MAX_CODES + 1;
    let huge = "x".repeat(MAX_BYTES * MAX_CODES + 10);
    share.set_markdown(&huge);
    assert_eq!(share.state(), ShareState::TooLong);
    assert_eq!(share.state_str(), "tooLong");
    assert_eq!(share.count(), 0);
    assert_eq!(share.codes_needed(), too_many);
    assert_eq!(share.part_text(), "");
    assert_eq!(QrShare::max_codes(), MAX_CODES);
}

#[test]
fn share_walks_the_codes() {
    let mut share = QrShare::new();
    let mut note = String::new();
    for i in 1..=200 {
        note.push_str(&format!(
            "- [ ] Zadanie {i}: zadzwonić do pani Łucji w sprawie żółtej ściany\n"
        ));
    }
    share.set_markdown(&note);
    assert_eq!(share.state(), ShareState::Ok);
    assert!(share.count() >= 4);
    assert_eq!(share.codes_needed(), share.count());

    share.take_events(); // clear setup events
    let mut joined = share.part_text().to_owned();
    let mut part_events = 0usize;
    for i in 1..share.count() {
        share.next();
        assert_eq!(share.index(), i);
        joined.push_str(share.part_text());
        part_events += share
            .take_events()
            .into_iter()
            .filter(|&e| e == ShareEvent::PartChanged)
            .count();
    }
    assert_eq!(joined, share.text());
    assert_eq!(part_events, share.count() - 1);

    // At the last code, next() does nothing and emits no event.
    share.next();
    assert_eq!(share.index(), share.count() - 1);
    assert!(share.take_events().is_empty());

    share.set_index(-5);
    assert_eq!(share.index(), 0);
    share.set_index(1000);
    assert_eq!(share.index(), share.count() - 1);
    share.previous();
    assert_eq!(share.index(), share.count() - 2);

    // Another text: from the first code again.
    share.set_with_title(false);
    share.set_title("Remont");
    assert_eq!(share.index(), share.count() - 2); // no title in the text: the same text
    share.set_with_title(true);
    assert_eq!(share.index(), 0);
    assert!(share.part_text().starts_with("# Remont\n\n"));
}

#[test]
fn share_block_references() {
    let mut blocks = MapQrHost::new();
    blocks.insert("abc123", "zadzwonić do Łucji");
    let host: Rc<dyn QrHost> = Rc::new(blocks);

    let mut share = QrShare::new();
    share.set_markdown("- Pamiętaj: ((abc123))\n");
    share.set_plain_text(true);
    assert_eq!(share.text(), "• Pamiętaj: ((abc123))"); // no host: as written
    share.set_host(Some(host.clone()));
    assert_eq!(share.text(), "• Pamiętaj: zadzwonić do Łucji");

    // Re-setting the same host does nothing.
    share.take_events();
    share.set_host(Some(host));
    assert!(share.take_events().is_empty());

    // Clearing the host restores raw block references in plain text mode.
    share.set_host(None);
    assert_eq!(share.text(), "• Pamiętaj: ((abc123))");
}

#[test]
fn share_host_ignored_in_markdown_mode() {
    let mut blocks = MapQrHost::new();
    blocks.insert("id1", "rozwiązany tekst");
    let host: Rc<dyn QrHost> = Rc::new(blocks);

    let mut share = QrShare::new();
    share.set_markdown("- Zobacz ((id1))\n");
    share.take_events();
    share.set_host(Some(host));
    // In Markdown mode, changing host emits HostChanged only and does not touch text.
    assert_eq!(share.take_events(), vec![ShareEvent::HostChanged]);
    assert_eq!(share.text(), "- Zobacz ((id1))");
}

// --- QrCodeView ----------------------------------------------------------------------------------

#[test]
fn view_code() {
    let mut view = QrCodeView::new();
    assert_eq!(view.modules(), 0);
    assert_eq!(view.version(), 0);
    assert_eq!(view.module_pixels(), 0);

    view.set_text("Zażółć gęślą jaźń");
    let code_changes = view
        .take_events()
        .into_iter()
        .filter(|&e| e == ViewEvent::CodeChanged)
        .count();
    assert_eq!(code_changes, 1);
    assert!(view.version() >= 1);
    assert_eq!(view.modules(), view.version() * 4 + 17);

    // Same text: nothing new.
    view.set_text("Zażółć gęślą jaźń");
    assert!(view.take_events().is_empty());

    // Too long for one code: cleared.
    let too_long = "x".repeat(MAX_BYTES + 1);
    view.set_text(&too_long);
    assert_eq!(view.modules(), 0);
    assert_eq!(view.version(), 0);
    assert_eq!(view.module_pixels(), 0);
    assert!(view.paint_plan().is_none());
}

#[test]
fn pixels_per_module_rows() {
    let rows: &[(&str, i32, f64, f64, i32)] = &[
        ("version 1, 290 px", 21, 290.0, 1.0, 10),
        ("version 1, 289 px", 21, 289.0, 1.0, 9),
        ("version 40, phone", 177, 328.0, 3.0, 5),
        ("version 40, 1.25", 177, 712.0, 1.25, 4),
        ("version 40, small", 177, 100.0, 1.0, 1),
        ("exact at 1.2", 21, 290.0 / 1.2, 1.2, 10),
        ("no code", 0, 300.0, 1.0, 0),
        ("negative modules", -5, 300.0, 1.0, 0),
        ("negative side", 21, -50.0, 1.0, 1),
    ];
    for &(name, modules, side, ratio, expected) in rows {
        assert_eq!(pixels_per_module(modules, side, ratio), expected, "{name}");
    }
}

#[test]
fn picture_reads_back() {
    let text = "# Zakupy\n\n- [ ] mleko 🥛\n- [ ] chleb";
    let code = encode(text).expect("encodes");
    let pic = picture(&code, 3).expect("picture");
    assert_eq!(pic.width, (code.size + 2 * QUIET_ZONE) * 3);
    assert_eq!(pic.height, pic.width);
    assert_eq!(pic.pixel(0, 0), 255); // quiet zone

    let decoded =
        qrdecode::decode(code.size, &sampled_picture(&pic, code.size, 3.0)).expect("decodes");
    assert_eq!(String::from_utf8(decoded.bytes).unwrap(), text);

    assert!(picture(&Code::default(), 3).is_none());
    assert!(picture(&code, 0).is_none());
}

#[test]
fn paint_reads_back_rows() {
    let full = "z".repeat(MAX_BYTES);
    let rows: &[(&str, &str, i32, i32)] = &[
        ("short, square", "Ala ma kota", 300, 300),
        ("short, wide", "Ala ma kota", 420, 250),
        ("full code", &full, 740, 740),
        ("polish, odd size", "Zażółć gęślą jaźń — notatka", 333, 347),
    ];
    for &(name, text, width, height) in rows {
        let mut view = QrCodeView::new();
        view.set_size(f64::from(width), f64::from(height));
        view.set_text(text);
        let total = view.modules() + 2 * QUIET_ZONE;
        assert_eq!(
            view.module_pixels(),
            1.max(width.min(height) / total),
            "{name}"
        );

        let canvas = view.paint_to_buffer().expect("painted");
        assert_eq!((canvas.width, canvas.height), (width, height), "{name}");
        let origin = light_square(&canvas).expect("light square");
        let side = total * view.module_pixels();
        assert_eq!(origin, ((width - side) / 2, (height - side) / 2), "{name}");
        // Outside the square nothing is painted.
        let alpha_corner = canvas.pixel(0, 0)[3];
        assert_eq!(
            alpha_corner,
            if origin == (0, 0) { 255 } else { 0 },
            "{name}"
        );

        let decoded = qrdecode::decode(
            view.modules(),
            &sampled_rgba(
                &canvas,
                origin,
                view.modules(),
                f64::from(view.module_pixels()),
            ),
        )
        .expect("decodes");
        assert_eq!(String::from_utf8(decoded.bytes).unwrap(), text, "{name}");

        // Whole pixels: every pixel of the square is pure black or pure white, never grey.
        let mut y = origin.1;
        while y < origin.1 + side {
            for x in origin.0..origin.0 + side {
                let [r, g, b, a] = canvas.pixel(x, y);
                assert_eq!(a, 255, "{name} at ({x}, {y})");
                assert!(
                    (r == 0 && g == 0 && b == 0) || (r == 255 && g == 255 && b == 255),
                    "{name}: grey ({r}, {g}, {b}) at ({x}, {y})"
                );
            }
            y += 7;
        }
    }
}

#[test]
fn paint_at_fractional_dpr() {
    let mut view = QrCodeView::new();
    view.set_size(240.0, 240.0);
    view.set_device_pixel_ratio(1.25);
    view.set_text("Żółta gęś");
    let plan = view.paint_plan().expect("plan");
    assert_eq!(plan.canvas_width_px, 300);
    assert_eq!(plan.canvas_height_px, 300);
    assert_eq!(
        view.module_pixels(),
        pixels_per_module(view.modules(), 240.0, 1.25)
    );
    let logical_bg = plan.background.to_logical(plan.device_pixel_ratio);
    assert!((logical_bg.width * 1.25 - f64::from(plan.background.width)).abs() < 1e-9);

    let canvas = plan.rasterize();
    let origin = light_square(&canvas).expect("light square");
    let decoded = qrdecode::decode(
        view.modules(),
        &sampled_rgba(
            &canvas,
            origin,
            view.modules(),
            f64::from(view.module_pixels()),
        ),
    )
    .expect("decodes");
    assert_eq!(String::from_utf8(decoded.bytes).unwrap(), "Żółta gęś");
}
