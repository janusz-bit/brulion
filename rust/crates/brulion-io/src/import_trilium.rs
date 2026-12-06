//! Trilium Notes importer (zadam/trilium, TriliumNext, Trilium 0.10x): the ZIP export of a note
//! tree, format "HTML" or "Markdown". `!!!meta.json` describes the tree — titles, types, labels
//! and relations, attachments, clones, the file of every note — so the import walks the meta,
//! never the (lossy) file names. Content conversion: [`crate::trilium`] (`import_trilium.cpp`).
//!
//! Mapping (see docs/IMPORT.md for the user's view):
//!
//! * A note with content is a page `<parent folders>/<title>.md`; a note with children gets a
//!   folder of the same name next to its page (or only the folder when it has no content). The
//!   branch prefix is part of the name ("Część I - Rozdział 1"), the bare title an alias. Sibling
//!   names are unique case-insensitively ("Zadania", "Zadania 2"), never a name the vault ignores
//!   or a daily note's path; the dialect has no order property, so Trilium's order shows only in
//!   the child lists.
//! * Below its content every page lists its children in Trilium's order (as Trilium shows its
//!   note list), after a `---` rule: links, images embedded; `#hideChildrenOverview`: only clone
//!   placements, image and file notes. Books (collections) are such lists; so are notes without
//!   content that carry labels, are linked to or hold clones.
//! * Day notes (#dateNote) are daily notes (a custom title suffix a heading); the calendar, year,
//!   quarter, month and week notes are folders only (pages when they have content or are linked
//!   to). Children of a day note are pages in the mirrored folder, listed in the day.
//! * Clones: the note is imported once, at its first place in the tree; every other place is a
//!   link to it in the child list of that place's parent.
//! * Code notes are pages with one fenced block (Markdown code notes: their Markdown); mermaid a
//!   `mermaid` block; a canvas one drawing (docs/SYNTAX.md §2 "Drawings"): Trilium's SVG picture
//!   with the Excalidraw scene embedded (the pictures pasted into the canvas inside the scene) —
//!   Brulion's own picture of the scene when Trilium's is missing or empty —, which Brulion's
//!   drawing editor and excalidraw.com open; mind map and spreadsheet (and a canvas whose content
//!   is no scene) their rendered image with the source kept as an attachment (mind maps also as a
//!   nested list) — an SVG Qt cannot draw (HTML labels, CSS) is linked instead of embedded;
//!   relation maps a list of their notes; web views a link. Image and file notes are attachments.
//!   Saved searches, note maps, rendered notes and launchers are skipped and listed in a warning;
//!   protected notes exported without a protected session have no content and are counted in a
//!   warning.
//! * Labels: without a value → tags, with a value → properties; relations → properties linking to
//!   the target page. Trilium's own labels and relations (iconClass, archived, sorted, calendar
//!   labels, scripts, sharing, …) are dropped; a template's attribute definitions become empty
//!   properties. Inheritable attributes stay on their note.
//! * Links name pages by their vault path, the title or the link's text as the alias
//!   (`[[Import/Trilium/Osoby/Jan Kowalski|Jan Kowalski]]`): Trilium's references are exact, a
//!   bare title would resolve to any page of that title (an earlier import, the user's own).
//!   References are resolved against the meta: relative links, links to other clone paths,
//!   attachment names, include-note boxes (by note id); links to notes outside the export keep
//!   only their text.
//! * Bounded work for hostile exports: notes over [`MAX_TEXT_BYTES`] or [`MAX_LIST_ITEMS`] are kept
//!   as files, folder paths stop at [`MAX_FOLDER_DEPTH`] / [`MAX_FOLDER_BYTES`], sibling names and
//!   frontmatter are built in linear time.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_dates::{Date, QtLocale};
use brulion_drawing::excalidraw::{
    MAX_SCENE_BYTES, MAX_SCENE_CONTAINERS, scene_from_object, scene_json,
};
use brulion_drawing::svgwrite::{SvgOptions, svg_with_scene_json, to_svg};
use brulion_drawing::{Drawing, editable as drawing_editable, read_drawing};
use brulion_markdown::{Value, VariantMap};
use brulion_qt::{
    ends_with_ignoring_case, eq_ignoring_case, starts_with_ignoring_case, string_to_i32,
};
use brulion_qtjson::{JsonFormat, Object, Value as Json, to_json};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::{case_fold, to_lower};
use regex::Regex;

use crate::files::{InputFile, bytes_of};
use crate::htmlmarkdown::escape_markdown_text;
use crate::htmlutil::{code_fence_for, decode_html_entities};
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, VaultPath, attachment_file_name, attachment_link, decode_data_uri, decode_text,
    extension_for_mime, page_segment, path_key, tag_name,
};
use crate::iomsg::plural;
use crate::links::{percent_decode, wiki_link};
use crate::trilium;
use crate::zip::sanitize_archive_path;

const MAX_META_BYTES: usize = 256 << 20;
const MAX_NOTES: usize = 500_000;
/// Deeper notes share the folder of their ancestor at this level (file systems limit paths)…
const MAX_FOLDER_DEPTH: usize = 40;
/// … and so do notes whose folder path (relative to the target folder) would get longer than this
/// many bytes of UTF-8 (Linux and Android allow 4096 for a whole path).
const MAX_FOLDER_BYTES: usize = 1024;
/// Larger text notes are kept as files (converting them would take very long).
const MAX_TEXT_BYTES: usize = 4 << 20;
/// Text notes with more list items are kept as files too.
const MAX_LIST_ITEMS: usize = 5_000;
/// Larger (or binary) code notes are kept as files.
const MAX_CODE_BYTES: usize = 4 << 20;
const MAX_LISTED_TITLES: usize = 10;
const MAX_MIND_MAP_DEPTH: usize = 32;

const META_NAME: &str = "!!!meta.json";

/// `!!!meta.json` of the export: the shallowest one (at the top of a ZIP, or in the folder of an
/// unpacked and re-packed export).
fn find_meta(files: &[InputFile]) -> Option<&InputFile> {
    let mut best: Option<&InputFile> = None;
    let mut best_depth = usize::MAX;
    for f in files {
        if paths::basename(&f.path) != META_NAME {
            continue;
        }
        let depth = f.path.matches('/').count();
        if depth < best_depth {
            best = Some(f);
            best_depth = depth;
        }
    }
    best
}

fn looks_like_meta(data: &[u8]) -> bool {
    let contains = |needle: &[u8]| data.windows(needle.len()).any(|w| w == needle);
    data.trim_ascii().starts_with(b"{") && contains(b"\"files\"") && contains(b"\"formatVersion\"")
}

fn has_scheme(text: &str) -> bool {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]{1,31}:").expect("valid pattern"));
    RE.is_match(text)
}

/// Text of a note file: UTF-8 as Trilium writes it (a BOM skipped). A damaged byte becomes U+FFFD
/// instead of the whole note being read in a single-byte code page ([`decode_text`]).
fn utf8_text(data: &[u8]) -> String {
    if data.starts_with(b"\xFF\xFE") || data.starts_with(b"\xFE\xFF") {
        return decode_text(data); // UTF-16 with a BOM: not Trilium's, but readable
    }
    brulion_qt::from_utf8(data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data))
}

/// A title as one line: control characters and line breaks become spaces.
fn clean_title(title: &str) -> String {
    let spaced: String = title
        .chars()
        .map(|c| {
            let u = c as u32;
            if u < 0x20 || u == 0x7f || u == 0x2028 || u == 0x2029 {
                ' '
            } else {
                c
            }
        })
        .collect();
    brulion_qt::simplified(&spaced)
}

/// Labels with a meaning for Trilium itself (packages/commons/src/lib/builtin_attributes.ts), not
/// the user's data.
fn is_system_label(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "inbox",
        "disableVersioning",
        "versioningLimit",
        "calendarRoot",
        "archived",
        "excludeFromExport",
        "disableInclusion",
        "appCss",
        "appTheme",
        "appThemeBase",
        "customFont",
        "hidePromotedAttributes",
        "readOnly",
        "autoReadOnlyDisabled",
        "cssClass",
        "iconClass",
        "keyboardShortcut",
        "run",
        "runOnInstance",
        "runAtHour",
        "customRequestHandler",
        "customResourceProvider",
        "widget",
        "similarNotesWidgetDisabled",
        "workspace",
        "searchHome",
        "sqlConsoleHome",
        "llmChatHome",
        "datePattern",
        "weekPattern",
        "enableWeekNote",
        "monthPattern",
        "quarterPattern",
        "yearPattern",
        "enableQuarterNote",
        "dateNote",
        "weekNote",
        "monthNote",
        "quarterNote",
        "yearNote",
        "pageSize",
        "viewType",
        "mapRootNoteId",
        "mapExcludeRelation",
        "mapIncludeRelation",
        "excludeFromNoteMap",
        "bookmarkFolder",
        "bookmarked",
        "sorted",
        "sortDirection",
        "sortFoldersFirst",
        "sortNatural",
        "sortLocale",
        "top",
        "bottom",
        "fullContentWidth",
        "subtreeHidden",
        "expanded",
        "displayRelations",
        "hideRelations",
        "titleTemplate",
        "template",
        "snippet",
        "snippetDescription",
        "textSnippet",
        "textSnippetDescription",
        "aiQuickAction",
        "toc",
        "color",
        "keepCurrentHoisting",
        "executeButton",
        "executeDescription",
        "executeTitle",
        "newNotesOnTop",
        "clipperInbox",
        "clipType",
        "sentFromSender",
        "hideChildrenOverview",
        "mediaNotesPlayMode",
        "collection",
        "webViewSrc",
        "hideHighlightWidget",
        "iconPack",
        "docName",
        "docUrl",
        "language",
        "originalFileName",
        "command",
        "displayMode",
        "searchString",
        "ancestorDepth",
        "orderBy",
        "orderDirection",
        "limit",
        "fastSearch",
        "includeArchivedNotes",
        "debug",
        "launcherType",
        "builtinWidget",
        "scriptInLauncherContent",
        "baseSize",
        "growthFactor",
        "desktopOnly",
        "electronOnly",
        "serverOnly",
        "beta",
        "oneNotePageId",
        "oneNoteSectionId",
        "oneNoteImportFailed",
        "stateId",
        "markdownSymbol",
        "isCompleted",
        "isHidden",
        "maxNestingDepth",
        "includeArchived",
        "boardCardRedirectTo",
        "tabWidth",
        "indentWithTabs",
        "wrapLines",
        "printLandscape",
        "printPageSize",
        "printScale",
        "printMargins",
        "mapType",
        // zadam/trilium 0.6x
        "bookZoomLevel",
        "hideIncludedImages",
        "manualTransactionHandling",
        "cssClassPrefix",
    ];
    // "label:x" / "relation:x" (attribute definitions), "board:…", "calendar:…", "disabled:…";
    // "noteInfoWidgetDisabled" and the like.
    static FAMILY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:share|workspace|runOn)[A-Z]|WidgetDisabled$").expect("valid pattern")
    });
    NAMES.contains(&name) || name.contains(':') || FAMILY.is_match(name)
}

/// Relations with a meaning for Trilium itself (links it records automatically, scripts,
/// templates, sharing).
fn is_system_relation(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "internalLink",
        "imageLink",
        "relationMapLink",
        "includeNoteLink",
        "internalBookmark",
        "template",
        "inherit",
        "dateTemplate",
        "weekTemplate",
        "monthTemplate",
        "quarterTemplate",
        "yearTemplate",
        "widget",
        "renderNote",
        "searchScript",
        "ancestor",
        "target",
        "script",
        "hoistedNote",
        "shareCss",
        "shareLogo",
        "shareOpenGraphImage",
        "shareJs",
        "shareHtml",
        "shareTemplate",
        "shareFavicon",
        "includeMapLink",
    ];
    static FAMILY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^runOn[A-Z]").expect("valid pattern"));
    NAMES.contains(&name) || name.contains(':') || FAMILY.is_match(name)
}

/// Note types without a counterpart in Brulion (skipped, listed in a warning).
fn is_skipped_type(kind: &str) -> bool {
    matches!(
        kind,
        "search"
            | "noteMap"
            | "note-map"
            | "render"
            | "launcher"
            | "doc"
            | "contentWidget"
            | "llmChat"
            | "aiChat"
    )
}

/// Types imported as pages with their own conversion (everything else unknown counts as text, as
/// in Trilium).
fn is_special_type(kind: &str) -> bool {
    matches!(
        kind,
        "code"
            | "mermaid"
            | "canvas"
            | "mindMap"
            | "spreadsheet"
            | "relationMap"
            | "relation-map"
            | "webView"
            | "web-view"
            | "book"
            | "image"
            | "file"
    )
}

fn is_container_label(name: &str) -> bool {
    matches!(
        name,
        "calendarRoot"
            | "workspaceCalendarRoot"
            | "yearNote"
            | "quarterNote"
            | "monthNote"
            | "weekNote"
    )
}

/// The rendered image Trilium stores with a diagram note ("mermaid-export.svg", …).
fn is_export_image(note_type: &str, attachment_title: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:mermaid|canvas|mindmap|spreadsheet)-export\.(?:svg|png)$")
            .expect("valid pattern")
    });
    matches!(note_type, "mermaid" | "canvas" | "mindMap" | "spreadsheet")
        && RE.is_match(attachment_title)
}

/// Can Brulion show the rendered image of a diagram? Mermaid's and mind maps' SVGs draw their
/// labels in `<foreignObject>` (HTML) and style everything with CSS: Qt's SVG renderer shows them
/// as black shapes without text. Such an image is linked, not embedded.
fn is_renderable_export(note_type: &str, file_name: &str, data: &[u8]) -> bool {
    if !brulion_qt::ends_with_ignoring_case(file_name, ".svg") {
        return true;
    }
    let contains = |needle: &[u8]| data.windows(needle.len()).any(|w| w == needle);
    if contains(b"<foreignObject") || contains(b"<foreignobject") {
        return false;
    }
    (note_type != "mermaid" && note_type != "mindMap") || !contains(b"<style")
}

/// Image files Brulion shows in a list of child notes (others are linked).
fn is_image_file(path: &str) -> bool {
    matches!(
        paths::extension(path).as_str(),
        ".png"
            | ".jpg"
            | ".jpeg"
            | ".gif"
            | ".webp"
            | ".svg"
            | ".bmp"
            | ".avif"
            | ".heic"
            | ".tif"
            | ".tiff"
            | ".ico"
    )
}

/// A URL as a Markdown link destination.
fn url_destination(url: &str) -> String {
    let mut out = String::new();
    for c in url.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '\n' | '\r' | '\t' => {}
            _ => out.push(c),
        }
    }
    out
}

/// A file name (one path segment) with an extension (from the MIME type when it has none): "/"
/// and "\" of a title are no folders, ".." goes nowhere.
fn file_name_of(name: &str, mime: &str, fallback: &str) -> String {
    let mut f = clean_title(&name.replace(['/', '\\'], " "));
    if f.is_empty() {
        f = fallback.to_owned();
    }
    if paths::extension(&f).is_empty() {
        f.push_str(&extension_for_mime(mime));
    }
    attachment_file_name(&f)
}

/// The page content: frontmatter and the non-empty parts separated by blank lines.
fn compose(frontmatter: &VariantMap, order: &[String], parts: &[String]) -> String {
    let kept: Vec<&String> = parts.iter().filter(|p| !p.trim().is_empty()).collect();
    let mut out = if frontmatter.is_empty() {
        String::new()
    } else {
        brulion_markdown::frontmatter::stringify_frontmatter(frontmatter, order)
    };
    if !kept.is_empty() {
        out.push_str(
            &kept
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
        );
        out.push('\n');
    }
    out
}

/// `code` as a fenced code block of `language`; nothing when it is blank.
fn fenced_code(code: &str, language: &str) -> String {
    if code.trim().is_empty() {
        return String::new();
    }
    let fence = code_fence_for(code);
    format!("{fence}{language}\n{code}\n{fence}")
}

#[derive(Debug, Clone, Default)]
struct Attribute {
    relation: bool,
    name: String,
    value: String,
}

#[derive(Debug, Clone)]
struct Attachment {
    id: String,
    title: String,
    mime: String,
    /// Archive path of its file.
    source: String,
    /// Linked or embedded by a note.
    referenced: bool,
    /// An image Brulion can show ([`is_renderable_export`]).
    renderable: bool,
    /// Where it was stored (empty: its file is missing).
    path: VaultPath,
    /// Kept inside its canvas's drawing (Trilium's picture of the canvas, a picture pasted into
    /// it): `path` is the drawing, nothing stored of its own.
    in_drawing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    /// Not imported (a clone placement, a saved search, a protected note …).
    #[default]
    Skip,
    /// A page.
    Page,
    /// A daily note.
    Journal,
    /// Only a folder for its children.
    Folder,
    /// An attachment (image and file notes).
    Asset,
}

#[derive(Debug, Clone, Default)]
struct Note {
    // From the meta.
    id: String,
    title: String,
    prefix: String,
    note_type: String,
    mime: String,
    format: String,
    clone: bool,
    /// "[protected]": exported without a protected session.
    protected_note: bool,
    /// Archive path of the content file ("" none).
    data_source: String,
    /// Archive path of the folder of the children.
    dir_source: String,
    /// The meta names a folder (dirFileName).
    has_dir: bool,
    attributes: Vec<Attribute>,
    attachments: Vec<Attachment>,
    parent: Option<usize>,
    children: Vec<usize>,

    // Decided by the import.
    kind: Kind,
    /// A clone placement: the imported note.
    primary: Option<usize>,
    /// The root of a whole-tree export: its children are at the top.
    transparent: bool,
    /// Its page lists its children.
    list_children: bool,
    /// Folder (relative to the target folder) the note is in.
    folder: String,
    /// Folder of its children.
    child_folder: String,
    /// Page / folder name in `folder`.
    name: String,
    page: VaultPath,
    date: Option<Date>,
    /// A day note: its title beyond "16 - Friday" ("Christmas Eve!").
    day_title: String,
    asset: VaultPath,
    /// A canvas: its drawing, one SVG with the scene ("" none).
    drawing: VaultPath,
    /// Brulion can show the drawing (else it is linked).
    drawing_renderable: bool,
}

impl Note {
    fn label(&self, key: &str) -> String {
        self.attributes
            .iter()
            .find(|a| !a.relation && a.name == key)
            .map(|a| a.value.clone())
            .unwrap_or_default()
    }

    fn has_label(&self, key: &str) -> bool {
        self.attributes.iter().any(|a| !a.relation && a.name == key)
    }
}

/// A reference in a note: a note, an attachment of a note, or something not in the export.
#[derive(Debug, Clone, Copy, Default)]
struct Ref {
    note: Option<usize>,
    attachment: Option<usize>,
    missing: bool,
}

/// `QVariant::toString()` of a JSON value that is no string.
fn variant_string(v: &Json) -> String {
    match v {
        Json::String(s) => s.as_str().to_owned(),
        Json::Bool(b) => b.to_string(),
        Json::Integer(i) => i.to_string(),
        Json::Double(d) => brulion_markdown::value::qt_number(*d),
        _ => String::new(),
    }
}

/// Has note `n` a file with content (an HTML page: something inside its content wrapper)?
fn has_content(files: &HashMap<String, &InputFile>, n: &Note) -> bool {
    let Some(f) = file_of(files, &n.data_source) else {
        return false;
    };
    if f.data.trim_ascii().is_empty() {
        return false;
    }
    let html = n.format != "markdown"
        && !paths::is_markdown(&n.data_source)
        && eq_ignoring_case(&paths::extension(&n.data_source), ".html");
    !html
        || f.data.len() > MAX_TEXT_BYTES
        || !trilium::note_body(&utf8_text(&f.data)).trim().is_empty()
}

fn file_of<'a>(files: &HashMap<String, &'a InputFile>, source: &str) -> Option<&'a InputFile> {
    if source.is_empty() {
        None
    } else {
        files.get(&path_key(source)).copied()
    }
}

fn has_user_attributes(n: &Note) -> bool {
    n.attributes.iter().any(|a| {
        if a.relation {
            !is_system_relation(&a.name)
        } else {
            !is_system_label(&a.name)
        }
    })
}

fn display_name(n: &Note) -> String {
    let title = if n.title.is_empty() {
        tr!("IoMessages", "Untitled")
    } else {
        n.title.clone()
    };
    if n.prefix.is_empty() {
        title
    } else {
        format!("{} - {title}", n.prefix)
    }
}

/// The imported note a reference to note `i` means (clones: the first placement).
fn effective(notes: &[Note], i: Option<usize>) -> Option<usize> {
    let i = i?;
    let n = notes.get(i)?;
    if n.clone { n.primary } else { Some(i) }
}

/// The part of a day note's title after Trilium's "16 - Friday" ("16 - Piątek - Urodziny" ->
/// "Urodziny"); empty for the plain pattern.
fn custom_day_title(title: &str, date: Date) -> String {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"^0?([0-9]{{1,2}}){WS}*-{WS}*[^-]+?{WS}+-{WS}+(.+)$"
        ))
        .expect("valid pattern")
    });
    let Some(m) = RE.captures(title.trim()) else {
        return String::new();
    };
    if string_to_i32(&m[1]).unwrap_or(0) != i32::from(date.day()) {
        return String::new();
    }
    m[2].trim().to_owned()
}

/// `QString::number(double)`.
fn number_text(d: f64) -> String {
    brulion_qt::number_g(d, 6)
}

/// A count of `needle` in `data` (`QByteArray::count`: occurrences that do not overlap).
fn count_sub(data: &[u8], needle: &[u8]) -> usize {
    let mut count = 0;
    let mut i = 0;
    while i + needle.len() <= data.len() {
        if data[i..i + needle.len()] == *needle {
            count += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    count
}

fn scheme_of(url: &str) -> String {
    Url::new(url).scheme().to_lowercase()
}

/// Where the references of the export lead to.
#[derive(Debug, Default)]
struct Lookups {
    by_id: HashMap<String, usize>,
    by_data: HashMap<String, usize>,
    by_dir: HashMap<String, usize>,
    by_attachment_path: HashMap<String, Ref>,
    by_attachment_id: HashMap<String, Ref>,
}

fn archive_path(dir: &str, name: &str) -> String {
    sanitize_archive_path(&if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    })
}

impl Lookups {
    fn by_note_id(&self, id: &str) -> Ref {
        match self.by_id.get(id) {
            Some(&i) => Ref {
                note: Some(i),
                ..Ref::default()
            },
            None => Ref {
                missing: true,
                ..Ref::default()
            },
        }
    }

    fn by_attachment_id(&self, id: &str) -> Ref {
        self.by_attachment_id.get(id).copied().unwrap_or(Ref {
            missing: true,
            ..Ref::default()
        })
    }

    /// Trilium's note path "root/…/<noteId>?viewMode=attachments&attachmentId=…".
    fn by_note_path(&self, path: &str) -> Ref {
        static ATTACHMENT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?:^|&)attachmentId=([A-Za-z0-9_]+)").expect("valid pattern")
        });
        let q = path.find('?');
        if let Some(q) = q
            && let Some(m) = ATTACHMENT.captures(&path[q + 1..])
        {
            return self.by_attachment_id(&m[1]);
        }
        let mut note_path = q.map_or(path, |q| &path[..q]);
        if let Some(hash) = note_path.find('#') {
            note_path = &note_path[..hash];
        }
        match note_path.split('/').rfind(|s| !s.is_empty()) {
            Some(id) => self.by_note_id(id),
            None => Ref {
                missing: true,
                ..Ref::default()
            },
        }
    }

    /// What `href` (an `href`/`src` as written in a note whose file is in `source_dir`) refers to;
    /// `None` when it is no reference into the export (a URL, a fragment).
    fn resolve(&self, href: &str, source_dir: &str) -> Option<Ref> {
        let h = href.trim();
        if h.is_empty() {
            return None;
        }
        if h.starts_with("#root") || h.starts_with("#/root") {
            let skip = if h.starts_with("#/") { 2 } else { 1 };
            return Some(self.by_note_path(&h[skip..]));
        }
        if h.starts_with('#') || has_scheme(h) || h.starts_with("//") {
            return None;
        }
        let decoded = percent_decode(h);
        let mut candidates: Vec<String> = vec![h.to_owned(), decoded.clone()];
        for c in [h, decoded.as_str()] {
            if let Some(cut) = c.find(['?', '#'])
                && cut > 0
            {
                candidates.push(c[..cut].to_owned());
            }
        }
        for c in &candidates {
            // A link to a note without a file and folder (a protected note): "Folder/" or, in old
            // exports, "Folder/undefined".
            if c.ends_with('/') || c == "undefined" || c.ends_with("/undefined") {
                return Some(Ref {
                    missing: true,
                    ..Ref::default()
                });
            }
            let key = path_key(&archive_path(source_dir, c));
            if let Some(&i) = self.by_data.get(&key) {
                return Some(Ref {
                    note: Some(i),
                    ..Ref::default()
                });
            }
            if let Some(r) = self.by_attachment_path.get(&key) {
                return Some(*r);
            }
            if let Some(&i) = self.by_dir.get(&key) {
                return Some(Ref {
                    note: Some(i),
                    ..Ref::default()
                });
            }
        }
        // References the export did not rewrite (the server's API paths).
        static API: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?:^|/)api/(images|attachments|notes)/([A-Za-z0-9_]+)")
                .expect("valid pattern")
        });
        if let Some(m) = API.captures(&decoded) {
            return Some(if &m[1] == "attachments" {
                self.by_attachment_id(&m[2])
            } else {
                self.by_note_id(&m[2])
            });
        }
        Some(Ref {
            missing: true,
            ..Ref::default()
        })
    }
}

/// What went wrong, for the closing warnings.
#[derive(Debug, Default)]
struct Flags {
    missing_links: Cell<bool>,
    missing_images: Cell<bool>,
    missing_files: Cell<bool>,
    flattened: Cell<bool>,
}

/// A canvas note's scene ([`TriliumImport::canvas_scene`]).
struct CanvasScene {
    drawing: Drawing,
    /// The scene as Trilium stored it (made a scene as `canvas_scene` says), with the pictures
    /// folded into it.
    object: Object,
    /// The picture old Trilium kept in the content (`svg`; empty: none).
    legacy_picture: Vec<u8>,
    /// The image attachments whose pictures are in `files` now (their indices).
    folded: HashSet<usize>,
    /// The pictures were not folded: together they are more than a scene may hold.
    pictures_too_large: bool,
}

struct TriliumImport<'a> {
    ctx: Rc<RefCell<ImportContext>>,
    /// Archive folder of the export (the folder of !!!meta.json).
    root: String,
    meta_data: Vec<u8>,
    files: HashMap<String, &'a InputFile>,
    /// Files the meta accounts for.
    known: HashSet<String>,
    notes: Vec<Note>,
    lookups: Lookups,
    used_names: HashMap<String, HashSet<String>>,
    /// Folder key + "\n" + name key -> next suffix to try.
    next_suffix: HashMap<String, usize>,
    /// Title keys of the imported pages.
    page_titles: HashSet<String>,
    skipped: Vec<String>,
    protected: i64,
    flags: Rc<Flags>,
}

struct Pending<'v> {
    object: &'v Json,
    parent: Option<usize>,
    dir: String,
}

/// The notes of a list, pushed last to first (so that they pop in the meta's order).
fn push_notes<'v>(
    stack: &mut Vec<Pending<'v>>,
    notes: &'v [Json],
    parent: Option<usize>,
    dir: &str,
) {
    for o in notes.iter().rev() {
        let Some(object) = o.as_object() else {
            continue;
        };
        if !object.is_empty() && !o.get("noImport").to_bool() {
            stack.push(Pending {
                object: o,
                parent,
                dir: dir.to_owned(),
            });
        }
    }
}

impl<'a> TriliumImport<'a> {
    fn new(
        files: &'a [InputFile],
        meta: &InputFile,
        ctx: Rc<RefCell<ImportContext>>,
    ) -> TriliumImport<'a> {
        let mut by_path = HashMap::new();
        for f in files {
            by_path.insert(path_key(&f.path), f);
        }
        let mut known = HashSet::new();
        known.insert(path_key(&meta.path));
        TriliumImport {
            ctx,
            root: paths::dirname(&meta.path).to_owned(),
            meta_data: meta.data.clone(),
            files: by_path,
            known,
            notes: Vec::new(),
            lookups: Lookups::default(),
            used_names: HashMap::new(),
            next_suffix: HashMap::new(),
            page_titles: HashSet::new(),
            skipped: Vec::new(),
            protected: 0,
            flags: Rc::new(Flags::default()),
        }
    }

    fn run(mut self) {
        if !self.parse_meta() {
            return;
        }
        self.resolve_clones();
        self.classify();
        self.mark_references();
        self.place();
        let renderer = Renderer::new(self);
        renderer.render_all();
        renderer.report();
    }

    fn warn(&self, message: &str) {
        self.ctx.borrow_mut().warn(message);
    }

    fn file(&self, source: &str) -> Option<&'a InputFile> {
        file_of(&self.files, source)
    }

    // --- the meta -------------------------------------------------------------------------------

    fn parse_meta(&mut self) -> bool {
        if self.meta_data.len() > MAX_META_BYTES {
            self.warn(&tr!(
                "IoMessages",
                "The Trilium export is too large to be read."
            ));
            return false;
        }
        let parsed = brulion_qtjson::parse(&self.meta_data);
        self.meta_data = Vec::new();
        let meta = match parsed {
            Ok(v) if v.is_object() && v.get("files").is_array() => v,
            other => {
                let reason = match other {
                    Err(e) => e.error_string().to_owned(),
                    Ok(_) => tr!("IoMessages", "the list of notes is missing"),
                };
                self.warn(&tr!(
                    "IoMessages",
                    "The Trilium export cannot be read: “!!!meta.json” is damaged (%1). Nothing was imported.",
                    reason
                ));
                return false;
            }
        };
        let top: &[Json] = meta.get("files").items();
        // "HTML for web publishing" (share theme): a static site, not notes to import.
        let mut share = self
            .files
            .contains_key(&path_key(&paths::join(&self.root, "search-index.json")));
        for o in top {
            if !o.get("noImport").to_bool() {
                continue;
            }
            let data = o.get("dataFileName").to_qstring();
            if data.starts_with("assets/") {
                share = true;
            }
            // navigation.html, index.html, style.css
            self.known
                .insert(path_key(&archive_path(&self.root, &data)));
        }
        if share {
            self.warn(&tr!(
                "IoMessages",
                "This is Trilium's export for web publishing. Export the notes again with the format “HTML” or “Markdown” and import that ZIP file."
            ));
            return false;
        }
        let version = meta.get("formatVersion");
        if !version.is_double() || (version.to_int() != 1 && version.to_int() != 2) {
            let shown = if version.is_double() {
                number_text(version.to_double())
            } else {
                version.to_qstring()
            };
            self.warn(&tr!(
                "IoMessages",
                "The Trilium export has a format version Brulion does not know (%1); the notes were imported as well as possible.",
                shown
            ));
        }

        // Depth-first in the meta's order.
        let mut stack: Vec<Pending> = Vec::new();
        let root = self.root.clone();
        push_notes(&mut stack, top, None, &root);
        while let Some(p) = stack.pop() {
            if self.notes.len() >= MAX_NOTES {
                self.warn(&tr!(
                    "IoMessages",
                    "The Trilium export is too large; only a part of it was imported."
                ));
                break;
            }
            let o = p.object;
            let mut n = Note {
                drawing_renderable: true,
                ..Note::default()
            };
            n.id = o.get("noteId").to_qstring().trim().to_owned();
            n.title = clean_title(&o.get("title").to_qstring());
            n.prefix = clean_title(&o.get("prefix").to_qstring());
            n.note_type = o.get("type").to_qstring().trim().to_owned();
            if n.note_type.is_empty() {
                n.note_type = "text".to_owned();
            }
            n.mime = o.get("mime").to_qstring().trim().to_owned();
            n.format = to_lower(o.get("format").to_qstring().trim());
            n.clone = o.get("isClone").to_bool();
            let data = o.get("dataFileName").to_qstring();
            if !data.is_empty() {
                n.data_source = archive_path(&p.dir, &data);
            }
            let dir = o.get("dirFileName").to_qstring();
            n.has_dir = !dir.is_empty() && !archive_path(&p.dir, &dir).is_empty();
            n.dir_source = if n.has_dir {
                archive_path(&p.dir, &dir)
            } else {
                p.dir.clone()
            };
            n.protected_note = n.data_source.is_empty() && n.title == "[protected]";
            n.parent = p.parent;
            for a in o.get("attributes").items() {
                let mut kind = a.get("type").to_qstring();
                let mut name = a.get("name").to_qstring().trim().to_owned();
                // Very old exports: attribute definitions as their own types.
                if kind == "label-definition" || kind == "relation-definition" {
                    name = format!("{}:{name}", kind.split('-').next().unwrap_or(""));
                    kind = "label".to_owned();
                }
                if name.is_empty() || (kind != "label" && kind != "relation") {
                    continue;
                }
                let value = a.get("value");
                n.attributes.push(Attribute {
                    relation: kind == "relation",
                    name,
                    value: variant_string(value),
                });
            }
            for a in o.get("attachments").items() {
                let source = a.get("dataFileName").to_qstring();
                n.attachments.push(Attachment {
                    id: a.get("attachmentId").to_qstring().trim().to_owned(),
                    title: clean_title(&a.get("title").to_qstring()),
                    mime: a.get("mime").to_qstring().trim().to_owned(),
                    source: if source.is_empty() {
                        String::new()
                    } else {
                        archive_path(&p.dir, &source)
                    },
                    referenced: false,
                    renderable: true,
                    path: String::new(),
                    in_drawing: false,
                });
            }
            let index = self.notes.len();
            if let Some(parent) = p.parent {
                self.notes[parent].children.push(index);
            }
            if let Some(children) = o.get("children").as_array() {
                push_notes(&mut stack, children, Some(index), &n.dir_source);
            }
            self.notes.push(n);
        }
        // Lookups for references.
        for (i, n) in self.notes.iter().enumerate() {
            self.known.insert(path_key(&n.data_source));
            for a in &n.attachments {
                self.known.insert(path_key(&a.source));
            }
            if n.clone {
                continue;
            }
            if !n.data_source.is_empty() {
                self.lookups.by_data.insert(path_key(&n.data_source), i);
            }
            if n.has_dir {
                self.lookups.by_dir.insert(path_key(&n.dir_source), i);
            }
            for (k, a) in n.attachments.iter().enumerate() {
                let r = Ref {
                    note: Some(i),
                    attachment: Some(k),
                    missing: false,
                };
                if !a.source.is_empty() {
                    self.lookups
                        .by_attachment_path
                        .insert(path_key(&a.source), r);
                }
                if !a.id.is_empty() {
                    self.lookups.by_attachment_id.insert(a.id.clone(), r);
                }
            }
        }
        true
    }

    /// The first placement of a note is imported, later ones (Trilium's clone stubs, or a note id
    /// seen again) are links to it.
    fn resolve_clones(&mut self) {
        for i in 0..self.notes.len() {
            let n = &mut self.notes[i];
            if n.id.is_empty() {
                n.clone = false;
                continue;
            }
            if !n.clone && !self.lookups.by_id.contains_key(&n.id) {
                self.lookups.by_id.insert(n.id.clone(), i);
            } else {
                n.clone = true;
            }
        }
        for n in &mut self.notes {
            if n.clone {
                n.primary = self.lookups.by_id.get(&n.id).copied();
            }
        }
    }

    fn classify(&mut self) {
        for i in 0..self.notes.len() {
            if self.notes[i].clone {
                continue;
            }
            let has_children = !self.notes[i].children.is_empty();
            let n = &self.notes[i];
            if n.parent.is_none() && n.id == "root" && n.data_source.is_empty() {
                let n = &mut self.notes[i];
                n.transparent = true;
                n.kind = Kind::Folder;
                continue;
            }
            if n.protected_note {
                self.protected += 1;
                self.notes[i].kind = if has_children {
                    Kind::Folder
                } else {
                    Kind::Skip
                };
                continue;
            }
            let kind_name = n.note_type.clone();
            if kind_name == "image" || kind_name == "file" {
                let missing = n.data_source.is_empty();
                self.notes[i].kind = if missing {
                    if has_children {
                        Kind::Folder
                    } else {
                        Kind::Skip
                    }
                } else {
                    Kind::Asset
                };
                if missing {
                    self.flags.missing_files.set(true);
                }
                continue;
            }
            if is_skipped_type(&kind_name) {
                self.skipped.push(n.title.clone());
                self.notes[i].kind = if has_children {
                    Kind::Folder
                } else {
                    Kind::Skip
                };
                continue;
            }
            if n.attributes
                .iter()
                .any(|a| !a.relation && is_container_label(&a.name))
            {
                // Calendar, year, month … notes: folders unless they have content.
                let content = has_content(&self.files, n);
                self.notes[i].kind = if content { Kind::Page } else { Kind::Folder };
                continue;
            }
            let day = brulion_dates::qt_format::parse_date(
                n.label("dateNote").trim(),
                "yyyy-MM-dd",
                QtLocale::C,
                1900,
            );
            if let Some(date) = day
                && !is_special_type(&kind_name)
            {
                let title = custom_day_title(&n.title, date);
                let n = &mut self.notes[i];
                n.kind = Kind::Journal;
                n.date = Some(date);
                n.day_title = title;
                continue;
            }
            // Collections ("geoMap": an old map collection).
            if kind_name == "book" || kind_name == "geoMap" {
                // An empty collection without children (a calendar root of another export) is
                // nothing; one that is linked to still gets a page (need_page).
                let content = has_children || has_content(&self.files, n);
                let n = &mut self.notes[i];
                n.kind = if content { Kind::Page } else { Kind::Folder };
                n.list_children = true;
                continue;
            }
            if is_special_type(&kind_name) || !n.data_source.is_empty() || !has_children {
                // A leaf always has a file; without one it is an empty page.
                let missing = n.data_source.is_empty()
                    && !has_children
                    && kind_name != "webView"
                    && kind_name != "web-view";
                self.notes[i].kind = Kind::Page;
                if missing {
                    self.flags.missing_files.set(true);
                }
                continue;
            }
            self.notes[i].kind = Kind::Folder;
        }
    }

    // --- references -----------------------------------------------------------------------------

    /// Mark what a reference leads to before names are given.
    fn mark(&mut self, r: Ref) {
        if r.missing {
            return;
        }
        let Some(note) = r.note else {
            return;
        };
        if let Some(attachment) = r.attachment {
            self.notes[note].attachments[attachment].referenced = true;
        } else {
            let target = effective(&self.notes, Some(note));
            self.need_page(target);
        }
    }

    fn need_page(&mut self, i: Option<usize>) {
        let Some(i) = i else {
            return;
        };
        let n = &mut self.notes[i];
        if n.kind == Kind::Folder && !n.transparent {
            n.kind = Kind::Page;
            n.list_children = true;
        }
    }

    /// Mark what the notes refer to before names are given: notes without content that are linked
    /// to get a page; attachments shown in some note are not listed again.
    fn mark_references(&mut self) {
        static HTML_REF: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(&format!(
                r#"(?i)(?-u:\b)(href|src|data-note-id){WS}*={WS}*(?:"([^"]*)"|'([^']*)')"#
            ))
            .expect("valid pattern")
        });
        // `](dest)`; old exports wrote attachment names with spaces raw, so up to the ")".
        static MARKDOWN_REF: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(&format!(r"\]\({WS}*(?:<([^>\n]*)>|([^)\n]+?)){WS}*\)"))
                .expect("valid pattern")
        });
        for i in 0..self.notes.len() {
            if self.notes[i].clone {
                continue;
            }
            let relations: Vec<Ref> = self.notes[i]
                .attributes
                .iter()
                .filter(|a| a.relation && !is_system_relation(&a.name))
                .map(|a| self.lookups.by_note_id(a.value.trim()))
                .collect();
            for r in relations {
                self.mark(r);
            }
            if self.notes[i].kind == Kind::Folder
                && !self.notes[i].transparent
                && has_user_attributes(&self.notes[i])
            {
                self.need_page(Some(i));
            }
            // Text notes (and books, unknown types read as text) and Markdown code notes.
            let n = &self.notes[i];
            let markdown_code =
                n.note_type == "code" && trilium::language_for_mime(&n.mime) == "markdown";
            let text = n.note_type == "book" || markdown_code || !is_special_type(&n.note_type);
            if (n.kind != Kind::Page && n.kind != Kind::Journal) || !text {
                continue;
            }
            let Some(f) = self.file(&n.data_source) else {
                continue;
            };
            if f.data.len() > MAX_TEXT_BYTES {
                continue;
            }
            let content = utf8_text(&f.data);
            let dir = paths::dirname(&n.data_source).to_owned();
            let markdown =
                n.format == "markdown" || markdown_code || paths::is_markdown(&n.data_source);
            let mut refs: Vec<Ref> = Vec::new();
            for m in HTML_REF.captures_iter(&content) {
                let value = decode_html_entities(&format!(
                    "{}{}",
                    m.get(2).map_or("", |g| g.as_str()),
                    m.get(3).map_or("", |g| g.as_str())
                ));
                if eq_ignoring_case(&m[1], "data-note-id") {
                    refs.push(self.lookups.by_note_id(value.trim()));
                } else if let Some(r) = self.lookups.resolve(&value, &dir) {
                    refs.push(r);
                }
            }
            if markdown {
                for m in MARKDOWN_REF.captures_iter(&content) {
                    let mut dest = format!(
                        "{}{}",
                        m.get(1).map_or("", |g| g.as_str()),
                        m.get(2).map_or("", |g| g.as_str())
                    );
                    if let Some(title) = dest.find(" \"")
                        && title > 0
                    {
                        dest.truncate(title); // `](dest "title")`
                    }
                    if let Some(r) = self.lookups.resolve(&dest, &dir) {
                        refs.push(r);
                    }
                }
            }
            for r in refs {
                self.mark(r);
            }
        }
        // Clone placements are listed on the page of their parent.
        let parents: Vec<usize> = self
            .notes
            .iter()
            .filter(|n| n.clone)
            .filter_map(|n| n.parent)
            .collect();
        for p in parents {
            self.need_page(Some(p));
        }
    }

    // --- names and paths ------------------------------------------------------------------------

    /// `base`, or "base 2", "base 3" … — unique in `folder`, case-insensitively, and no name the
    /// vault ignores ("logseq", "node_modules": everything in them would be skipped). The search
    /// resumes after the suffix claimed last time: thousands of same-titled siblings stay linear.
    fn claim_name(&mut self, folder: &str, base: &str) -> String {
        let folder_key = path_key(folder);
        let base_key = path_key(base);
        let used = self.used_names.entry(folder_key.clone()).or_default();
        let next = self
            .next_suffix
            .entry(format!("{folder_key}\n{base_key}"))
            .or_insert(0);
        let mut k = (*next).max(1);
        loop {
            let (name, key) = if k == 1 {
                (base.to_owned(), base_key.clone())
            } else {
                (format!("{base} {k}"), format!("{base_key} {k}"))
            };
            if used.contains(&key) || paths::is_ignored(&name) {
                k += 1;
                continue;
            }
            *next = k + 1;
            used.insert(key);
            return name;
        }
    }

    /// A page `base` (or "base 2" …) in `folder`: [`claim_name`](Self::claim_name) (its folder is
    /// named like it), and free in the vault too; the title it gets there is taken among its
    /// siblings as well.
    fn claim_page_name(&mut self, folder: &str, base: &str) -> VaultPath {
        let name = self.claim_name(folder, base);
        let page = self
            .ctx
            .borrow_mut()
            .claim_page(&paths::join(folder, &name));
        self.used_names
            .entry(path_key(folder))
            .or_default()
            .insert(path_key(paths::page_title(&page)));
        page
    }

    /// The folder for the children of note `i` named `name` in `parent_folder`, or `parent_folder`
    /// itself when the path would get too deep or too long (flattened).
    fn child_folder_of(&self, i: usize, parent_folder: &str) -> String {
        let n = &self.notes[i];
        let bytes = parent_folder.len() + 1 + n.name.len();
        if parent_folder.is_empty()
            || (parent_folder.matches('/').count() + 1 < MAX_FOLDER_DEPTH
                && bytes <= MAX_FOLDER_BYTES)
        {
            return paths::join(parent_folder, &n.name);
        }
        if !n.children.is_empty() {
            self.flags.flattened.set(true);
        }
        parent_folder.to_owned()
    }

    fn place(&mut self) {
        // Daily notes are written to the journal's paths: no page may take them.
        for n in &self.notes {
            if n.kind == Kind::Journal
                && !n.clone
                && let Some(date) = n.date
            {
                let mut ctx = self.ctx.borrow_mut();
                let path = ctx.journal_path(date);
                ctx.reserve_path(&path);
            }
        }
        for i in 0..self.notes.len() {
            let parent_folder = match self.notes[i].parent {
                None => String::new(),
                Some(p) => self.notes[p].child_folder.clone(),
            };
            self.notes[i].folder = parent_folder.clone();
            self.notes[i].child_folder = parent_folder.clone();
            if self.notes[i].transparent || self.notes[i].clone {
                continue;
            }
            let display = display_name(&self.notes[i]);
            let kind = self.notes[i].kind;
            if kind == Kind::Page {
                // The page decides the name (free in the vault too); its folder follows it.
                let page = self.claim_page_name(&parent_folder, &page_segment(&display));
                self.notes[i].name = paths::page_title(&page).to_owned();
                self.notes[i].page = page;
                self.notes[i].child_folder = self.child_folder_of(i, &parent_folder);
            } else if kind != Kind::Skip || !self.notes[i].children.is_empty() {
                let name = self.claim_name(&parent_folder, &page_segment(&display));
                self.notes[i].name = name;
                self.notes[i].child_folder = self.child_folder_of(i, &parent_folder);
            } else {
                // Only names the folder of its attachments.
                self.notes[i].name = page_segment(&display);
            }
            if kind == Kind::Asset {
                let n = &self.notes[i];
                let original = n.label("originalFileName");
                let file_name = file_name_of(
                    if original.is_empty() {
                        &n.title
                    } else {
                        &original
                    },
                    &n.mime,
                    "file",
                );
                if let Some(f) = self.file(&n.data_source) {
                    let path = self
                        .ctx
                        .borrow_mut()
                        .add_attachment_file(&paths::join(&parent_folder, &file_name), f);
                    self.notes[i].asset = path;
                } else {
                    self.flags.missing_files.set(true);
                }
            }
            if self.notes[i].note_type == "canvas" && kind == Kind::Page {
                self.place_canvas(i, &parent_folder);
            }
            for k in 0..self.notes[i].attachments.len() {
                let n = &self.notes[i];
                let a = &n.attachments[k];
                if a.in_drawing {
                    continue;
                }
                let Some(f) = self.file(&a.source) else {
                    self.flags.missing_images.set(true);
                    continue;
                };
                let export_image = is_export_image(&n.note_type, &a.title);
                let relative = if export_image {
                    paths::join(
                        &parent_folder,
                        &format!("{}{}", n.name, paths::extension(&a.title)),
                    )
                } else {
                    paths::join(
                        &paths::join(&parent_folder, &n.name),
                        &file_name_of(&a.title, &a.mime, "attachment"),
                    )
                };
                let renderable =
                    !export_image || is_renderable_export(&n.note_type, &a.title, &f.data);
                let path = self.ctx.borrow_mut().add_attachment_file(&relative, f);
                let a = &mut self.notes[i].attachments[k];
                a.path = path;
                a.renderable = renderable;
            }
        }
        for n in &self.notes {
            if n.kind == Kind::Page && !n.clone {
                self.page_titles
                    .insert(path_key(paths::page_title(&n.page)));
            }
        }
    }

    // --- canvases -------------------------------------------------------------------------------

    /// The scene of canvas note `i`: its content (an Excalidraw scene's JSON) as Brulion reads a
    /// scene — `type` "excalidraw" and `version` 2 added when missing (zadam/trilium before 0.61),
    /// Trilium's own keys `_meta` and `svg` left out, `files` given as an array (some versions)
    /// made an object by `id` — and, with `fold_pictures`, the pictures of the scene's image
    /// elements that Trilium (0.61 and later) keeps as image attachments of the note, titled with
    /// their `fileId`, added to `files` as excalidraw.com keeps them (`{mimeType, id, dataURL,
    /// created: 0}`; a file the scene has already wins — the attachment is the same picture). None
    /// is folded when their data URLs alone are more than a scene may hold (`MAX_SCENE_BYTES`:
    /// Brulion could not read the drawing back) — known before any is encoded, so the work stays
    /// bounded however often an export names one large file. `None`: no JSON object with an
    /// `elements` array (a damaged or protected note), more than a scene may hold
    /// (`MAX_SCENE_BYTES`, `MAX_SCENE_CONTAINERS`) or no Excalidraw scene.
    fn canvas_scene(&self, i: usize, fold_pictures: bool) -> Option<CanvasScene> {
        let n = &self.notes[i];
        let f = self.file(&n.data_source)?;
        if f.data.len() > MAX_SCENE_BYTES {
            return None;
        }
        // (Counted before parsing, as the scene reader does.)
        let mut containers = 0usize;
        for &c in &f.data {
            if c == b'[' || c == b'{' {
                containers += 1;
                if containers > MAX_SCENE_CONTAINERS {
                    return None;
                }
            }
        }
        let Ok(Json::Object(mut scene)) = brulion_qtjson::parse(&f.data) else {
            return None;
        };
        if !scene.value("elements").is_array() {
            return None;
        }
        if !scene.contains_key("type") {
            scene.insert("type", "excalidraw");
        }
        if !scene.contains_key("version") {
            scene.insert("version", 2_i32);
        }
        let legacy_picture = scene.value("svg").to_qstring().into_bytes();
        scene.remove("_meta");
        scene.remove("svg");
        // The files by id, made an object once at the end.
        let mut files: BTreeMap<String, Json> = BTreeMap::new();
        let given = scene.value("files").clone();
        if let Some(object) = given.as_object() {
            for (key, value) in object.iter() {
                files.insert(key.as_str().to_owned(), value.clone());
            }
        } else {
            for entry in given.items() {
                let id = entry.get("id").to_qstring();
                if !id.is_empty() && !files.contains_key(&id) {
                    files.insert(id, entry.clone());
                }
            }
        }
        let mut folded = HashSet::new();
        let mut pictures_too_large = false;
        if fold_pictures {
            let mut used: HashSet<String> = HashSet::new();
            for e in scene.value("elements").items() {
                if e.get("type").to_qstring() == "image" && !e.get("isDeleted").to_bool() {
                    used.insert(e.get("fileId").to_qstring());
                }
            }
            // The attachments to fold (by index): the first one of a fileId the scene has no file
            // for brings its picture, the others are the same picture.
            let mut pictures: Vec<(usize, Option<&InputFile>)> = Vec::new();
            let mut taken: HashSet<String> = HashSet::new();
            let mut data_url_bytes: i64 = 0;
            for (k, a) in n.attachments.iter().enumerate() {
                let Some(picture) = self.file(&a.source) else {
                    continue;
                };
                if !starts_with_ignoring_case(&a.mime, "image/")
                    || is_export_image(&n.note_type, &a.title)
                    || a.title.is_empty()
                    || !used.contains(&a.title)
                {
                    continue;
                }
                if !files.contains_key(&a.title) && !taken.contains(&a.title) {
                    taken.insert(a.title.clone());
                    // data:…;base64,…
                    data_url_bytes +=
                        13 + a.mime.encode_utf16().count() as i64 + (picture.size() + 2) / 3 * 4;
                    if data_url_bytes > MAX_SCENE_BYTES as i64 {
                        pictures_too_large = true;
                        pictures.clear();
                        break;
                    }
                    pictures.push((k, Some(picture)));
                } else {
                    pictures.push((k, None));
                }
            }
            for (k, picture) in pictures {
                folded.insert(k);
                let Some(picture) = picture else {
                    continue;
                };
                let a = &n.attachments[k];
                let mime = to_lower(&a.mime);
                let mut entry = Object::new();
                entry.insert("mimeType", mime.as_str());
                entry.insert("id", a.title.as_str());
                entry.insert(
                    "dataURL",
                    format!(
                        "data:{mime};base64,{}",
                        brulion_qt::base64::encode(&bytes_of(picture))
                    ),
                );
                entry.insert("created", 0_i32);
                files.insert(a.title.clone(), Json::Object(entry));
            }
        }
        let mut files_object = Object::new();
        for (key, value) in files {
            files_object.insert(key, value);
        }
        scene.insert("files", files_object);
        let drawing = scene_from_object(&scene)?;
        Some(CanvasScene {
            drawing,
            object: scene,
            legacy_picture,
            folded,
            pictures_too_large,
        })
    }

    /// Store canvas note `i`'s drawing (`Note::drawing`): Trilium's SVG picture of it
    /// (`canvas-export.svg`, else old Trilium's picture in the content) with the scene embedded
    /// (`svg_with_scene_json`); when there is none or it is no usable picture (a PNG, an empty
    /// drawing's `width="0"`), the drawing as Brulion draws it (`to_svg`) — only when Brulion
    /// draws every element (`editable`), else its picture would miss some. A drawing Brulion only
    /// shows keeps the scene as Trilium stored it (the order of its elements: the Drawing model
    /// writes foreign elements last). Nothing (the note is imported as before: its picture and the
    /// source as `.excalidraw`) when the content is no scene. The export images and the pictures
    /// folded into the scene then point at the drawing; a folded picture another note shows is
    /// stored as before too (that note shows the picture, not the whole drawing).
    fn place_canvas(&mut self, i: usize, parent_folder: &str) {
        struct Made {
            file: Vec<u8>,
            renderable: bool,
            folded: HashSet<usize>,
            pictures_too_large: bool,
        }
        let note_type = self.notes[i].note_type.clone();
        let mut export_svg: Vec<u8> = Vec::new();
        for a in &self.notes[i].attachments {
            if is_export_image(&note_type, &a.title)
                && ends_with_ignoring_case(&a.title, ".svg")
                && let Some(f) = self.file(&a.source)
            {
                export_svg = f.data.clone();
                break;
            }
        }
        let make = |fold_pictures: bool| -> Option<Made> {
            let scene = self.canvas_scene(i, fold_pictures)?;
            let editable = drawing_editable(&scene.drawing);
            let picture: &[u8] = if export_svg.is_empty() {
                &scene.legacy_picture
            } else {
                &export_svg
            };
            if !picture.is_empty() {
                let json = if editable {
                    scene_json(&scene.drawing)
                } else {
                    to_json(&Json::Object(scene.object.clone()), JsonFormat::Compact).into_bytes()
                };
                if let Some(svg) = svg_with_scene_json(picture, &json) {
                    // Brulion draws an editable drawing itself; another one is Trilium's picture
                    // through Qt's SVG renderer (HTML labels it cannot draw: linked).
                    return Some(Made {
                        file: svg,
                        renderable: editable
                            || is_renderable_export(&note_type, "canvas-export.svg", picture),
                        folded: scene.folded,
                        pictures_too_large: scene.pictures_too_large,
                    });
                }
            }
            if !editable {
                return None;
            }
            Some(Made {
                file: to_svg(&scene.drawing, &SvgOptions::default()),
                renderable: true,
                folded: scene.folded,
                pictures_too_large: scene.pictures_too_large,
            })
        };
        // Brulion must read its drawing back: a scene beyond `MAX_SCENE_BYTES` (large pictures
        // pasted into the canvas) keeps its pictures as files next to it.
        let mut made = make(true);
        if made
            .as_ref()
            .is_some_and(|m| read_drawing(&m.file).is_err())
        {
            let retry = made.as_ref().is_some_and(|m| !m.folded.is_empty());
            made = if retry { make(false) } else { None };
            if made
                .as_ref()
                .is_some_and(|m| read_drawing(&m.file).is_err())
            {
                made = None;
            }
            if let Some(m) = made.as_mut() {
                m.pictures_too_large = true;
            }
        }
        let Some(made) = made else {
            return;
        };
        if made.pictures_too_large {
            self.warn(&tr!(
                "IoMessages",
                "The pictures of the drawing “%1” are too large to keep inside it; they were saved next to it.",
                display_name(&self.notes[i])
            ));
        }
        // Where its picture was stored before: links into the import keep their shape.
        let name = self.notes[i].name.clone();
        let drawing = self.ctx.borrow_mut().add_attachment(
            &paths::join(parent_folder, &format!("{name}.svg")),
            &made.file,
        );
        let n = &mut self.notes[i];
        n.drawing = drawing.clone();
        n.drawing_renderable = made.renderable;
        let renderable = n.drawing_renderable;
        for (k, a) in n.attachments.iter_mut().enumerate() {
            // References to Trilium's picture (an image of the note, an include box) and to the
            // pictures folded into the scene show the drawing.
            let export_image = is_export_image(&note_type, &a.title);
            if !export_image && (a.referenced || !made.folded.contains(&k)) {
                continue;
            }
            a.in_drawing = true;
            a.path = drawing.clone();
            a.renderable = renderable;
            if !export_image {
                a.referenced = true; // not listed under the drawing
            }
        }
    }
}

// --- links ------------------------------------------------------------------------------------

/// Wiki-link target of a page: its vault path. Trilium's references are exact; a bare title would
/// resolve to any page of the vault with that title (an earlier import, the user's own "Zadania").
fn page_target(n: &Note) -> String {
    paths::strip_markdown_extension(&n.page).to_owned()
}

/// Can `label` be the text of a wiki link (`[[target|label]]`)?
fn usable_alias(label: &str) -> bool {
    !label.trim().is_empty()
        && !label.contains('|')
        && !label.contains('[')
        && !label.contains(']')
        && !label.contains('\n')
}

/// A link to page `n` showing `display` — else the note's title, else the page's name.
fn page_link(n: &Note, display: &str) -> String {
    let mut alias = paths::page_title(&n.page).to_owned();
    for candidate in [display, n.title.as_str()] {
        if usable_alias(candidate) {
            alias = candidate.trim().to_owned();
            break;
        }
    }
    wiki_link(&page_target(n), "", "", &alias, false)
}

/// A link to an attachment (never an embed), labelled like `attachment_link` does.
fn file_link(path: &str, label: &str) -> String {
    let shown = if usable_alias(label) {
        label.trim()
    } else {
        paths::basename(path)
    };
    wiki_link(path, "", "", shown, false)
}

fn plain_label(markdown: &str) -> String {
    // A backslash before an ASCII punctuation character escapes it.
    let chars: Vec<char> = markdown.chars().collect();
    let mut out = String::with_capacity(markdown.len());
    for (k, &c) in chars.iter().enumerate() {
        if c == '\\' && chars.get(k + 1).is_some_and(|d| d.is_ascii_punctuation()) {
            continue;
        }
        out.push(c);
    }
    out.trim().to_owned()
}

/// The state the converters of a note's content share: the notes as placed, the lookups, what the
/// references found. Shared (`Rc`) by the renderer and the callbacks of the conversions.
struct Shared {
    notes: Vec<Note>,
    lookups: Lookups,
    ctx: Rc<RefCell<ImportContext>>,
    /// Title keys of the imported pages.
    page_titles: HashSet<String>,
    flags: Rc<Flags>,
    data_images: RefCell<HashMap<usize, usize>>,
}

impl Shared {
    /// Wiki-link target of the daily note of `date`: its title, or its path when an imported page
    /// has that title too ("2026-10-16.md" in a folder).
    fn journal_target(&self, date: Date) -> String {
        let ctx = self.ctx.borrow();
        let target = ctx.journal_link_target(date);
        if !target.contains('/') && self.page_titles.contains(&path_key(&target)) {
            return paths::strip_markdown_extension(&ctx.journal_path(date)).to_owned();
        }
        target
    }

    /// A link to the daily note of `date` (shown as a date; by path with the date as its text).
    fn journal_link(&self, date: Date) -> String {
        let target = self.journal_target(date);
        let title = self.ctx.borrow().journal_link_target(date);
        let display = if target == title {
            ""
        } else {
            paths::basename(&title)
        };
        wiki_link(&target, "", "", display, false)
    }

    /// A link (not an embed) to note `t` shown as `display` (empty: its title).
    fn link_to_note(&self, t: usize, display: &str) -> String {
        let n = &self.notes[t];
        match n.kind {
            Kind::Page => page_link(n, display),
            Kind::Journal => n.date.map_or_else(String::new, |d| self.journal_link(d)),
            Kind::Asset if !n.asset.is_empty() => file_link(&n.asset, display),
            _ => String::new(),
        }
    }

    fn link_markdown(&self, r: Ref, label_markdown: &str, reference: bool) -> String {
        if !r.missing
            && let (Some(note), Some(attachment)) = (r.note, r.attachment)
        {
            let a = &self.notes[note].attachments[attachment];
            return if a.path.is_empty() {
                label_markdown.to_owned()
            } else {
                file_link(&a.path, &plain_label(label_markdown))
            };
        }
        let t = if r.missing {
            None
        } else {
            effective(&self.notes, r.note)
        };
        let Some(t) = t else {
            self.flags.missing_links.set(true);
            return label_markdown.to_owned();
        };
        // A reference link shows the target's title (its text is only a snapshot).
        let shown = if reference {
            self.notes[t].title.clone()
        } else {
            plain_label(label_markdown)
        };
        let link = self.link_to_note(t, &shown);
        if link.is_empty() {
            label_markdown.to_owned()
        } else {
            link
        }
    }

    /// The rendered image of a diagram note (mermaid, canvas …) Brulion can show.
    fn shown_export_image(n: &Note) -> Option<&Attachment> {
        n.attachments
            .iter()
            .find(|a| is_export_image(&n.note_type, &a.title) && !a.path.is_empty() && a.renderable)
    }

    /// Markdown of note `t` as an embed (an image, an include-note box).
    fn embed_note(&self, t: Option<usize>) -> String {
        let Some(t) = t else {
            return String::new();
        };
        let n = &self.notes[t];
        if !n.drawing.is_empty() && n.drawing_renderable {
            return attachment_link(&n.drawing, "");
        }
        if let Some(image) = Shared::shown_export_image(n) {
            return attachment_link(&image.path, "");
        }
        match n.kind {
            Kind::Page => wiki_link(&page_target(n), "", "", "", true),
            Kind::Journal => n.date.map_or_else(String::new, |d| {
                wiki_link(&self.journal_target(d), "", "", "", true)
            }),
            Kind::Asset if !n.asset.is_empty() => attachment_link(&n.asset, ""),
            _ => String::new(),
        }
    }

    fn image_markdown(&self, owner: usize, source_dir: &str, src: &str, alt: &str) -> String {
        let s = src.trim();
        let alt_text = if alt.is_empty() {
            String::new()
        } else {
            escape_markdown_text(alt, false, false)
        };
        if starts_with_ignoring_case(s, "data:") {
            let Some((mime, data)) = decode_data_uri(s) else {
                return alt_text;
            };
            let ext = extension_for_mime(&mime);
            let n = &self.notes[owner];
            let counter = {
                let mut images = self.data_images.borrow_mut();
                let c = images.entry(owner).or_insert(0);
                *c += 1;
                *c
            };
            let name = format!(
                "image-{counter}{}",
                if ext.is_empty() { ".bin" } else { ext.as_str() }
            );
            let path = self
                .ctx
                .borrow_mut()
                .add_attachment(&paths::join(&paths::join(&n.folder, &n.name), &name), &data);
            return attachment_link(&path, "");
        }
        if has_scheme(s) || s.starts_with("//") {
            let scheme = scheme_of(s);
            if scheme != "http" && scheme != "https" {
                return alt_text;
            }
            return format!(
                "![{}]({})",
                escape_markdown_text(alt, false, true),
                url_destination(s)
            );
        }
        let r = match self.lookups.resolve(s, source_dir) {
            Some(r) if !r.missing && r.note.is_some() => r,
            _ => {
                self.flags.missing_images.set(true);
                return alt_text;
            }
        };
        let note = r.note.expect("checked above");
        if let Some(attachment) = r.attachment {
            let a = &self.notes[note].attachments[attachment];
            if a.path.is_empty() {
                return alt_text;
            }
            if !a.renderable {
                // A diagram Brulion cannot draw: its page (with the source).
                return self.embed_note(effective(&self.notes, Some(note)));
            }
            return attachment_link(&a.path, "");
        }
        let embed = self.embed_note(effective(&self.notes, Some(note)));
        if embed.is_empty() {
            self.flags.missing_images.set(true);
            return alt_text;
        }
        embed
    }

    fn resolver(self: &Rc<Shared>, owner: usize, source_dir: &str) -> trilium::Resolver {
        let dir = source_dir.to_owned();
        let link: Rc<dyn Fn(&str, &str, bool) -> Option<String>> = {
            let sh = Rc::clone(self);
            let dir = dir.clone();
            Rc::new(move |href: &str, label: &str, reference: bool| {
                sh.lookups
                    .resolve(href, &dir)
                    .map(|r| sh.link_markdown(r, label, reference))
            })
        };
        let image: Rc<dyn Fn(&str, &str) -> String> = {
            let sh = Rc::clone(self);
            Rc::new(move |src: &str, alt: &str| sh.image_markdown(owner, &dir, src, alt))
        };
        let include: Rc<dyn Fn(&str) -> String> = {
            let sh = Rc::clone(self);
            Rc::new(move |id: &str| {
                let r = sh.lookups.by_note_id(id);
                let embed = if r.missing {
                    String::new()
                } else {
                    sh.embed_note(effective(&sh.notes, r.note))
                };
                if embed.is_empty() {
                    sh.flags.missing_links.set(true);
                }
                embed
            })
        };
        trilium::Resolver {
            link: Some(link),
            image: Some(image),
            include: Some(include),
        }
    }
}

// --- content ----------------------------------------------------------------------------------

struct FrontmatterBuilder {
    order: Vec<String>,
    values: HashMap<String, Vec<String>>,
    aliases: Vec<String>,
    tags: Vec<String>,
    tag_keys: HashSet<String>,
}

impl FrontmatterBuilder {
    fn add_tag(&mut self, text: &str) {
        let tag = tag_name(text);
        let key = case_fold(&tag);
        if !tag.is_empty() && !self.tag_keys.contains(&key) {
            self.tag_keys.insert(key);
            self.tags.push(tag);
        }
    }

    fn add(&mut self, key: &str, value: &str) {
        if eq_ignoring_case(key, "tags") {
            for t in value.split(',').filter(|t| !t.is_empty()) {
                self.add_tag(t);
            }
            return;
        }
        if eq_ignoring_case(key, "aliases") {
            if !self.aliases.iter().any(|a| a == value) {
                self.aliases.push(value.to_owned());
            }
            return;
        }
        match self.values.get_mut(key) {
            Some(list) => list.push(value.to_owned()),
            None => {
                self.order.push(key.to_owned());
                self.values.insert(key.to_owned(), vec![value.to_owned()]);
            }
        }
    }
}

struct Renderer<'a> {
    sh: Rc<Shared>,
    files: HashMap<String, &'a InputFile>,
    /// Files the meta accounts for.
    known: HashSet<String>,
    skipped: Vec<String>,
    protected: i64,
}

impl<'a> Renderer<'a> {
    fn new(t: TriliumImport<'a>) -> Renderer<'a> {
        let TriliumImport {
            ctx,
            files,
            known,
            notes,
            lookups,
            page_titles,
            skipped,
            protected,
            flags,
            ..
        } = t;
        Renderer {
            sh: Rc::new(Shared {
                notes,
                lookups,
                ctx,
                page_titles,
                flags,
                data_images: RefCell::new(HashMap::new()),
            }),
            files,
            known,
            skipped,
            protected,
        }
    }

    fn warn(&self, message: &str) {
        self.sh.ctx.borrow_mut().warn(message);
    }

    fn render_all(&self) {
        for i in 0..self.sh.notes.len() {
            let kind = self.sh.notes[i].kind;
            if kind == Kind::Page || kind == Kind::Journal {
                self.render(i);
            }
        }
    }

    /// The file of note `i`, or `None` (reported as missing when the meta names one).
    fn data_file(&self, i: usize) -> Option<&'a InputFile> {
        let n = &self.sh.notes[i];
        let f = file_of(&self.files, &n.data_source);
        if f.is_none() && !n.data_source.is_empty() {
            self.sh.flags.missing_files.set(true);
        }
        f
    }

    /// A note too large to convert, kept as a file of its own and linked.
    fn kept_as_file(&self, i: usize, f: &InputFile, extension: &str) -> String {
        let n = &self.sh.notes[i];
        self.warn(&tr!(
            "IoMessages",
            "“%1” is too large to convert; it was saved as an attachment.",
            display_name(n)
        ));
        let path = self.sh.ctx.borrow_mut().add_attachment(
            &paths::join(&n.folder, &format!("{}{extension}", n.name)),
            &f.data,
        );
        attachment_link(&path, paths::basename(&path))
    }

    fn text_content(&self, i: usize) -> String {
        let n = &self.sh.notes[i];
        let Some(f) = self.data_file(i) else {
            return String::new();
        };
        let markdown = n.format == "markdown"
            || (n.format.is_empty() && paths::is_markdown(&n.data_source))
            || paths::extension(&n.data_source) == ".mkd";
        if f.data.len() > MAX_TEXT_BYTES
            || (!markdown
                && count_sub(&f.data, b"<li") + count_sub(&f.data, b"<LI") > MAX_LIST_ITEMS)
        {
            return self.kept_as_file(i, f, if markdown { ".md" } else { ".html" });
        }
        let raw = utf8_text(&f.data);
        let r = self.sh.resolver(i, paths::dirname(&n.data_source));
        if markdown {
            trilium::markdown_note_to_markdown(&raw, &n.title, &r)
        } else {
            trilium::html_note_to_markdown(&trilium::note_body(&raw), &r)
        }
    }

    fn code_content(&self, i: usize) -> String {
        let n = &self.sh.notes[i];
        let Some(f) = self.data_file(i) else {
            return String::new();
        };
        let language = trilium::language_for_mime(&n.mime);
        if f.data.len() > MAX_CODE_BYTES || f.data.contains(&0) {
            let ext = paths::extension(&n.data_source);
            let ext = if ext.is_empty() || ext == ".dat" {
                ".txt".to_owned()
            } else {
                ext
            };
            return self.kept_as_file(i, f, &ext);
        }
        let mut code = utf8_text(&f.data).replace("\r\n", "\n");
        if code.ends_with('\n') {
            code.pop();
        }
        if language == "markdown" {
            let r = self.sh.resolver(i, paths::dirname(&n.data_source));
            return trilium::markdown_note_to_markdown(&code, "", &r);
        }
        fenced_code(&code, &language)
    }

    /// The rendered image of a diagram note (mermaid, canvas …), as an embed.
    fn export_image(&self, n: &Note) -> String {
        Shared::shown_export_image(n).map_or_else(String::new, |a| attachment_link(&a.path, ""))
    }

    /// The rendered image of a diagram note that Brulion cannot show (`is_renderable_export`), as a
    /// link to the file.
    fn export_image_link(&self, n: &Note) -> String {
        n.attachments
            .iter()
            .find(|a| {
                is_export_image(&n.note_type, &a.title) && !a.path.is_empty() && !a.renderable
            })
            .map_or_else(String::new, |a| {
                file_link(&a.path, paths::basename(&a.path))
            })
    }

    /// The source of a drawing kept as an attachment ("Szkic.excalidraw"), as a link.
    fn source_file(&self, i: usize, extension: &str) -> String {
        let n = &self.sh.notes[i];
        let Some(f) = self.data_file(i) else {
            return String::new();
        };
        if f.data.trim_ascii().is_empty() {
            return String::new();
        }
        let path = self.sh.ctx.borrow_mut().add_attachment(
            &paths::join(&n.folder, &format!("{}{extension}", n.name)),
            &f.data,
        );
        attachment_link(&path, paths::basename(&path))
    }

    /// The content of note `i` as a JSON object (empty when it is none).
    fn json_content(&self, i: usize) -> Json {
        let Some(f) = self.data_file(i) else {
            return Json::Object(Object::new());
        };
        match brulion_qtjson::parse(&f.data) {
            Ok(v) if v.is_object() => v,
            _ => Json::Object(Object::new()),
        }
    }

    /// A mind map's topics as a nested list; a node without a topic adds no level.
    fn mind_map_list(&self, i: usize) -> String {
        let content = self.json_content(i);
        let mut lines: Vec<String> = Vec::new();
        // Depth-first without recursion: the children are pushed last to first.
        let mut stack: Vec<(&Json, usize)> = vec![(content.get("nodeData"), 0)];
        while let Some((node, depth)) = stack.pop() {
            if depth > MAX_MIND_MAP_DEPTH {
                continue;
            }
            let topic = clean_title(&node.get("topic").to_qstring());
            if !topic.is_empty() {
                lines.push(format!(
                    "{}- {}",
                    "\t".repeat(depth),
                    escape_markdown_text(&topic, false, false)
                ));
            }
            for child in node.get("children").items().iter().rev() {
                stack.push((child, if topic.is_empty() { depth } else { depth + 1 }));
            }
        }
        lines.join("\n")
    }

    fn relation_map_list(&self, i: usize) -> String {
        let content = self.json_content(i);
        let mut lines: Vec<String> = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();
        for v in content.get("notes").items() {
            let r = self.sh.lookups.by_note_id(&v.get("noteId").to_qstring());
            let t = effective(&self.sh.notes, r.note);
            let Some(t) = t else {
                continue;
            };
            if r.missing || seen.contains(&t) {
                continue;
            }
            seen.insert(t);
            let link = self.sh.link_to_note(t, "");
            if !link.is_empty() {
                lines.push(format!("- {link}"));
            }
        }
        lines.join("\n")
    }

    fn web_view_link(&self, n: &Note) -> String {
        let label = n.label("webViewSrc");
        let url = label.trim();
        if url.is_empty() {
            return String::new();
        }
        let scheme = scheme_of(url);
        if scheme == "http" || scheme == "https" {
            return format!("<{}>", url_destination(url));
        }
        escape_markdown_text(url, false, false)
    }

    /// The list of a note's children in Trilium's order, as Trilium shows it below a note: links,
    /// images embedded, folders by name. Not `all`: only clone placements and image and file notes
    /// (they have no other place).
    fn child_list(&self, i: usize, all: bool) -> String {
        let notes = &self.sh.notes;
        let mut lines: Vec<String> = Vec::new();
        for &c in &notes[i].children {
            let child = &notes[c];
            let t = if child.clone { child.primary } else { Some(c) };
            let Some(t) = t else {
                continue;
            };
            let target = &notes[t];
            if target.protected_note
                || (!all && !child.clone && target.kind != Kind::Asset)
                || (target.kind == Kind::Journal && !self.writes_journal(target))
            {
                continue;
            }
            let mut link = if target.kind == Kind::Asset
                && !target.asset.is_empty()
                && is_image_file(&target.asset)
            {
                attachment_link(&target.asset, "")
            } else {
                self.sh.link_to_note(t, &display_name(child))
            };
            if link.is_empty() && target.kind == Kind::Folder {
                link = escape_markdown_text(&display_name(child), false, false);
            }
            if !link.is_empty() {
                lines.push(format!("- {link}"));
            }
        }
        lines.join("\n")
    }

    /// Does day note `n` make a daily note (`render` skips an empty one)?
    fn writes_journal(&self, n: &Note) -> bool {
        // (The content last: reading it is the expensive check.)
        !n.children.is_empty()
            || !n.day_title.is_empty()
            || has_user_attributes(n)
            || n.attachments.iter().any(|a| !a.path.is_empty())
            || has_content(&self.files, n)
    }

    fn frontmatter(&self, i: usize) -> (VariantMap, Vec<String>) {
        let n = &self.sh.notes[i];
        // Values are collected per key and the map built once: thousands of labels stay linear.
        let mut b = FrontmatterBuilder {
            order: vec!["aliases".to_owned(), "tags".to_owned()],
            values: HashMap::new(),
            aliases: Vec::new(),
            tags: Vec::new(),
            tag_keys: HashSet::new(),
        };
        if n.kind == Kind::Page && !n.title.is_empty() && page_segment(&display_name(n)) != n.title
        {
            b.aliases.push(n.title.clone());
        }
        let is_template = n.has_label("template");
        let mut definitions: Vec<String> = Vec::new();
        for a in &n.attributes {
            if a.relation {
                if is_system_relation(&a.name) {
                    continue;
                }
                let link = self.relation_link(self.sh.lookups.by_note_id(a.value.trim()));
                if !link.is_empty() {
                    b.add(&a.name, &link);
                }
                continue;
            }
            if a.name == "pageUrl" {
                if !a.value.trim().is_empty() {
                    b.add("source", a.value.trim());
                }
                continue;
            }
            if is_template && (a.name.starts_with("label:") || a.name.starts_with("relation:")) {
                definitions.push(a.name.split_once(':').map_or("", |(_, r)| r).to_owned());
                continue;
            }
            if is_system_label(&a.name) {
                continue;
            }
            if a.value.is_empty() {
                b.add_tag(&a.name);
            } else {
                b.add(&a.name, &a.value);
            }
        }
        let mut order = std::mem::take(&mut b.order);
        let mut fm = VariantMap::new();
        for (key, list) in std::mem::take(&mut b.values) {
            let value = if list.len() == 1 {
                Value::String(list.into_iter().next().unwrap_or_default())
            } else {
                Value::StringList(list)
            };
            fm.insert(key, value);
        }
        // A template's attribute definitions: the properties a note made from it gets (empty).
        for key in definitions {
            if !key.is_empty() && !key.contains(':') && !fm.contains_key(&key) {
                fm.insert(key.clone(), Value::String(String::new()));
                order.push(key);
            }
        }
        if !b.aliases.is_empty() {
            fm.insert("aliases".to_owned(), Value::StringList(b.aliases));
        }
        if !b.tags.is_empty() {
            fm.insert("tags".to_owned(), Value::StringList(b.tags));
        }
        (fm, order)
    }

    /// A relation's value: a link to the target note, empty when it was not imported.
    fn relation_link(&self, r: Ref) -> String {
        let t = if r.missing {
            None
        } else {
            effective(&self.sh.notes, r.note)
        };
        match t {
            Some(t) => self.sh.link_to_note(t, &self.sh.notes[t].title),
            None => String::new(),
        }
    }

    fn render(&self, i: usize) {
        let n = &self.sh.notes[i];
        let ty = n.note_type.as_str();
        let mut parts: Vec<String> = Vec::new();
        if n.kind == Kind::Journal && !n.day_title.is_empty() {
            parts.push(format!(
                "# {}",
                escape_markdown_text(&n.day_title, false, false)
            ));
        }
        if ty == "code" {
            parts.push(self.code_content(i));
        } else if ty == "mermaid" {
            parts.push(self.export_image(n));
            if let Some(f) = self.data_file(i) {
                let mut code = utf8_text(&f.data).replace("\r\n", "\n");
                while code.ends_with('\n') {
                    code.pop();
                }
                parts.push(fenced_code(&code, "mermaid"));
            }
            parts.push(self.export_image_link(n));
        } else if ty == "canvas" && !n.drawing.is_empty() {
            parts.push(if n.drawing_renderable {
                attachment_link(&n.drawing, "")
            } else {
                file_link(&n.drawing, paths::basename(&n.drawing))
            });
        } else if ty == "canvas" || ty == "mindMap" || ty == "spreadsheet" {
            // The rendered image and the source as an attachment (a mind map also as a list).
            parts.push(self.export_image(n));
            if ty == "mindMap" {
                parts.push(self.mind_map_list(i));
            }
            parts.push(self.export_image_link(n));
            parts.push(self.source_file(
                i,
                if ty == "canvas" {
                    ".excalidraw"
                } else {
                    ".json"
                },
            ));
        } else if ty == "relationMap" || ty == "relation-map" {
            parts.push(self.relation_map_list(i));
        } else if ty == "webView" || ty == "web-view" {
            parts.push(self.web_view_link(n));
        } else if ty == "text" || !n.mime.starts_with("application/json") {
            // Text, books, unknown types (Trilium reads them as text).
            parts.push(self.text_content(i));
        }
        // Attachments the content does not show.
        let attachments: Vec<String> = n
            .attachments
            .iter()
            .filter(|a| !a.referenced && !a.path.is_empty() && !is_export_image(ty, &a.title))
            .map(|a| attachment_link(&a.path, &a.title))
            .collect();
        parts.push(attachments.join("\n"));
        // The children below the content, after a rule (a list ending the content would merge with
        // them).
        let all =
            n.list_children || n.kind == Kind::Journal || !n.has_label("hideChildrenOverview");
        let children = self.child_list(i, all);
        if !children.is_empty() {
            if parts.iter().any(|p| !p.trim().is_empty()) {
                parts.push("---".to_owned());
            }
            parts.push(children);
        }
        let (fm, order) = self.frontmatter(i);
        let content = compose(&fm, &order, &parts);
        let mut ctx = self.sh.ctx.borrow_mut();
        if n.kind != Kind::Journal {
            ctx.add_page(&n.page, &content);
        } else if !content.trim().is_empty()
            && let Some(date) = n.date
        {
            ctx.add_journal(date, &content);
        }
    }

    // --- report ---------------------------------------------------------------------------------

    fn title_list(titles: &[String]) -> String {
        let quoted: Vec<String> = titles
            .iter()
            .take(MAX_LISTED_TITLES)
            .map(|t| {
                tr!(
                    "IoMessages",
                    "“%1”",
                    disambiguation = "a quoted note title in a list",
                    t
                )
            })
            .collect();
        let mut out = quoted.join(", ");
        if titles.len() > MAX_LISTED_TITLES {
            out.push_str(" …");
        }
        out
    }

    fn report(&self) {
        // Files the meta does not know: another export picked together with this one (they all
        // unpack next to each other), or files added by hand.
        let unknown = self
            .files
            .keys()
            .filter(|key| !self.known.contains(*key))
            .count();
        if unknown > 0 {
            self.warn(&plural(
                "%n file(s) of the selection are not part of the Trilium export and were not imported. Import each Trilium export on its own.",
                unknown as i64,
            ));
        }
        if self.protected > 0 {
            self.warn(&plural(
                "%n protected note(s) could not be imported: Trilium exports their content only while a protected session is open.",
                self.protected,
            ));
        }
        if !self.skipped.is_empty() {
            let message = plural(
                "%n Trilium note(s) of a kind Brulion does not have (saved searches, note maps, rendered notes, launchers) were skipped: %1",
                self.skipped.len() as i64,
            );
            let list = Self::title_list(&self.skipped);
            self.warn(&brulion_qt::arg(&message, &[list.as_str()]));
        }
        let flags = &self.sh.flags;
        if flags.missing_links.get() {
            self.warn(&tr!(
                "IoMessages",
                "Some links point to notes that are not in the export (another part of the tree, an excluded or a protected note); only their text was kept."
            ));
        }
        if flags.missing_images.get() {
            self.warn(&tr!(
                "IoMessages",
                "Some attachments referenced by notes are missing in the export."
            ));
        }
        if flags.missing_files.get() {
            self.warn(&tr!(
                "IoMessages",
                "Some notes of the Trilium export have no file in it; they were imported without content."
            ));
        }
        if flags.flattened.get() {
            self.warn(&tr!(
                "IoMessages",
                "The note tree is nested too deeply for file paths; the deepest notes were put into the folder of an ancestor."
            ));
        }
    }
}

struct TriliumImporter;

impl Importer for TriliumImporter {
    fn id(&self) -> &str {
        "trilium"
    }

    fn name(&self) -> String {
        "Trilium".to_owned()
    }

    fn file_types(&self) -> Vec<String> {
        vec!["*.zip".to_owned()]
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        let Some(meta) = find_meta(files) else {
            return 0;
        };
        // A damaged meta still means Trilium: the import explains what is wrong.
        if looks_like_meta(&meta.data) { 100 } else { 70 }
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let ctx = Rc::new(RefCell::new(ImportContext::new(options, &self.name())));
        if let Some(meta) = find_meta(files) {
            TriliumImport::new(files, meta, Rc::clone(&ctx)).run();
        } else {
            ctx.borrow_mut().warn(&tr!(
                "IoMessages",
                "This is no Trilium export: “!!!meta.json” is missing. Export the notes in Trilium with the format “HTML” or “Markdown” and choose the ZIP file."
            ));
        }
        ctx.borrow_mut().take()
    }
}

pub fn make_trilium_importer() -> Box<dyn Importer> {
    Box::new(TriliumImporter)
}
