//! What the clean-up offers for the trash, and moves there (docs/UI.md "Cleaning up"): the app
//! (`cleanup.*`) and `brulion-cli cleanup` both ask here.
//!
//! [`unreferenced_files`] knows what the index has read. This looks at the rest: the files that can
//! name others and that the index reads no links from. While such a file cannot be read, nothing it
//! may name is offered. When its whole text is at hand (a canvas with conflict marks, a note that is
//! not UTF-8), that is what the text names; when a part of it is missing or hidden (a canvas cut in
//! the middle, a file that does not open, a locked encrypted note), it may name anything, and
//! nothing is offered.

use std::borrow::Cow;
use std::collections::HashSet;

use brulion_drawing::Drawing;
use brulion_drawing::drawingfile::{looks_like_drawing_file, read_drawing_file};
use brulion_drawing::excalidraw::scene_object;
use brulion_drawing::excalidrawmd::looks_like_excalidraw_markdown;
use brulion_index::canvasglue::CanvasError;
use brulion_index::{VaultIndex, canvasglue};
use brulion_markdown::lines::{MaskOptions, mask_inline};
use brulion_markdown::{
    BlockKind, EncryptedSpan, ParsedNote, find_encrypted_fragments, is_encrypted_note_path,
    may_contain_encrypted,
};
use brulion_qt::ends_with_ignoring_case;
use brulion_qtjson::{JsonFormat, Value, to_json};
use brulion_util::paths;
use brulion_vault::config::{VAULT_CONFIG_PATH, VaultConfig, parse_vault_config};
use brulion_vault::util::decode_utf8;
use brulion_vault::{ChangeSource, Vault, VaultPath};
use zeroize::Zeroizing;

use crate::cleanup::{UnreferencedFile, is_hidden, is_in_templates_folder, unreferenced_files};
use crate::filenames::{FileNames, PageNames, Written};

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
    /// It may name anything: nothing is offered.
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
    /// Files not offered only because of `unread` and `locked_notes`.
    pub withheld: usize,
}

impl CleanupScan {
    /// Nothing is offered: a file that could not be read may name anything.
    pub fn is_blocked(&self) -> bool {
        self.locked_notes > 0 || self.unread.iter().any(|f| f.names_unknown)
    }
}

/// What [`trash_unreferenced`] did with the files it was asked to move.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanupTrash {
    pub trashed: Vec<VaultPath>,
    /// Files that stay: something names them by now, a file that may name them cannot be read, or
    /// they could not be moved.
    pub kept: Vec<VaultPath>,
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
    let items = candidates(vault, index, host);
    let mut reader = Reader::new(index, &items);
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
        mut unread,
        locked_notes,
        ..
    } = reader;
    unread.sort_by(|a, b| a.path.cmp(&b.path));
    let unread_paths: HashSet<&str> = unread.iter().map(|f| f.path.as_str()).collect();
    let mut out = CleanupScan {
        locked_notes,
        ..CleanupScan::default()
    };
    let found = items.len();
    let blocked = locked_notes > 0 || unread.iter().any(|f| f.names_unknown);
    if !blocked {
        out.items = items
            .into_iter()
            .enumerate()
            // (Of a note that cannot be read nobody can say what it is.)
            .filter(|(i, item)| {
                !named.contains(i) && !unread_paths.contains(item.file.path.as_str())
            })
            .map(|(_, item)| item)
            .collect();
    }
    out.withheld = found - out.items.len();
    out.unread = unread;
    out
}

/// Moves those of `requested` to the trash that `offered`, a scan made for this move (not the one
/// they were chosen from), still offers.
pub fn trash_unreferenced(
    vault: &mut Vault,
    requested: &[String],
    offered: &CleanupScan,
) -> CleanupTrash {
    let offered: HashSet<&str> = offered
        .items
        .iter()
        .map(|item| item.file.path.as_str())
        .collect();
    let mut seen = HashSet::new();
    let mut out = CleanupTrash::default();
    for raw in requested {
        let path = paths::normalize(raw.trim());
        if path.is_empty() || is_hidden(&path) || !seen.insert(path.clone()) || !vault.exists(&path)
        {
            continue;
        }
        if offered.contains(path.as_str()) && vault.remove(&path, ChangeSource::User) {
            out.trashed.push(path);
        } else {
            out.kept.push(path);
        }
    }
    out
}

/// What the index says nothing refers to, without what is never offered.
fn candidates(vault: &mut Vault, index: &VaultIndex, host: &CleanupHost<'_>) -> Vec<CleanupItem> {
    let config = vault.config().clone();
    let settings_note = paths::normalize(vault.settings_note());
    let theme_page = paths::normalize(&config.theme_page);
    let mut out = Vec::new();
    for file in unreferenced_files(index, &config) {
        // Nobody links to a favourite on purpose.
        if host.favorites.contains(&file.path) || is_encrypted_note_path(&file.path) {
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
    /// The numbers of the items something names.
    named: HashSet<usize>,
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

/// Is a part of this JSON object missing: does the text not begin with it, or end within it? A text
/// with conflict marks is whole, though its brackets need not match.
fn is_cut_short(json: &str) -> bool {
    let json = json.trim_start_matches('\u{FEFF}').trim();
    if has_conflict_marks(json) {
        return false;
    }
    if !json.starts_with('{') {
        return true;
    }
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
    in_string || depth > 0
}

/// Both sides of a conflict stand in the text, from the first mark to the last.
fn has_conflict_marks(text: &str) -> bool {
    let count = |mark: &str| text.lines().filter(|l| l.starts_with(mark)).count();
    let opened = count("<<<<<<<");
    opened > 0 && opened == count(">>>>>>>")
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
            named: HashSet::new(),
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
        let (items, named) = (self.items, &mut self.named);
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
        if !file.is_utf8 && kind != Kind::Encrypted {
            self.not_read(path, UnreadReason::NotUtf8, false);
        }
        match kind {
            Kind::Encrypted => match secrets.note(path, &file.text) {
                Some(text) => self.take_secret(path, &text),
                None => self.locked_notes += 1,
            },
            Kind::Canvas => self.read_canvas(path, &file, index, copy),
            Kind::Note => self.read_note(path, &file, copy),
            // (Its filters name pages; nothing of it is in the index.)
            Kind::Base => self.take_file(path, &file, Written::Plainly, PageNames::InLinks),
            Kind::Scene => self.read_scene(path, &file),
            Kind::Picture => {}
        }
        if matches!(kind, Kind::Note | Kind::Canvas) {
            let shown = index.content(path).filter(|_| !copy);
            let text = shown.as_deref().unwrap_or(&file.text);
            self.read_passages(path, text, index.note(path).filter(|_| !copy), secrets);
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

    /// The text of an encrypted note or passage that is open.
    fn take_secret(&mut self, path: &str, text: &str) {
        self.take_names(path, text, true, Written::Plainly, PageNames::InLinks);
    }

    fn read_note(&mut self, path: &str, file: &FileText<'_>, copy: bool) {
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
                    let whole =
                        has_conflict_marks(end) || end.ends_with("```") || end.ends_with("%%");
                    self.not_read_whole(path, file, UnreadReason::Damaged, whole);
                    self.take_file(path, file, Written::Plainly, PageNames::Anywhere);
                }
            }
        } else if copy || !file.is_utf8 {
            self.take_file(path, file, Written::Plainly, PageNames::InLinks);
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
        } else if copy || !file.is_utf8 {
            self.take_file(path, file, Written::InJson, PageNames::InLinks);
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
        if !looks_like_drawing_file(path, bytes) {
            return;
        }
        match read_drawing_file(bytes) {
            Ok(read) => self.take_scene(path, &read.drawing),
            Err(_) => self.not_read(path, UnreadReason::Damaged, true),
        }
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
        self.not_read(path, reason, !whole);
    }

    /// The encrypted passages of a note or of a canvas's cards; one shown as code is none.
    fn read_passages(
        &mut self,
        path: &str,
        text: &str,
        note: Option<&ParsedNote>,
        secrets: &mut dyn OpenSecrets,
    ) {
        if !may_contain_encrypted(text) {
            return;
        }
        let mut locked = false;
        for span in find_encrypted_fragments(text) {
            if is_code(text, span.from, note) {
                continue;
            }
            match secrets.passage(path, text, &span) {
                Some(plain) => self.take_secret(path, &plain),
                None => locked = true,
            }
        }
        self.locked_notes += usize::from(locked);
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

/// Does `text[at..]` stand in a block of code or in a code span?
fn is_code(text: &str, at: usize, note: Option<&ParsedNote>) -> bool {
    let line = text[..at].bytes().filter(|&b| b == b'\n').count();
    let in_block = note.is_some_and(|note| {
        note.blocks
            .iter()
            .any(|b| b.kind == BlockKind::Code && (b.line..=b.own_end_line).contains(&line))
    });
    if in_block {
        return true;
    }
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
    let shown = &text[start..end];
    let masked = mask_inline(
        shown,
        MaskOptions {
            comments: false,
            html_comments: false,
        },
    );
    masked.as_bytes().get(at - start) != shown.as_bytes().get(at - start)
}
