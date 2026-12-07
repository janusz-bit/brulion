//! The project files' helpers for QML — the port of `CodeFiles` (`src/app/codefiles/codefiles.cpp`,
//! the QML singleton, docs/CODE-FILES.md): links of agents' answers to a project's files, paths
//! inside a folder, recently opened files, a file's icon.
//!
//! What `CodeFiles` only forwards to `brulion-codefiles` is called there (`mention_at`,
//! `with_mention`, `mention_end`, `hash_at`, `with_hash`, `hash_end`, `review_label`,
//! `review_comment`, `language_for_path`): the facade converts the UTF-16 carets. What stays C++:
//! `copyText` (the clipboard), `sizeText` (`QLocale::formattedDataSize`, the locale's) and
//! `refresh` (the index cache's, see [`crate::index`]).

use brulion_codefiles::{
    FileStat, ViewerFs, clean_relative_path, is_picture_name, language_for_path, parse_file_link,
    relative_inside,
};
use sha1::{Digest, Sha1};

/// A file or folder inside the project that a link names (`linkTarget`'s map).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkTarget {
    /// Relative to the project's folder.
    pub path: String,
    /// 0: none.
    pub line: i32,
    pub column: i32,
    pub end_line: i32,
    pub is_folder: bool,
}

/// A link a thread's message or tool call has (the chat's href: "page:<target>", a bare path, a
/// file: URL) as a file or folder inside `folder` that exists; `None` for anything else (pages of
/// the notebook, web addresses, files outside it, ones that are not there).
pub fn link_target(fs: &dyn ViewerFs, folder: &str, href: &str) -> Option<LinkTarget> {
    if folder.is_empty() || href.is_empty() {
        return None;
    }
    // The chat's links: "page:<percent-encoded target>[#fragment]" (InlineRenderer's).
    let target = if let Some(rest) = href.strip_prefix("page:") {
        rest
    } else if ["ext:", "tag:", "block:", "task:", "part:"]
        .iter()
        .any(|p| href.starts_with(p))
    {
        return None;
    } else {
        href
    };
    let link = parse_file_link(target)?;
    let relative = relative_inside(folder, &link.path);
    if relative.is_empty() {
        return None;
    }
    let absolute = format!("{}/{relative}", brulion_qt::clean_path(folder));
    let is_folder = match fs.stat(&absolute) {
        FileStat::Missing => return None,
        FileStat::Folder => true,
        FileStat::File { .. } => false,
    };
    Some(LinkTarget {
        path: relative,
        line: link.line,
        column: link.column,
        end_line: link.end_line,
        is_folder,
    })
}

/// `link_target`'s path ("" none).
pub fn link_path(fs: &dyn ViewerFs, folder: &str, href: &str) -> String {
    link_target(fs, folder, href)
        .map(|t| t.path)
        .unwrap_or_default()
}

/// `link_target`'s line (0 none).
pub fn link_line(fs: &dyn ViewerFs, folder: &str, href: &str) -> i32 {
    link_target(fs, folder, href).map_or(0, |t| t.line)
}

/// `path` (relative to `folder`, or absolute inside it) as an absolute path; "" when it leaves it.
pub fn absolute_path(folder: &str, path: &str) -> String {
    let relative = relative_inside(folder, path);
    if relative.is_empty() {
        String::new()
    } else {
        brulion_qt::clean_path(&format!("{}/{relative}", brulion_qt::clean_path(folder)))
    }
}

/// The relative path of `path` inside `folder` ("" outside).
pub fn relative_path(folder: &str, path: &str) -> String {
    relative_inside(folder, path)
}

/// [`relative_path`] of each of `paths`, those outside left out, each once.
pub fn relative_paths(folder: &str, paths: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in paths {
        let relative = relative_inside(folder, p);
        if !relative.is_empty() && !out.contains(&relative) {
            out.push(relative);
        }
    }
    out
}

/// `recent` with `path` first, each once, at most `max`.
pub fn with_recent(recent: &[String], path: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if !path.is_empty() {
        out.push(path.to_string());
    }
    for p in recent {
        if out.len() >= max {
            break;
        }
        if !p.is_empty() && !out.contains(p) {
            out.push(p.clone());
        }
    }
    out.truncate(max);
    out
}

/// The settings key of a folder's recent files ("code/recentFiles/<hash of the folder>": the
/// first 16 hex digits of the SHA-1 of the cleaned folder).
pub fn recent_key(folder: &str) -> String {
    let digest = Sha1::digest(brulion_qt::clean_path(folder).as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("code/recentFiles/{}", &hex[..16])
}

/// A file's icon by its name: "image", "code", "file-text"; a folder "folder".
pub fn file_icon(path: &str, folder: bool) -> &'static str {
    if folder {
        return "folder";
    }
    if is_picture_name(path) {
        return "image";
    }
    let language = language_for_path(path);
    if language.is_empty() || language == "text" || language == "markdown" || language == "csv" {
        "file-text"
    } else {
        "code"
    }
}

/// A relative path as the index keeps it ("" refused): `cleanRelativePath`.
pub fn clean_relative(path: &str) -> String {
    clean_relative_path(path)
}
