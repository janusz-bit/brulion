//! Import from other apps and export to other formats (`src/core/io`), GUI-free: the port of the
//! C++ module as a pure crate (docs/RUST.md "Before the bridge"), in three parts. This holds
//! **part A (the foundation) and part B (all 19 importers)**; part C adds the remaining exporters.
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
//! | [`csvimport`] | `csvimport.h` | the types of the CSV import ([`csvimport::CsvImportOptions`], the analysis) and its public functions (re-exported from [`csvmap`]) |
//! | [`csvmap`] | `csvimport.cpp`, `csvimport_p.h` | part B: a CSV file read ([`csvmap::read_csv`]), typed cells, the plan of a table ([`csvmap::plan_csv`]), a row's page, the table page, the base, [`csvmap::import_csv_plans`], [`csvimport::analyze_csv`] |
//! | [`import_tree`] | `import_tree.cpp` | part B: the "markdown", "obsidian" and "bear" importers |
//! | [`import_logseq`] | `import_logseq.cpp` | part B: the "logseq" importer |
//! | [`import_html`] | `import_html.cpp` | part B: the "html" importer |
//! | [`import_ics`] | `import_ics.cpp` | part B: the "ics" importer |
//! | [`import_csv`] | `import_csv.cpp` | part B: the "csv" and "airtable" importers |
//! | [`import_todoist`] | `import_todoist.cpp` | part B: the "todoist" importer |
//! | [`import_notion`] | `import_notion.cpp` | part B: the "notion" importer (Markdown & CSV exports, 32-hex ids, tables) |
//! | [`import_evernote`] | `import_evernote.cpp` | part B: the "evernote" importer (ENEX XML, ENML, base64 resources, MD5 hashes) |
//! | [`import_keep`] | `import_keep.cpp` | part B: the "keep" importer (Google Takeout JSON notes and attachments) |
//! | [`import_joplin`] | `import_joplin.cpp` | part B: the "joplin" importer (JEX / RAW tar archives and Markdown + frontmatter) |
//! | [`import_simplenote`] | `import_simplenote.cpp` | part B: the "simplenote" importer (`notes.json`) |
//! | [`import_roam`] | `import_roam.cpp` | part B: the "roam" importer (Roam Research JSON graphs, block references) |
//! | [`import_mstodo`] | `import_mstodo.cpp` | part B: the "mstodo" importer (Microsoft Graph To Do JSON bundles and responses) |
//! | [`import_onenote`] | `import_onenote.cpp` | part B: the "onenote" importer (Microsoft Graph download manifest, HTML pages, resources) |
//! | [`sqlitereader`] | `sqlitereader.cpp`, `sqlitereader_p.h` | part B: read-only SQLite 3 B-tree, record, overflow and WAL reader (no C) |
//! | [`protobuf`] | `protobuf.cpp`, `protobuf_p.h` | part B: schema-less protocol buffers wire decoder for Apple Notes |
//! | [`import_applenotes`] | `import_applenotes.cpp` | part B: the "applenotes" importer (Mac `NoteStore.sqlite` + WAL + attachments, CRDT tables) |
//! | [`trilium`] | `trilium.cpp`, `trilium_p.h` | part B: Trilium Notes content conversion (CKEditor HTML and Turndown Markdown → dialect, MIME languages) |
//! | [`import_trilium`] | `import_trilium.cpp` | part B: the "trilium" importer (`!!!meta.json`, trees, clones, journals, canvas drawings) |
//! | [`importers`] | `importer.cpp` | part B: [`importers::builtin_registry`], all 19 importers in presentation order |
//! | [`isotime`], [`iomsg`], [`md5`] | — | part B: ISO texts as instants (`QDateTime::fromString`), plural texts (`%n`), RFC 1321 MD5 for Evernote resource hashes |
//! | [`exporter`] | `exporter.h`, `exporter.cpp` | the exporters' interface ([`exporter::Exporter`], [`exporter::ExporterRegistry`]), [`exporter::ExportInput`], [`exporter::clean_export_input`], [`exporter::prepare_export_input`] (macros and the inline calculations and queries of the documents), [`exporter::run_export`], [`exporter::web_picture_targets`], [`exporter::html_site_files`] |
//! | [`exportutil`] | `exportutil_p.h`, `exportutil.cpp` | [`exportutil::ExportVault`] (the vault parsed and indexed for the exporters: link resolution, block ids, the pictures of drawings and canvases), [`exportutil::ordered_notes`], MIME types, picture file names, Logseq UUIDs, Obsidian's date formats, block texts and sections |
//! | [`rendercommon`] | `rendercommon_p.h` | what the HTML and Pandoc renderers share: inline atoms and emphasis, list levels, table cells, callout titles |
//! | [`htmlrender`] | `htmlrender_p.h` | Markdown → semantic HTML for the exports: [`htmlrender::HtmlRenderer`], [`htmlrender::HtmlLinks`], [`htmlrender::tint_style`] |
//! | [`pandocrender`] | `pandocrender_p.h` | Markdown → Pandoc Markdown: [`pandocrender::PandocRenderer`], [`pandocrender::PandocLinks`] |
//! | [`exportpandoc`] | `export_pandoc.cpp` | the "pandoc" exporter ([`exportpandoc::PandocExporter`]) — the one exporter part A has, so that the renderer's tests read the document |
//! | [`clipboardhtml`] | `clipboardhtml.h` | [`clipboardhtml::clipboard_html`]: the HTML flavour of copied blocks |
//!
//! # What parts A and B leave to part C
//!
//! * [`exporter::html_site_files`] takes the function that writes the site's pages
//!   (`htmlSiteEntries`, `export_html.cpp`: part C's HTML exporter); the rest of it is here.
//! * The registry of exporters is a value ([`exporter::ExporterRegistry`]); only the "pandoc"
//!   exporter is written ([`exportpandoc::make_pandoc_exporter`]).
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
//!   tags, Trilium's HTML passes) are ASCII-insensitive (Qt's folding also matches `ſ` for `s`).
//! * The Windows time zone ids of iCalendar / Microsoft To Do files go through a table written by
//!   hand ([`brulion_qt::windows_id_to_default_iana_id`]), the zones through `jiff`'s database.
//! * [`iomsg::plural`] replaces `%n` in the English source text (the host's translator handles
//!   plural forms behind the bridge).
//! * Importers convert timestamps to [`importer::ImportOptions::time_zone`] (never the system
//!   clock or zone unless `ImportOptions::default()` reads the system zone); OneNote copies the
//!   manifest's resource files once for the `'static` HTML callbacks.
//! * [`htmlrender::HtmlLinks`] and [`pandocrender::PandocLinks`] borrow what their callbacks read
//!   (a lifetime parameter); the chart's query runner ([`htmlrender::HtmlLinks::chart_query`]) is an
//!   `Rc` of a closure that owns what it reads (the exporter holds its vault in an `Rc`), because the
//!   chart crate's runner is `'static`.
//! * [`exportutil::VaultNote::parsed`] is an `Arc<ParsedNote>` of the index (the C++ points into
//!   it); the vault's attachments and made pictures are `Rc<FileEntry>` (the canvas pictures' closures
//!   read them); inline Dataview values are in English (`brulion_dataview`'s default translator —
//!   the host sets the notebook's).
//! * The importers' registry ([`importers::builtin_registry`]) and the exporters' are values
//!   ([`importer::Registry`], [`exporter::ExporterRegistry`]), not process-wide singletons; the
//!   interfaces' text getters return `&str` / `String`.
//! * [`importer::ImportOptions::config`] is the notebook's full `VaultConfig` (the C++ has one
//!   type); [`importer::ImportOptions::time_zone`] defaults to the system's zone.
//! * `tst_io_html` is ported but for `escapedTextShowsAsWritten` and the dollar count of
//!   `randomTextShowsItsDollars` (they read the result with `QTextDocument` and the renderers) and
//!   the exact random documents of `generatedDocumentsConvert` (an own generator replaces
//!   `QRandomGenerator`); `tst_io_pandoc` but for `throughPandoc` (it needs the `pandoc` program and
//!   is skipped without it); every importer test file (`tst_io_import`, `tst_io_import_csv`,
//!   `tst_io_import_ics`, `tst_io_import_mstodo`, `tst_io_import_apps`, `tst_io_import_notes`,
//!   `tst_io_import_trilium`, `tst_io_logseq`, and `tst_io_robust`'s `importersSurviveHostileInput`)
//!   is ported in full; `tst_io_export`'s remaining tests and `tst_io_robust`'s exporter rows belong
//!   to part C. The ZIP tests keep the C++'s sizes (a 24 MB film, a 50 MB zip bomb); the dev profile
//!   optimises `miniz_oxide` for them.

#![forbid(unsafe_code)]

pub mod clipboardhtml;
pub mod csv;
pub mod csvimport;
pub mod csvmap;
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
pub mod import_applenotes;
pub mod import_csv;
pub mod import_evernote;
pub mod import_html;
pub mod import_ics;
pub mod import_joplin;
pub mod import_keep;
pub mod import_logseq;
pub mod import_mstodo;
pub mod import_notion;
pub mod import_onenote;
pub mod import_roam;
pub mod import_simplenote;
pub mod import_todoist;
pub mod import_tree;
pub mod import_trilium;
pub mod importer;
pub mod importers;
pub mod importutil;
pub mod iomsg;
pub mod isotime;
pub mod links;
pub mod logseq;
pub mod md5;
pub mod pandocrender;
pub mod protobuf;
pub mod rendercommon;
pub mod sqlitereader;
pub mod staging;
pub mod tablecells;
pub mod tablecsv;
pub mod tar;
pub mod trilium;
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
