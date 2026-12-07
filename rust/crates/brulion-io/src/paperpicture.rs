//! A picture of a paper document (PDF, DOCX) as it is embedded, and who prepares it
//! (`paperpicture.h`).
//!
//! The paper library sets the preparer (the app's: decoders for every format, every picture scaled,
//! turned by its EXIF orientation, re-encoded when it is neither PNG nor JPEG, an SVG rasterized).
//! Without one (a build without it, the CLI), PNG and JPEG are embedded as they are and anything
//! else is shown as "Picture: …". The C++ keeps the preparer in a global; here the exporter and
//! [`crate::paperhtml::PaperHtml`] take it as a value.

use std::rc::Rc;

/// A picture as the paper documents embed it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PreparedPicture {
    /// PNG or JPEG bytes, as a DOCX embeds them.
    pub data: Vec<u8>,
    /// "png" | "jpeg".
    pub format: String,
    /// Its own size in CSS px: pixels / device pixel ratio (an SVG's: its natural size).
    pub size: (f64, f64),
}

/// A picture's bytes (`mime`: "image/png", "image/svg+xml"…) made into what the paper documents
/// embed; `None`: it cannot be shown.
pub type PicturePreparer = Rc<dyn Fn(&[u8], &str) -> Option<PreparedPicture>>;
