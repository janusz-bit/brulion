//! What the host lends the project-files side of Code mode (docs/RUST.md R7): the project's
//! files ([`CodeFs`], usable from the host's background threads) and the conversions the app's
//! `io` module still does in C++ ([`DocServices`], the main thread's). Processes come through
//! [`crate::runtime::Runner`], work off the main thread through [`crate::runtime::Background`].

use brulion_codefiles::{DirEntry, ViewerFs};

/// One file of a ZIP archive's listing (`io::ZipListEntry`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    pub path: String,
    pub size: i64,
    pub encrypted: bool,
}

/// A ZIP archive's listing (`io::ZipListing`, read).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ZipListing {
    pub entries: Vec<ZipEntry>,
    /// There were more files than listed.
    pub cut: bool,
}

/// The project's files as the host sees them. Absolute paths, "/"-separated.
pub trait CodeFs: ViewerFs + Send + Sync {
    /// The entries of a folder (`QDir::entryInfoList` of everything, hidden and system ones too,
    /// no "." or ".."); none when it cannot be read.
    fn list_dir(&self, absolute: &str) -> Vec<DirEntry>;
    /// A file's or folder's modification time (ms since the epoch); `None` when it is not there.
    fn modified_ms(&self, absolute: &str) -> Option<i64>;
    /// A whole file's bytes when it is at most `max_size` bytes; `None` when it is bigger or
    /// cannot be opened.
    fn read_small(&self, absolute: &str, max_size: i64) -> Option<Vec<u8>>;
    /// The file's bytes, all of them (`None` when it cannot be opened).
    fn read_all(&self, absolute: &str) -> Option<Vec<u8>>;
    /// Writes the file atomically (`QSaveFile`); the failure's message.
    fn write_atomic(&self, absolute: &str, bytes: &[u8]) -> Result<(), String>;
    /// The listing of a file that is a ZIP archive (`io::isZip` of its first bytes, then
    /// `io::listZipFile`), at most `max_entries` files; `None` for anything else.
    fn zip_listing(&self, absolute: &str, max_entries: usize) -> Option<ZipListing>;
}

/// The app's conversions (`io`), on the main thread.
pub trait DocServices {
    /// `io::clipboardHtml`: Markdown as the rich text the viewer shows, everything escaped.
    fn render_markdown(&self, markdown: &str) -> String;
    /// `io::htmlToMarkdown(html).markdown`.
    fn html_to_markdown(&self, html: &str) -> String;
    /// `io::parseCsv(text, separator)`.
    fn parse_csv(&self, text: &str, separator: char) -> Vec<Vec<String>>;
}
