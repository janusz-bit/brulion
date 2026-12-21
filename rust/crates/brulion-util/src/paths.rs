//! Vault paths (`util/paths.h`). Vault paths are POSIX-style, relative, without a leading "./"
//! or "/", in NFC.
//!
//! Where the C++ uses `QRegularExpression` here, the patterns are hand-written scanners that keep
//! PCRE's `$` (it also matches before a final "\n"), pinned by tests.

use crate::unicode::{self, nfc};

/// Normalise separators ("\\" → "/"), collapse "." and "..", strip leading and trailing slashes,
/// NFC. ".." above the root is dropped.
pub fn normalize(path: &str) -> String {
    let unified = nfc(path).replace('\\', "/");
    // Most paths are clean already (no empty, "." or ".." segment): as they are.
    let clean = !unified.is_empty()
        && unified
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..");
    if clean {
        return unified;
    }
    let mut parts: Vec<&str> = Vec::new();
    for segment in unified.split('/').filter(|s| !s.is_empty()) {
        match segment {
            ".." => {
                parts.pop();
            }
            "." => {}
            _ => parts.push(segment),
        }
    }
    parts.join("/")
}

/// `a` and `b` joined with "/" and normalised (an empty side is left out).
pub fn join(a: &str, b: &str) -> String {
    if a.is_empty() {
        return normalize(b);
    }
    if b.is_empty() {
        return normalize(a);
    }
    normalize(&format!("{a}/{b}"))
}

/// "a/b/c.md" → "a/b"; "c.md" → "".
pub fn dirname(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

/// "a/b/c.md" → "c.md".
pub fn basename(path: &str) -> &str {
    path.rfind('/').map_or(path, |i| &path[i + 1..])
}

/// "a/b/c.md" → ".md" (lower case); "" when the name has none (a hidden file ".png" has none).
pub fn extension(path: &str) -> String {
    let base = basename(path);
    match base.rfind('.') {
        Some(i) if i > 0 => unicode::to_lower(&base[i..]),
        _ => String::new(),
    }
}

/// A Markdown note: ".md" or ".markdown" in any case.
pub fn is_markdown(path: &str) -> bool {
    let ext = extension(path);
    ext == ".md" || ext == ".markdown"
}

/// Is `ext` (as returned by [`extension`], with the dot) a real file extension: 1-10 ASCII
/// letters/digits with at least one letter, not Markdown? ".png", ".pdf", ".mp3" are; "",
/// ". smith" ("Dr. Smith"), ".10" ("Spotkanie 14.10"), ".2" ("v1.2") are not. A link target with
/// one names an attachment (docs/SYNTAX.md §2).
pub fn is_attachment_extension(ext: &str) -> bool {
    const MAX_EXTENSION_LENGTH: usize = 10;
    let Some(rest) = ext.strip_prefix('.') else {
        return false;
    };
    // (Counted in UTF-16 units in the C++: only ASCII passes, where both counts agree.)
    if rest.is_empty() || rest.len() > MAX_EXTENSION_LENGTH || !rest.is_ascii() {
        return false;
    }
    if rest.eq_ignore_ascii_case("md") || rest.eq_ignore_ascii_case("markdown") {
        return false;
    }
    rest.bytes().all(|c| c.is_ascii_alphanumeric()) && rest.bytes().any(|c| c.is_ascii_alphabetic())
}

/// The extensions [`is_picture_path`] accepts (lower case, with the dot).
pub const PICTURE_EXTENSIONS: [&str; 9] = [
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp", ".avif", ".ico",
];
/// The extensions [`is_audio_path`] accepts: Obsidian's audio formats plus opus, oga, aac, weba.
pub const AUDIO_EXTENSIONS: [&str; 10] = [
    ".mp3", ".wav", ".m4a", ".ogg", ".3gp", ".flac", ".opus", ".oga", ".aac", ".weba",
];
/// The extensions [`is_video_path`] accepts: Obsidian's video formats plus m4v.
pub const VIDEO_EXTENSIONS: [&str; 6] = [".mp4", ".webm", ".ogv", ".mov", ".mkv", ".m4v"];

/// An attachment picture (png, jpg, jpeg, gif, webp, svg, bmp, avif, ico).
pub fn is_picture_path(path: &str) -> bool {
    PICTURE_EXTENSIONS.contains(&extension(path).as_str())
}

/// An attachment PDF by its name (".pdf", any case; also a hidden file named ".pdf").
pub fn is_pdf_path(path: &str) -> bool {
    let base = basename(path);
    base.len() >= 4
        && base.is_char_boundary(base.len() - 4)
        && base[base.len() - 4..].eq_ignore_ascii_case(".pdf")
}

/// An attachment sound file by its name (`.webm` is a video).
pub fn is_audio_path(path: &str) -> bool {
    AUDIO_EXTENSIONS.contains(&extension(path).as_str())
}

/// An attachment video by its name.
pub fn is_video_path(path: &str) -> bool {
    VIDEO_EXTENSIONS.contains(&extension(path).as_str())
}

/// [`is_audio_path`] || [`is_video_path`].
pub fn is_media_path(path: &str) -> bool {
    let ext = extension(path);
    AUDIO_EXTENSIONS.contains(&ext.as_str()) || VIDEO_EXTENSIONS.contains(&ext.as_str())
}

/// A standalone Obsidian Base (".base" in any case): a database view of the notebook, like a note
/// or a canvas — never an attachment, even though the index knows it by name among them.
pub fn is_base_path(path: &str) -> bool {
    extension(path) == ".base"
}

/// "a/b/Page.md" → "a/b/Page" (".md" or ".markdown" in any case; only the last one).
pub fn strip_markdown_extension(path: &str) -> &str {
    for ext in [".md", ".markdown"] {
        if path.len() >= ext.len()
            && path.is_char_boundary(path.len() - ext.len())
            && path[path.len() - ext.len()..].eq_ignore_ascii_case(ext)
        {
            return &path[..path.len() - ext.len()];
        }
    }
    path
}

/// "a/b/Page.md" → "Page".
pub fn page_title(path: &str) -> &str {
    basename(strip_markdown_extension(path))
}

/// The folders that are never notes: the app's own, the trash, what git, Obsidian, Logseq,
/// Syncthing and npm keep in a notebook's folder.
const IGNORED_DIRS: [&str; 10] = [
    ".brulion",
    // The app's own backups (`brulion-app-shell`'s default folder is inside the notebook): an
    // archive of the notebook is no file of the notebook — tracked, every backup would hold the
    // backups before it, and they would be listed as attachments and synced.
    ".brulion-backups",
    ".trash",
    ".git",
    ".obsidian",
    "logseq",
    ".stfolder",
    ".stversions",
    "node_modules",
    ".github",
];

/// Code points a file system may leave out when it compares names (Default_Ignorable_Code_Point).
fn is_ignorable_code_point(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x034F | 0x061C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF
        | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

/// A name every storage reads as it is written: ASCII, no dot at its start, no `:` or `~`, no dot
/// or space at its end.
fn is_plain_name(name: &str) -> bool {
    if name.starts_with('.') || name.ends_with('.') || name.ends_with(' ') {
        return false;
    }
    name.bytes().all(|c| c < 128 && c != b':' && c != b'~')
}

/// Windows' short name of a folder whose own name is none — "GIT~1" for ".git", "OBSIDI~1" for
/// ".obsidian"; after four of a kind, two letters and four hex digits ("GI1A2B~1"). `upper`:
/// the name in upper case.
fn is_short_name_of(upper: &str, dir: &str) -> bool {
    let hidden = dir.starts_with('.');
    if !hidden && dir.len() <= 8 {
        return false; // a short name of its own ("logseq")
    }
    let stem = if hidden { &dir[1..] } else { dir };
    let chars: Vec<char> = upper.chars().collect();
    let Some(tilde) = chars.iter().position(|&c| c == '~') else {
        return false;
    };
    if !(2..=6).contains(&tilde) || tilde + 1 >= chars.len() {
        return false;
    }
    if !chars[tilde + 1..].iter().all(char::is_ascii_digit) {
        return false;
    }
    let head = &chars[..tilde];
    let stem = stem.as_bytes();
    let starts_stem = |letters: usize| {
        letters <= stem.len()
            && head[..letters]
                .iter()
                .zip(&stem[..letters])
                .all(|(&a, &b)| a == char::from(b.to_ascii_uppercase()))
    };
    if head.len() >= 3.min(stem.len()) && starts_stem(head.len()) {
        return true;
    }
    head.len() == 6
        && starts_stem(2)
        && head[2..]
            .iter()
            .all(|c| c.is_ascii_digit() || ('A'..='F').contains(c))
}

/// Is `segment` another name of an ignored folder on some storage (any letter case of a hidden
/// one, dots and spaces at its end, an NTFS stream, Windows' short name, ignorable code points)?
fn is_ignored_elsewhere(segment: &str) -> bool {
    let mut name: String = segment
        .chars()
        .filter(|&c| !is_ignorable_code_point(c))
        .collect();
    let hidden = name.starts_with('.');
    if let Some(colon) = name.find(':') {
        // (A visible name before any colon is a title, "logseq: tips.md"; before a stream type it
        // is the folder.)
        if hidden || name[colon..].contains(":$") {
            name.truncate(colon);
        }
    }
    while name.ends_with('.') || name.ends_with(' ') {
        name.pop();
    }
    if name.is_empty() {
        return false;
    }
    // Folded both ways: storage compares names in upper case (NTFS: "ı" and "ſ" become "I" and
    // "S") or case-folded (Linux: "ſ" and the Kelvin sign become "s" and "k").
    let folded = if hidden {
        unicode::case_fold(&name)
    } else {
        String::new()
    };
    let upper = unicode::to_upper(&name);
    IGNORED_DIRS.iter().any(|dir| {
        name == *dir
            || is_short_name_of(&upper, dir)
            || (hidden
                && dir.starts_with('.')
                && (folded == *dir || upper == dir.to_ascii_uppercase()))
    })
}

fn is_ignored_dir(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    if IGNORED_DIRS.contains(&segment) {
        return true;
    }
    !is_plain_name(segment) && is_ignored_elsewhere(segment)
}

/// `name` is `prefix`, then text without a line break, then `suffix`, and at most one "\n" after
/// it: PCRE's `^prefix.*suffix$` (`$` also matches before a final line break).
fn pcre_prefix_any_suffix(name: &str, prefix: &str, suffix: &str) -> bool {
    let body = name.strip_suffix('\n').unwrap_or(name);
    body.len() >= prefix.len() + suffix.len()
        && body.starts_with(prefix)
        && body.ends_with(suffix)
        && !body[prefix.len()..body.len() - suffix.len()].contains('\n')
}

/// Temp files of sync tools and editors: Syncthing's, office lock files, downloads in progress,
/// Brulion's own, `.DS_Store`, `Thumbs.db`, `.stignore`, `.nomedia`.
pub fn is_temp_file(name: &str) -> bool {
    pcre_prefix_any_suffix(name, "~syncthing~", ".tmp")
        || pcre_prefix_any_suffix(name, ".syncthing.", ".tmp")
        || pcre_prefix_any_suffix(name, ".~lock.", "#")
        || name.ends_with(".part")
        || name.starts_with(".brulion-tmp-")
        || matches!(name, ".DS_Store" | "Thumbs.db" | ".stignore" | ".nomedia")
}

/// Paths that must never be indexed, read as notes or written by anything that takes a path from
/// outside: .brulion/, .brulion-backups/, .trash/, .git/, .obsidian/, logseq/, .stfolder,
/// .stversions/, node_modules/, .github/, and temp files ([`is_temp_file`]). A hidden name counts under every
/// name storage has for it — any letter case, dots and spaces at its end, an NTFS stream,
/// Windows' short name, ignorable code points inside it. Visible names keep their case:
/// "Import/Logseq/…" is a folder of notes.
pub fn is_ignored(path: &str) -> bool {
    let mut last = "";
    for segment in path.split('/') {
        if is_ignored_dir(segment) {
            return true;
        }
        last = segment;
    }
    // (A hidden file in any letter case: ".STIGNORE" is Syncthing's .stignore on storage that
    // folds case.)
    is_temp_file(last) || (last.starts_with('.') && is_temp_file(&unicode::to_lower(last)))
}

/// A Syncthing conflict copy's parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncthingConflict {
    pub original: String,
    /// "YYYY-MM-DDTHH:mm:ss", local.
    pub time: String,
    /// Short device id.
    pub device: String,
}

/// Parse "dir/Note.sync-conflict-20261014-101010-ABCDEFG.md" (the last such marker in the name).
pub fn parse_syncthing_conflict(path: &str) -> Option<SyncthingConflict> {
    const MARK: &str = ".sync-conflict-";
    let base = basename(path);
    // PCRE's `^(.*)\.sync-conflict-(\d{8})-(\d{6})-([A-Z0-9]{7})(\.[^./]*)?$`: the greedy `(.*)`
    // takes the last marker that fits; `.` matches no "\n"; `$` may stand before a final "\n".
    let mut candidates = base.match_indices(MARK).map(|(i, _)| i).collect::<Vec<_>>();
    candidates.reverse();
    for at in candidates {
        let head = &base[..at];
        if head.contains('\n') {
            continue;
        }
        let rest = &base.as_bytes()[at + MARK.len()..];
        let digits = |r: &[u8]| r.iter().all(u8::is_ascii_digit);
        if rest.len() < 8 + 1 + 6 + 1 + 7
            || !digits(&rest[..8])
            || rest[8] != b'-'
            || !digits(&rest[9..15])
            || rest[15] != b'-'
            || !rest[16..23]
                .iter()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            continue;
        }
        let tail = &base[at + MARK.len() + 23..];
        let ext = if tail.is_empty() || tail == "\n" {
            ""
        } else if tail.starts_with('.') && !tail[1..].contains(['.', '/']) {
            tail
        } else {
            continue;
        };
        let d = &base[at + MARK.len()..at + MARK.len() + 8];
        let t = &base[at + MARK.len() + 9..at + MARK.len() + 15];
        return Some(SyncthingConflict {
            original: join(dirname(path), &format!("{head}{ext}")),
            time: format!(
                "{}-{}-{}T{}:{}:{}",
                &d[..4],
                &d[4..6],
                &d[6..8],
                &t[..2],
                &t[2..4],
                &t[4..6]
            ),
            device: base[at + MARK.len() + 16..at + MARK.len() + 23].to_string(),
        });
    }
    None
}

/// A Syncthing conflict copy or Brulion's own "Name.conflict-<device>-<stamp>.md".
pub fn is_conflict_copy(path: &str) -> bool {
    if parse_syncthing_conflict(path).is_some() {
        return true;
    }
    // PCRE's `\.conflict-[^/]*\.md$`, case-insensitive: `[^/]*` takes line breaks too, and `$`
    // matches at the end or before a final "\n".
    let lower = path.to_ascii_lowercase();
    let ends = [Some(lower.len()), lower.strip_suffix('\n').map(str::len)];
    ends.into_iter().flatten().any(|end| {
        let Some(md) = lower[..end].strip_suffix(".md").map(str::len) else {
            return false;
        };
        lower[..md]
            .match_indices(".conflict-")
            .any(|(i, m)| !lower[i + m.len()..md].contains('/'))
    })
}

/// File-name-safe page name: reserved characters (`\ / : * ? " < > | # ^ [ ]` and controls) and
/// runs of spaces become one space, no leading dot or space (a hidden file), at most 180 UTF-16
/// units (never half an emoji), trimmed, NFC; "Untitled" when nothing is left.
pub fn sanitize_file_name(name: &str) -> String {
    const MAX_LENGTH: usize = 180;
    let mut replaced = String::with_capacity(name.len());
    let mut last_space = false;
    for c in nfc(name).chars() {
        let reserved = matches!(
            c,
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#' | '^' | '[' | ']'
        ) || (c as u32) < 0x20;
        // (PCRE's `\s` without Unicode properties: ASCII white space only.)
        let space = reserved || matches!(c, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r');
        if space {
            if !last_space {
                replaced.push(' ');
            }
        } else {
            replaced.push(c);
        }
        last_space = space;
    }
    let out = replaced.trim_start_matches(|c: char| c == '.' || unicode::is_space(c));
    let out = &out[..crate::strings::cut_length(out, MAX_LENGTH)];
    let out = out.trim();
    if out.is_empty() {
        "Untitled".to_string()
    } else {
        out.to_string()
    }
}

/// `path`, or with " 2", " 3", … before its extension until `exists` says no.
pub fn unique_path(path: &str, mut exists: impl FnMut(&str) -> bool) -> String {
    if !exists(path) {
        return path.to_string();
    }
    // The C++ appends the lower-cased extension: "Żółw.MD" → "Żółw 2.md".
    let ext = extension(path);
    let stem = if ext.is_empty() {
        path
    } else {
        let base_start = path.len() - basename(path).len();
        &path[..base_start + basename(path).rfind('.').unwrap_or(basename(path).len())]
    };
    let mut i = 2;
    loop {
        let candidate = format!("{stem} {i}{ext}");
        if !exists(&candidate) {
            return candidate;
        }
        i += 1;
    }
}
