//! XML as Qt's `QXmlStreamReader` reads it and `QXmlStreamWriter` writes it — the part the
//! drawing module needs: the first start tag of a picture (`svg_with_scene`) and the dark
//! copy of an SVG (`palette::dark_svg`). (Not ported yet: stubs.)

/// An element's start tag: its (local) name, its attributes (qualified name, value) and the
/// character offset after it (UTF-16 units, the reader's `characterOffset()`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartTag {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub end: usize,
}

/// The first start tag `text` holds (after the prolog); `None` for none or a text that is not
/// well-formed before it.
pub fn first_start_tag(_text: &[u16]) -> Option<StartTag> {
    None
}

/// An SVG picture with its colours as the dark theme shows them (`palette.h` `darkSvg`);
/// `None` when the bytes are no well-formed XML.
pub fn dark_svg(_svg: &[u8]) -> Option<Vec<u8>> {
    None
}
