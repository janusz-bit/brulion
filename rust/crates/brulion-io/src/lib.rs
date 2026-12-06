//! Import from other apps and export to other formats (`src/core/io`), GUI-free: the port of the
//! C++ module as a pure crate (docs/RUST.md "Before the bridge"), in three parts. This is **part
//! A, the foundation** — what the importers (part B) and the exporters (part C) stand on.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`files`] | `files.h` | [`FileEntry`] (a path and its bytes, in memory or in a file on disk), [`bytes_of`], [`same_content`] |
//! | [`zip`] | `zip.h` | [`read_zip`], [`read_zip_file`], [`list_zip_file`], [`write_zip`], [`gunzip`], [`sanitize_archive_path`], the limits ([`ZipReadOptions`]); the container read and written over `flate2` |
//! | [`staging`] | `staging_p.h` | which entries are unpacked to a staging folder instead of memory ([`staging::is_staged_kind`]) |
//! | [`tar`] | `tar.h` | [`read_tar`], [`read_tar_file`], [`is_tar`] |
//! | [`csv`] | `csv.h` | [`parse_csv`], [`csv_field`], [`csv_row`], [`csv_safe_text`] |
//! | [`tablecsv`] | `tablecsv.h` | one Markdown table as CSV and back: [`table_to_csv`], [`table_from_csv`], [`detect_csv_separator`] |
//! | [`tablecells`] | `tablecells.h` | a rectangle of table cells copied as TSV or Markdown, pasted, cleared |
//! | [`ical`] | `ical.h` | iCalendar: [`ical::parse`], TEXT escaping and folding, DATE/DATE-TIME values and zones ([`ical::to_wall_clock`]), durations, the RRULE subset ([`ical::parse_rrule`], [`ical::format_rrule`]), [`ical::Writer`] |
//! | [`links`] | `links_p.h` | [`links::replace_links`] (the links `parse_note` reports, spliced byte for byte), [`links::wiki_link`], [`links::markdown_link`], [`links::encode_link_path`], [`links::percent_decode`], [`links::relative_path`] |
//! | [`logseq`] | `logseq_p.h` | Logseq syntax: [`logseq::logseq_blocks_to_brulion`], [`logseq::JournalTitleFormat`], page properties, namespace file names, [`logseq::uuid_from_seed`], [`logseq::logseq_timestamp`] |
//! | [`htmldom`] | `htmldom.h` | the own HTML parser: [`htmldom::Document`], [`htmldom::decode_character_references`] |
//! | [`htmlutil`] | `htmlutil_p.h` | [`htmlutil::remove_elements`], [`htmlutil::limit_nesting`], [`htmlutil::html_attribute`], [`htmlutil::decode_html_entities`], [`htmlutil::escape_text_formulas`], [`htmlutil::code_fence_for`] |
//! | [`htmlmath`] | `htmlmath_p.h` | the formulas of web pages (KaTeX, MathJax, Wikipedia, MathML → TeX): [`htmlmath::extract_math`], [`htmlmath::mathml_to_tex`] |
//! | [`htmlmarkdown`] | `htmlmarkdown.h` | HTML → Markdown: [`htmlmarkdown::html_to_markdown`], [`htmlmarkdown::html_to_plain_text`], [`htmlmarkdown::escape_markdown_text`] |
//! | [`importer`] | `importer.h`, `importer.cpp` | the importers' interface ([`importer::Importer`], [`importer::Registry`]), what an import takes and produces, [`importer::prepare_import_files`], [`importer::run_import`] (the path rules), [`importer::append_imported`] |
//! | [`importutil`] | `importutil_p.h` | what the importers share: [`importutil::ImportContext`], [`importutil::PathClaims`], [`importutil::SourceTree`], [`importutil::import_tree`], names, tags, titles, data URIs |
//! | [`csvimport`] | `csvimport.h` | the types of the CSV import ([`csvimport::CsvImportOptions`], the analysis); its functions are part B's |
//! | [`exporter`] | `exporter.h`, `exporter.cpp` | the exporters' interface ([`exporter::Exporter`], [`exporter::ExporterRegistry`]), [`exporter::ExportInput`], [`exporter::clean_export_input`], [`exporter::prepare_export_input`], [`exporter::run_export`] |
//! | [`exportutil`] | `exportutil_p.h` | MIME types, picture file names, Logseq UUIDs, Obsidian's date formats, block texts and sections |
//!
//! # What is not yet in part A
//!
//! The rest of the frameworks (the next session's work): `exportutil`'s `ExportVault` and
//! `ordered_notes` (the vault parsed and indexed for the exporters; the pictures of drawings and
//! canvases), `rendercommon`, `htmlrender` (Markdown → HTML for exports), `pandocrender`,
//! `exporter`'s `web_picture_targets` and `html_site_files` and the inline values
//! `prepare_export_input` puts in the documents, `clipboardhtml`, and the tests of `tst_io_html`
//! (the clipboard's functions), `tst_io_pandoc`, `tst_io_export` and `tst_io_import` that exercise
//! them.
//!
//! # What parts B and C add
//!
//! * Part B (the importers): `import_*.cpp` — Obsidian/tree, Logseq, Notion, Evernote, Google
//!   Keep, Microsoft To Do, Joplin, Simplenote, Roam, Trilium, HTML, iCalendar, CSV, Todoist,
//!   OneNote, Apple Notes — with `csvimport`, `trilium`, `sqlitereader` and `protobuf`.
//! * Part C (the exporters): `export_*.cpp` — Markdown/Obsidian, Logseq, HTML, Pandoc, data
//!   (JSON, iCalendar, OPML, CSV tasks), DOCX, PDF — with `papersize`, `paperpicture`,
//!   `picturefile`, `paperhtml`, `docx` and the paper library (`paperdoc`, `export_paper`).
//!
//! # Conventions
//!
//! Text is UTF-8 and positions are byte offsets (R5); where the C++ limits a length in UTF-16
//! units (CSV cells, the CSV text) the limit is still counted in UTF-16 units
//! (`brulion_util::strings::utf16_len`). Warnings are strings pushed to a `&mut Vec<String>`
//! (the C++'s `QStringList *`), translated through `tr!` in the context `IoMessages` (the C++
//! class's), so the catalogs' translations carry over. A `QDateTime` that is a local wall-clock
//! time is a [`jiff::civil::DateTime`]; nothing here reads the clock.
//!
//! # Differences from the C++ (each pinned by a test)
//!
//! * The ZIP container is read and written by this crate over `flate2`, not by miniz: ZIP64 is
//!   not supported (archives over 4 GB or 65 535 entries are refused, a writer returns an empty
//!   archive); a written archive is the same entries but not the same bytes (deflate encoder,
//!   "version made by" 20); stored entries are CRC-checked like deflated ones.
//! * `write_zip` takes the modification time as a civil date and time (the C++ converts a
//!   `QDateTime` through `localtime`, which gives the same fields except in a time-zone gap).
//! * `ZipReadOptions::on_staged_piece` is an `Rc<dyn Fn(i64)>` (the core is single-threaded).
//! * A lone UTF-16 surrogate cannot occur in a Rust string (the facade folds it to U+FFFD).
//! * Case-insensitive searches of tag names in the HTML passes (`</script`, `<img`, the math
//!   tags) are ASCII-insensitive (Qt's folding also matches `ſ` for `s`).
//! * The Windows time zone ids of iCalendar files go through a table written by hand
//!   ([`brulion_qt::windows_id_to_default_iana_id`]), the zones through `jiff`'s database.
//! * The importers' registry and the exporters' are values ([`importer::Registry`],
//!   [`exporter::ExporterRegistry`]) part B and part C fill, not process-wide singletons; the
//!   interfaces' text getters return `&str` / `String`.
//! * [`importer::ImportOptions::config`] is the notebook's full `VaultConfig` (the C++ has one
//!   type); [`importer::ImportOptions::time_zone`] defaults to the system's zone.
//! * `tst_io_html` is ported but for `escapedTextShowsAsWritten` and the dollar count of
//!   `randomTextShowsItsDollars` (they read the result with `QTextDocument` and the renderers), the
//!   clipboard functions (they need the HTML renderer) and the exact random documents of
//!   `generatedDocumentsConvert` (an own generator replaces `QRandomGenerator`); `tst_io_logseq`'s
//!   importer functions and `tst_io_import`'s importer ones are part B's; `tst_io_robust`'s importer
//!   and exporter rows are B's and C's. The ZIP tests keep the C++'s sizes (a 24 MB film, a 50 MB
//!   zip bomb); the dev profile optimises `miniz_oxide` for them.

#![forbid(unsafe_code)]

pub mod clipboardhtml;
pub mod csv;
pub mod csvimport;
pub mod exporter;
pub mod exportpandoc;
pub mod exportutil;
pub mod files;
pub mod htmldom;
pub mod htmlmarkdown;
pub mod htmlmath;
pub mod htmlrender;
pub mod htmlutil;
pub mod ical;
pub mod importer;
pub mod importutil;
pub mod links;
pub mod logseq;
pub mod pandocrender;
pub mod rendercommon;
pub mod staging;
pub mod tablecells;
pub mod tablecsv;
pub mod tar;
pub mod zip;

pub use csv::{csv_field, csv_row, csv_safe_text, parse_csv};
pub use files::{FileEntry, InputFile, bytes_of, same_content};
pub use tablecells::{
    PasteResult, PasteTarget, PastedCells, TableCells, clear_table_cells, parse_pasted_cells,
    paste_table_cells, records_to_tsv, table_cells_to_markdown, table_cells_to_tsv,
};
pub use tablecsv::{
    CsvTable, MAX_CSV_CELL_LENGTH, MAX_CSV_COLUMNS, MAX_CSV_ROWS, MAX_CSV_TEXT_LENGTH,
    detect_csv_separator, table_from_csv, table_to_csv,
};
pub use tar::{is_tar, read_tar, read_tar_file};
pub use zip::{
    ZipListEntry, ZipListing, ZipReadOptions, ZipWriteOptions, file_head, gunzip, is_zip,
    list_zip_file, read_zip, read_zip_file, sanitize_archive_path, write_zip,
};
