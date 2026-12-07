//! `WorkspaceCamera` (`src/app/shell/workspacecamera.{h,cpp}`): photos and document scan pages
//! captured through the device's camera app.

use std::collections::HashSet;
use std::fmt;

use brulion_app_editor::host::WriteResult;
use brulion_dates::iso_date;
use brulion_notebook::{append_block, block_from_text};
use brulion_tr::tr;
use brulion_util::paths;

use crate::Workspace;

/// Purpose prefix for a photo attached to a note (`platform::PagePhotoPrefix`).
pub const PAGE_PHOTO_PREFIX: &str = "page:";
/// Purpose prefix for a scan page (`platform::ScanPhotoPrefix`).
pub const SCAN_PHOTO_PREFIX: &str = "scan:";

/// Whether `purpose` belongs to the editor (`page:` or `scan:`), as opposed to AI chat drafts.
pub fn is_editor_photo(purpose: &str) -> bool {
    purpose.starts_with(PAGE_PHOTO_PREFIX) || purpose.starts_with(SCAN_PHOTO_PREFIX)
}

/// The note path named by an editor camera purpose ("" for another purpose).
pub fn note_of(purpose: &str) -> String {
    if let Some(rest) = purpose.strip_prefix(PAGE_PHOTO_PREFIX) {
        return rest.to_owned();
    }
    if let Some(rest) = purpose.strip_prefix(SCAN_PHOTO_PREFIX) {
        return match rest.find(':') {
            Some(colon) => rest[colon + 1..].to_owned(),
            None => rest.to_owned(),
        };
    }
    String::new()
}

/// A photo taken by the camera app (`platform::CapturedPhoto`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CapturedPhoto {
    /// Local path of the JPEG in the app's cache.
    pub file: String,
    /// `Vault::id()` that asked for it (empty = any notebook).
    pub notebook: String,
    /// Caller-defined purpose (`page:<note>`, `scan:<scan>:<note>`, or a chat draft path).
    pub purpose: String,
}

/// Platform camera abstraction (`platform::PhotoCamera`).
pub trait PhotoCamera: fmt::Debug {
    /// Ask the camera app for a photo for `purpose` in `notebook`.
    fn take(&mut self, notebook: &str, purpose: &str) -> bool;

    /// Take pending photos for `notebook` (or empty notebook) whose purpose satisfies `wanted`.
    /// Photos not matching `wanted` stay queued for other takers (e.g. AI chat).
    fn take_photos_where(
        &mut self,
        notebook: &str,
        wanted: &dyn Fn(&str) -> bool,
    ) -> Vec<CapturedPhoto>;
}

/// Abstraction over `ScanSession`'s on-disk scan folders for [`WorkspaceCamera`].
pub trait ScanSessionStore: fmt::Debug {
    /// Folder path of scan `scan` (`ScanSession::folderOf`), or `None` if invalid.
    fn folder_of(&self, scan: &str) -> Option<String>;

    /// Scan ids waiting for `page`, newest first (`ScanSession::waitingFor`).
    fn waiting_for(&self, page: &str) -> Vec<String>;

    /// Existing `photo.*` file names inside `folder`.
    fn list_photo_files(&self, folder: &str) -> Vec<String>;

    fn is_dir(&self, path: &str) -> bool;
    fn is_file(&self, path: &str) -> bool;
    fn remove_file(&self, path: &str) -> bool;

    /// Move `from` to `to`, falling back to copy + remove.
    fn rename_or_copy_file(&self, from: &str, to: &str) -> bool;
}

/// Default no-op scan store (no scans exist).
#[derive(Debug, Default, Clone, Copy)]
pub struct NullScanStore;

impl ScanSessionStore for NullScanStore {
    fn folder_of(&self, _scan: &str) -> Option<String> {
        None
    }
    fn waiting_for(&self, _page: &str) -> Vec<String> {
        Vec::new()
    }
    fn list_photo_files(&self, _folder: &str) -> Vec<String> {
        Vec::new()
    }
    fn is_dir(&self, _path: &str) -> bool {
        false
    }
    fn is_file(&self, _path: &str) -> bool {
        false
    }
    fn remove_file(&self, _path: &str) -> bool {
        false
    }
    fn rename_or_copy_file(&self, _from: &str, _to: &str) -> bool {
        false
    }
}

/// Events emitted by [`WorkspaceCamera`] (replacing Qt signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraEvent {
    PhotoTaken { page: String, file: String },
    ScanPhotoTaken { scan: String, file: String },
    ScanWaiting { scan: String, page: String },
    Stored { page: String, path: String },
    CaptureFailed { page: String, why: String },
}

/// Optional synchronous handler invoked when an in-process photo arrives for an active editor
/// (mirrors a connected `PageController` slot that consumes and deletes the cache file before
/// `WorkspaceCamera` falls back to `store_at_end`).
pub type PhotoTakenHandler = Box<dyn FnMut(&mut Workspace, &str, &str)>;

/// Coordinator for editor camera photos and scan pages (`Workspace.camera`).
pub struct WorkspaceCamera {
    asked: HashSet<String>,
    events: Vec<CameraEvent>,
    on_photo_taken: Option<PhotoTakenHandler>,
}

impl Default for WorkspaceCamera {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for WorkspaceCamera {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceCamera")
            .field("asked", &self.asked)
            .field("events", &self.events.len())
            .finish()
    }
}

impl WorkspaceCamera {
    pub fn new() -> Self {
        Self {
            asked: HashSet::new(),
            events: Vec::new(),
            on_photo_taken: None,
        }
    }

    /// Install an optional synchronous handler for `PhotoTaken` (e.g. an open `PageController`
    /// inserting at its caret and deleting the temporary cache file).
    pub fn set_photo_taken_handler(&mut self, handler: Option<PhotoTakenHandler>) {
        self.on_photo_taken = handler;
    }

    pub fn take_events(&mut self) -> Vec<CameraEvent> {
        std::mem::take(&mut self.events)
    }

    /// Whether a camera is present.
    pub fn available(&self, camera: Option<&dyn PhotoCamera>) -> bool {
        camera.is_some()
    }

    /// Ask the camera for a photo for the note `page`.
    pub fn take_photo(
        &mut self,
        workspace: &Workspace,
        camera: Option<&mut dyn PhotoCamera>,
        page: &str,
    ) -> bool {
        self.ask(workspace, camera, &format!("{PAGE_PHOTO_PREFIX}{page}"))
    }

    /// Ask the camera for the next page of scan `scan` for note `page`.
    pub fn take_scan_page(
        &mut self,
        workspace: &Workspace,
        camera: Option<&mut dyn PhotoCamera>,
        scans: &dyn ScanSessionStore,
        scan: &str,
        page: &str,
    ) -> bool {
        if scan.is_empty() || scan.contains(':') {
            return false;
        }
        let Some(folder) = scans.folder_of(scan) else {
            return false;
        };
        if folder.is_empty() {
            return false;
        }
        self.ask(
            workspace,
            camera,
            &format!("{SCAN_PHOTO_PREFIX}{scan}:{page}"),
        )
    }

    /// The newest scan of `page` whose photo waits to be cropped ("" when none).
    pub fn waiting_scan(&self, scans: &dyn ScanSessionStore, page: &str) -> String {
        scans
            .waiting_for(page)
            .into_iter()
            .next()
            .unwrap_or_default()
    }

    /// Deliver any pending editor photos waiting in `camera` once the notebook is ready.
    pub fn take_captured_photos(
        &mut self,
        workspace: &mut Workspace,
        camera: Option<&mut dyn PhotoCamera>,
        scans: &dyn ScanSessionStore,
    ) {
        if !workspace.ready() {
            return;
        }
        let vault_id = workspace.vault_id();
        if vault_id.is_empty() {
            return;
        }
        let Some(camera) = camera else {
            return;
        };
        let photos = camera.take_photos_where(&vault_id, &is_editor_photo);
        for photo in photos {
            self.place_photo(workspace, scans, &photo);
        }
    }

    /// Handle a failure signal from the camera.
    pub fn on_camera_failed(&mut self, purpose: &str, why: &str) {
        if !is_editor_photo(purpose) {
            return;
        }
        self.asked.remove(purpose);
        self.events.push(CameraEvent::CaptureFailed {
            page: note_of(purpose),
            why: why.to_owned(),
        });
    }

    /// Store `file` in the notebook's attachments and embed it as a new block at the end of `page`
    /// (or today's journal if `page` is empty/missing/not Markdown), then remove `file`.
    pub fn store_at_end(
        &mut self,
        workspace: &mut Workspace,
        scans: &dyn ScanSessionStore,
        page: &str,
        file: &str,
    ) -> String {
        let path = if workspace.is_open() {
            workspace.import_attachment_local_file(file, u64::MAX)
        } else {
            String::new()
        };
        if path.is_empty() {
            self.events.push(CameraEvent::CaptureFailed {
                page: page.to_owned(),
                why: tr!(
                    "brulion::shell::WorkspaceCamera",
                    "The photo could not be stored in the notebook."
                ),
            });
            return String::new();
        }
        scans.remove_file(file);
        let embed_for = |ws: &Workspace, note: &str| {
            let target = ws.link_target(&path, note);
            let shown = if target.is_empty() {
                paths::basename(&path).to_owned()
            } else {
                target
            };
            format!("![[{shown}]]")
        };
        if !page.is_empty()
            && paths::is_markdown(page)
            && workspace.exists(page)
            && let Some(content) = workspace.read_vault_text(page)
        {
            let block = block_from_text(&embed_for(workspace, page));
            let updated = append_block(&content, &block);
            if workspace.write_if_unchanged(page, &updated, &content) == WriteResult::Written {
                self.events.push(CameraEvent::Stored {
                    page: page.to_owned(),
                    path: path.clone(),
                });
                return path;
            }
        }
        let today = iso_date(workspace.now().date());
        let journal = workspace.journal_path(&today);
        let embed = embed_for(workspace, &journal);
        let written = workspace.capture_to_journal(&embed);
        self.events.push(CameraEvent::Stored {
            page: written,
            path: path.clone(),
        });
        path
    }

    fn ask(
        &mut self,
        workspace: &Workspace,
        camera: Option<&mut dyn PhotoCamera>,
        purpose: &str,
    ) -> bool {
        if !workspace.ready() {
            return false;
        }
        let vault_id = workspace.vault_id();
        if vault_id.is_empty() {
            return false;
        }
        let Some(camera) = camera else {
            return false;
        };
        let asked = camera.take(&vault_id, purpose);
        if asked {
            self.asked.insert(purpose.to_owned());
        }
        asked
    }

    fn place_photo(
        &mut self,
        workspace: &mut Workspace,
        scans: &dyn ScanSessionStore,
        photo: &CapturedPhoto,
    ) {
        if !scans.is_file(&photo.file) {
            self.asked.remove(&photo.purpose);
            self.events.push(CameraEvent::CaptureFailed {
                page: note_of(&photo.purpose),
                why: tr!(
                    "brulion::shell::WorkspaceCamera",
                    "The photo could not be stored in the notebook."
                ),
            });
            return;
        }
        if photo.purpose.starts_with(SCAN_PHOTO_PREFIX) {
            self.place_scan_page(scans, photo);
            return;
        }
        let page = note_of(&photo.purpose);
        if self.asked.remove(&photo.purpose) {
            self.events.push(CameraEvent::PhotoTaken {
                page: page.clone(),
                file: photo.file.clone(),
            });
            if let Some(handler) = self.on_photo_taken.as_mut() {
                handler(workspace, &page, &photo.file);
            }
        }
        if scans.is_file(&photo.file) {
            self.store_at_end(workspace, scans, &page, &photo.file);
        }
    }

    fn place_scan_page(&mut self, scans: &dyn ScanSessionStore, photo: &CapturedPhoto) {
        let asked = self.asked.remove(&photo.purpose);
        let rest = photo
            .purpose
            .strip_prefix(SCAN_PHOTO_PREFIX)
            .unwrap_or(&photo.purpose);
        let scan = rest.split(':').next().unwrap_or("");
        let folder = scans.folder_of(scan).unwrap_or_default();
        if folder.is_empty() || !scans.is_dir(&folder) {
            scans.remove_file(&photo.file);
            return;
        }
        for name in scans.list_photo_files(&folder) {
            scans.remove_file(&format!("{folder}/{name}"));
        }
        let kept = format!("{folder}/photo.jpg");
        if !scans.rename_or_copy_file(&photo.file, &kept) {
            self.events.push(CameraEvent::CaptureFailed {
                page: note_of(&photo.purpose),
                why: tr!(
                    "brulion::shell::WorkspaceCamera",
                    "The photo could not be stored in the notebook."
                ),
            });
            return;
        }
        if asked {
            self.events.push(CameraEvent::ScanPhotoTaken {
                scan: scan.to_owned(),
                file: kept,
            });
        } else {
            self.events.push(CameraEvent::ScanWaiting {
                scan: scan.to_owned(),
                page: note_of(&photo.purpose),
            });
        }
    }
}
