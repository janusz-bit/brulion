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
//! | [`ical`] | `ical.h` | iCalendar: [`ical::parse`], TEXT escaping and folding, DATE/DATE-TIME values and zones ([`ical::to_wall_clock`]), durations, the RRULE subset ([`ical::parse_rrule`], [`ical::format_rrule`]), [`ical::Writer`] |
//! | [`links`] | `links_p.h` | [`links::replace_links`] (the links `parse_note` reports, spliced byte for byte), [`links::wiki_link`], [`links::markdown_link`], [`links::encode_link_path`], [`links::percent_decode`], [`links::relative_path`] |
//! | [`logseq`] | `logseq_p.h` | Logseq syntax: [`logseq::logseq_blocks_to_brulion`], [`logseq::JournalTitleFormat`], page properties, namespace file names, [`logseq::uuid_from_seed`], [`logseq::logseq_timestamp`] |
//! | [`tablecells`] | `tablecells.h` | a rectangle of table cells copied as TSV or Markdown, pasted, cleared |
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

#![forbid(unsafe_code)]

pub mod csv;
pub mod csvimport;
pub mod files;
pub mod htmldom;
pub mod htmlmarkdown;
pub mod htmlmath;
pub mod htmlutil;
pub mod ical;
pub mod importer;
pub mod importutil;
pub mod links;
pub mod logseq;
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
