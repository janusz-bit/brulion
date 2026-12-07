//! Shared helpers of the importers' tests (`iotest.h`): input files built in code, fixed options
//! (time zone Europe/Warsaw, never the system clock) and lookups in import results.
#![allow(dead_code)]

use std::rc::Rc;

use brulion_io::importer::{ImportOptions, ImportResult, ImportedFile, run_import};
use brulion_io::importers::builtin_registry;
use brulion_io::{FileEntry, InputFile, ZipWriteOptions, write_zip};
use brulion_markdown::VariantMap;
use brulion_markdown::frontmatter::parse_frontmatter;
use brulion_text::{TextEncoding, decode_text_as};
use jiff::tz::TimeZone;

pub fn text(path: &str, content: &str) -> InputFile {
    InputFile::new(path, content.as_bytes())
}

pub fn bytes(path: &str, data: &[u8]) -> InputFile {
    InputFile::new(path, data)
}

pub fn entry(path: &str, data: &[u8]) -> FileEntry {
    FileEntry::new(path, data)
}

/// The bytes of a ZIP of `entries`.
pub fn zip_bytes(entries: &[FileEntry]) -> Vec<u8> {
    write_zip(entries, &ZipWriteOptions::default())
}

/// A zip input file built from entries.
pub fn zip(path: &str, entries: &[FileEntry]) -> InputFile {
    InputFile::new(path, zip_bytes(entries))
}

pub fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the time zone database has Warsaw")
}

pub fn options(target_folder: &str) -> ImportOptions {
    ImportOptions {
        target_folder: target_folder.to_owned(),
        time_zone: warsaw(),
        ..ImportOptions::default()
    }
}

/// The vault holds `existing`.
pub fn with_existing(mut o: ImportOptions, existing: &'static [&'static str]) -> ImportOptions {
    o.exists = Some(Rc::new(move |p: &str| existing.contains(&p)));
    o
}

/// Paths of an import result, sorted.
pub fn paths_of(r: &ImportResult) -> Vec<String> {
    let mut out: Vec<String> = r.files.iter().map(|f| f.path.clone()).collect();
    out.sort();
    out
}

pub fn file_at<'a>(r: &'a ImportResult, path: &str) -> Option<&'a ImportedFile> {
    r.files.iter().find(|f| f.path == path)
}

/// Text of a file of an import result ("<missing>" when absent).
pub fn text_at(r: &ImportResult, path: &str) -> String {
    match file_at(r, path) {
        Some(f) => String::from_utf8_lossy(&f.data).into_owned(),
        None => format!("<missing: {path}> in {}", paths_of(r).join(", ")),
    }
}

/// Entry of a file list (zip contents) by path.
pub fn entry_data(entries: &[FileEntry], path: &str) -> Vec<u8> {
    entries
        .iter()
        .find(|e| e.path == path)
        .map_or_else(|| b"<missing>".to_vec(), |e| e.data.clone())
}

/// Body of a note without its frontmatter.
pub fn body_of(content: &str) -> String {
    content[parse_frontmatter(content).body_start..].to_owned()
}

pub fn frontmatter_of(content: &str) -> VariantMap {
    parse_frontmatter(content).data
}

/// Runs the built-in importer `id` the way the app does ([`run_import`]).
pub fn import_with(id: &str, files: &[InputFile], options: &ImportOptions) -> ImportResult {
    let registry = builtin_registry();
    let importer = registry.by_id(id).expect("a built-in importer");
    run_import(importer, files, options)
}

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// What a note shows, block by block (frontmatter left out): each block's text rendered by the
/// editor's `InlineRenderer` (`render_block`, as the block editor does) or, with `exported`, by
/// the HTML export's renderer, as plain text (table cells one by one, joined by " | "). A formula
/// shows as rich text without its dollars ("$x$" → "x").
pub fn shown_text(note: &str, exported: bool) -> String {
    use brulion_io::htmlrender::HtmlRenderer;
    use brulion_markdown::inlinerenderer::InlineRenderer;
    use brulion_markdown::renderedtext::rendered_text_from_html;
    use brulion_markdown::{BlockDocument, BlockKind};

    let shown = |markdown: &str, kind: BlockKind| -> String {
        let html = if exported {
            HtmlRenderer::default().render_inline(markdown, false)
        } else {
            InlineRenderer::default().render_block(markdown, kind)
        };
        rendered_text_from_html(&html, &[])
            .text
            .replace('\u{A0}', " ")
    };
    let doc = BlockDocument::new(note);
    let mut out: Vec<String> = Vec::new();
    for i in 0..doc.count() {
        let e = doc.at(i);
        if e.kind == BlockKind::Frontmatter {
            continue;
        }
        if e.kind != BlockKind::Table {
            out.push(shown(&e.body, e.kind));
            continue;
        }
        for row in e.body.split('\n') {
            if row.chars().all(|c| "|-: \t".contains(c)) {
                continue; // the delimiter row
            }
            let chars: Vec<char> = row.chars().collect();
            let mut cells: Vec<String> = Vec::new();
            let start = usize::from(row.starts_with('|'));
            let mut from = start;
            for k in start..=chars.len() {
                if k == chars.len() || (chars[k] == '|' && (k == 0 || chars[k - 1] != '\\')) {
                    if k > from || k < chars.len() {
                        let cell: String = chars[from..k].iter().collect();
                        cells.push(shown(cell.trim(), BlockKind::Paragraph));
                    }
                    from = k + 1;
                }
            }
            out.push(cells.join(" | "));
        }
    }
    out.join("\n")
}

/// Polish text in an 8-bit code page (the characters of the fixtures only).
pub fn legacy(text: &str, encoding: TextEncoding) -> Vec<u8> {
    let table: Vec<String> = (0u8..=255)
        .map(|b| decode_text_as(&[b], encoding))
        .collect();
    let mut out = Vec::new();
    for c in text.chars() {
        if (c as u32) < 0x80 {
            out.push(c as u8);
            continue;
        }
        if let Some(b) = (0x80..0x100).find(|&b| table[b] == c.to_string()) {
            out.push(b as u8);
        }
    }
    out
}
