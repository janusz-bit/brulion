//! The gallery's fonts in the program itself (the web and Android have no fonts folder to read):
//! the same files in the order `gallery_fonts` reads them.

pub fn gallery_fonts() -> atrament_text::FontCollection {
    macro_rules! font {
        ($f:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../assets/fonts/",
                $f
            )) as &'static [u8]
        };
    }
    let files: [&'static [u8]; 14] = [
        font!("ui/BrulionInter-Bold.ttf"),
        font!("ui/BrulionInter-BoldItalic.ttf"),
        font!("ui/BrulionInter-Italic.ttf"),
        font!("ui/BrulionInter-Medium.ttf"),
        font!("ui/BrulionInter-Regular.ttf"),
        font!("ui/BrulionInter-SemiBold.ttf"),
        font!("ui/BrulionJetBrainsMono-Bold.ttf"),
        font!("ui/BrulionJetBrainsMono-Regular.ttf"),
        font!("ui/BrulionLiterata-Bold.ttf"),
        font!("ui/BrulionLiterata-BoldItalic.ttf"),
        font!("ui/BrulionLiterata-Italic.ttf"),
        font!("ui/BrulionLiterata-Regular.ttf"),
        font!("BrulionEmoji.ttf"),
        font!("BrulionMath.otf"),
    ];
    let mut collection = atrament_text::FontCollection::new();
    for f in files {
        collection.add_font_data(std::sync::Arc::new(f.to_vec()));
    }
    collection.set_fallback_families(&["Brulion Emoji", "Brulion Math", "Brulion Inter"]);
    collection
}
