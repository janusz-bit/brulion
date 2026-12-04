//! Brulion's bundled fonts for the text tests, loaded from the source tree (textfixtures.h), and
//! UTF-16 ↔ UTF-8 offsets for rows kept from the C++ tests.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;

use atrament_text::{FaceId, FontBytes, FontCollection, NO_FACE};

pub fn font_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../assets/fonts")
        .join(relative)
}

/// A font file's bytes, as the browser hands a fetched font over (empty when it is missing).
pub fn read_font(relative: &str) -> FontBytes {
    Arc::new(std::fs::read(font_path(relative)).unwrap_or_default())
}

pub fn load_face(fonts: &mut FontCollection, relative: &str) -> FaceId {
    let faces = fonts.add_font_file(font_path(relative));
    if faces.len() == 1 { faces[0] } else { NO_FACE }
}

/// Inter Regular is the collection's first face (the default for runs without one); emoji and
/// math are the fallback families.
pub struct BundledFonts {
    pub fonts: FontCollection,
    pub inter_regular: FaceId,
    pub inter_medium: FaceId,
    pub inter_semi_bold: FaceId,
    pub inter_bold: FaceId,
    pub inter_italic: FaceId,
    pub inter_bold_italic: FaceId,
    pub literata_regular: FaceId,
    pub literata_italic: FaceId,
    pub literata_bold: FaceId,
    pub literata_bold_italic: FaceId,
    pub mono_regular: FaceId,
    pub mono_bold: FaceId,
    pub emoji: FaceId,
    pub math: FaceId,
}

impl BundledFonts {
    pub fn new() -> Self {
        let mut fonts = FontCollection::new();
        let mut l = |f: &str| load_face(&mut fonts, f);
        let mut b = BundledFonts {
            inter_regular: l("ui/BrulionInter-Regular.ttf"),
            inter_medium: l("ui/BrulionInter-Medium.ttf"),
            inter_semi_bold: l("ui/BrulionInter-SemiBold.ttf"),
            inter_bold: l("ui/BrulionInter-Bold.ttf"),
            inter_italic: l("ui/BrulionInter-Italic.ttf"),
            inter_bold_italic: l("ui/BrulionInter-BoldItalic.ttf"),
            literata_regular: l("ui/BrulionLiterata-Regular.ttf"),
            literata_italic: l("ui/BrulionLiterata-Italic.ttf"),
            literata_bold: l("ui/BrulionLiterata-Bold.ttf"),
            literata_bold_italic: l("ui/BrulionLiterata-BoldItalic.ttf"),
            mono_regular: l("ui/BrulionJetBrainsMono-Regular.ttf"),
            mono_bold: l("ui/BrulionJetBrainsMono-Bold.ttf"),
            emoji: l("BrulionEmoji.ttf"),
            math: l("BrulionMath.otf"),
            fonts: FontCollection::new(),
        };
        fonts.set_fallback_families(&["Brulion Emoji", "Brulion Math"]);
        b.fonts = fonts;
        b
    }

    pub fn all_loaded(&self) -> bool {
        [
            self.inter_regular,
            self.inter_medium,
            self.inter_semi_bold,
            self.inter_bold,
            self.inter_italic,
            self.inter_bold_italic,
            self.literata_regular,
            self.literata_italic,
            self.literata_bold,
            self.literata_bold_italic,
            self.mono_regular,
            self.mono_bold,
            self.emoji,
            self.math,
        ]
        .iter()
        .all(|&f| f != NO_FACE)
    }
}

/// QCOMPARE's comparison of two floats (QtTest's `floatingCompare`): equal, both NaN, `expected`
/// about 0 (`qFuzzyIsNull`: within 1e-5) and `actual` too, or else `qFuzzyCompare` (equal to
/// about 5 significant digits).
pub fn fuzzy(actual: f32, expected: f32) -> bool {
    if actual == expected || (actual.is_nan() && expected.is_nan()) {
        return true;
    }
    if !expected.is_finite() || !actual.is_finite() {
        return false;
    }
    if expected.abs() <= 1e-5 {
        return actual.abs() <= 1e-5;
    }
    (actual - expected).abs() * 100_000.0 <= actual.abs().min(expected.abs())
}

/// `QCOMPARE(actual, expected)` of floats.
#[track_caller]
pub fn assert_fuzzy(actual: f32, expected: f32, what: &str) {
    assert!(
        fuzzy(actual, expected),
        "{what}: {actual} is not {expected}"
    );
}

/// The byte offset of UTF-16 offset `u`.
pub fn b(text: &str, u: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units >= u {
            return i;
        }
        units += c.len_utf16();
    }
    text.len()
}
