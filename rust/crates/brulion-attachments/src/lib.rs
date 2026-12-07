//! Brulion's attachments (`src/core/attachments`): the text of PDFs, pictures and documents in the
//! whole-notebook search.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`record`] | `record.h` | [`Record`] of one file as the device's cache keeps it (`encode_record` / `decode_record`, one page alone, the header alone), OCR helpers |
//! | [`manifest`] | `manifest.h` | the notebook's attachments by path ([`Manifest`]), SHA-256 of a file, file names |
//! | [`search`] | `attachmentsearch.h` | [`AttachmentSearch`]: one document per page and one for the name, hits per file, excerpts |
//! | [`filters`] | `searchfilters.h` | the search field's `in:` filters |
//! | [`formats`] | `documenttext.h` | [`DocumentFormat`], [`DocumentText`], `document_record` |
//!
//! Pure: what a PDF page or a picture says is read by the host (R7); a random-access file is
//! lent as `Read + Seek`. Texts are UTF-8; a word's range in an OCR page and the limits of
//! texts stay in UTF-16 units, as the cache's files keep them and the C++ counts them.

#![forbid(unsafe_code)]

mod codec;
mod compound;
pub mod filters;
pub mod formats;
pub mod manifest;
pub mod office;
pub mod record;
pub mod rtf;
pub mod search;
mod zipdoc;

pub use filters::*;
pub use formats::*;
pub use manifest::*;
pub use office::{BinaryText, read_power_point_binary, read_word_binary};
pub use record::*;
pub use rtf::rtf_paragraphs;
pub use search::{ALL_KINDS, AttachmentSearch, Hit, Prepared, PreparedPage, excerpt, find_text};
pub use zipdoc::read_document_picture;
