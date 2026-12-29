//! What the clean-up offers for the trash, and moves there (docs/UI.md "Cleaning up"): the app
//! (`cleanup.*`) and `brulion-cli cleanup` both ask here.
//!
//! [`unreferenced_files`] knows what the index has read. This looks at the rest: the files that can
//! name others and that the index reads no links from. What the text of such a file names is not
//! offered, whether the text reads as what it should be or not (a canvas with conflict marks, a
//! note that is not UTF-8, half a canvas): one file too many kept costs less than one too few. What
//! cannot be known (the missing half, a file that does not open, a locked encrypted note) holds
//! nothing back: it is told with the list ([`CleanupScan::is_uncertain`]), so one encrypted note
//! does not take the whole clean-up away.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use brulion_drawing::Drawing;
use brulion_drawing::drawingfile::{looks_like_drawing_file, read_drawing_file};
use brulion_drawing::excalidraw::scene_object;
use brulion_drawing::excalidrawmd::looks_like_excalidraw_markdown;
use std::sync::Arc;

use brulion_index::canvasglue::CanvasError;
use brulion_index::{VaultIndex, canvasglue};
use brulion_markdown::lines::{MaskOptions, mask_inline};
use brulion_markdown::{
    BlockKind, EncryptedSpan, ParsedNote, find_encrypted_fragments, is_encrypted_note_path,
    may_contain_encrypted, parse_note,
};
use brulion_qt::ends_with_ignoring_case;
use brulion_qtjson::{JsonFormat, Value, parse as parse_json, to_json};
use brulion_util::paths;
use brulion_vault::config::{VAULT_CONFIG_PATH, VaultConfig, parse_vault_config};
use brulion_vault::util::decode_utf8;
use brulion_vault::{ChangeSource, Vault, VaultPath};
use zeroize::Zeroizing;

use crate::cleanup::{
    UnreferencedFile, collect_base_refs, collect_note_query_and_cover_refs, is_hidden,
    is_in_templates_folder, property_string_values, unreferenced_files,
};
use crate::filenames::{FileNames, PageNames, Written, json_unescaped};

/// Why a file could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnreadReason {
    /// Its text does not read as what it should be: conflict marks, a typing error.
    Damaged,
    /// A part of it is missing: half synced, cut in the middle.
    CutShort,
    /// Beyond the limits of a canvas.
    TooLarge,
    /// Not saved as UTF-8.
    NotUtf8,
    /// It does not open.
    Unreadable,
}

impl UnreadReason {
    /// Its name in the answers of the app and the command line.
    pub fn name(self) -> &'static str {
        match self {
            UnreadReason::Damaged => "damaged",
            UnreadReason::CutShort => "cutShort",
            UnreadReason::TooLarge => "tooLarge",
            UnreadReason::NotUtf8 => "notUtf8",
            UnreadReason::Unreadable => "unreadable",
        }
    }
}

/// A file that can name others and could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadFile {
    /// A folder that cannot be listed is here, too; "" is the notebook's own.
    pub path: VaultPath,
    pub reason: UnreadReason,
    /// It may name more than its text at hand does: files that are offered may be used there.
    pub names_unknown: bool,
}

/// A file offered for the trash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupItem {
    pub file: UnreferencedFile,
    pub size_bytes: u64,
}

/// What a scan found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanupScan {
    pub items: Vec<CleanupItem>,
    /// Sorted by path.
    pub unread: Vec<UnreadFile>,
    /// Notes that are encrypted, or have an encrypted passage, and are locked. They are counted
    /// and not named: what is in them, and that one names a file, is not told.
    pub locked_notes: usize,
    /// Files not offered only because one of `unread` may name them, sorted by path.
    pub withheld: Vec<VaultPath>,
}

impl CleanupScan {
    /// Files that are offered may be used all the same: where, could not be read.
    pub fn is_uncertain(&self) -> bool {
        self.locked_notes > 0 || self.unread.iter().any(|f| f.names_unknown)
    }
}

/// What [`trash_unreferenced`] did with the files it was asked to move.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanupTrash {
    pub trashed: Vec<VaultPath>,
    /// Files that stay: something names them by now, or a file that may name them cannot be read.
    pub kept: Vec<VaultPath>,
    /// Files that could not be moved.
    pub failed: Vec<VaultPath>,
    /// Nothing was moved: files that are still offered may be used where nothing can be read.
    pub needs_confirmation: bool,
}

/// Reads what is encrypted, as far as it is open in this session.
pub trait OpenSecrets {
    /// The text of an encrypted note from its file's; `None` while it is locked.
    fn note(&mut self, path: &str, file_text: &str) -> Option<Zeroizing<String>>;
    /// The text of the encrypted passage `span` of `text`; `None` while it is locked.
    fn passage(
        &mut self,
        path: &str,
        text: &str,
        span: &EncryptedSpan,
    ) -> Option<Zeroizing<String>>;
}

/// Everything encrypted is locked.
#[derive(Debug, Clone, Copy, Default)]
pub struct AllLocked;

impl OpenSecrets for AllLocked {
    fn note(&mut self, _: &str, _: &str) -> Option<Zeroizing<String>> {
        None
    }
    fn passage(&mut self, _: &str, _: &str, _: &EncryptedSpan) -> Option<Zeroizing<String>> {
        None
    }
}

/// Where the app keeps the favourites in the notebook's store: a key for each path.
pub const FAVORITE_PREFIX: &str = "shell/favorites/";

/// Load persisted favorite page paths from `vault.store()`.
pub fn load_favorites(vault: &Vault) -> HashSet<String> {
    let mut out = HashSet::new();
    for key in vault.store_ref().keys(FAVORITE_PREFIX) {
        if vault.store_ref().get(&key).to_bool()
            && let Some(path) = key.strip_prefix(FAVORITE_PREFIX)
        {
            out.insert(path.to_string());
        }
    }
    out
}

const MAX_BOOKMARKS_BYTES: u64 = 2 * 1024 * 1024;
const MAX_BOOKMARK_DEPTH: usize = 64;
const BOOKMARKS_PATHS: &[&str] = &[".brulion/bookmarks.json", ".obsidian/bookmarks.json"];

fn collect_bookmark_paths(
    val: &Value,
    index: &VaultIndex,
    depth: usize,
    out: &mut HashSet<String>,
) {
    if depth > MAX_BOOKMARK_DEPTH {
        return;
    }
    let Value::Array(items) = val else {
        return;
    };
    for item in items {
        let Value::Object(obj) = item else {
            continue;
        };
        let kind = match (obj.get("kind"), obj.get("type")) {
            (Some(Value::String(k)), _) => k.as_str(),
            (_, Some(Value::String(t))) => t.as_str(),
            _ => "file",
        };
        if kind == "file"
            && let Some(Value::String(raw)) = obj.get("path")
        {
            let norm = paths::normalize(raw.as_str());
            if !norm.is_empty() && !is_hidden(&norm) {
                if norm == norm.trim()
                    && let Some(resolved) = index.resolve_link(&norm, "")
                {
                    out.insert(resolved.to_string());
                }
                out.insert(norm);
            }
        }
        if let Some(children) = obj.get("items") {
            collect_bookmark_paths(children, index, depth + 1, out);
        }
    }
}

/// Load bookmarked file paths from `.brulion/bookmarks.json` (falling back to
/// `.obsidian/bookmarks.json` only when the primary file does not exist), matching
/// `obsidian_features::list_bookmarks`.
fn load_bookmarked_paths(
    vault: &Vault,
    index: &VaultIndex,
) -> (HashSet<String>, Option<UnreadFile>) {
    let mut out = HashSet::new();
    for rel in BOOKMARKS_PATHS {
        let abs = vault.absolute_path(rel);
        let Some(meta) = vault.fs().metadata(&abs) else {
            continue;
        };
        if !meta.exists() {
            continue;
        }
        let bytes = match vault.fs().read(&abs, MAX_BOOKMARKS_BYTES) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                return (
                    out,
                    Some(UnreadFile {
                        path: (*rel).to_owned(),
                        reason: UnreadReason::TooLarge,
                        names_unknown: true,
                    }),
                );
            }
            Err(_) => {
                return (
                    out,
                    Some(UnreadFile {
                        path: (*rel).to_owned(),
                        reason: UnreadReason::Unreadable,
                        names_unknown: true,
                    }),
                );
            }
        };
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return (out, None);
        }
        if std::str::from_utf8(&bytes).is_err() {
            return (
                out,
                Some(UnreadFile {
                    path: (*rel).to_owned(),
                    reason: UnreadReason::NotUtf8,
                    names_unknown: true,
                }),
            );
        }
        let Ok(Value::Object(root)) = parse_json(&bytes) else {
            return (
                out,
                Some(UnreadFile {
                    path: (*rel).to_owned(),
                    reason: UnreadReason::Damaged,
                    names_unknown: true,
                }),
            );
        };
        if let Some(items) = root.get("items") {
            collect_bookmark_paths(items, index, 0, &mut out);
        }
        return (out, None);
    }
    (out, None)
}

/// What the scan asks its host.
pub struct CleanupHost<'a> {
    pub favorites: &'a HashSet<String>,
    /// Is the note an extension of the notebook?
    pub is_extension: &'a dyn Fn(&ParsedNote) -> bool,
    pub secrets: &'a mut dyn OpenSecrets,
}

impl std::fmt::Debug for CleanupHost<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CleanupHost")
            .field("favorites", &self.favorites.len())
            .finish_non_exhaustive()
    }
}

/// The notes and attachments nothing refers to that may go to the trash, and the files that could
/// not be read. The caller has the vault compare itself with the disk first (`Vault::rescan`) and
/// the index follow it: a scan is as true as they are.
pub fn scan_cleanup(
    vault: &mut Vault,
    index: &VaultIndex,
    host: &mut CleanupHost<'_>,
) -> CleanupScan {
    let (bookmarks, unread_bookmarks) = load_bookmarked_paths(vault, index);
    let items = candidates(vault, index, host, &bookmarks);
    let mut reader = Reader::new(index, &items);
    if let Some(file) = unread_bookmarks {
        reader.unread.push(file);
    }
    reader.read_settings(vault);
    for stat in vault.files() {
        if !stat.is_dir {
            reader.read(vault, index, &stat.path, host.secrets);
        }
    }
    for path in vault.files_not_opened() {
        reader.read(vault, index, &path, host.secrets);
    }
    let Reader {
        named,
        maybe_named,
        mut unread,
        locked_notes,
        ..
    } = reader;
    unread.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out = CleanupScan {
        unread,
        locked_notes,
        ..CleanupScan::default()
    };
    let unread: HashSet<&str> = out.unread.iter().map(|f| f.path.as_str()).collect();
    for (i, item) in items.iter().enumerate() {
        if named.contains(&i) {
            continue;
        }
        // (Of a note that cannot be read nobody can say what it is.)
        if maybe_named.contains(&i) || unread.contains(item.file.path.as_str()) {
            out.withheld.push(item.file.path.clone());
        } else {
            out.items.push(item.clone());
        }
    }
    out.withheld.sort();
    out
}

/// Those of `requested` that are there, as `offered` still offers them (first) or not. A name is
/// taken as it is: " Plan.md" is another file than "Plan.md".
fn still_offered(
    vault: &mut Vault,
    requested: &[String],
    offered: &CleanupScan,
) -> (Vec<VaultPath>, Vec<VaultPath>) {
    let offered: HashSet<&str> = offered
        .items
        .iter()
        .map(|item| item.file.path.as_str())
        .collect();
    let mut seen = HashSet::new();
    requested
        .iter()
        .map(|raw| paths::normalize(raw))
        .filter(|path| {
            !path.is_empty() && !is_hidden(path) && seen.insert(path.clone()) && vault.exists(path)
        })
        .partition(|path| offered.contains(path.as_str()))
}

/// Moves those of `requested` to the trash that `offered`, a scan made for this move (not the one
/// they were chosen from), still offers. While one of them may be used all the same
/// ([`CleanupScan::is_uncertain`]), nothing is moved until `even_if_uncertain` is said.
pub fn trash_unreferenced(
    vault: &mut Vault,
    requested: &[String],
    offered: &CleanupScan,
    even_if_uncertain: bool,
) -> CleanupTrash {
    let (movable, kept) = still_offered(vault, requested, offered);
    let mut out = CleanupTrash {
        kept,
        ..CleanupTrash::default()
    };
    if offered.is_uncertain() && !even_if_uncertain && !movable.is_empty() {
        out.needs_confirmation = true;
        return out;
    }
    for path in movable {
        if vault.remove(&path, ChangeSource::User) {
            out.trashed.push(path);
        } else {
            out.failed.push(path);
        }
    }
    out
}

/// What the index says nothing refers to, without what is never offered.
fn candidates(
    vault: &mut Vault,
    index: &VaultIndex,
    host: &CleanupHost<'_>,
    bookmarks: &HashSet<String>,
) -> Vec<CleanupItem> {
    let config = vault.config().clone();
    let settings_note = paths::normalize(vault.settings_note());
    let theme_page = paths::normalize(&config.theme_page);
    let mut out = Vec::new();
    for file in unreferenced_files(index, &config) {
        // Nobody links to a favourite or a bookmarked file on purpose.
        if host.favorites.contains(&file.path)
            || bookmarks.contains(&file.path)
            || is_encrypted_note_path(&file.path)
        {
            continue;
        }
        let stays = if file.attachment {
            // A drawing may stand on its own: it is in the list of drawings. A picture that cannot
            // be read may be one.
            is_svg(&file.path)
                && vault
                    .read_binary(&file.path)
                    .is_none_or(|bytes| looks_like_drawing_file(&file.path, &bytes))
        } else {
            file.path == settings_note
                || file.path == theme_page
                || is_in_templates_folder(&file.path, &config)
                || index
                    .note(&file.path)
                    .is_some_and(|note| (host.is_extension)(note))
                // An index page, say: it leads to other pages, though nothing leads to it.
                || index
                    .outgoing_links(&file.path)
                    .iter()
                    .any(|link| link.target.as_deref() != Some(file.path.as_str()))
        };
        if stays {
            continue;
        }
        let size_bytes = vault
            .stat(&file.path)
            .map_or(0, |s| u64::try_from(s.size).unwrap_or(0));
        out.push(CleanupItem { file, size_bytes });
    }
    out
}

fn is_svg(path: &str) -> bool {
    ends_with_ignoring_case(path, ".svg")
}

/// Reads the files that can name others, for the names of the files that may be offered.
struct Reader<'a> {
    items: &'a [CleanupItem],
    names: FileNames,
    by_path: HashMap<&'a str, usize>,
    /// The numbers of the items something names.
    named: HashSet<usize>,
    /// Those a file that could not be read may name.
    maybe_named: HashSet<usize>,
    unread: Vec<UnreadFile>,
    locked_notes: usize,
}

/// What a file is, as far as its links go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Note,
    Canvas,
    Base,
    Encrypted,
    /// `.excalidraw`: the scene's JSON.
    Scene,
    /// `.svg`: a picture, or a drawing with its scene in it.
    Picture,
}

fn kind_of(path: &str) -> Option<Kind> {
    if is_encrypted_note_path(path) {
        Some(Kind::Encrypted)
    } else if canvasglue::is_canvas_path(path) {
        Some(Kind::Canvas)
    } else if paths::is_markdown(path) {
        Some(Kind::Note)
    } else if paths::is_base_path(path) {
        Some(Kind::Base)
    } else if ends_with_ignoring_case(path, ".excalidraw") {
        Some(Kind::Scene)
    } else if is_svg(path) {
        Some(Kind::Picture)
    } else {
        None
    }
}

/// The text of a file, as the index keeps it or read from the disk.
struct FileText<'t> {
    text: Cow<'t, str>,
    is_utf8: bool,
}

/// The text in `bytes`; UTF-16 is read when it says that it is.
fn text_of(bytes: &[u8]) -> FileText<'static> {
    let units = |from_bytes: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks()
            .0
            .iter()
            .map(|&unit| from_bytes(unit))
            .collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes {
        [0xFF, 0xFE, ..] => units(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => units(u16::from_be_bytes),
        _ => decode_utf8(bytes),
    };
    FileText {
        text: Cow::Owned(text),
        is_utf8: std::str::from_utf8(bytes).is_ok(),
    }
}

/// Is a part of this JSON missing: does the text not begin with it, or end within it, or
/// close more than it opened? A text with conflict marks is whole when one of its sides is.
fn is_cut_short(json: &str) -> bool {
    match conflict_sides(json) {
        Some(sides) => sides.iter().all(|side| !is_closed_object(side)),
        None => !is_closed_object(json),
    }
}

fn is_closed_object(json: &str) -> bool {
    let json = json.trim_start_matches('\u{FEFF}').trim();
    let mut depth = 0i64;
    let mut in_string = false;
    let mut escaped = false;
    for b in json.bytes() {
        if escaped {
            escaped = false;
        } else if in_string {
            match b {
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
        } else {
            match b {
                b'"' => in_string = true,
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth -= 1,
                _ => {}
            }
        }
    }
    json.starts_with(['{', '[']) && !in_string && depth == 0
}

/// The two versions of a text with conflict marks; `None` for one without, or whose marks do not
/// match.
fn conflict_sides(text: &str) -> Option<[String; 2]> {
    let mut sides = [String::new(), String::new()];
    // Which side the lines belong to: 0 and 1, or neither (the common version of `diff3`).
    let mut side: Option<Option<usize>> = None;
    let mut found = false;
    for line in text.lines() {
        side = if line.starts_with("<<<<<<<") && side.is_none() {
            found = true;
            Some(Some(0))
        } else if line.starts_with("|||||||") && side == Some(Some(0)) {
            Some(None)
        } else if line.starts_with("=======") && matches!(side, Some(Some(0) | None)) {
            Some(Some(1))
        } else if line.starts_with(">>>>>>>") && side == Some(Some(1)) {
            None
        } else {
            for (i, out) in sides.iter_mut().enumerate() {
                if side.is_none_or(|s| s == Some(i)) {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            continue;
        };
    }
    (found && side.is_none()).then_some(sides)
}

/// A drawing or picture in SVG whose end is missing.
fn is_cut_svg(bytes: &[u8]) -> bool {
    let end = bytes.trim_ascii_end();
    !end.is_empty() && !end.ends_with(b"/>") && !end.windows(4).any(|w| w == b"svg>")
}

impl<'a> Reader<'a> {
    fn new(index: &VaultIndex, items: &'a [CleanupItem]) -> Self {
        let mut names = FileNames::default();
        for (i, item) in items.iter().enumerate() {
            let path = &item.file.path;
            if item.file.attachment {
                names.add_attachment(i, paths::basename(path));
                continue;
            }
            names.add_title(i, paths::page_title(path));
            if let Some(note) = index.note(path) {
                for alias in &note.aliases {
                    names.add_title(i, alias);
                }
                for id in note.block_ids.keys() {
                    names.add_block(i, id);
                }
            }
        }
        Self {
            items,
            names,
            by_path: items
                .iter()
                .enumerate()
                .map(|(i, item)| (item.file.path.as_str(), i))
                .collect(),
            named: HashSet::new(),
            maybe_named: HashSet::new(),
            unread: Vec::new(),
            locked_notes: 0,
        }
    }

    fn not_read(&mut self, path: &str, reason: UnreadReason, names_unknown: bool) {
        self.unread.push(UnreadFile {
            path: path.to_owned(),
            reason,
            names_unknown,
        });
    }

    /// The items `text`, a file at `path`, names; a file's own name in it does not count.
    fn take_names(
        &mut self,
        path: &str,
        text: &str,
        is_utf8: bool,
        written: Written,
        pages: PageNames,
    ) {
        let certain = is_utf8 && pages == PageNames::InLinks;
        let items = self.items;
        let named = if certain {
            &mut self.named
        } else {
            &mut self.maybe_named
        };
        let mut found = |i: usize| {
            if items[i].file.path != path {
                named.insert(i);
            }
        };
        if is_utf8 {
            self.names.find(text, written, pages, &mut found);
        } else {
            self.names
                .find_in_unknown_encoding(text, written, pages, &mut found);
        }
    }

    /// The items a cut in `text` left a piece of the name of.
    fn take_cut_names(&mut self, text: &str) {
        let (names, maybe_named) = (&self.names, &mut self.maybe_named);
        names.find_at_cuts(text, &mut |i| {
            maybe_named.insert(i);
        });
    }

    /// The notebook's settings say which folder holds the templates and which notes are days; and
    /// a folder that cannot be listed may hold any note.
    fn read_settings(&mut self, vault: &mut Vault) {
        let status = vault.scan_status();
        if !status.is_ok() {
            let mut folders = status.unreadable_folders.clone();
            if folders.is_empty() {
                folders.push(String::new());
            }
            for folder in folders {
                self.not_read(&folder, UnreadReason::Unreadable, true);
            }
        }
        if !vault.exists(VAULT_CONFIG_PATH) {
            return;
        }
        match vault.read_binary(VAULT_CONFIG_PATH) {
            None => self.not_read(VAULT_CONFIG_PATH, UnreadReason::Unreadable, true),
            Some(bytes) => {
                let parsed = parse_vault_config(&bytes);
                if parsed.raw.is_empty()
                    && !parsed.warnings.is_empty()
                    && parsed.config == VaultConfig::default()
                {
                    self.not_read(VAULT_CONFIG_PATH, UnreadReason::Damaged, true);
                }
            }
        }
    }

    fn read(
        &mut self,
        vault: &mut Vault,
        index: &VaultIndex,
        path: &str,
        secrets: &mut dyn OpenSecrets,
    ) {
        let Some(kind) = kind_of(path).filter(|_| !is_hidden(path)) else {
            return;
        };
        // Conflict copies are not in the index, though a picture may be in this version alone.
        let copy = paths::is_conflict_copy(path);
        let indexed = index
            .file_text(path)
            .filter(|text| !copy && is_whole(text, vault, path));
        let file = match &indexed {
            Some(text) => FileText {
                text: Cow::Borrowed(text),
                is_utf8: true,
            },
            None => {
                let Some(bytes) = vault.read_binary(path) else {
                    if kind == Kind::Encrypted {
                        self.locked_notes += 1;
                    } else {
                        self.not_read(path, UnreadReason::Unreadable, true);
                    }
                    return;
                };
                if kind == Kind::Picture {
                    self.read_picture(path, &bytes);
                    return;
                }
                text_of(&bytes)
            }
        };
        if file.text.trim().is_empty() {
            return; // (An empty file is an empty canvas, too: docs/SYNTAX.md.)
        }
        // Zeros where text should be: a file whose data never reached the disk, or UTF-16 that does
        // not say so.
        if file.text.contains('\0') && kind != Kind::Encrypted {
            self.not_read(path, UnreadReason::Damaged, true);
            let units = |from_bytes: fn([u8; 2]) -> u16| {
                let units = file.text.as_bytes().as_chunks().0.iter();
                String::from_utf16_lossy(&units.map(|&u| from_bytes(u)).collect::<Vec<_>>())
            };
            let written = match kind {
                Kind::Canvas | Kind::Scene => Written::InJson,
                _ => Written::Plainly,
            };
            for text in [
                file.text.replace('\0', ""),
                units(u16::from_le_bytes),
                units(u16::from_be_bytes),
            ] {
                self.take_names(path, &text, false, written, PageNames::Anywhere);
                self.take_cut_names(&text);
            }
            // (Names the zeros cut: the first pieces are enough, zeros come in runs.)
            const PIECES: usize = 64;
            let pieces = file.text.split('\0').filter(|p| p.len() > 1);
            for piece in pieces.take(PIECES) {
                self.take_cut_names(piece);
            }
            return;
        }
        if !file.is_utf8 && kind != Kind::Encrypted {
            self.not_read(path, UnreadReason::NotUtf8, false);
        }
        match kind {
            Kind::Encrypted => match secrets.note(path, &file.text) {
                Some(text) => {
                    let locked = self.take_secret(path, &text, index, secrets);
                    self.locked_notes += usize::from(locked);
                }
                None => self.locked_notes += 1,
            },
            Kind::Canvas => self.read_canvas(path, &file, index, copy),
            Kind::Note => self.read_note(path, &file, index, copy),
            // (Its filters name pages; nothing of it is in the index.)
            Kind::Base => {
                self.take_file(path, &file, Written::Plainly, PageNames::InLinks);
                if file.is_utf8 {
                    let mut targets = HashSet::new();
                    collect_base_refs(&file.text, path, index, &mut targets);
                    self.mark_targets(path, targets);
                }
            }
            Kind::Scene => self.read_scene(path, &file),
            Kind::Picture => {}
        }
        if matches!(kind, Kind::Note | Kind::Canvas) && may_contain_encrypted(&file.text) {
            let indexed = index.content(path).filter(|text| !copy && !text.is_empty());
            let locked = if let Some(text) = indexed {
                self.read_passages(path, &text, index.note(path), index, secrets)
            } else {
                // (A canvas that did not read, or a copy: the text as it stands.)
                let text = match kind {
                    Kind::Canvas => json_unescaped(&file.text),
                    _ => file.text.to_string(),
                };
                self.read_passages(path, &text, None, index, secrets)
            };
            self.locked_notes += usize::from(locked);
        }
    }

    fn take_file(&mut self, path: &str, file: &FileText<'_>, written: Written, pages: PageNames) {
        let pages = if file.is_utf8 {
            pages
        } else {
            PageNames::Anywhere
        };
        self.take_names(path, &file.text, file.is_utf8, written, pages);
    }

    /// The text of an encrypted note or passage that is open; does it hold a locked one?
    fn take_secret(
        &mut self,
        path: &str,
        text: &str,
        index: &VaultIndex,
        secrets: &mut dyn OpenSecrets,
    ) -> bool {
        let note = self.take_markdown(path, text, index);
        self.read_passages(path, text, Some(&note), index, secrets)
    }

    /// What a Markdown text that is not in the index links to, by the rules of the index, and the
    /// names in it.
    fn take_markdown(&mut self, path: &str, text: &str, index: &VaultIndex) -> ParsedNote {
        let note = parse_note(path, text, index.config(), &jiff::tz::TimeZone::UTC);
        self.take_links(path, text, &note, index);
        self.take_names(path, text, true, Written::Plainly, PageNames::InLinks);
        note
    }

    fn mark_targets(&mut self, path: &str, targets: HashSet<String>) {
        for target in targets {
            if let Some(&i) = self.by_path.get(target.as_str())
                && target != path
            {
                self.named.insert(i);
            }
        }
    }

    fn take_links(&mut self, path: &str, text: &str, note: &ParsedNote, index: &VaultIndex) {
        let links = note
            .links
            .iter()
            .filter_map(|l| index.resolve_link(&l.target, path));
        let tags = note.tags.iter().filter_map(|t| index.resolve_tag(t));
        for target in links.chain(tags) {
            if let Some(&i) = self.by_path.get(&*target)
                && *target != *path
            {
                self.named.insert(i);
            }
        }
        let mut extra = HashSet::new();
        collect_note_query_and_cover_refs(path, text, Some(note), index, &mut extra);
        self.mark_targets(path, extra);
        // Decoded frontmatter properties cover YAML `\u` escapes and custom cover properties
        // without matching ordinary property words against page titles.
        let (items, named) = (self.items, &mut self.named);
        let mut mark_attachment = |i: usize| {
            if items[i].file.attachment && items[i].file.path != path {
                named.insert(i);
            }
        };
        for prop_val in property_string_values(note) {
            self.names.find(
                &prop_val,
                Written::Plainly,
                PageNames::InLinks,
                &mut mark_attachment,
            );
        }
    }

    fn read_note(&mut self, path: &str, file: &FileText<'_>, index: &VaultIndex, copy: bool) {
        if looks_like_excalidraw_markdown(file.text.as_bytes()) {
            match read_drawing_file(file.text.as_bytes()) {
                Ok(read) => {
                    self.take_file(path, file, Written::Plainly, PageNames::InLinks);
                    self.take_scene(path, &read.drawing);
                }
                Err(_) => {
                    // The plugin writes the links and pictures of the scene beside it, before it:
                    // they are all there when the end of its block is.
                    let end = file.text.trim_end();
                    let whole = conflict_sides(end).is_some()
                        || end.ends_with("```")
                        || end.ends_with("%%");
                    self.not_read_whole(path, file, UnreadReason::Damaged, whole);
                    self.take_file(path, file, Written::Plainly, PageNames::Anywhere);
                    self.take_file(path, file, Written::InJson, PageNames::Anywhere);
                }
            }
        } else if !file.is_utf8 {
            self.take_file(path, file, Written::Plainly, PageNames::Anywhere);
        } else if copy {
            self.take_markdown(path, &file.text, index);
        }
    }

    fn read_canvas(&mut self, path: &str, file: &FileText<'_>, index: &VaultIndex, copy: bool) {
        // (A canvas with any card that was read has a text in the index.)
        let has_cards = !copy && index.content(path).is_some_and(|text| !text.is_empty());
        let error = if has_cards {
            None
        } else {
            canvasglue::read_error(&file.text)
        };
        if let Some(error) = error {
            let reason = match error {
                CanvasError::TooLarge => UnreadReason::TooLarge,
                _ => UnreadReason::Damaged,
            };
            self.not_read_whole(path, file, reason, !is_cut_short(&file.text));
            self.take_file(path, file, Written::InJson, PageNames::Anywhere);
        } else if !file.is_utf8 {
            self.take_file(path, file, Written::InJson, PageNames::Anywhere);
        } else {
            if copy {
                let cards = canvasglue::index_text_of_file(&file.text);
                let text: Arc<str> = Arc::from(cards.text);
                let note = canvasglue::index_note(path, &text, &cards.segments, index.config());
                self.take_links(path, &text, &note, index);
                self.take_file(path, file, Written::InJson, PageNames::InLinks);
            }
            let beside = canvasglue::beside_index(&file.text);
            for text in beside.open_texts {
                self.take_markdown(path, &text, index);
            }
            // Cards of a type Brulion does not know (a plugin's) may show a file, too.
            for name in beside.files {
                let name = format!("[[{name}]]");
                self.take_names(path, &name, true, Written::Plainly, PageNames::InLinks);
            }
        }
    }

    fn read_scene(&mut self, path: &str, file: &FileText<'_>) {
        if read_drawing_file(file.text.as_bytes()).is_ok() {
            self.take_file(path, file, Written::InJson, PageNames::InLinks);
        } else {
            let whole = !is_cut_short(&file.text);
            self.not_read_whole(path, file, UnreadReason::Damaged, whole);
            self.take_file(path, file, Written::InJson, PageNames::Anywhere);
        }
    }

    /// The drawing in a picture. Its scene is encoded: of one that cannot be read, the text tells
    /// nothing.
    fn read_picture(&mut self, path: &str, bytes: &[u8]) {
        if is_cut_svg(bytes) {
            self.take_picture_text(path, bytes);
            self.not_read(path, UnreadReason::CutShort, true);
            return;
        }
        if !looks_like_drawing_file(path, bytes) {
            return;
        }
        match read_drawing_file(bytes) {
            Ok(read) => self.take_scene(path, &read.drawing),
            Err(_) => {
                self.take_picture_text(path, bytes);
                self.not_read(path, UnreadReason::Damaged, true);
            }
        }
    }

    /// What the text around a scene that cannot be read names.
    fn take_picture_text(&mut self, path: &str, bytes: &[u8]) {
        let file = text_of(bytes);
        let (written, pages) = (Written::Plainly, PageNames::Anywhere);
        self.take_names(path, &file.text, file.is_utf8, written, pages);
        self.take_cut_names(&file.text);
    }

    /// What the elements of a drawing name (without its pictures' data).
    fn take_scene(&mut self, path: &str, drawing: &Drawing) {
        let mut scene = scene_object(drawing);
        scene.remove("files");
        let json = to_json(&Value::Object(scene), JsonFormat::Compact);
        self.take_names(path, &json, true, Written::InJson, PageNames::InLinks);
    }

    /// A file that is not what it should be: `whole`, or with a part missing.
    fn not_read_whole(
        &mut self,
        path: &str,
        file: &FileText<'_>,
        reason: UnreadReason,
        whole: bool,
    ) {
        if !file.is_utf8 {
            self.unread.pop(); // told already, as not UTF-8
        }
        let reason = match (whole, file.is_utf8) {
            (false, _) => UnreadReason::CutShort,
            (true, false) => UnreadReason::NotUtf8,
            (true, true) => reason,
        };
        if !whole {
            self.take_cut_names(&file.text);
        }
        self.not_read(path, reason, !whole);
    }

    /// Reads the encrypted passages of `text`; is one of them locked? One shown as code is none.
    fn read_passages(
        &mut self,
        path: &str,
        text: &str,
        note: Option<&ParsedNote>,
        index: &VaultIndex,
        secrets: &mut dyn OpenSecrets,
    ) -> bool {
        if !may_contain_encrypted(text) {
            return false;
        }
        let mut locked = false;
        let mut code = CodeAt::new(text, note);
        for span in find_encrypted_fragments(text) {
            if code.is_code(span.from) {
                continue;
            }
            let Some(plain) = secrets.passage(path, text, &span) else {
                locked = true;
                continue;
            };
            locked |= self.take_secret(path, &plain, index, secrets);
        }
        locked
    }
}

/// Is `text`, which the index keeps, all of the file as it is on the disk? One that is not UTF-8
/// has another length than its text; one that no longer opens left its old text in the index.
fn is_whole(text: &str, vault: &Vault, path: &str) -> bool {
    const BYTE_ORDER_MARK: usize = 3;
    vault
        .fs()
        .metadata(&vault.absolute_path(path))
        .and_then(|meta| meta.target)
        .filter(|file| file.readable)
        .and_then(|file| usize::try_from(file.size).ok())
        .is_some_and(|size| size == text.len() || size == text.len() + BYTE_ORDER_MARK)
}

/// Which places of a text are code, asked for in rising order.
struct CodeAt<'t> {
    text: &'t str,
    /// The lines of its blocks of code, first and last.
    blocks: Vec<(usize, usize)>,
    line: usize,
    line_start: usize,
    /// The line with its code spans masked, once it was asked for.
    masked: Option<String>,
}

impl<'t> CodeAt<'t> {
    fn new(text: &'t str, note: Option<&ParsedNote>) -> Self {
        let blocks = note.map_or(&[][..], |note| &note.blocks);
        Self {
            text,
            blocks: blocks
                .iter()
                .filter(|b| b.kind == BlockKind::Code)
                .map(|b| (b.line, b.own_end_line))
                .collect(),
            line: 0,
            line_start: 0,
            masked: None,
        }
    }

    fn is_code(&mut self, at: usize) -> bool {
        while let Some(n) = self.text[self.line_start..at].find('\n') {
            self.line += 1;
            self.line_start += n + 1;
            self.masked = None;
        }
        // (Blocks stand in the order of the text.)
        let block = self.blocks.partition_point(|&(_, last)| last < self.line);
        if self.blocks.get(block).is_some_and(|b| b.0 <= self.line) {
            return true;
        }
        let rest = &self.text[self.line_start..];
        let shown = &rest[..rest.find('\n').unwrap_or(rest.len())];
        let masked = self.masked.get_or_insert_with(|| {
            mask_inline(
                shown,
                MaskOptions {
                    comments: false,
                    html_comments: false,
                },
            )
        });
        let place = at - self.line_start;
        masked.as_bytes().get(place) != shown.as_bytes().get(place)
    }
}
