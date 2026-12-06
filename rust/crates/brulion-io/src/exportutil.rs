//! Shared machinery of the exporters (`exportutil_p.h`, `exportutil.cpp`): file names, MIME types,
//! deterministic block UUIDs, the text and the sections of blocks.
//!
//! Not yet here (the rest of part A): `ExportVault` (the vault being exported: notes parsed and
//! indexed with `brulion_index` for SYNTAX §2 link resolution, the pictures of drawings and
//! canvases) and `ordered_notes`, which stands on it.

use std::sync::LazyLock;

use brulion_markdown::linkformat::find_heading;
use brulion_markdown::{BlockKind, ParsedNote};
use brulion_util::paths;
use brulion_util::unicode::is_letter_or_number;
use regex::Regex;

use crate::exporter::WebPictureCopy;
use crate::importutil::page_segment;
use crate::logseq::uuid_from_seed;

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
