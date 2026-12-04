//! tst_atrament_text_fonts ported: faces' names, weights and styles, CSS matching, fallback,
//! the generation counter, metrics, malformed data, files and folders. (The C++ row asking for a
//! lone surrogate's face is left out: a `char` cannot be one.)

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use atrament_text::*;
use support::{BundledFonts, font_path, load_face, read_font};

#[test]
fn face_info() {
    let rows: &[(&str, &str, &str, u16, FontStyle, bool)] = &[
        (
            "ui/BrulionInter-Regular.ttf",
            "Brulion Inter",
            "BrulionInter-Regular",
            400,
            FontStyle::Normal,
            false,
        ),
        (
            "ui/BrulionInter-Medium.ttf",
            "Brulion Inter",
            "BrulionInter-Medium",
            500,
            FontStyle::Normal,
            false,
        ),
        (
            "ui/BrulionInter-SemiBold.ttf",
            "Brulion Inter",
            "BrulionInter-SemiBold",
            600,
            FontStyle::Normal,
            false,
        ),
        (
            "ui/BrulionInter-Bold.ttf",
            "Brulion Inter",
            "BrulionInter-Bold",
            700,
            FontStyle::Normal,
            false,
        ),
        (
            "ui/BrulionInter-Italic.ttf",
            "Brulion Inter",
            "BrulionInter-Italic",
            400,
            FontStyle::Italic,
            false,
        ),
        (
            "ui/BrulionInter-BoldItalic.ttf",
            "Brulion Inter",
            "BrulionInter-BoldItalic",
            700,
            FontStyle::Italic,
            false,
        ),
        (
            "ui/BrulionLiterata-Italic.ttf",
            "Brulion Literata",
            "BrulionLiterata-Italic",
            400,
            FontStyle::Italic,
            false,
        ),
        (
            "ui/BrulionLiterata-Bold.ttf",
            "Brulion Literata",
            "BrulionLiterata-Bold",
            700,
            FontStyle::Normal,
            false,
        ),
        (
            "ui/BrulionJetBrainsMono-Regular.ttf",
            "Brulion JetBrains Mono",
            "BrulionJetBrainsMono-Regular",
            400,
            FontStyle::Normal,
            true,
        ),
        (
            "ui/BrulionJetBrainsMono-Bold.ttf",
            "Brulion JetBrains Mono",
            "BrulionJetBrainsMono-Bold",
            700,
            FontStyle::Normal,
            true,
        ),
        // Not post.isFixedPitch, though its glyphs are all as wide.
        (
            "BrulionEmoji.ttf",
            "Brulion Emoji",
            "BrulionEmoji-Regular",
            400,
            FontStyle::Normal,
            false,
        ),
        (
            "BrulionMath.otf",
            "Brulion Math",
            "BrulionMath-Regular",
            400,
            FontStyle::Normal,
            false,
        ),
    ];
    for &(file, family, postscript, weight, style, monospace) in rows {
        let mut fonts = FontCollection::new();
        let faces = fonts.add_font_file(font_path(file));
        assert_eq!(faces.len(), 1, "{file}");
        assert_eq!(fonts.face_count(), 1);
        let info = fonts.face_info(faces[0]);
        assert_eq!(info.family, family, "{file}");
        assert_eq!(info.postscript_name, postscript, "{file}");
        assert_eq!(info.weight.0, weight, "{file}");
        assert_eq!(info.style, style, "{file}");
        assert_eq!(info.monospace, monospace, "{file}");
        assert!(fonts.font(faces[0]).is_some());
        assert!(fonts.units_per_em(faces[0]) >= 16);
    }
}

#[test]
fn matching() {
    let b = BundledFonts::new();
    assert!(b.all_loaded());
    let inter = "Brulion Inter";
    let rows: &[(&str, &str, u16, FontStyle, &str)] = &[
        (
            "regular",
            inter,
            400,
            FontStyle::Normal,
            "BrulionInter-Regular",
        ),
        (
            "case-insensitive",
            "bRULION inter",
            400,
            FontStyle::Normal,
            "BrulionInter-Regular",
        ),
        ("bold", inter, 700, FontStyle::Normal, "BrulionInter-Bold"),
        (
            "650: heavier first above 500",
            inter,
            650,
            FontStyle::Normal,
            "BrulionInter-Bold",
        ),
        (
            "550",
            inter,
            550,
            FontStyle::Normal,
            "BrulionInter-SemiBold",
        ),
        (
            "450: up to 500 first",
            inter,
            450,
            FontStyle::Normal,
            "BrulionInter-Medium",
        ),
        (
            "300: lighter first, then heavier",
            inter,
            300,
            FontStyle::Normal,
            "BrulionInter-Regular",
        ),
        (
            "900: nothing heavier",
            inter,
            900,
            FontStyle::Normal,
            "BrulionInter-Bold",
        ),
        ("100", inter, 100, FontStyle::Normal, "BrulionInter-Regular"),
        (
            "italic",
            inter,
            400,
            FontStyle::Italic,
            "BrulionInter-Italic",
        ),
        (
            "bold italic",
            inter,
            700,
            FontStyle::Italic,
            "BrulionInter-BoldItalic",
        ),
        (
            "italic before weight (500)",
            inter,
            500,
            FontStyle::Italic,
            "BrulionInter-Italic",
        ),
        (
            "italic before weight (600)",
            inter,
            600,
            FontStyle::Italic,
            "BrulionInter-BoldItalic",
        ),
        (
            "Literata 500: lighter when no heavier ≤ 500",
            "Brulion Literata",
            500,
            FontStyle::Normal,
            "BrulionLiterata-Regular",
        ),
        (
            "Literata 600 italic",
            "Brulion Literata",
            600,
            FontStyle::Italic,
            "BrulionLiterata-BoldItalic",
        ),
        (
            "mono without italic",
            "Brulion JetBrains Mono",
            700,
            FontStyle::Italic,
            "BrulionJetBrainsMono-Bold",
        ),
    ];
    for &(name, family, weight, style, postscript) in rows {
        let face = b.fonts.match_family(family, FontWeight(weight), style);
        assert_ne!(face, NO_FACE, "{name}");
        assert_eq!(
            b.fonts.face_info(face).postscript_name,
            postscript,
            "{name}"
        );
    }
}

/// One collection asked again (in another case, after a face was added): the same answers as
/// asked once, a new face counted as soon as it is there.
#[test]
fn matching_again() {
    let mut fonts = FontCollection::new();
    let regular = load_face(&mut fonts, "ui/BrulionInter-Regular.ttf");
    assert_ne!(regular, NO_FACE);
    let bold_weight = FontWeight::BOLD;
    assert_eq!(
        fonts.match_family("Brulion Inter", bold_weight, FontStyle::Normal),
        regular
    );
    assert_eq!(
        fonts.match_family("bRULION iNTER", bold_weight, FontStyle::Normal),
        regular
    );
    assert_eq!(
        fonts.match_family("Brulion Interx", bold_weight, FontStyle::Normal),
        NO_FACE
    );
    assert_eq!(
        fonts.match_family("Brulion Inte", bold_weight, FontStyle::Normal),
        NO_FACE
    );
    let bold = load_face(&mut fonts, "ui/BrulionInter-Bold.ttf");
    assert_ne!(bold, NO_FACE);
    assert_eq!(
        fonts.match_family("BRULION INTER", bold_weight, FontStyle::Normal),
        bold
    );
    assert_eq!(
        fonts.match_family("Brulion Inter", FontWeight::NORMAL, FontStyle::Normal),
        regular
    );
    assert_eq!(
        fonts.match_family("Brulion Inter", bold_weight, FontStyle::Italic),
        bold
    );
}

#[test]
fn unknown_family() {
    let b = BundledFonts::new();
    let normal = (FontWeight::NORMAL, FontStyle::Normal);
    assert_eq!(
        b.fonts.match_family("Comic Sans", normal.0, normal.1),
        NO_FACE
    );
    assert_eq!(b.fonts.match_family("", normal.0, normal.1), NO_FACE);
    assert_eq!(b.fonts.match_family("Brulion", normal.0, normal.1), NO_FACE);
    assert_eq!(
        FontCollection::new().match_family("Brulion Inter", normal.0, normal.1),
        NO_FACE
    );
}

#[test]
fn fallback() {
    let b = BundledFonts::new();
    let fonts = &b.fonts;
    assert_eq!(fonts.face_for('a', b.inter_regular), b.inter_regular);
    assert_eq!(fonts.face_for('ż', b.inter_regular), b.inter_regular);
    assert_eq!(fonts.face_for('Ź', b.literata_italic), b.literata_italic);
    assert!(!fonts.has_glyph(b.inter_regular, '👍'));
    assert_eq!(fonts.face_for('👍', b.inter_regular), b.emoji);
    assert_eq!(fonts.face_for('👍', b.inter_regular), b.emoji); // cached
    assert_eq!(fonts.face_for('\u{1F3FD}', b.inter_bold), b.emoji); // skin tone
    assert!(!fonts.has_glyph(b.inter_regular, '\u{2A06}'));
    assert_eq!(fonts.face_for('\u{2A06}', b.inter_regular), b.math); // ⨆
    assert_eq!(fonts.face_for('\u{1D49C}', b.literata_regular), b.math); // 𝒜
    assert_eq!(fonts.face_for('👍', NO_FACE), b.emoji);
    assert_eq!(fonts.face_for('a', NO_FACE), b.inter_regular); // any face that has it: the first
    assert_eq!(fonts.face_for('\u{10FFFD}', b.inter_regular), NO_FACE); // nobody has it
    assert!(fonts.has_glyph(b.emoji, '👍'));
    assert!(!fonts.has_glyph(NO_FACE, 'a'));
    // A fallback family loaded later: the cache is dropped.
    let mut late = FontCollection::new();
    let inter = load_face(&mut late, "ui/BrulionInter-Regular.ttf");
    late.set_fallback_families(&["Brulion Emoji"]);
    assert_eq!(late.face_for('👍', inter), NO_FACE);
    let emoji = load_face(&mut late, "BrulionEmoji.ttf");
    assert_eq!(late.face_for('👍', inter), emoji);
}

#[test]
fn fallback_without_families() {
    let mut fonts = FontCollection::new();
    let math = load_face(&mut fonts, "BrulionMath.otf");
    let inter = load_face(&mut fonts, "ui/BrulionInter-Regular.ttf");
    let emoji = load_face(&mut fonts, "BrulionEmoji.ttf");
    // No fallback families: any face with the glyph, in the order they were added.
    assert_eq!(fonts.face_for('😀', inter), emoji);
    assert_eq!(fonts.face_for('\u{2A06}', inter), math);
    // The fallback families come before the others.
    fonts.set_fallback_families(&["Brulion Inter"]);
    assert_eq!(fonts.face_for('\u{2A06}', math), math);
    assert_eq!(fonts.face_for('ł', math), inter);
}

/// A character asked for again after the fallback families changed: the new order answers, not
/// the cached answer of the old one.
#[test]
fn other_fallbacks_answer_anew() {
    let mut fonts = FontCollection::new();
    let emoji = load_face(&mut fonts, "BrulionEmoji.ttf");
    let literata = load_face(&mut fonts, "ui/BrulionLiterata-Regular.ttf");
    let inter = load_face(&mut fonts, "ui/BrulionInter-Regular.ttf");
    assert!(!fonts.has_glyph(emoji, 'ł'));
    fonts.set_fallback_families(&["Brulion Literata"]);
    assert_eq!(fonts.face_for('ł', emoji), literata);
    fonts.set_fallback_families(&["Brulion Inter", "Brulion Literata"]);
    assert_eq!(fonts.face_for('ł', emoji), inter);
}

/// generation(): what may change which face draws a text counts once; what changes nothing —
/// the same font again, in any buffer or by its path, bytes that are no font, a missing file —
/// does not.
#[test]
fn generation() {
    #[derive(Debug, Clone, Copy)]
    enum Change {
        NewFont,
        NewFontData,
        SameBytes,
        SameFontCopied,
        SameFontByPath,
        NewAndSame,
        SameSize,
        Malformed,
        MissingFile,
        Nothing,
        NewFallbacks,
        SameFallbacks,
    }
    use Change::*;
    let rows = [
        (NewFont, 1, 1),
        (NewFontData, 1, 1),
        (SameBytes, 0, 0),
        (SameFontCopied, 0, 0),
        (SameFontByPath, 0, 0),
        (NewAndSame, 1, 1),
        (SameSize, 1, 1),
        (Malformed, 0, 0),
        (MissingFile, 0, 0),
        (Nothing, 0, 0),
        (NewFallbacks, 1, 0),
        (SameFallbacks, 0, 0),
    ];
    for (change, generations, faces) in rows {
        let mut fonts = FontCollection::new();
        assert_eq!(fonts.generation(), 0);
        let inter = read_font("ui/BrulionInter-Regular.ttf");
        assert_eq!(
            fonts.add_fonts(&[FontSource::Bytes(inter.clone())]).len(),
            1
        );
        fonts.set_fallback_families(&["Brulion Emoji"]);
        let before = fonts.generation();
        assert_eq!(before, 2);
        let faces_before = fonts.face_count();
        let emoji = read_font("BrulionEmoji.ttf");
        match change {
            NewFont => {
                fonts.add_fonts(&[FontSource::Bytes(emoji)]);
            }
            NewFontData => {
                fonts.add_font_data(emoji);
            }
            SameBytes => {
                fonts.add_fonts(&[FontSource::Bytes(inter)]);
            }
            SameFontCopied => {
                fonts.add_fonts(&[FontSource::Bytes(Arc::new(inter.as_ref().clone()))]);
            }
            SameFontByPath => {
                fonts.add_fonts(&[FontSource::File(font_path("ui/BrulionInter-Regular.ttf"))]);
            }
            NewAndSame => {
                fonts.add_fonts(&[
                    FontSource::Bytes(emoji.clone()),
                    FontSource::Bytes(inter),
                    FontSource::Bytes(emoji),
                ]);
            }
            SameSize => {
                // Inter with its last byte changed: another file of the same size, never given
                // Inter's face.
                let mut other = inter.as_ref().clone();
                *other.last_mut().unwrap() ^= 0x01;
                assert_ne!(
                    fonts.add_fonts(&[FontSource::Bytes(Arc::new(other))]),
                    vec![0]
                );
            }
            Malformed => {
                fonts.add_fonts(&[FontSource::Bytes(Arc::new(vec![0x42; 100]))]);
            }
            MissingFile => {
                fonts.add_fonts(&[FontSource::File(PathBuf::from("/nonexistent/źdźbło.ttf"))]);
            }
            Nothing => {
                fonts.add_fonts(&[]);
            }
            NewFallbacks => fonts.set_fallback_families(&["Brulion Emoji", "Brulion Math"]),
            SameFallbacks => fonts.set_fallback_families(&["Brulion Emoji"]),
        }
        assert_eq!(fonts.generation() - before, generations, "{change:?}");
        assert_eq!(fonts.face_count() - faces_before, faces, "{change:?}");
    }
}

/// A character no face had: drawn by the font added later, from the next question on.
#[test]
fn add_fonts_finds_the_new_glyph() {
    let mut fonts = FontCollection::new();
    let inter = fonts.add_fonts(&[FontSource::File(font_path("ui/BrulionInter-Regular.ttf"))]);
    assert_eq!(inter.len(), 1);
    fonts.set_fallback_families(&["Brulion Emoji"]);
    assert_eq!(fonts.face_for('😀', inter[0]), NO_FACE);
    let zet = fonts.nominal_glyph(inter[0], 'ż');
    assert!(zet.is_some());
    let emoji = fonts.add_fonts(&[FontSource::Bytes(read_font("BrulionEmoji.ttf"))]);
    assert_eq!(emoji.len(), 1);
    assert_eq!(fonts.face_info(emoji[0]).family, "Brulion Emoji");
    assert_eq!(fonts.face_for('😀', inter[0]), emoji[0]);
    assert_eq!(fonts.face_for('ż', inter[0]), inter[0]);
    // The first face is the same face after: its id, its family, its glyphs.
    assert_eq!(fonts.face_info(inter[0]).family, "Brulion Inter");
    assert_eq!(fonts.nominal_glyph(inter[0], 'ż'), zet);
}

/// A font added again gives the faces it gave the first time, whichever way it comes.
#[test]
fn add_fonts_twice_gives_the_same_faces() {
    let mut fonts = FontCollection::new();
    let emoji = read_font("BrulionEmoji.ttf");
    let first = fonts.add_fonts(&[FontSource::Bytes(emoji.clone())]);
    assert_eq!(first.len(), 1);
    assert_eq!(fonts.add_fonts(&[FontSource::Bytes(emoji.clone())]), first);
    assert_eq!(fonts.add_font_data(Arc::new(emoji.as_ref().clone())), first);
    assert_eq!(fonts.add_font_file(font_path("BrulionEmoji.ttf")), first);
    assert_eq!(fonts.face_count(), 1);
    // Two sources at once: the faces of each, in their order.
    let math = read_font("BrulionMath.otf");
    let both = fonts.add_fonts(&[FontSource::Bytes(math), FontSource::Bytes(emoji)]);
    assert_eq!(both, vec![1, first[0]]);
}

#[test]
fn metrics() {
    let b = BundledFonts::new();
    let fonts = &b.fonts;
    assert_eq!(fonts.units_per_em(b.inter_regular), 2048);
    let inter = fonts.metrics(b.inter_regular);
    assert_eq!(inter.ascent, 1984.0 / 2048.0);
    assert_eq!(inter.descent, 494.0 / 2048.0);
    assert_eq!(inter.line_gap, 0.0);
    // post.underlinePosition −348, underlineThickness 140; OS/2 yStrikeoutPosition 671, size 140.
    assert_eq!(inter.underline_position, 348.0 / 2048.0);
    assert_eq!(inter.underline_thickness, 140.0 / 2048.0);
    assert_eq!(inter.strikeout_position, 671.0 / 2048.0);
    assert_eq!(inter.strikeout_thickness, 140.0 / 2048.0);
    assert_eq!(inter.x_height, 1118.0 / 2048.0);
    assert_eq!(inter.cap_height, 1490.0 / 2048.0);
    // Brulion Emoji's post table puts the underline 1244 units above the baseline: replaced.
    let emoji = fonts.metrics(b.emoji);
    assert_eq!(emoji.underline_position, emoji.descent / 2.0);
    assert_eq!(
        fonts.metrics(b.literata_regular).underline_position,
        100.0 / fonts.units_per_em(b.literata_regular) as f32
    );
    for face in 0..fonts.face_count() as FaceId {
        let m = fonts.metrics(face);
        let name = &fonts.face_info(face).postscript_name;
        assert!(m.ascent > 0.5 && m.ascent < 2.0, "{name}");
        assert!(m.descent > 0.0 && m.descent < 1.0, "{name}");
        assert!(m.line_gap >= 0.0, "{name}");
        assert!(m.underline_position > 0.0, "{name}");
        assert!(m.underline_thickness > 0.0, "{name}");
        assert!(m.strikeout_position > 0.0, "{name}");
        assert!(m.cap_height > 0.0 && m.cap_height <= m.ascent, "{name}");
    }
}

#[test]
fn invalid_faces() {
    let b = BundledFonts::new();
    let fonts = &b.fonts;
    assert!(fonts.face_info(NO_FACE).family.is_empty());
    assert_eq!(fonts.face_info(999).weight.0, 400);
    assert_eq!(fonts.metrics(NO_FACE).ascent, 0.0);
    assert_eq!(fonts.units_per_em(NO_FACE), 0);
    assert!(fonts.font(NO_FACE).is_none());
    assert!(fonts.font(12345).is_none());
    assert_eq!(fonts.face_for('a', 12345), b.inter_regular);
}

/// Bytes from a small deterministic generator (the C++ test's std::mt19937 in spirit).
fn noise(seed: u32, n: usize) -> Vec<u8> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 24) as u8
        })
        .collect()
}

#[test]
fn malformed_data() {
    let font = std::fs::read(font_path("ui/BrulionInter-Regular.ttf")).unwrap();
    let garbage = noise(42, 4096);
    let mut scrambled = font.clone();
    let scramble = noise(7, scrambled.len());
    for i in (200..scrambled.len()).step_by(7) {
        scrambled[i] = scramble[i];
    }
    let rows: Vec<(&str, Vec<u8>)> = vec![
        ("random bytes", garbage.clone()),
        ("one byte", b"x".to_vec()),
        ("text", "Zażółć gęślą jaźń".as_bytes().to_vec()),
        ("truncated font", font[..100].to_vec()),
        ("header only", font[..12].to_vec()),
        (
            "TrueType tag and garbage",
            [&[0u8, 1, 0, 0][..], &garbage].concat(),
        ),
        ("OTTO and garbage", [&b"OTTO"[..], &garbage].concat()),
        (
            "collection tag and garbage",
            [&b"ttcf\x00\x02\x00\x00\x00\x00\x00\x09"[..], &garbage].concat(),
        ),
        ("scrambled tables", scrambled),
    ];
    for (name, bytes) in rows {
        let mut fonts = FontCollection::new();
        let faces = fonts.add_font_data(Arc::new(bytes));
        // Scrambled tables may still give a face read-fonts can read: then it must be usable
        // without crashing; everything else gives nothing.
        assert_eq!(fonts.face_count(), faces.len(), "{name}");
        for &face in &faces {
            let _ = fonts.face_info(face);
            let _ = fonts.metrics(face);
            let _ = fonts.face_for('a', face);
            let runs = [FontRun {
                length: "Zażółć".len(),
                face,
                ..Default::default()
            }];
            let _ = layout_paragraph(&fonts, "Zażółć", &runs, &ParagraphStyle::default());
        }
        if name != "scrambled tables" {
            assert!(faces.is_empty(), "{name}");
        }
        // Rejected bytes change nothing a cache keys on.
        assert_eq!(
            fonts.generation(),
            if faces.is_empty() { 0 } else { 1 },
            "{name}"
        );
        assert!(fonts.add_font_data(Arc::new(Vec::new())).is_empty());
    }
}

#[test]
fn missing_file() {
    let mut fonts = FontCollection::new();
    assert!(fonts.add_font_file("/nonexistent/font.ttf").is_empty());
    assert!(fonts.add_font_file("").is_empty());
    assert!(fonts.add_font_file(env!("CARGO_MANIFEST_DIR")).is_empty()); // a directory
    assert_eq!(fonts.face_count(), 0);
}

/// A scratch folder for one test, removed when it ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("atrament-text-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A folder's .ttf and .otf files (in a folder with Polish letters), not its other files nor its
/// folders' fonts; a missing folder adds nothing.
#[test]
fn font_files_in_a_folder() {
    let dir = TempDir::new("folder");
    let root = dir.0.join("czcionki źdźbła");
    std::fs::create_dir_all(root.join("ui")).unwrap();
    std::fs::copy(
        font_path("ui/BrulionInter-Regular.ttf"),
        root.join("Inter.ttf"),
    )
    .unwrap();
    std::fs::copy(font_path("BrulionEmoji.ttf"), root.join("Emoji.otf")).unwrap();
    std::fs::copy(
        font_path("ui/BrulionInter-Bold.ttf"),
        root.join("ui/Bold.ttf"),
    )
    .unwrap();
    std::fs::write(root.join("notatki.txt"), "nie font").unwrap();
    std::fs::copy(
        font_path("ui/BrulionInter-Bold.ttf"),
        root.join("Bold.woff"),
    )
    .unwrap(); // (not a .ttf / .otf name)
    let mut fonts = FontCollection::new();
    assert_eq!(fonts.add_font_files_in(&root).len(), 2);
    assert_eq!(fonts.face_count(), 2);
    assert_ne!(
        fonts.match_family("Brulion Emoji", FontWeight::NORMAL, FontStyle::Normal),
        NO_FACE
    );
    let bold = fonts.match_family("Brulion Inter", FontWeight::BOLD, FontStyle::Normal);
    assert_eq!(fonts.face_info(bold).weight, FontWeight::NORMAL);
    assert!(fonts.add_font_files_in(root.join("brak")).is_empty());
    assert_eq!(fonts.face_count(), 2);
}

/// Upper-case extensions and font collections (.ttc) count too; the files are added in the order
/// of their names, whatever the folder's listing gives.
#[test]
fn font_files_in_a_folder_in_name_order() {
    let dir = TempDir::new("order");
    // Created in another order than their names': c, a, b.
    std::fs::copy(font_path("BrulionEmoji.ttf"), dir.0.join("c-emoji.TTF")).unwrap();
    std::fs::copy(
        font_path("ui/BrulionInter-Regular.ttf"),
        dir.0.join("a-zwykły.Otf"),
    )
    .unwrap();
    std::fs::copy(
        font_path("ui/BrulionInter-Bold.ttf"),
        dir.0.join("b-gruby.ttc"),
    )
    .unwrap();
    let mut fonts = FontCollection::new();
    let faces = fonts.add_font_files_in(&dir.0);
    assert_eq!(faces.len(), 3);
    assert_eq!(fonts.face_info(faces[0]).weight, FontWeight::NORMAL);
    assert_eq!(fonts.face_info(faces[1]).weight, FontWeight::BOLD);
    assert_eq!(fonts.face_info(faces[2]).family, "Brulion Emoji");
}
