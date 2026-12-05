//! Attachments (`pagecontroller.cpp`, "Attachments"): pasted, dropped and picked pictures and
//! files embedded (`![[name]]`) or linked (`[[name]]`), drawings (new, on a picture or a PDF's
//! pages), voice notes, PDFs and drawings opened, pictures from the internet inserted, shown and
//! stored in the notebook.
//!
//! The slash commands "/image", "/file", "/web image", "/drawing", "/drawing on…" and "/voice
//! note" only remove their text and name an `action` (`applySlashCommand`): what the view does
//! then is one of these functions (a picker's files to [`PageController::insert_files`] or
//! [`PageController::insert_file_links`], [`PageController::insert_web_picture`],
//! [`PageController::insert_drawing`], [`PageController::insert_drawings_on`],
//! [`PageController::insert_recording`]).
//!
//! # Differences
//!
//! * URLs are text (`QUrl` in the C++): a local file is `file://` (decoded by `brulion-qurl` as
//!   `QUrl::toLocalFile`), an Android document `content://`.
//! * Files of the device are read, checked and removed through the host
//!   ([`EditorHost::read_local_file`](crate::host::EditorHost::read_local_file), [`EditorHost::local_file_exists`](crate::host::EditorHost::local_file_exists),
//!   [`EditorHost::remove_local_file`](crate::host::EditorHost::remove_local_file), [`EditorHost::import_attachment_file`](crate::host::EditorHost::import_attachment_file)): the crate does no
//!   I/O (R7).
//! * The clipboard's copied files are its `text/uri-list` format ([`mime_urls`], as
//!   `QMimeData::urls()` reads it).
//! * The browser's picker answers through the host: [`EditorHost::open_files_in_browser`](crate::host::EditorHost::open_files_in_browser), then
//!   [`PageController::browser_files_picked`]; the receivers are [`PickReceiver`]s handed to
//!   [`PageController::receive_picked`] (the C++: closures over a `QPointer`).
//! * Results with more than `{row, cursor}` are typed structs ([`FilesResult`],
//!   [`DrawingResult`], [`RecordingResult`], [`DrawingsResult`]); a prepared backdrop is a
//!   [`PreparedBackdrop`] (the C++'s map; an invalid `QVariant` is its default).
//! * [`PageController::paste_image`] gives the caret only (the C++'s map of pasted files also
//!   has their count).
//! * Translations: the English source text.

use std::sync::LazyLock;

use brulion_markdown::Value;
use regex::Regex;

use super::{CaretResult, ControllerEvent, Focus, PageController};
use crate::blocktext::{self, BlockView, shape_of, shows_embeds};
use crate::clipboard::{ClipboardMode, MimeData};
use crate::host::ValueMap;

/// The largest attachment stored (bytes; `MaxAttachmentBytes`).
pub const MAX_ATTACHMENT_BYTES: u64 = 200 * 1024 * 1024;
/// The pictures of one browser pick in all: every one stays in the browser's memory until all are
/// read, and stored attachments live there too.
pub const MAX_PICKED_ATTACHMENT_BYTES: u64 = 512 * 1024 * 1024;

/// One file from the browser's picker (`platform::PickedFile`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickedFile {
    /// As the browser reports it (Polish letters kept).
    pub name: String,
    /// Empty when not read (`too_large`, `over_total`).
    pub data: Vec<u8>,
    pub size: u64,
    /// Above the limit per file: never read into memory.
    pub too_large: bool,
    /// The pick's total was reached before it: not read (nor any file after it).
    pub over_total: bool,
}

impl PickedFile {
    /// Its bytes are in `data`.
    pub fn is_read(&self) -> bool {
        !self.too_large && !self.over_total
    }
}

/// What a browser pick into a block does with the picked files (`pictureReceiver` /
/// `fileLinkReceiver`): the block is tracked from its making, so the files land where it is then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickReceiver {
    handle: i32,
    from: isize,
    to: isize,
    links: bool,
}

/// `{row, cursor, count}` of files inserted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesResult {
    pub caret: CaretResult,
    /// The files stored.
    pub count: usize,
}

/// `{row, cursor, path}` of a new drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingResult {
    pub caret: CaretResult,
    /// Its vault path ("" when it could not be stored).
    pub path: String,
}

/// `{row, cursor, path, target, line}` of a voice note stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingResult {
    pub caret: CaretResult,
    pub path: String,
    /// The embed's target as written.
    pub target: String,
    /// Where its block starts in the file, saved (-1: none).
    pub line: isize,
}

/// `{row, cursor, paths}` of drawings on backdrops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingsResult {
    pub caret: CaretResult,
    pub paths: Vec<String>,
}

/// A backdrop prepared for a new drawing (`DrawingBackdrops.prepare()`'s map): the drawing's file
/// (`svg`) when the job made it, else the raster (`bytes`, `mime_type`, `width`, `height`); where
/// it came from (`path`, `page`: 0 a picture), the name for the drawing, an `error` of the job.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreparedBackdrop {
    pub svg: Vec<u8>,
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub width: i32,
    pub height: i32,
    pub path: String,
    pub page: i32,
    pub name: String,
    pub error: String,
}

/// The controller's state of attachments.
#[derive(Debug, Default)]
pub(crate) struct AttachmentsState {
    /// Pictures from the internet being stored (their URLs as written).
    web_downloads: Vec<String>,
    web_stored: usize,
    web_failed: Vec<String>,
    /// The browser's picker is open for this pick.
    pending_pick: Option<PickReceiver>,
}

/// The URLs of `data`'s `text/uri-list` (`QMimeData::urls()`: a line each, blanks around and
/// empty lines dropped).
pub fn mime_urls(data: &MimeData) -> Vec<String> {
    let Some(list) = data.formats.get("text/uri-list") else {
        return Vec::new();
    };
    String::from_utf8_lossy(list)
        .split('\n')
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `data` with `urls` as its `text/uri-list` (a file manager's copy).
pub fn with_urls(mut data: MimeData, urls: &[&str]) -> MimeData {
    let list: String = urls.iter().map(|u| format!("{u}\r\n")).collect();
    data.formats
        .insert("text/uri-list".into(), list.into_bytes());
    data
}

/// `QUrl::fromLocalFile(path)` as text: `file://` and the path percent-encoded.
pub fn local_file_url(path: &str) -> String {
    format!(
        "file://{}",
        brulion_qt::to_percent_encoding(path.as_bytes(), b"/", b"")
    )
}

/// Local files of a copy or drop (`file://` URLs; Android `content://` documents).
fn is_file_url(url: &str) -> bool {
    let u = brulion_qurl::Url::new(url);
    u.is_local_file() || u.scheme() == "content"
}

/// What `QFile` opens: a local path, or the URL itself for `content://` documents.
fn file_system_path(url: &str) -> String {
    let u = brulion_qurl::Url::new(url);
    if u.is_local_file() {
        u.to_local_file()
    } else {
        url.to_owned()
    }
}

/// The file's name (`QFileInfo(fileSystemPath(url)).fileName()`, else `QUrl::fileName()`).
fn file_name_of(url: &str) -> String {
    let name = brulion_util::paths::basename(&file_system_path(url)).to_owned();
    if !name.is_empty() {
        return name;
    }
    brulion_util::paths::basename(&brulion_qurl::Url::new(url).path_decoded()).to_owned()
}

static ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(https?|file|data):\S*$").expect("pattern"));

/// A copied picture is pasted as a picture unless real text came with it (a browser's "Copy
/// image" adds the image's address, nothing to type into a note).
fn image_without_text(data: Option<&MimeData>) -> bool {
    let Some(data) = data.filter(|d| d.has_image()) else {
        return false;
    };
    let text = data.text.as_deref().unwrap_or("").trim();
    text.is_empty() || ADDRESS.is_match(text)
}

impl PageController {
    /// Local files of a copy (none when any of them is no file of the device).
    fn copied_files(&self, data: Option<&MimeData>) -> Vec<String> {
        let Some(data) = data else { return Vec::new() };
        let mut out = Vec::new();
        for url in mime_urls(data) {
            let local = brulion_qurl::Url::new(&url).is_local_file();
            if !is_file_url(&url)
                || (local
                    && !self
                        .host
                        .as_ref()
                        .is_some_and(|h| h.local_file_exists(&file_system_path(&url))))
            {
                return Vec::new();
            }
            out.push(url);
        }
        out
    }

    /// The file dialog's filters for pictures: the pictures the editor embeds as pictures
    /// (`paths::PICTURE_EXTENSIONS`), then any file.
    pub fn image_name_filters(&self) -> Vec<String> {
        let patterns: Vec<String> = brulion_util::paths::PICTURE_EXTENSIONS
            .iter()
            .map(|e| format!("*{e}"))
            .collect();
        vec![
            format!("Pictures ({})", patterns.join(" ")),
            "All files (*)".to_owned(),
        ]
    }

    /// The clipboard holds a picture (a screenshot, a copied image) or copied files to paste as
    /// attachments instead of text.
    pub fn clipboard_has_image(&self) -> bool {
        let data =
            crate::clipboard::clipboard().and_then(|c| c.mime_data(ClipboardMode::Clipboard));
        image_without_text(data.as_ref()) || !self.copied_files(data.as_ref()).is_empty()
    }

    /// The embed for an attachment at vault path `path`: `![[name]]` when the name finds it, else
    /// `![[path]]`.
    pub fn embed_for(&self, path: &str) -> String {
        let name = brulion_util::paths::basename(path);
        let by_name = !name.is_empty()
            && self
                .host
                .as_ref()
                .is_none_or(|h| h.resolve_link(name, &self.path) == path);
        format!("![[{}]]", if by_name { name } else { path })
    }

    /// The embeds of the stored attachments, separated by spaces, inserted as
    /// [`Self::insert_embed_text`] does.
    pub fn insert_embeds(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        stored: &[String],
        new_block: bool,
    ) -> CaretResult {
        let embeds: Vec<String> = stored.iter().map(|p| self.embed_for(p)).collect();
        if embeds.is_empty() {
            return CaretResult::at(-1, -1);
        }
        self.insert_embed_text(row, from, to, &embeds.join(" "), new_block)
    }

    /// `inserted` into `from..to` of the row's edit text (-1: its end), with spaces around it —
    /// or, for row -1, a block that is not text or `new_block`, a block of its own after the row
    /// (at the end of the page).
    pub fn insert_embed_text(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        inserted: &str,
        new_block: bool,
    ) -> CaretResult {
        let view = if self.valid_row(row) {
            self.model.shape_at(row as usize).view
        } else {
            BlockView::Rule
        };
        if !new_block && matches!(view, BlockView::Text | BlockView::Heading) {
            let edit = self.edit_text_at(row);
            let from = blocktext::snap_to_character(
                &edit,
                if from < 0 { edit.len() } else { from as usize },
            );
            let to = from.max(blocktext::snap_to_character(
                &edit,
                if to < 0 { from } else { to as usize },
            ));
            let before = if edit[..from]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_whitespace())
            {
                " "
            } else {
                ""
            };
            let after = if edit[to..]
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace())
            {
                " "
            } else {
                ""
            };
            let cursor = self.replace_range(
                row,
                from as isize,
                to as isize,
                &format!("{before}{inserted}{after}"),
            ) - after.len() as isize;
            if self.editing_row() == row {
                self.set_focus(&Focus::at(row, cursor), true);
            }
            self.sync_model();
            return CaretResult::at(row, cursor);
        }
        // Not into text: a block of its own after the row, or at the end of the page.
        self.begin_command();
        let target = if self.valid_row(row) {
            self.insert_block_after(row, inserted)
        } else {
            let target = self.append_empty_block();
            let len = self.edit_text_at(target).len() as isize;
            self.replace_range(target, 0, len, inserted);
            target
        };
        self.end_command(Focus::at(-1, -1));
        self.stop_editing();
        self.sync_model();
        CaretResult::at(target, -1)
    }

    // --- Pictures from the internet -----------------------------------------------------------

    /// `url` is the address of a picture from the internet (http or https with a host).
    pub fn is_web_picture_url(&self, url: &str) -> bool {
        brulion_webpicture::is_web_url(url)
    }

    /// The picture from the internet `url` as `![](url)` at `from..to` of the row's edit text —
    /// or a block of its own after a block that is not text — and, with `download`, stored in the
    /// notebook right away ([`Self::download_web_pictures`]). Row -1: no web address.
    pub fn insert_web_picture(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        url: &str,
        download: bool,
    ) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        self.place_web_picture(row, from, to, url, download, false)
    }

    fn place_web_picture(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        url: &str,
        download: bool,
        in_place: bool,
    ) -> CaretResult {
        let target = url.trim();
        if !brulion_webpicture::is_web_url(target) {
            return CaretResult::at(-1, -1);
        }
        // A destination with blanks or parentheses goes between angle brackets (CommonMark).
        let angle = target.contains(' ') || target.contains('(') || target.contains(')');
        let dest = if angle {
            format!("<{}>", target.replace('<', "%3C").replace('>', "%3E"))
        } else {
            target.to_owned()
        };
        let picture = format!("![]({dest})");
        let out = if in_place
            && self.valid_row(row)
            && shows_embeds(self.model.shape_at(row as usize).view)
        {
            // The address is in the text already (a quote or callout too): it becomes the picture.
            let cursor = self.replace_range(row, from, to, &picture);
            if self.editing_row() == row {
                self.set_focus(&Focus::at(row, cursor), true);
            }
            CaretResult::at(row, cursor)
        } else {
            self.insert_embed_text(row, from, to, &picture, false)
        };
        if download && out.row >= 0 {
            let wanted = brulion_webpicture::web_url(target);
            if let Some(on_page) = self
                .web_picture_urls()
                .into_iter()
                .find(|u| brulion_webpicture::web_url(u) == wanted)
            {
                self.download_web_pictures(&on_page);
            }
        }
        self.sync_model();
        out
    }

    /// The web address at `from..to` of the row's edit text made the picture `![](url)` there.
    pub fn url_to_picture(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        url: &str,
        download: bool,
    ) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        if !self.valid_row(row) || !brulion_webpicture::is_web_url(url) || from < 0 || to < from {
            return CaretResult::at(-1, -1);
        }
        let edit = self.edit_text_at(row);
        let (from_u, to_u) = (from as usize, to as usize);
        if to_u > edit.len() || edit.get(from_u..to_u) != Some(url) {
            return CaretResult::at(-1, -1);
        }
        self.place_web_picture(row, from, to, url, download, true)
    }

    /// Put a picture's address on the clipboard; false when the platform has none (`copyText`'s
    /// read-back: a platform without a clipboard must not be told "copied").
    pub fn copy_web_picture_url(&self, url: &str) -> bool {
        if url.is_empty() {
            return false;
        }
        let Some(clipboard) = crate::clipboard::clipboard() else {
            return false;
        };
        clipboard.set_text(url, ClipboardMode::Clipboard);
        clipboard.text(ClipboardMode::Clipboard) == url
    }

    /// Show the picture from the internet `url` (as written): the user's "Show".
    pub fn show_web_picture(&self, url: &str) {
        if let Some(h) = &self.host
            && brulion_webpicture::is_web_url(url)
        {
            h.load_web_picture(url, false);
        }
    }

    /// The pictures from the internet on the page: their URLs as written, each once.
    pub fn web_picture_urls(&self) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        let doc = self.model.document();
        for i in 0..doc.count() {
            let body = &doc.at(i).body;
            if !body.contains("![") || !shows_embeds(shape_of(doc.at(i)).view) {
                continue;
            }
            for em in blocktext::embeds_of(body) {
                if em.web && !urls.contains(&em.target) {
                    urls.push(em.target);
                }
            }
        }
        urls
    }

    /// Store pictures from the internet as attachments and point the page's `![alt](url)` at
    /// them: the picture `url`, or — "" — every picture from the internet on the page. Fetched
    /// first when not cached; [`ControllerEvent::WebPicturesDownloaded`] once all are done. How
    /// many are being stored, those already on their way included (0: none; -1: refused, the
    /// page is in source mode).
    pub fn download_web_pictures(&mut self, url: &str) -> isize {
        // In source mode the blocks are not what is saved: the caller says "switch back to blocks".
        if self.refuses_edit() || self.source_mode {
            return -1;
        }
        let Some(host) = self.host.clone() else {
            return 0;
        };
        let on_page = self.web_picture_urls();
        let wanted: Vec<String> = if url.is_empty() {
            on_page
        } else if on_page.iter().any(|u| u == url) {
            vec![url.to_owned()]
        } else {
            Vec::new()
        };
        for u in &wanted {
            if !self.attachments.web_downloads.contains(u) {
                self.attachments.web_downloads.push(u.clone());
            }
        }
        // Being stored: the new ones and those already on their way — counted before the cached
        // ones finish below.
        let pending = wanted.len() as isize;
        // Cached ones are stored at once, the rest once fetched (on_web_picture_changed()).
        for u in &wanted {
            if !self.attachments.web_downloads.contains(u) {
                continue;
            }
            if host
                .web_picture_data(u)
                .is_some_and(|(data, _)| !data.is_empty())
            {
                self.finish_web_download(u, true);
            } else {
                host.load_web_picture(u, true);
            }
        }
        self.sync_model();
        pending
    }

    /// Pictures being stored by [`Self::download_web_pictures`].
    pub fn web_picture_downloads(&self) -> usize {
        self.attachments.web_downloads.len()
    }

    /// The host's picture from the internet `url` changed state ("" — all of them): the rows
    /// showing it, the cover, the downloads waiting for it (`onWebPictureChanged`).
    pub(crate) fn on_web_picture_changed(&mut self, url: &str) {
        self.model.web_picture_changed(url);
        // The cover from the internet (docs/UI.md "Page icon and cover").
        if url.is_empty() || self.look().cover.target == url {
            self.update_look();
        }
        let Some(host) = self.host.clone() else {
            return;
        };
        let pending = self.attachments.web_downloads.clone();
        for u in &pending {
            if !url.is_empty() && u != url {
                continue;
            }
            let state = host.web_picture(u).state;
            if state == "ready" || state == "failed" {
                self.finish_web_download(u, state == "ready");
            }
        }
    }

    /// The blocks showing pictures whose `![alt](url)` would point at `path`: (row, new body).
    fn retargeted_web_picture(&self, url: &str, path: &str) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        let doc = self.model.document();
        for i in 0..doc.count() {
            let body = &doc.at(i).body;
            if !body.contains("![") || !shows_embeds(shape_of(doc.at(i)).view) {
                continue;
            }
            let changed = blocktext::retarget_web_picture(body, url, path);
            if changed != *body {
                out.push((i, changed));
            }
        }
        out
    }

    fn finish_web_download(&mut self, url: &str, ready: bool) {
        let Some(k) = self.attachments.web_downloads.iter().position(|u| u == url) else {
            return;
        };
        self.attachments.web_downloads.remove(k);
        let web = brulion_webpicture::web_url(url);
        let (data, format) = if ready {
            self.host
                .as_ref()
                .and_then(|h| h.web_picture_data(url))
                .unwrap_or_default()
        } else {
            Default::default()
        };
        let mut stored = false;
        // The blocks that would point at the attachment, found before it is saved: a picture an
        // edit or a reload removed while it was fetched, or one no block can point elsewhere,
        // leaves no file behind. In source mode the blocks are not what is saved: not stored.
        let name = match &web {
            Some(w) if !format.is_empty() => brulion_webpicture::attachment_name(w, &format),
            _ => String::new(),
        };
        if !data.is_empty()
            && !name.is_empty()
            && !self.source_mode
            && !self.retargeted_web_picture(url, &name).is_empty()
        {
            let path = self
                .host
                .as_ref()
                .map(|h| h.save_attachment(&name, &data))
                .unwrap_or_default();
            let edits = if path.is_empty() {
                Vec::new()
            } else {
                self.retargeted_web_picture(url, &path)
            };
            if !edits.is_empty() {
                self.begin_command();
                for (i, body) in edits {
                    self.edit_body(i as isize, &body, -2);
                }
                let focus = self.current_focus();
                self.end_command(focus);
                stored = true;
            }
        }
        if stored {
            self.attachments.web_stored += 1;
        } else {
            self.attachments.web_failed.push(
                web.as_ref()
                    .map(brulion_webpicture::display_name)
                    .unwrap_or_default(),
            );
        }
        if !self.attachments.web_downloads.is_empty() {
            return;
        }
        let stored = std::mem::take(&mut self.attachments.web_stored);
        let failed = std::mem::take(&mut self.attachments.web_failed);
        self.emit(ControllerEvent::WebPicturesDownloaded { stored, failed });
    }

    // --- Files ------------------------------------------------------------------------------------

    /// A link to the file at vault path `path`: `[[target]]` by the shortest target that reaches
    /// it ([`EditorHost::link_target`](crate::host::EditorHost::link_target)), or `[name](path)` percent-encoded when a wiki link cannot
    /// hold its name (a file of the notebook named "C#.pdf").
    pub fn link_to_file(&self, path: &str) -> String {
        let target = self
            .host
            .as_ref()
            .map(|h| h.link_target(path, &self.path))
            .unwrap_or_default();
        if !target.is_empty() {
            return format!("[[{target}]]");
        }
        // No wiki link can hold the name: a Markdown link to its path does.
        let not_in_wiki_link =
            path.contains(['#', '|', '\n', '\r']) || path.contains("[[") || path.contains("]]");
        if !not_in_wiki_link {
            return format!("[[{path}]]");
        }
        let text = brulion_util::paths::basename(path)
            .replace('\\', "\\\\")
            .replace('[', "\\[")
            .replace(']', "\\]");
        format!(
            "[{text}]({})",
            brulion_qt::to_percent_encoding(path.as_bytes(), b"/", b"")
        )
    }

    /// "/File…": picked files of any type (`file://` URLs, Android `content://` documents)
    /// imported ([`Self::import_backdrop_source`]: a file of the notebook where it is, the same
    /// file in the attachments folder reused, else copied there; one that cannot be read or stored
    /// is `attachmentFailed`) and linked, separated by spaces, into `from..to` of the row's edit
    /// text (row -1 or a block that is not text: a new block). One undo step.
    pub fn insert_file_links(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        urls: &[&str],
    ) -> FilesResult {
        if self.refuses_edit() {
            return FilesResult {
                caret: CaretResult::read_only(),
                count: 0,
            };
        }
        let stored: Vec<String> = urls
            .iter()
            .map(|u| self.import_picked_file(u))
            .filter(|p| !p.is_empty())
            .collect();
        let caret = self.insert_links(row, from, to, &stored);
        FilesResult {
            caret,
            count: stored.len(),
        }
    }

    /// Links to the stored files, separated by spaces, inserted as [`Self::insert_embed_text`].
    pub fn insert_links(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        stored: &[String],
    ) -> CaretResult {
        let links: Vec<String> = stored.iter().map(|p| self.link_to_file(p)).collect();
        if links.is_empty() {
            return CaretResult::at(-1, -1);
        }
        self.insert_embed_text(row, from, to, &links.join(" "), false)
    }

    /// Store `data` as the attachment `file_name` ([`EditorHost::save_attachment`](crate::host::EditorHost::save_attachment)) and insert
    /// its embed `![[name]]` into `from..to` of the row's edit text — or, for row -1 or a block
    /// that is not text, as a new block after the row (at the end). Row -1: failed
    /// (`attachmentFailed`).
    pub fn insert_attachment(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        file_name: &str,
        data: &[u8],
    ) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        let name = if file_name.trim().is_empty() {
            "Attachment".to_owned()
        } else {
            file_name.trim().to_owned()
        };
        let path = match &self.host {
            Some(h) if !data.is_empty() => h.save_attachment(&name, data),
            _ => String::new(),
        };
        if path.is_empty() {
            self.emit(ControllerEvent::AttachmentFailed(name));
            return CaretResult::at(-1, -1);
        }
        self.insert_embeds(row, from, to, &[path], false)
    }

    /// A new drawing: an empty drawing stored as the attachment "Drawing <yyyy-MM-dd HH.mm>.svg"
    /// (a free name: " 2", " 3" …) and embedded like [`Self::insert_attachment`].
    pub fn insert_drawing(&mut self, row: isize, from: isize, to: isize) -> DrawingResult {
        if self.refuses_edit() {
            return DrawingResult {
                caret: CaretResult::read_only(),
                path: String::new(),
            };
        }
        let name = format!(
            "Drawing {}.svg",
            self.current_date_time().strftime("%Y-%m-%d %H.%M")
        );
        let svg = brulion_drawing::svgwrite::to_svg(
            &brulion_drawing::model::Drawing::default(),
            &Default::default(),
        );
        let path = self
            .host
            .as_ref()
            .map(|h| h.save_attachment(&name, &svg))
            .unwrap_or_default();
        if path.is_empty() {
            self.emit(ControllerEvent::AttachmentFailed(name));
            return DrawingResult {
                caret: CaretResult::at(-1, -1),
                path,
            };
        }
        let caret = self.insert_embeds(row, from, to, std::slice::from_ref(&path), false);
        DrawingResult { caret, path }
    }

    /// A voice note just recorded: the file `file` (the recorder's, in the cache folder) moved into
    /// the attachments folder and embedded like [`Self::insert_attachment`] — at `from..to` of the
    /// row's text, else in a block of its own after it (row -1: at the end of the page).
    pub fn insert_recording(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        file: &str,
    ) -> RecordingResult {
        if self.refuses_edit() {
            return RecordingResult {
                caret: CaretResult::read_only(),
                path: String::new(),
                target: String::new(),
                line: -1,
            };
        }
        let name = brulion_util::paths::basename(file).to_owned();
        let path = match self.host.clone() {
            Some(h) if h.local_file_exists(file) => {
                h.import_attachment_file(&local_file_url(file), MAX_ATTACHMENT_BYTES)
            }
            _ => String::new(),
        };
        if path.is_empty() {
            self.emit(ControllerEvent::AttachmentFailed(if name.is_empty() {
                file.to_owned()
            } else {
                name
            }));
            return RecordingResult {
                caret: CaretResult::at(-1, -1),
                path,
                target: String::new(),
                line: -1,
            };
        }
        // (Stored in the notebook: the recorder's copy goes.)
        if let Some(h) = &self.host {
            h.remove_local_file(file);
        }
        let embed = self.embed_for(&path);
        let caret = self.insert_embed_text(row, from, to, &embed, false);
        let line = if caret.row >= 0 {
            self.saved_line_at(caret.row)
        } else {
            -1
        };
        let target = embed[3..embed.len() - 2].to_owned();
        RecordingResult {
            caret,
            path,
            target,
            line,
        }
    }

    /// A file picked for drawings on a picture or a PDF: its vault path through the host
    /// ([`EditorHost::import_attachment_file`](crate::host::EditorHost::import_attachment_file)). "" and `attachmentFailed` when it cannot be read
    /// or stored.
    pub fn import_backdrop_source(&mut self, url: &str) -> String {
        self.import_picked_file(url)
    }

    fn import_picked_file(&mut self, url: &str) -> String {
        if !is_file_url(url) {
            return String::new();
        }
        let path = self
            .host
            .as_ref()
            .map(|h| h.import_attachment_file(url, MAX_ATTACHMENT_BYTES))
            .unwrap_or_default();
        if path.is_empty() {
            self.emit(ControllerEvent::AttachmentFailed(file_name_of(url)));
        }
        path
    }

    /// The pick that stored `path` was abandoned: the copy it stored is removed again
    /// ([`EditorHost::discard_import`](crate::host::EditorHost::discard_import)).
    pub fn discard_backdrop_source(&self, path: &str) {
        if let Some(h) = &self.host
            && !path.is_empty()
        {
            h.discard_import(path);
        }
    }

    /// New drawings on prepared backdrops: each a drawing with that backdrop (on a picture light,
    /// on a PDF page as the app), stored as "<name> p. <page>.svg" or "<name> (drawing).svg" (free
    /// names). The first is embedded at `from..to` of the row's edit text, every further one in a
    /// block of its own after it, in order — one undo step. Row -1: none stored; an item with an
    /// error or bad data is `attachmentFailed`.
    pub fn insert_drawings_on(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        prepared: &[PreparedBackdrop],
    ) -> DrawingsResult {
        if self.refuses_edit() {
            return DrawingsResult {
                caret: CaretResult::read_only(),
                paths: Vec::new(),
            };
        }
        let mut stored = Vec::new();
        let now = self
            .time_zone
            .to_timestamp(self.current_date_time())
            .map_or(0, |t| t.as_millisecond());
        for item in prepared {
            let source = brulion_drawing::backdrop::BackdropSource {
                path: item.path.clone(),
                page: item.page.max(0),
            };
            let mut name = item.name.trim().to_owned();
            if name.is_empty() {
                // `QFileInfo::completeBaseName()`: the name without its last suffix.
                let base = brulion_util::paths::basename(&source.path);
                name = base
                    .rfind('.')
                    .map_or(base, |dot| &base[..dot])
                    .trim()
                    .to_owned();
            }
            if name.is_empty() {
                name = "Drawing".to_owned();
            }
            let file_name = format!("{}.svg", Self::drawing_file_name_on(&name, source.page));
            // The drawing's file as the backdrop job prepared it, else made here from the raster.
            let mut svg = if item.error.is_empty() {
                item.svg.clone()
            } else {
                Vec::new()
            };
            if svg.is_empty() && item.error.is_empty() {
                let image = brulion_drawing::backdrop::BackdropImage {
                    bytes: item.bytes.clone(),
                    mime_type: item.mime_type.clone(),
                    width: item.width,
                    height: item.height,
                };
                if let Some(d) = brulion_drawing::backdrop::new_drawing_on_backdrop(
                    &image,
                    &source,
                    &brulion_drawing::edit::random_edit_stamp(now),
                ) {
                    svg = brulion_drawing::svgwrite::to_svg(&d, &Default::default());
                }
            }
            let path = match &self.host {
                Some(h) if !svg.is_empty() => h.save_attachment(&file_name, &svg),
                _ => String::new(),
            };
            if path.is_empty() {
                self.emit(ControllerEvent::AttachmentFailed(file_name));
                continue;
            }
            stored.push(path);
        }
        if stored.is_empty() {
            return DrawingsResult {
                caret: CaretResult::at(-1, -1),
                paths: Vec::new(),
            };
        }
        self.begin_command();
        let caret = self.insert_embeds(row, from, to, &stored[..1], false);
        let mut last = caret.row;
        for path in &stored[1..] {
            if last < 0 {
                break;
            }
            let embed = self.embed_for(path);
            last = self.insert_block_after(last, &embed);
        }
        let focus = self.current_focus();
        self.end_command(focus);
        if stored.len() > 1 {
            self.stop_editing(); // (several drawings: the note stays, its blocks shown)
        }
        self.sync_model();
        DrawingsResult {
            caret,
            paths: stored,
        }
    }

    /// The file name of a drawing on page `page` of `name`, or on a picture
    /// ([`crate::host::drawing_file_name_on`]).
    pub fn drawing_file_name_on(name: &str, page: i32) -> String {
        crate::host::drawing_file_name_on(name, page)
    }

    /// A PDF embed clicked: its viewer — route `{view: "page", path, pdfPage (when > 1), from:
    /// this page, fromLine: the row's first line}`, the page saved first; where PDFs cannot be
    /// shown, the PDF handed to another app at once ([`EditorHost::open_in_other_app`](crate::host::EditorHost::open_in_other_app)).
    pub fn open_pdf(&mut self, row: isize, path: &str, page: i32, new_pane: bool) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if path.is_empty() {
            return;
        }
        if !host.pdf_viewable() {
            host.open_in_other_app(path);
            return;
        }
        self.flush();
        let mut route = ValueMap::new();
        route.insert("view".into(), Value::String("page".into()));
        route.insert("path".into(), Value::String(path.to_owned()));
        if page > 1 {
            route.insert("pdfPage".into(), Value::Int(i64::from(page)));
        }
        // Where it was opened from: "Draw on this page" embeds the drawing right after this block.
        if !self.path.is_empty() {
            route.insert("from".into(), Value::String(self.path.clone()));
            if self.valid_row(row) {
                route.insert(
                    "fromLine".into(),
                    Value::Int(self.model.document().at(row as usize).line as i64),
                );
            }
        }
        host.navigate(&route, new_pane);
    }

    /// Open the drawing editor on the drawing at `path` (route "drawing", with the page it was
    /// opened from); the page is saved first. Reading mode: the drawing as a picture.
    pub fn open_drawing(&mut self, path: &str) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if path.is_empty() {
            return;
        }
        self.flush();
        let mut route = ValueMap::new();
        route.insert("path".into(), Value::String(path.to_owned()));
        if self.read_only {
            route.insert("view".into(), Value::String("page".into()));
            host.navigate(&route, false);
            return;
        }
        route.insert("view".into(), Value::String("drawing".into()));
        if !self.path.is_empty() {
            route.insert("from".into(), Value::String(self.path.clone()));
        }
        host.navigate(&route, false);
    }

    /// Dropped or picked files (`file://` URLs, Android `content://` documents): each stored as
    /// an attachment and embedded like [`Self::insert_attachment`].
    pub fn insert_files(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        urls: &[&str],
    ) -> FilesResult {
        if self.refuses_edit() {
            return FilesResult {
                caret: CaretResult::read_only(),
                count: 0,
            };
        }
        let stored = self.store_files(urls);
        let caret = self.insert_embeds(row, from, to, &stored, false);
        FilesResult {
            caret,
            count: stored.len(),
        }
    }

    /// Like [`Self::insert_files`], always as a new block after `row` (-1: at the end of the page).
    pub fn insert_files_after(&mut self, row: isize, urls: &[&str]) -> FilesResult {
        if self.refuses_edit() {
            return FilesResult {
                caret: CaretResult::read_only(),
                count: 0,
            };
        }
        let stored = self.store_files(urls);
        let row = if self.valid_row(row) { row } else { -1 };
        let caret = self.insert_embeds(row, -1, -1, &stored, true);
        FilesResult {
            caret,
            count: stored.len(),
        }
    }

    /// Read and store files as attachments (`attachmentFailed` for each one that fails).
    fn store_files(&mut self, urls: &[&str]) -> Vec<String> {
        let mut stored = Vec::new();
        for url in urls {
            if !is_file_url(url) {
                continue;
            }
            let name = file_name_of(url);
            let data = self
                .host
                .as_ref()
                .and_then(|h| h.read_local_file(&file_system_path(url), MAX_ATTACHMENT_BYTES));
            let Some(data) = data else {
                self.emit(ControllerEvent::AttachmentFailed(name));
                continue;
            };
            let path = match &self.host {
                Some(h) if !data.is_empty() => h.save_attachment(&name, &data),
                _ => String::new(),
            };
            if path.is_empty() {
                self.emit(ControllerEvent::AttachmentFailed(name));
                continue;
            }
            stored.push(path);
        }
        stored
    }

    /// Paste the clipboard's picture (PNG "Pasted image <yyyyMMddHHmmss>.png") or copied files as
    /// attachments into `from..to` of the row's edit text; the caret (row -1 when there was
    /// nothing to paste or saving failed).
    pub fn paste_image(&mut self, row: isize, from: isize, to: isize) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        let clipboard = crate::clipboard::clipboard();
        let data = clipboard
            .as_ref()
            .and_then(|c| c.mime_data(ClipboardMode::Clipboard));
        let files = self.copied_files(data.as_ref());
        if !files.is_empty() {
            let urls: Vec<&str> = files.iter().map(String::as_str).collect();
            return self.insert_files(row, from, to, &urls).caret;
        }
        if !image_without_text(data.as_ref()) {
            return CaretResult::at(-1, -1);
        }
        let png = clipboard
            .map(|c| c.image_png(ClipboardMode::Clipboard))
            .unwrap_or_default();
        if png.is_empty() {
            return CaretResult::at(-1, -1);
        }
        let name = format!(
            "Pasted image {}.png",
            self.current_date_time().strftime("%Y%m%d%H%M%S")
        );
        self.insert_attachment(row, from, to, &name, &png)
    }

    // --- The browser's picker -------------------------------------------------------------------

    /// Browser: its file picker for pictures (several at once, [`MAX_ATTACHMENT_BYTES`] per
    /// picture, [`MAX_PICKED_ATTACHMENT_BYTES`] in all), inserted like [`Self::insert_files`] when
    /// they come ([`Self::browser_files_picked`]). False elsewhere (the view uses a file dialog and
    /// [`Self::insert_files`]).
    pub fn pick_image_in_browser(&mut self, row: isize, from: isize, to: isize) -> bool {
        let filters = self.image_name_filters();
        self.pick_in_browser(&filters, row, from, to, false)
    }

    /// Browser: its file picker for any files, linked like [`Self::insert_file_links`] when they
    /// come. False elsewhere.
    pub fn pick_file_links_in_browser(&mut self, row: isize, from: isize, to: isize) -> bool {
        self.pick_in_browser(&[], row, from, to, true)
    }

    fn pick_in_browser(
        &mut self,
        filters: &[String],
        row: isize,
        from: isize,
        to: isize,
        links: bool,
    ) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let Some(host) = self.host.clone() else {
            return false;
        };
        if !host.open_files_in_browser(filters, MAX_ATTACHMENT_BYTES, MAX_PICKED_ATTACHMENT_BYTES) {
            return false;
        }
        let receiver = self.pick_receiver(row, from, to, links);
        if let Some(old) = self.attachments.pending_pick.replace(receiver) {
            self.untrack(old.handle);
        }
        true
    }

    /// The browser's picker answered (an empty list: cancelled): the files go where the pick
    /// asked.
    pub fn browser_files_picked(&mut self, picked: &[PickedFile]) {
        if let Some(receiver) = self.attachments.pending_pick.take() {
            self.receive_picked(&receiver, picked);
        }
    }

    /// What a browser pick of pictures into `row` does with the picked files
    /// ([`Self::receive_picked`]): the block is tracked from now on.
    pub fn picture_receiver(&mut self, row: isize, from: isize, to: isize) -> PickReceiver {
        self.pick_receiver(row, from, to, false)
    }

    /// The same for "/File…": each read file imported (the same file reused) and linked.
    pub fn file_link_receiver(&mut self, row: isize, from: isize, to: isize) -> PickReceiver {
        self.pick_receiver(row, from, to, true)
    }

    fn pick_receiver(&mut self, row: isize, from: isize, to: isize, links: bool) -> PickReceiver {
        // (The block may move or go while the picker is open.)
        PickReceiver {
            handle: self.track_block(row),
            from,
            to,
            links,
        }
    }

    /// The picked files of `receiver`'s pick: they land where its block is now — after the last
    /// block when it is gone; each read one stored (or, for links, imported), each skipped (too
    /// large, over the total), empty or failing one `attachmentFailed` and the others still come;
    /// then one insert of all stored. An empty list (cancelled) inserts nothing.
    pub fn receive_picked(&mut self, receiver: &PickReceiver, picked: &[PickedFile]) {
        let current = self.tracked_row(receiver.handle);
        self.untrack(receiver.handle);
        if picked.is_empty() {
            return; // cancelled
        }
        let mut stored = Vec::new();
        for file in picked {
            let mut name = brulion_util::paths::basename(&file.name).trim().to_owned();
            if name.is_empty() {
                name = "Attachment".to_owned();
            }
            // As store_files(): one too large (or not read: over the pick's total), empty or not
            // stored is refused; the others still come.
            let readable = self.host.is_some() && file.is_read() && !file.data.is_empty();
            let path = match &self.host {
                Some(h) if readable => {
                    if receiver.links {
                        h.import_attachment(&name, &file.data)
                    } else {
                        h.save_attachment(&name, &file.data)
                    }
                }
                _ => String::new(),
            };
            if path.is_empty() {
                self.emit(ControllerEvent::AttachmentFailed(name));
                continue;
            }
            stored.push(path);
        }
        if stored.is_empty() {
            return;
        }
        let (at, end) = if current >= 0 {
            (receiver.from, receiver.to)
        } else {
            (-1, -1)
        };
        if receiver.links {
            self.insert_links(current, at, end, &stored);
        } else {
            self.insert_embeds(current, at, end, &stored, false);
        }
    }
}
