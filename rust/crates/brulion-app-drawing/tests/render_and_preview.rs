mod common;

use std::collections::HashSet;
use std::f64::consts::FRAC_PI_2;

use brulion_app_drawing::preview::{
    MAX_PREVIEW_SIDE, PDF_THUMBNAIL_DEFAULT_SIDE, PDF_THUMBNAIL_MAX_SIDE, PDF_THUMBNAIL_MIN_SIDE,
    PreviewInput, PreviewPlan, add_embedded_pictures, drawing_export_candidates,
    drawing_preview_url, fitted_preview_size, frame_around, is_drawing_path, is_pdf_preview_path,
    looks_dark, parse_drawing_provider_id, parse_pdf_provider_id, pdf_page_url,
    plan_drawing_preview, provider_id_from_url, safe_absolute_path,
};
use brulion_app_drawing::render::{
    Affine2D, Color, DrawCommand, TextFontConfig, dark_image, dark_picture_key,
    decode_picture_data_url, element_draw_commands, file_id_of_picture_key, paper_plan,
    path_bounds, plan_drawing_render, prepare, stroke_path, translate_path,
};
use brulion_drawing::drawingfile::read_drawing_file;
use brulion_drawing::edit::TextMetrics;
use brulion_drawing::excalidrawmd::embedded_file_entry;
use brulion_drawing::geom::{Point, Rect, Size};
use brulion_drawing::geometry::{DRAWING_HATCH_LINES, MAX_HATCH_LINES};
use brulion_drawing::model::{
    Arrowhead, Background, Drawing, Element, ElementType, FillStyle, PaperTheme, StrokePoint,
    TextAlign, read_drawing,
};
use brulion_drawing::palette::{Ink, Rgba, dark_color, dark_rgba};
use brulion_drawing::svgwrite::picture_rect;
use brulion_util::pixels::{Pixels, encoded_png, from_straight_rgba, straight_rgba};

use common::{fixture, foreign_picture_svg, ink_file, shapes_file, solid_pixels, unreadable_svg};

#[test]
fn color_affine_and_path_helpers() {
    assert_eq!(
        Color::from_css_hex("#12345680").unwrap().hex_argb(),
        "#80123456"
    );
    assert!(Color::from_css_hex("granatowy").is_none());
    assert_eq!(
        Color::from_qt_string("#801f2430").unwrap().name(),
        "#801f2430"
    );
    assert_eq!(Color::rgb(0x1f, 0x24, 0x30).name(), "#1f2430");
    let ink_c = Color::from_ink(&Ink {
        color: "#ff0000".to_owned(),
        opacity: 50,
    });
    assert_eq!((ink_c.r, ink_c.g, ink_c.b), (255, 0, 0));
    assert!((i32::from(ink_c.a) - 128).abs() <= 1);

    // Affine2D compose and invert.
    let mut t = Affine2D::identity();
    t.translate(100.0, 50.0);
    t.rotate_radians(FRAC_PI_2);
    t.scale(2.0, 3.0);
    let inv = t.inverted().expect("invertible");
    let p = Point::new(12.5, -7.25);
    let back = inv.map_point(t.map_point(p));
    assert!((back.x - p.x).abs() < 1e-9 && (back.y - p.y).abs() < 1e-9);
    let singular = Affine2D {
        m11: 0.0,
        m12: 0.0,
        m21: 0.0,
        m22: 0.0,
        dx: 5.0,
        dy: 6.0,
    };
    assert!(singular.inverted().is_none());

    // stroke_path, path_bounds, translate_path.
    let stroke = Element {
        points: vec![
            StrokePoint {
                x: 10.0,
                y: 20.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 110.0,
                y: 20.0,
                pressure: 0.5,
            },
        ],
        ..Element::default()
    };
    let mut path = stroke_path(&stroke);
    assert!(!path.is_empty());
    let b0 = path_bounds(&path);
    assert!(!b0.is_null());
    translate_path(&mut path, Point::new(50.0, -10.0));
    let b1 = path_bounds(&path);
    assert!((b1.left() - (b0.left() + 50.0)).abs() < 1e-9);
    assert!((b1.top() - (b0.top() - 10.0)).abs() < 1e-9);

    // TextFontConfig.
    let fonts = TextFontConfig::new("Inter", "JetBrains Mono");
    assert_eq!(fonts.family_for(2, "sans", "mono"), "Inter");
    assert_eq!(fonts.family_for(3, "sans", "mono"), "JetBrains Mono");
    assert_eq!(fonts.family_for(8, "sans", "mono"), "JetBrains Mono");
    let empty = TextFontConfig::default();
    assert_eq!(
        empty.family_for(2, "DefaultSans", "DefaultMono"),
        "DefaultSans"
    );
    assert_eq!(
        empty.family_for(3, "DefaultSans", "DefaultMono"),
        "DefaultMono"
    );
    assert_eq!(TextFontConfig::pixel_size(0.2), 1);
    assert_eq!(TextFontConfig::pixel_size(5000.0), 1000);
    assert_eq!(TextFontConfig::pixel_size(19.6), 20);

    // Picture key helpers.
    let key = dark_picture_key("file123");
    assert_eq!(file_id_of_picture_key(&key), "file123");
    assert_eq!(file_id_of_picture_key("plain"), "plain");
}

#[test]
fn paper_plan_draw_commands_render_plan_and_hatch_budget() {
    let mut d = read_drawing(&shapes_file()).unwrap();
    d.background = Background::Grid;
    let plan = paper_plan(
        &d,
        false,
        &Affine2D::identity(),
        Size::new(400.0, 300.0),
        2.0,
    );
    assert_eq!(plan.paper_color.hex_rgb(), "#ffffff");
    assert!(!plan.horizontal_lines.is_empty());
    assert!(!plan.vertical_lines.is_empty());
    // Zoomed way out (< 6px spacing): lines suppressed.
    let mut tiny = Affine2D::identity();
    tiny.scale(0.1, 0.1);
    let zoomed_out = paper_plan(&d, true, &tiny, Size::new(400.0, 300.0), 1.0);
    assert_eq!(zoomed_out.paper_color.hex_rgb(), "#121212");
    assert!(zoomed_out.horizontal_lines.is_empty());
    assert!(zoomed_out.vertical_lines.is_empty());

    // Render plan: empty pixels -> None; natural size & aspect-fitted box.
    let ink_doc = read_drawing(&ink_file(PaperTheme::Auto)).unwrap();
    assert!(
        plan_drawing_render(
            &ink_doc,
            (0, 0),
            false,
            None,
            &HashSet::new(),
            &TextMetrics::default(),
        )
        .is_none()
    );
    let rect = picture_rect(&ink_doc);
    let light_plan = plan_drawing_render(
        &ink_doc,
        (rect.width() as u32, rect.height() as u32),
        false,
        None,
        &HashSet::new(),
        &TextMetrics::default(),
    )
    .unwrap();
    assert_eq!(light_plan.paper.paper_color.hex_rgb(), "#ffffff");
    assert_eq!(light_plan.elements.len(), 1);
    let dark_plan = plan_drawing_render(
        &ink_doc,
        (rect.width() as u32, rect.height() as u32 * 3),
        true,
        None,
        &HashSet::new(),
        &TextMetrics::default(),
    )
    .unwrap();
    assert_eq!(dark_plan.paper.paper_color.hex_rgb(), "#121212");
    let mapped_mid = dark_plan.scene_to_image.map_point(Point::new(200.0, 100.0));
    assert!((mapped_mid.y - (rect.height() * 1.5 + (100.0 - rect.center().y))).abs() < 1.0);

    // Arrow, centered text, image and image placeholder draw commands.
    let arrow = Element {
        r#type: ElementType::Arrow,
        id: "strzalka".to_owned(),
        points: vec![
            StrokePoint {
                x: 0.0,
                y: 0.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 100.0,
                y: 0.0,
                pressure: 0.5,
            },
        ],
        end_arrowhead: Arrowhead::Triangle,
        ..Element::default()
    };
    let arrow_cmds = element_draw_commands(
        &arrow,
        &prepare(&arrow, MAX_HATCH_LINES),
        false,
        false,
        false,
        &TextMetrics::default(),
    );
    assert!(
        arrow_cmds
            .iter()
            .any(|c| matches!(c, DrawCommand::StrokePath { .. }))
    );
    assert!(
        arrow_cmds
            .iter()
            .any(|c| matches!(c, DrawCommand::FillPath { .. }))
    );

    let txt = Element {
        r#type: ElementType::Text,
        id: "t".to_owned(),
        r#box: Rect::new(100.0, 200.0, 160.0, 30.0),
        text: "Zażółć\nDruga".to_owned(),
        text_align: TextAlign::Center,
        font_size: 20.0,
        line_height: 1.25,
        ..Element::default()
    };
    let txt_cmds = element_draw_commands(
        &txt,
        &prepare(&txt, MAX_HATCH_LINES),
        true,
        false,
        false,
        &TextMetrics::default(),
    );
    assert_eq!(txt_cmds.len(), 2);
    if let DrawCommand::DrawText { color, .. } = &txt_cmds[0] {
        assert_eq!(color.hex_rgb(), dark_color("#1f2430", "#1f2430"));
    } else {
        panic!("expected DrawText");
    }

    let img = Element {
        r#type: ElementType::Image,
        id: "img".to_owned(),
        file_id: "f1".to_owned(),
        r#box: Rect::new(0.0, 0.0, 120.0, 80.0),
        ..Element::default()
    };
    let prep_img = prepare(&img, MAX_HATCH_LINES);
    let placeholder_cmds = element_draw_commands(
        &img,
        &prep_img,
        false,
        false,
        false,
        &TextMetrics::default(),
    );
    assert!(matches!(
        placeholder_cmds[0],
        DrawCommand::DrawImagePlaceholder { .. }
    ));
    let backdrop_cmds =
        element_draw_commands(&img, &prep_img, true, true, true, &TextMetrics::default());
    assert!(matches!(
        backdrop_cmds[0],
        DrawCommand::DrawImage {
            dark_backdrop: true,
            ..
        }
    ));

    // Data URL decoding from Drawing::files.
    let mut files = brulion_qtjson::Object::new();
    let png = encoded_png(&solid_pixels(4, 4, Color::rgb(10, 20, 30)));
    files.insert("f1", embedded_file_entry("f1", &png).unwrap());
    let decoded = decode_picture_data_url(&files, "f1").unwrap();
    assert_eq!(decoded.mime_type, "image/png");
    assert_eq!(decoded.bytes, png);
    assert!(!decoded.is_svg);
    assert!(decode_picture_data_url(&files, "missing").is_none());

    // Hostile 300 huge cross-hatched squares stay within DRAWING_HATCH_LINES budget.
    let mut hostile = Drawing::default();
    for i in 0..300 {
        hostile.strokes.push(Element {
            r#type: ElementType::Rectangle,
            id: format!("k{i}"),
            r#box: Rect::new(0.0, 0.0, 55_000.0, 55_000.0),
            width: 0.05,
            fill: "#ffc9c9".to_owned(),
            fill_style: FillStyle::CrossHatch,
            ..Element::default()
        });
    }
    let hostile_plan = plan_drawing_render(
        &hostile,
        (400, 400),
        false,
        None,
        &HashSet::new(),
        &TextMetrics::default(),
    )
    .unwrap();
    assert!(hostile_plan.total_hatch_lines <= DRAWING_HATCH_LINES);
    assert_eq!(hostile_plan.elements.len(), 300);
}

#[test]
fn dark_image_matches_dark_rgba_and_preserves_alpha() {
    let colours = [
        (255u8, 255u8, 255u8, 255u8),
        (0x1f, 0x24, 0x30, 255),
        (0xe0, 0x31, 0x31, 255),
        (0xff, 0xd4, 0x3b, 255),
        (0, 0, 0, 255),
        (0x2f, 0x9e, 0x44, 255),
        (0x12, 0x34, 0x56, 255),
        (0xc9, 0xd3, 0xe0, 255),
    ];
    let mut rgba = Vec::with_capacity(colours.len() * 4);
    for (r, g, b, a) in colours {
        rgba.extend_from_slice(&[r, g, b, a]);
    }
    let light = from_straight_rgba(4, 2, rgba);
    let dark = dark_image(&light);
    assert_eq!((dark.width, dark.height), (4, 2));
    let out = straight_rgba(&dark);
    for (i, &(r, g, b, a)) in colours.iter().enumerate() {
        let expected = dark_rgba(Rgba::new(
            i32::from(r),
            i32::from(g),
            i32::from(b),
            i32::from(a),
        ));
        assert_eq!(out[i * 4], expected.r as u8);
        assert_eq!(out[i * 4 + 1], expected.g as u8);
        assert_eq!(out[i * 4 + 2], expected.b as u8);
        assert_eq!(out[i * 4 + 3], 255);
    }

    let translucent = from_straight_rgba(1, 1, vec![255, 255, 255, 128]);
    let dark_translucent = dark_image(&translucent);
    assert_eq!(straight_rgba(&dark_translucent)[3], 128);
    assert!(dark_image(&Pixels::default()).is_null());
}

#[test]
fn preview_urls_path_safety_fitting_looks_dark_and_routing() {
    // URL building, provider id extraction and Polish path roundtrip.
    let path = "/vault/Rysunek ćwiczenia #1 (100%).svg";
    let url = drawing_preview_url(path, "123-456", true);
    let id = provider_id_from_url(&url, "drawing").expect("drawing id");
    let parsed = parse_drawing_provider_id(id).expect("valid request");
    assert_eq!(parsed.path, path);
    assert!(parsed.dark);
    assert!(parsed.embedded.is_empty());

    // Embedded `f=` entries keep safe absolute paths and drop relative / `..` / empty fileId.
    let with_f = format!(
        "{id}&f=a1%3A%2Fvault%2Fimg.png&f=bad1%3Arel.png&f=bad2%3A%2Ftmp%2F..%2Fx.png&f=%3A%2Fvault%2Fno_id.png"
    );
    let parsed_f = parse_drawing_provider_id(&with_f).unwrap();
    assert_eq!(
        parsed_f.embedded,
        vec![("a1".to_owned(), "/vault/img.png".to_owned())]
    );

    // Refused drawing provider ids.
    for bad in [
        "",
        "assets%2FRysunek.svg?dark=1",
        "%2Ftmp%2F..%2Fetc%2Fpasswd.svg?dark=0",
        "%2Fetc%2Fpasswd?v=1",
        "%2Ftmp%2Fa%00b.svg",
    ] {
        assert!(parse_drawing_provider_id(bad).is_none(), "bad id: {bad}");
    }

    assert!(safe_absolute_path("C:/Users/notes/a.svg"));
    assert!(!safe_absolute_path("relative/a.svg"));
    assert!(!safe_absolute_path("/a/../b.svg"));
    assert!(is_drawing_path("/a/b.EXCALIDRAW"));
    assert!(is_drawing_path("/a/b.md"));
    assert!(is_pdf_preview_path("/a/wykład.PDF"));
    assert!(!is_pdf_preview_path("/a/wykład.svg"));

    // PDF thumbnail URL & clamping.
    let pdf_url = pdf_page_url("/vault/Wykład ćwiczenia.pdf", 2, "10-20");
    let pdf_id = provider_id_from_url(&pdf_url, "pdfpage").unwrap();
    let pdf_req = parse_pdf_provider_id(pdf_id, 0, 0).unwrap();
    assert_eq!(pdf_req.path, "/vault/Wykład ćwiczenia.pdf");
    assert_eq!(pdf_req.page, 2);
    assert_eq!(pdf_req.target_side, PDF_THUMBNAIL_DEFAULT_SIDE);
    assert_eq!(
        parse_pdf_provider_id(pdf_id, 4, 0).unwrap().target_side,
        PDF_THUMBNAIL_MIN_SIDE
    );
    assert_eq!(
        parse_pdf_provider_id(pdf_id, 9999, 0).unwrap().target_side,
        PDF_THUMBNAIL_MAX_SIDE
    );
    let bad_page_url = pdf_page_url("/vault/a.pdf", 0, "1");
    assert!(
        parse_pdf_provider_id(
            provider_id_from_url(&bad_page_url, "pdfpage").unwrap(),
            100,
            100
        )
        .is_none()
    );

    // fitted_preview_size & frame_around.
    assert!(fitted_preview_size(Size::new(0.0, 10.0), 100, 100).is_none());
    assert_eq!(
        fitted_preview_size(Size::new(240.0, 230.0), 120, 0),
        Some((120, 115))
    );
    let capped = fitted_preview_size(Size::new(800.0, 400.0), 100_000, 100_000).unwrap();
    assert!(capped.0 <= MAX_PREVIEW_SIDE && capped.1 <= MAX_PREVIEW_SIDE);
    let frame = frame_around(Rect::new(10.0, 20.0, 100.0, 80.0), 240, 230);
    assert_eq!(frame.center(), Point::new(60.0, 60.0));
    assert_eq!(frame.width(), 240.0);
    assert_eq!(frame.height(), 230.0);

    // looks_dark on white vs dark paper.
    assert!(!looks_dark(&solid_pixels(
        20,
        20,
        Color::rgb(255, 255, 255)
    )));
    assert!(looks_dark(&solid_pixels(
        20,
        20,
        Color::rgb(0x12, 0x12, 0x12)
    )));
    assert!(!looks_dark(&Pixels::default()));

    // Export candidates beside Obsidian plugin `.excalidraw.md` and plain `.md`.
    assert_eq!(
        drawing_export_candidates("/v/Szkic ćwiczeń.excalidraw.md"),
        vec![
            "/v/Szkic ćwiczeń.excalidraw.svg",
            "/v/Szkic ćwiczeń.excalidraw.png",
            "/v/Szkic ćwiczeń.svg",
            "/v/Szkic ćwiczeń.png",
        ]
    );
    assert!(drawing_export_candidates("/v/x.svg").is_empty());

    // add_embedded_pictures inserts valid pictures and skips bad paths.
    let mut mixed_doc = read_drawing_file(&fixture("obsidian_mixed.excalidraw.md"))
        .unwrap()
        .drawing;
    let green_png = encoded_png(&solid_pixels(8, 8, Color::rgb(0x2f, 0x9e, 0x44)));
    add_embedded_pictures(
        &mut mixed_doc,
        &[
            ("a1b2c3d4e5f60718".to_owned(), "/v/p.png".to_owned()),
            ("bad".to_owned(), "rel.png".to_owned()),
        ],
        |p| (p == "/v/p.png").then(|| green_png.clone()),
    );
    assert!(mixed_doc.files.contains_key("a1b2c3d4e5f60718"));
    assert!(!mixed_doc.files.contains_key("bad"));

    // plan_drawing_preview routing across all drawing types.
    // 1) Editable SVG with Excalidraw's own 240x230 frame.
    let freedraw_svg = fixture("excalidraw_freedraw.svg");
    let plan = plan_drawing_preview(PreviewInput {
        bytes: &freedraw_svg,
        parsed: None,
        app_dark: true,
        requested_width: 120,
        requested_height: 0,
        own_svg_size: Some((240, 230)),
        export_bytes: None,
    });
    match plan {
        PreviewPlan::RenderScene {
            dark,
            natural,
            target,
            ..
        } => {
            assert!(dark);
            assert_eq!(natural, (240, 230));
            assert_eq!(target, (120, 115));
        }
        other => panic!("expected RenderScene, got {other:?}"),
    }

    // 2) Non-editable SVG with embedded web page: RenderOwnSvg with dark_svg_bytes.
    let foreign_svg = foreign_picture_svg();
    let plan = plan_drawing_preview(PreviewInput {
        bytes: &foreign_svg,
        parsed: None,
        app_dark: true,
        requested_width: 0,
        requested_height: 0,
        own_svg_size: Some((120, 60)),
        export_bytes: None,
    });
    match plan {
        PreviewPlan::RenderOwnSvg {
            dark,
            dark_svg_bytes,
            ..
        } => {
            assert!(dark);
            assert!(dark_svg_bytes.is_some());
        }
        other => panic!("expected RenderOwnSvg, got {other:?}"),
    }

    // 3) Unreadable/corrupt SVG falls back to its own SVG picture.
    let broken_svg = unreadable_svg(ink_file(PaperTheme::Auto));
    assert!(matches!(
        plan_drawing_preview(PreviewInput {
            bytes: &broken_svg,
            parsed: None,
            app_dark: true,
            requested_width: 0,
            requested_height: 0,
            own_svg_size: None,
            export_bytes: None,
        }),
        PreviewPlan::RenderOwnSvg { dark: true, .. }
    ));

    // 4) Plugin drawing with frame: RenderScene preview without export, RenderOwnPng with PNG export.
    let plugin_frame = fixture("obsidian_frame.excalidraw.md");
    assert!(matches!(
        plan_drawing_preview(PreviewInput {
            bytes: &plugin_frame,
            parsed: None,
            app_dark: true,
            requested_width: 0,
            requested_height: 0,
            own_svg_size: None,
            export_bytes: None,
        }),
        PreviewPlan::RenderScene { dark: true, .. }
    ));
    assert!(matches!(
        plan_drawing_preview(PreviewInput {
            bytes: &plugin_frame,
            parsed: None,
            app_dark: false,
            requested_width: 0,
            requested_height: 0,
            own_svg_size: None,
            export_bytes: Some(&green_png),
        }),
        PreviewPlan::RenderOwnPng { dark: false, .. }
    ));

    // 5) Empty bytes -> PreviewPlan::None.
    assert_eq!(
        plan_drawing_preview(PreviewInput {
            bytes: &[],
            parsed: None,
            app_dark: false,
            requested_width: 0,
            requested_height: 0,
            own_svg_size: None,
            export_bytes: None,
        }),
        PreviewPlan::None
    );
}
