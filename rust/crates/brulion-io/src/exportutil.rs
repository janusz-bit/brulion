//! Shared machinery of the exporters (`exportutil_p.h`, `exportutil.cpp`): the vault being
//! exported ([`ExportVault`]: notes parsed and indexed with `brulion_index` for SYNTAX §2 link
//! resolution, the pictures of drawings and canvases), file names, MIME types, deterministic block
//! UUIDs, the text and the sections of blocks, [`ordered_notes`].

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::LazyLock;

use brulion_canvas::canvas::{is_canvas_path, read_canvas};
use brulion_canvas::svg::{NoteText, PictureDataUrl, SvgOptions as CanvasSvgOptions};
use brulion_dates::Date;
use brulion_drawing::drawingfile::{preview_drawing, read_drawing_file};
use brulion_drawing::excalidraw::HEAD_BYTES;
use brulion_drawing::excalidrawmd::{
    embedded_file_entry, embedded_files, looks_like_excalidraw_markdown,
};
use brulion_drawing::svgwrite::{SvgOptions as DrawingSvgOptions, to_svg as drawing_to_svg};
use brulion_index::{Links, VaultIndex};
use brulion_markdown::linkformat::find_heading;
use brulion_markdown::{BlockKind, ParsedNote, journal_date_from_path};
use brulion_util::paths;
use brulion_util::unicode::is_letter_or_number;
use regex::Regex;

use crate::exporter::{ExportInput, WebPictureCopy};
use crate::files::FileEntry;
use crate::importutil::{decode_text, page_segment};
use crate::logseq::uuid_from_seed;
use crate::zip::{ZipWriteOptions, write_zip};

/// The files by path ([`ExportVault`]'s canvas pictures read them).
type FileMap = Rc<RefCell<HashMap<String, Rc<FileEntry>>>>;
/// The notes' texts by path.
type TextMap = Rc<HashMap<String, Rc<str>>>;

/// A note of the vault being exported.
#[derive(Debug, Clone)]
pub struct VaultNote {
    pub path: String,
    pub content: Rc<str>,
    /// The parsed note (owned by the index).
    pub parsed: Option<Arc<ParsedNote>>,
    pub journal: Option<Date>,
}

/// The vault being exported: its notes (Markdown files outside ignored folders) parsed and
/// indexed with [`VaultIndex`] for SYNTAX §2 link resolution, its other files, and the pictures
/// the export makes of drawings and canvases ([`ExportVault::drawing_picture`]).
#[derive(Debug)]
pub struct ExportVault {
    input: ExportInput,
    index: VaultIndex,
    notes: Vec<VaultNote>,
    attachments: Vec<Rc<FileEntry>>,
    note_index: HashMap<String, usize>,
    attachment_index: HashMap<String, usize>,
    drawing_pictures: HashMap<String, String>,
    made: Vec<Rc<FileEntry>>,
    made_index: HashMap<String, usize>,
}

impl ExportVault {
    pub fn new(input: &ExportInput) -> ExportVault {
        let dialect = brulion_notebook::dialect_config(&input.config);
        let mut index = VaultIndex::new(dialect.clone());
        let mut files: Vec<&FileEntry> = input.files.iter().collect();
        files.sort_by(|a, b| brulion_util::strings::utf16_cmp(&a.path, &b.path));
        let mut notes: Vec<VaultNote> = Vec::new();
        let mut attachments: Vec<Rc<FileEntry>> = Vec::new();
        let mut note_index = HashMap::new();
        let mut attachment_index = HashMap::new();
        index.begin_batch(Links::Now);
        for f in files {
            if paths::is_ignored(&f.path) || paths::is_conflict_copy(&f.path) {
                continue;
            }
            if paths::is_markdown(&f.path) {
                let content: Rc<str> = Rc::from(decode_text(&f.data));
                index.update(&f.path, &content);
                note_index.insert(f.path.clone(), notes.len());
                notes.push(VaultNote {
                    path: f.path.clone(),
                    content,
                    parsed: None,
                    journal: journal_date_from_path(&f.path, &dialect),
                });
            } else {
                // (A canvas's text too: its links count, as in the app.)
                let text = if brulion_index::reads_text(&f.path) {
                    decode_text(&f.data)
                } else {
                    String::new()
                };
                index.update(&f.path, &text);
                attachment_index.insert(f.path.clone(), attachments.len());
                attachments.push(Rc::new(f.clone()));
            }
        }
        index.end_batch(Links::Now);
        for n in &mut notes {
            n.parsed = index.shared_note(&n.path);
        }
        let mut vault = ExportVault {
            input: input.clone(),
            index,
            notes,
            attachments,
            note_index,
            attachment_index,
            drawing_pictures: HashMap::new(),
            made: Vec::new(),
            made_index: HashMap::new(),
        };
        vault.make_drawing_pictures();
        vault.make_canvas_pictures();
        vault
    }

    /// Obsidian Excalidraw plugin drawings: their pictures ([`ExportVault::drawing_picture`]).
    fn make_drawing_pictures(&mut self) {
        let notes: Vec<(String, Rc<str>)> = self
            .notes
            .iter()
            .map(|n| (n.path.clone(), n.content.clone()))
            .collect();
        for (path, content) in notes {
            let bytes = content.as_bytes();
            if !looks_like_excalidraw_markdown(&bytes[..bytes.len().min(HEAD_BYTES)]) {
                continue;
            }
            let base = paths::strip_markdown_extension(&path).to_owned();
            let mut picture: Option<String> = None;
            for ext in [".svg", ".png"] {
                if picture.is_none() && self.is_attachment(&format!("{base}{ext}")) {
                    picture = Some(format!("{base}{ext}"));
                }
            }
            if picture.is_none() {
                let Ok(file) = read_drawing_file(bytes) else {
                    continue;
                };
                let mut d = if brulion_drawing::editable(&file.drawing) {
                    file.drawing.clone()
                } else {
                    preview_drawing(&file.drawing)
                };
                for e in embedded_files(bytes) {
                    let target = if d.files.contains_key(&e.file_id) {
                        None
                    } else {
                        self.resolve(&e.link, &path)
                    };
                    let attachment = target.and_then(|t| self.attachment(&t));
                    if let Some(entry) =
                        attachment.and_then(|a| embedded_file_entry(&e.file_id, &a.data))
                    {
                        d.files.insert(e.file_id.as_str(), entry);
                    }
                }
                let at = format!("{base}.svg");
                self.add_made(FileEntry::new(
                    at.clone(),
                    drawing_to_svg(&d, &DrawingSvgOptions::default()),
                ));
                picture = Some(at);
            }
            if let Some(p) = picture {
                self.drawing_pictures.insert(path, p);
            }
        }
    }

    fn add_made(&mut self, entry: FileEntry) {
        self.made_index.insert(entry.path.clone(), self.made.len());
        self.made.push(Rc::new(entry));
    }

    /// Canvases (docs/SYNTAX.md §2 "Canvases"): their pictures — cards, groups, edges and labels,
    /// the pictures and the first lines of the notes their cards show (`canvas::to_svg`) — made at
    /// `Plan.canvas.svg`; embeds and links show them.
    fn make_canvas_pictures(&mut self) {
        // What the canvas's closures read (they outlive the borrow of the vault): the files by
        // path — the attachments, then the pictures made so far — and the notes' texts.
        let files: FileMap = Rc::new(RefCell::new(
            self.attachments
                .iter()
                .map(|a| (a.path.clone(), a.clone()))
                .collect(),
        ));
        for m in &self.made {
            files
                .borrow_mut()
                .entry(m.path.clone())
                .or_insert_with(|| m.clone());
        }
        let texts: TextMap = Rc::new(
            self.notes
                .iter()
                .map(|n| (n.path.clone(), n.content.clone()))
                .collect(),
        );
        let canvases: Vec<Rc<FileEntry>> = self
            .attachments
            .iter()
            .filter(|f| is_canvas_path(&f.path))
            .cloned()
            .collect();
        for f in canvases {
            let Ok(canvas) = read_canvas(&decode_text(&f.data)) else {
                continue;
            };
            let budget = Rc::new(Cell::new(32usize * 1024 * 1024)); // pictures embedded in one canvas's picture
            let lookup = files.clone();
            let picture_data_url: PictureDataUrl = Box::new(move |path: &str| -> String {
                let found = lookup.borrow().get(&paths::normalize(path)).cloned();
                let Some(a) = found else {
                    return String::new();
                };
                let ext = paths::extension(&a.path);
                let mime = mime_for_picture_format(ext.get(1..).unwrap_or(""));
                if mime.is_empty() || a.data.len() > budget.get() {
                    return String::new();
                }
                budget.set(budget.get() - a.data.len());
                format!("data:{mime};base64,{}", brulion_qt::base64::encode(&a.data))
            });
            let notes = texts.clone();
            let note_text: NoteText = Box::new(move |path: &str, _: &str| -> String {
                notes
                    .get(&paths::normalize(path))
                    .map(|c| brulion_qt::left(c, 4000).to_owned())
                    .unwrap_or_default()
            });
            let options = CanvasSvgOptions {
                picture_data_url: Some(picture_data_url),
                note_text: Some(note_text),
                ..CanvasSvgOptions::default()
            };
            let picture = format!("{}.svg", f.path);
            if self.attachment_index.contains_key(&picture) {
                continue;
            }
            let svg = brulion_canvas::svg::to_svg(&canvas, &options);
            let entry = Rc::new(FileEntry::new(picture.clone(), svg.into_bytes()));
            files
                .borrow_mut()
                .entry(picture.clone())
                .or_insert_with(|| entry.clone());
            self.made_index.insert(picture.clone(), self.made.len());
            self.made.push(entry);
            self.drawing_pictures.insert(f.path.clone(), picture);
        }
    }

    pub fn input(&self) -> &ExportInput {
        &self.input
    }

    pub fn config(&self) -> &brulion_vault::config::VaultConfig {
        &self.input.config
    }

    /// Notes (Markdown files outside ignored folders), sorted by path.
    pub fn notes(&self) -> &[VaultNote] {
        &self.notes
    }

    /// Other files (attachments), sorted by path; `.brulion/` is not included.
    pub fn attachments(&self) -> &[Rc<FileEntry>] {
        &self.attachments
    }

    pub fn note(&self, path: &str) -> Option<&VaultNote> {
        self.note_index.get(path).map(|&i| &self.notes[i])
    }

    pub fn is_attachment(&self, path: &str) -> bool {
        self.attachment_index.contains_key(path)
    }

    /// An attachment, or a picture the export made ([`ExportVault::made_pictures`]).
    pub fn attachment(&self, path: &str) -> Option<Rc<FileEntry>> {
        if let Some(&i) = self.attachment_index.get(path) {
            return Some(self.attachments[i].clone());
        }
        self.made_index.get(path).map(|&i| self.made[i].clone())
    }

    /// The pictures the export made of Obsidian Excalidraw plugin drawings and canvases
    /// ([`ExportVault::drawing_picture`]), by path: not among [`ExportVault::attachments`] —
    /// exports that copy the vault's files leave them out.
    pub fn made_pictures(&self) -> &[Rc<FileEntry>] {
        &self.made
    }

    /// The picture of a note that is an Obsidian Excalidraw plugin drawing (`*.excalidraw.md`,
    /// docs/SYNTAX.md §2 "Drawings"): the plugin's export beside it (`Szkic.excalidraw.svg`, else
    /// `.png`), else the SVG Brulion makes of it (the pictures of its "## Embedded Files" in it;
    /// one Brulion does not draw: its elements with a dashed box for each of the others) — made
    /// at `Szkic.excalidraw.svg` ([`ExportVault::made_pictures`]). Embeds, links to it as an
    /// attachment and the note's own page show it. A canvas (`*.canvas`, docs/SYNTAX.md §2
    /// "Canvases") has one too: the SVG of it, the pictures and the notes its cards show in it,
    /// made at `Plan.canvas.svg` — embeds show it, the HTML exports' links lead to it. `None` for
    /// any other note or file.
    pub fn drawing_picture(&self, note: &str) -> Option<String> {
        self.drawing_pictures.get(note).cloned()
    }

    /// SYNTAX §2 resolution of a link written in note `from` (notes and attachments). `target` is
    /// a parsed link target (`Link::target`): '#' and '|' in it belong to the file name.
    pub fn resolve(&self, target: &str, from: &str) -> Option<String> {
        if target.is_empty() {
            return None;
        }
        // `VaultIndex::resolve_link` reads '#' and '|' as fragment / display separators, but a
        // parsed Markdown target ("C#.md" from "[C#](C%23.md)") can hold them as part of the file
        // name.
        if target.contains('#') || target.contains('|') {
            for candidate in [
                paths::join(paths::dirname(from), target),
                paths::normalize(target),
            ] {
                for p in [candidate.clone(), format!("{candidate}.md")] {
                    if self.note(&p).is_some() || self.is_attachment(&p) {
                        return Some(p);
                    }
                }
            }
        }
        self.index.resolve_link(target, from).map(|p| p.to_string())
    }

    /// The note and block index of a block id (`^id` / `id::`).
    pub fn block(&self, id: &str) -> Option<(String, usize)> {
        self.index
            .block_by_id(id)
            .map(|r| (r.path.to_string(), r.block))
    }

    pub fn index(&self) -> &VaultIndex {
        &self.index
    }

    /// "Vault name" or "Brulion".
    pub fn vault_name(&self) -> String {
        let name = self
            .input
            .vault_name
            .trim_matches(brulion_util::unicode::is_space);
        if name.is_empty() {
            "Brulion".to_owned()
        } else {
            name.to_owned()
        }
    }

    /// "<name>-<yyyy-MM-dd>[-suffix]<extension>" (date from [`ExportInput::now`] when valid).
    pub fn file_name(&self, suffix: &str, extension: &str) -> String {
        let mut out = page_segment(&self.vault_name());
        if let Some(now) = self.input.now {
            out.push_str(&format!(
                "-{:04}-{:02}-{:02}",
                now.year(),
                now.month(),
                now.day()
            ));
        }
        if !suffix.is_empty() {
            out.push('-');
            out.push_str(suffix);
        }
        out.push_str(extension);
        out
    }

    /// ZIP with the export time as modification time.
    pub fn zip(&self, entries: &[FileEntry]) -> Vec<u8> {
        let options = ZipWriteOptions {
            modified: self.input.now,
            ..ZipWriteOptions::default()
        };
        write_zip(entries, &options)
    }
}

/// MIME type of a file by extension ("application/octet-stream" when unknown).
pub fn mime_for_path(path: &str) -> &'static str {
    match paths::extension(path).as_str() {
        ".md" | ".markdown" => "text/markdown",
        ".txt" => "text/plain",
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".gif" => "image/gif",
        ".webp" => "image/webp",
        ".svg" => "image/svg+xml",
        ".bmp" => "image/bmp",
        ".heic" => "image/heic",
        ".avif" => "image/avif",
        ".ico" => "image/x-icon",
        ".pdf" => "application/pdf",
        ".mp3" => "audio/mpeg",
        ".m4a" => "audio/mp4",
        ".wav" => "audio/wav",
        ".ogg" => "audio/ogg",
        ".mp4" => "video/mp4",
        ".webm" => "video/webm",
        ".mov" => "video/quicktime",
        ".html" => "text/html",
        ".css" => "text/css",
        ".json" => "application/json",
        ".csv" => "text/csv",
        ".zip" => "application/zip",
        ".ics" => "text/calendar",
        ".opml" => "text/x-opml",
        _ => "application/octet-stream",
    }
}

/// MIME type of a picture format ("png", "jpg", "svg" — [`WebPictureCopy::format`]): "image/png",
/// "image/jpeg", "image/svg+xml"; "" when it names no picture format.
pub fn mime_for_picture_format(format: &str) -> &'static str {
    let lower = brulion_util::unicode::to_lower(format);
    if lower.is_empty() || !lower.chars().all(is_letter_or_number) {
        return "";
    }
    let mime = mime_for_path(&format!("picture.{lower}"));
    if mime.starts_with("image/") { mime } else { "" }
}

/// File name of a picture copy in an export ([`WebPictureCopy::file_name`] made file-name-safe,
/// with the format's extension when it has none; "picture.<format>" when empty).
pub fn web_picture_file_name(copy: &WebPictureCopy) -> String {
    let format = brulion_util::unicode::to_lower(&copy.format);
    let base = paths::basename(&paths::normalize(&copy.file_name)).to_owned();
    let mut name = if base.is_empty() {
        String::new()
    } else {
        page_segment(&base)
    };
    if name.is_empty() || name == "Untitled" {
        name = "picture".to_owned();
    }
    if paths::extension(&name).is_empty() && !format.is_empty() {
        name.push('.');
        name.push_str(&format);
    }
    name
}

static UUID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")
        .expect("valid pattern")
});

/// Is `id` a UUID (8-4-4-4-12 hex)?
pub fn is_uuid(id: &str) -> bool {
    UUID.is_match(id)
}

/// Logseq id of a block id: the id itself when it is a UUID, else a deterministic UUID.
pub fn logseq_uuid(id: &str) -> String {
    if is_uuid(id) {
        brulion_util::unicode::to_lower(id)
    } else {
        uuid_from_seed(&format!("brulion-block:{id}"))
    }
}

/// A Qt date format ("yyyy-MM-dd", "dd.MM.yyyy", "dddd") as a moment.js format ("YYYY-MM-DD",
/// "DD.MM.YYYY", "dddd") — Obsidian's daily notes settings.
pub fn moment_format(qt_format: &str) -> String {
    let chars: Vec<char> = qt_format.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            let close = chars[i + 1..]
                .iter()
                .position(|&x| x == '\'')
                .map(|p| p + i + 1);
            let end = close.unwrap_or(chars.len());
            out.push('[');
            out.extend(&chars[i + 1..end]);
            out.push(']');
            i = end + 1;
            continue;
        }
        let mut n = 1;
        while i + n < chars.len() && chars[i + n] == c {
            n += 1;
        }
        let run: String = chars[i..i + n].iter().collect();
        if c == 'y' {
            out.push_str(if n == 2 { "YY" } else { "YYYY" });
        } else if c == 'd' && n <= 2 {
            out.push_str(if n == 1 { "D" } else { "DD" });
        } else if brulion_util::unicode::is_letter(c) && c != 'd' && c != 'M' {
            out.push('[');
            out.push_str(&run);
            out.push(']');
        } else {
            out.push_str(&run); // M… and ddd / dddd are the same in moment
        }
        i += n;
    }
    out
}

/// Text of a block for backlink excerpts and block references (its first line; the note's title
/// when empty or out of range).
pub fn block_text(note: &ParsedNote, index: i64) -> String {
    let Some(block) = usize::try_from(index).ok().and_then(|i| note.blocks.get(i)) else {
        return note.title.clone();
    };
    let first = block.text.split('\n').next().unwrap_or("").trim();
    if first.is_empty() {
        note.title.clone()
    } else {
        first.to_owned()
    }
}

/// The block of the heading of `note` that the link fragment `fragment` names — by
/// `find_heading`, the one matcher of the app's links and embeds (markup and tag hashes ignored,
/// Obsidian heading paths "Budżet#Zadania").
pub fn linked_heading(note: &ParsedNote, fragment: &str) -> Option<usize> {
    let found = find_heading(&note.headings, fragment)?;
    let line = note.headings[found].line;
    note.blocks
        .iter()
        .position(|b| b.parent.is_none() && b.kind == BlockKind::Heading && b.line == line)
}

/// Root blocks of a heading section ("[[Page#Heading]]" embeds): the heading and following roots
/// up to the next heading of the same or a higher level.
pub fn section_blocks(note: &ParsedNote, heading: &str) -> Vec<usize> {
    let Some(first) = linked_heading(note, heading) else {
        return Vec::new();
    };
    let level = note.blocks[first].heading_level;
    let mut out = vec![first];
    for (i, b) in note.blocks.iter().enumerate().skip(first + 1) {
        if b.parent.is_some() {
            continue;
        }
        if b.kind == BlockKind::Heading && b.heading_level <= level {
            break;
        }
        out.push(i);
    }
    out
}

/// Notes of a one-document export: pages by path, then journals newest first.
pub fn ordered_notes(vault: &ExportVault) -> Vec<&VaultNote> {
    let mut pages: Vec<&VaultNote> = Vec::new();
    let mut journals: Vec<&VaultNote> = Vec::new();
    for n in vault.notes() {
        if n.journal.is_some() {
            journals.push(n);
        } else {
            pages.push(n);
        }
    }
    journals.sort_by_key(|n| std::cmp::Reverse(n.journal)); // (stable, as `std::ranges::stable_sort`)
    pages.extend(journals);
    pages
}
