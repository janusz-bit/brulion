//! Incoming shares and desktop "Open with" handling (`src/app/shell/appshare.cpp`, docs/ANDROID.md,
//! docs/WASM.md, docs/WINDOWS.md, docs/NIXOS.md): validates and reads shared files, builds dialog
//! previews, detects opened files that already belong to the open notebook, merges consecutive
//! `--open` shares, saves shares to today's journal or new pages, and safely cleans up temporary
//! share inbox folders.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::Path;

use brulion_notebook::pages::{PathProblemKind, create_page, planned_page};
use brulion_notebook::share::{
    SHARED_FILE_MAX_BYTES, SHARED_FILES_MAX, SharedContent, SharedFile, SharedFileProblem,
    check_shared_file, compose_shared_text, decode_shared_bytes, looks_binary, merge_opened_shares,
    page_for_opened_file, shared_content_from_json, shared_content_from_query,
    shared_content_to_json, shared_file_block, shared_file_error, shared_page_content,
    shared_page_title,
};
use brulion_qt::{clean_path, left};
use brulion_qtjson::{Object, Value, parse};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use brulion_vault::{ChangeSource, Vault};

/// One shared file after validation and reading from disk.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoadedShareFile {
    pub path: String,
    pub name: String,
    pub title: String,
    pub content: String,
    pub size: i64,
    /// Machine error code (`"tooLarge"`, `"notText"`, `"binary"`, `"tooMany"`, `"unreadable"`, or `""`).
    pub error: String,
}

/// One file row inside [`PendingShareView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingShareFileView {
    pub name: String,
    pub title: String,
    pub preview: String,
    pub size: i64,
    /// Translated user-facing error, or `""` if readable.
    pub error: String,
}

/// Share dialog payload (`AppController::pendingShare`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingShareView {
    /// `"files"` or `"text"`.
    pub kind: String,
    pub text: String,
    pub files: Vec<PendingShareFileView>,
    pub readable: usize,
    /// Suggested target: `"page"` (single readable file) or `"journal"`.
    pub target: String,
    pub title: String,
    /// `""` (share) or `"open"` (desktop "Open with").
    pub source: String,
}

/// Choice submitted by the user in the share dialog (`AppController::saveShare`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaveShareChoice {
    /// `"journal"` or `"page"`.
    pub target: String,
    pub title: String,
    pub text: String,
}

/// Result of [`ShareManager::save_share`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveShareResult {
    pub ok: bool,
    pub error: String,
    pub path: String,
    pub count: usize,
    pub skipped: Vec<String>,
}

impl SaveShareResult {
    fn failed(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: error.into(),
            path: String::new(),
            count: 0,
            skipped: Vec::new(),
        }
    }
}

/// Side-effect actions requested by [`ShareManager`] for the shell / [`crate::appcontroller::AppController`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareAction {
    PendingShareChanged,
    ShowWindow,
    RequestUiAction(String),
    Toast { message: String, kind: String },
    OpenToday,
    OpenPage(String),
}

/// File-system operations needed by [`ShareManager`] (default: [`StdShareFs`]).
pub trait ShareFs: std::fmt::Debug {
    fn is_file(&self, path: &str) -> bool;
    fn is_symlink(&self, path: &str) -> bool;
    fn file_size(&self, path: &str) -> Option<i64>;
    fn canonical_path(&self, path: &str) -> String;
    fn read_bounded(&self, path: &str, max_bytes: usize) -> std::io::Result<Vec<u8>>;
    fn remove_dir_all(&self, path: &str) -> std::io::Result<()>;
    /// Detect MIME type of an existing file without an explicit MIME hint (matching
    /// `QMimeDatabase::mimeTypeForFile`: extensionless UTF-8/text files return `"text/plain"`,
    /// binary files return `"application/octet-stream"`).
    fn guess_mime(&self, path: &str) -> String;
}

/// Standard OS file-system implementation of [`ShareFs`].
#[derive(Debug, Default, Clone, Copy)]
pub struct StdShareFs;

impl ShareFs for StdShareFs {
    fn is_file(&self, path: &str) -> bool {
        fs::metadata(path).is_ok_and(|m| m.is_file())
    }

    fn is_symlink(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    }

    fn file_size(&self, path: &str) -> Option<i64> {
        fs::metadata(path)
            .ok()
            .and_then(|m| i64::try_from(m.len()).ok())
    }

    fn canonical_path(&self, path: &str) -> String {
        fs::canonicalize(path)
            .ok()
            .and_then(|p| p.to_str().map(|s| clean_path(&s.replace('\\', "/"))))
            .unwrap_or_default()
    }

    fn read_bounded(&self, path: &str, max_bytes: usize) -> std::io::Result<Vec<u8>> {
        let mut file = fs::File::open(path)?;
        let mut buf = Vec::new();
        file.by_ref().take(max_bytes as u64).read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn remove_dir_all(&self, path: &str) -> std::io::Result<()> {
        fs::remove_dir_all(path)
    }

    fn guess_mime(&self, path: &str) -> String {
        let ext = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match ext.as_str() {
            "md" | "markdown" | "mkd" | "mdown" => return "text/markdown".to_owned(),
            "txt" | "log" | "csv" | "tsv" | "ini" | "cfg" | "conf" | "org" | "rst" => {
                return "text/plain".to_owned();
            }
            "png" => return "image/png".to_owned(),
            "jpg" | "jpeg" => return "image/jpeg".to_owned(),
            "gif" => return "image/gif".to_owned(),
            "pdf" => return "application/pdf".to_owned(),
            "zip" => return "application/zip".to_owned(),
            "bin" | "exe" | "so" | "dll" => return "application/octet-stream".to_owned(),
            _ => {}
        }
        // Sniff the first 4 KiB for extensionless files (e.g. "README", "notatka").
        let Ok(sample) = self.read_bounded(path, 4096) else {
            return String::new();
        };
        if sample.is_empty() {
            return "text/plain".to_owned();
        }
        if sample.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            return "image/png".to_owned();
        }
        if sample.starts_with(b"%PDF-") {
            return "application/pdf".to_owned();
        }
        if looks_binary(&sample) {
            "application/octet-stream".to_owned()
        } else {
            "text/plain".to_owned()
        }
    }
}

/// First lines of a shared file for the dialog preview (up to 12 lines and 600 UTF-16 code units).
pub fn preview_of(content: &str) -> String {
    const MAX_LINES: usize = 12;
    const MAX_CHARS: usize = 600;
    let mut end: Option<usize> = None;
    let mut search_from = 0usize;
    for _ in 0..MAX_LINES {
        if let Some(rel) = content[search_from..].find('\n') {
            let pos = search_from + rel;
            end = Some(pos);
            search_from = pos + 1;
        } else {
            end = None;
            break;
        }
    }
    let more = end.is_some();
    let slice = match end {
        Some(pos) => &content[..pos],
        None => content,
    };
    let preview = slice.replace('\r', "");
    let preview = preview.trim();
    if utf16_len(preview) > MAX_CHARS {
        return format!("{}…", left(preview, MAX_CHARS));
    }
    if more {
        format!("{preview}\n…")
    } else {
        preview.to_owned()
    }
}

fn is_absolute_path(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with('/')
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'/' || b[2] == b'\\'))
}

/// Remove the platform's local copies of a share only when `raw_dir` is an absolute clean path
/// strictly inside `inbox + "/"`. Never removes anything outside the inbox.
pub fn remove_share_copies(fs: &dyn ShareFs, raw_dir: &str, inbox: &str) -> bool {
    if raw_dir.is_empty() || !is_absolute_path(raw_dir) {
        return false;
    }
    let dir = clean_path(&raw_dir.replace('\\', "/"));
    let prefix = format!("{inbox}/");
    if !dir.starts_with(&prefix) {
        return false;
    }
    if let Err(e) = fs.remove_dir_all(&dir) {
        log::warn!("Could not remove the shared files' copies in {dir}: {e}");
        return false;
    }
    true
}

/// Return the relative vault page path if `file` (absolute, clean) is already a page of `vault`.
pub fn notebook_page_of(fs: &dyn ShareFs, file: &str, vault: &mut Vault) -> String {
    if !fs.is_file(file) || fs.is_symlink(file) {
        return String::new();
    }
    let ignore_case = cfg!(windows);
    let root = vault.root_path().to_owned();
    let canonical_root = fs.canonical_path(&root);
    let canonical = fs.canonical_path(file);
    let given = clean_path(&file.replace('\\', "/"));
    let tries = [
        (canonical.as_str(), canonical_root.as_str()),
        (given.as_str(), root.as_str()),
        (given.as_str(), canonical_root.as_str()),
    ];
    let mut pages: Vec<String> = Vec::new();
    for (path, folder) in tries {
        if path.is_empty() || folder.is_empty() {
            continue;
        }
        let page = page_for_opened_file(path, folder, ignore_case);
        if !page.is_empty() && !pages.contains(&page) {
            pages.push(page);
        }
    }
    for page in &pages {
        let spelled = vault.existing_case(page);
        if let Some(known) = vault.stat(&spelled)
            && !known.is_dir
        {
            return known.path;
        }
    }
    for page in pages {
        if vault.reaches(&page) {
            return page;
        }
    }
    String::new()
}

/// Workspace context passed to [`ShareManager::apply_pending_share`] and [`ShareManager::save_share`].
pub trait ShareWorkspace {
    /// App status (`"boot"`, `"loading"`, `"ready"`, `"welcome"`, `"error"`).
    fn status(&self) -> &str;
    fn is_open(&self) -> bool;
    fn in_docs_vault(&self) -> bool;
    fn last_user_vault(&self) -> String;
    /// Try opening a recently used notebook (returns `true` if opening started).
    fn open_recent_vault(&mut self, path: &str) -> bool;
    fn append_journal_blocks(&mut self, markdown: &str) -> String;
    fn capture_to_journal(&mut self, text: &str) -> String;
    fn vault_mut(&mut self) -> Option<&mut Vault>;
}

/// Stateful controller for incoming shares and desktop "Open with" requests.
#[derive(Debug)]
pub struct ShareManager {
    data_dir: String,
    share: Option<SharedContent>,
    files: Vec<LoadedShareFile>,
    actions: Vec<ShareAction>,
}

impl ShareManager {
    pub fn new(data_dir: impl Into<String>) -> Self {
        Self {
            data_dir: data_dir.into(),
            share: None,
            files: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn set_data_dir(&mut self, data_dir: impl Into<String>) {
        self.data_dir = data_dir.into();
    }

    pub fn share_inbox_path(&self) -> String {
        clean_path(&format!("{}/share-in", self.data_dir.replace('\\', "/")))
    }

    pub fn has_pending_share(&self) -> bool {
        self.share.is_some()
    }

    pub fn take_actions(&mut self) -> Vec<ShareAction> {
        std::mem::take(&mut self.actions)
    }

    pub fn receive_share_json(
        &mut self,
        fs: &dyn ShareFs,
        ws: &mut dyn ShareWorkspace,
        json: &[u8],
    ) {
        let obj = match parse(json) {
            Ok(Value::Object(o)) => o,
            Ok(_) => {
                log::warn!("The shared content is no JSON object");
                Object::new()
            }
            Err(e) => {
                log::warn!("The shared content is no JSON object: {}", e.error_string());
                Object::new()
            }
        };
        self.receive_share(fs, ws, &obj);
    }

    pub fn receive_share_query(
        &mut self,
        fs: &dyn ShareFs,
        ws: &mut dyn ShareWorkspace,
        query: &str,
    ) {
        let obj = shared_content_to_json(&shared_content_from_query(query));
        self.receive_share(fs, ws, &obj);
    }

    pub fn receive_share(&mut self, fs: &dyn ShareFs, ws: &mut dyn ShareWorkspace, map: &Object) {
        let mut share = shared_content_from_json(map);
        if share.is_empty() {
            log::info!("Ignoring an empty share");
            remove_share_copies(fs, &share.dir, &self.share_inbox_path());
            self.actions.push(ShareAction::Toast {
                message: tr!("brulion::shell::AppController", "Nothing to save."),
                kind: "info".to_owned(),
            });
            return;
        }

        let mut known: Vec<LoadedShareFile> = Vec::new();
        let mut reopened: HashSet<String> = HashSet::new();
        if self.share.as_ref().is_some_and(|s| s.source == "open") && share.source == "open" {
            for file in &share.files {
                if !file.path.is_empty() {
                    reopened.insert(file.path.clone());
                }
            }
            if let Some(waiting) = self.share.take() {
                share = merge_opened_shares(&waiting, &share);
            }
            known = std::mem::take(&mut self.files);
        } else if self.share.is_some() {
            self.clear_share(fs);
        }

        let fallback_title = tr!("brulion::shell::AppController", "Shared note");
        let mut loaded = Vec::with_capacity(share.files.len());
        for shared in &share.files {
            if !shared.path.is_empty()
                && shared.error.is_empty()
                && !reopened.contains(&shared.path)
                && let Some(prev) = known.iter().find(|k| k.path == shared.path)
            {
                loaded.push(prev.clone());
                continue;
            }
            let mut file = LoadedShareFile {
                path: shared.path.clone(),
                name: if shared.name.is_empty() {
                    Path::new(&shared.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    shared.name.clone()
                },
                title: String::new(),
                content: String::new(),
                size: shared.size,
                error: shared.error.clone(),
            };
            if file.error.is_empty() {
                let is_file = fs.is_file(&shared.path);
                let mut mime = shared.mime.clone();
                if is_file {
                    if let Some(sz) = fs.file_size(&shared.path) {
                        file.size = sz;
                    }
                    if mime.is_empty() {
                        mime = fs.guess_mime(&shared.path);
                    }
                }
                let problem = check_shared_file(&file.name, &mime, file.size);
                if problem == SharedFileProblem::None && !is_file {
                    file.error = "unreadable".to_owned();
                } else {
                    file.error = shared_file_error(problem).to_owned();
                }
            }
            if file.error.is_empty() {
                let limit = (SHARED_FILE_MAX_BYTES + 1) as usize;
                match fs.read_bounded(&shared.path, limit) {
                    Err(_) => {
                        file.error = "unreadable".to_owned();
                    }
                    Ok(bytes) => {
                        if (bytes.len() as i64) > SHARED_FILE_MAX_BYTES {
                            file.error = shared_file_error(SharedFileProblem::TooLarge).to_owned();
                        } else if looks_binary(&bytes) {
                            file.error = shared_file_error(SharedFileProblem::Binary).to_owned();
                        } else {
                            file.content = decode_shared_bytes(&bytes);
                        }
                    }
                }
            }
            file.title = shared_page_title(&file.name, &file.content, &fallback_title);
            loaded.push(file);
        }

        self.share = Some(share);
        self.files = loaded;
        self.actions.push(ShareAction::PendingShareChanged);
        self.actions.push(ShareAction::ShowWindow);
        self.apply_pending_share(fs, ws);
    }

    pub fn apply_pending_share(&mut self, fs: &dyn ShareFs, ws: &mut dyn ShareWorkspace) {
        if self.share.is_none() || matches!(ws.status(), "boot" | "loading") {
            return;
        }
        if !ws.is_open() || ws.status() != "ready" {
            self.actions.push(ShareAction::Toast {
                message: tr!(
                    "brulion::shell::AppController",
                    "Open or create a notebook first to save what you shared."
                ),
                kind: "warning".to_owned(),
            });
            return;
        }
        if ws.in_docs_vault() {
            let back = ws.last_user_vault();
            if !back.is_empty() && ws.open_recent_vault(&back) {
                return;
            }
            self.actions.push(ShareAction::Toast {
                message: tr!(
                    "brulion::shell::AppController",
                    "Open or create a notebook first to save what you shared."
                ),
                kind: "warning".to_owned(),
            });
            return;
        }
        if self.share.as_ref().is_some_and(|s| s.source == "open")
            && let Some(vault) = ws.vault_mut()
        {
            let mut first = String::new();
            let mut kept_shared: Vec<SharedFile> = Vec::new();
            let mut kept_files: Vec<LoadedShareFile> = Vec::new();
            let shared_files = self
                .share
                .as_ref()
                .map(|s| s.files.clone())
                .unwrap_or_default();
            for (i, file) in self.files.iter().enumerate() {
                let page = if file.path.is_empty() {
                    String::new()
                } else {
                    notebook_page_of(fs, &file.path, vault)
                };
                if !page.is_empty() {
                    if first.is_empty() {
                        first = page;
                    }
                    continue;
                }
                kept_files.push(file.clone());
                if let Some(orig) = shared_files.get(i) {
                    kept_shared.push(orig.clone());
                }
            }
            if !first.is_empty() {
                log::info!("An opened file is a page of the notebook: opening it");
                self.files = kept_files;
                if let Some(share) = self.share.as_mut() {
                    share.files = kept_shared;
                }
                if self.files.is_empty() {
                    self.share = None;
                }
                self.actions.push(ShareAction::PendingShareChanged);
                self.actions.push(ShareAction::OpenPage(first));
                if self.share.is_none() {
                    return;
                }
            }
        }
        self.actions
            .push(ShareAction::RequestUiAction("share".to_owned()));
    }

    pub fn share_saves_files(&self) -> bool {
        let Some(share) = &self.share else {
            return false;
        };
        if self.files.is_empty() {
            return false;
        }
        self.files.iter().any(|f| f.error.is_empty())
            || compose_shared_text(&share.subject, &share.text, &share.url)
                .trim()
                .is_empty()
    }

    pub fn pending_share(&self) -> Option<PendingShareView> {
        let share = self.share.as_ref()?;
        let mut files = Vec::with_capacity(self.files.len());
        let mut readable = 0usize;
        let mut title = String::new();
        for file in &self.files {
            let problem = if file.error == "tooLarge" {
                tr!(
                    "brulion::shell::AppController",
                    "Too large to save (over %1 MB)",
                    SHARED_FILE_MAX_BYTES / (1024 * 1024)
                )
            } else if file.error == "notText" || file.error == "binary" {
                tr!("brulion::shell::AppController", "Not a text file")
            } else if file.error == "tooMany" {
                tr!(
                    "brulion::shell::AppController",
                    "Too many files at once (at most %1)",
                    SHARED_FILES_MAX
                )
            } else if !file.error.is_empty() {
                tr!("brulion::shell::AppController", "Could not be read")
            } else {
                String::new()
            };
            if problem.is_empty() {
                readable += 1;
                if title.is_empty() {
                    title = file.title.clone();
                }
            }
            files.push(PendingShareFileView {
                name: if file.name.is_empty() {
                    tr!("brulion::shell::AppController", "(no name)")
                } else {
                    file.name.clone()
                },
                title: file.title.clone(),
                preview: if problem.is_empty() {
                    preview_of(&file.content)
                } else {
                    String::new()
                },
                size: file.size,
                error: problem,
            });
        }
        let has_files = self.share_saves_files();
        let text = compose_shared_text(&share.subject, &share.text, &share.url);
        if !has_files {
            let source = if share.subject.trim().is_empty() {
                share.text.as_str()
            } else {
                share.subject.as_str()
            };
            let fallback = tr!("brulion::shell::AppController", "Shared note");
            title = shared_page_title("", source, &fallback);
        }
        Some(PendingShareView {
            kind: if has_files { "files" } else { "text" }.to_owned(),
            text: if has_files { String::new() } else { text },
            files,
            readable,
            target: if has_files && readable == 1 {
                "page"
            } else {
                "journal"
            }
            .to_owned(),
            title,
            source: share.source.clone(),
        })
    }

    pub fn save_share(
        &mut self,
        fs: &dyn ShareFs,
        ws: &mut dyn ShareWorkspace,
        choice: &SaveShareChoice,
    ) -> SaveShareResult {
        if self.share.is_none() {
            return SaveShareResult::failed(tr!(
                "brulion::shell::AppController",
                "Nothing to save."
            ));
        }
        if ws.status() != "ready" || !ws.is_open() || ws.in_docs_vault() {
            return SaveShareResult::failed(tr!(
                "brulion::shell::AppController",
                "Open or create a notebook first to save what you shared."
            ));
        }
        let files: Vec<LoadedShareFile> = self
            .files
            .iter()
            .filter(|f| f.error.is_empty())
            .cloned()
            .collect();
        let has_files = self.share_saves_files();
        if has_files && files.is_empty() {
            return SaveShareResult::failed(tr!(
                "brulion::shell::AppController",
                "None of the shared files can be saved."
            ));
        }
        let target = choice.target.as_str();
        let chosen_title = choice.title.trim();
        let text = choice.text.as_str();

        if target == "journal" {
            let (path, count) = if has_files {
                let mut blocks = Vec::with_capacity(files.len());
                for file in &files {
                    let title = if files.len() == 1 && !chosen_title.is_empty() {
                        chosen_title
                    } else {
                        file.title.as_str()
                    };
                    blocks.push(shared_file_block(title, &file.content));
                }
                let joined = blocks.join("\n");
                (ws.append_journal_blocks(&joined), blocks.len())
            } else {
                if text.trim().is_empty() {
                    return SaveShareResult::failed(tr!(
                        "brulion::shell::AppController",
                        "Nothing to save."
                    ));
                }
                (ws.capture_to_journal(text), 1)
            };
            if path.is_empty() {
                return SaveShareResult::failed(tr!(
                    "brulion::shell::AppController",
                    "Could not save to today's journal."
                ));
            }
            self.clear_share(fs);
            self.actions.push(ShareAction::OpenToday);
            self.actions.push(ShareAction::Toast {
                message: tr!("brulion::shell::AppController", "Saved in today's journal"),
                kind: "success".to_owned(),
            });
            return SaveShareResult {
                ok: true,
                error: String::new(),
                path,
                count,
                skipped: Vec::new(),
            };
        }

        if target != "page" {
            return SaveShareResult::failed(tr!(
                "brulion::shell::AppController",
                "Nothing to save."
            ));
        }

        let mut pages: Vec<(String, String)> = Vec::new();
        if has_files {
            for file in &files {
                let title = if files.len() == 1 && !chosen_title.is_empty() {
                    chosen_title.to_owned()
                } else {
                    file.title.clone()
                };
                pages.push((title, shared_page_content(&file.content)));
            }
        } else {
            if text.trim().is_empty() {
                return SaveShareResult::failed(tr!(
                    "brulion::shell::AppController",
                    "Nothing to save."
                ));
            }
            let title = if chosen_title.is_empty() {
                self.pending_share().map(|p| p.title).unwrap_or_default()
            } else {
                chosen_title.to_owned()
            };
            pages.push((title, shared_page_content(text)));
        }

        let Some(vault) = ws.vault_mut() else {
            return SaveShareResult::failed(tr!(
                "brulion::shell::AppController",
                "Open or create a notebook first to save what you shared."
            ));
        };
        if pages.len() == 1 {
            let planned = planned_page(vault, &pages[0].0, None);
            if planned.existing {
                return SaveShareResult::failed(tr!(
                    "brulion::shell::AppController",
                    "A page with this name already exists: %1",
                    paths::page_title(&planned.path)
                ));
            }
        }
        let mut created: Vec<String> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        for (title, content) in &pages {
            let made = create_page(vault, title, None, None, content, ChangeSource::User);
            if made.existing {
                skipped.push(title.clone());
            } else if made.path.is_empty() {
                if created.is_empty() {
                    let msg = if made.problem.kind == PathProblemKind::Failed {
                        tr!(
                            "brulion::shell::AppController",
                            "Could not create the page: %1",
                            made.problem.detail
                        )
                    } else {
                        tr!("brulion::shell::AppController", "Nothing to save.")
                    };
                    return SaveShareResult::failed(msg);
                }
                skipped.push(title.clone());
            } else {
                created.push(made.path);
            }
        }
        if created.is_empty() {
            return SaveShareResult::failed(tr!(
                "brulion::shell::AppController",
                "A page with this name already exists: %1",
                skipped.join(", ")
            ));
        }

        let first = created[0].clone();
        let count = created.len();
        self.clear_share(fs);
        self.actions.push(ShareAction::OpenPage(first.clone()));
        if !skipped.is_empty() {
            let msg = tr!(
                "brulion::shell::AppController",
                "Saved %n page(s); not saved, a page with this name exists: %1",
                skipped.join(", ")
            )
            .replace("%n", &count.to_string());
            self.actions.push(ShareAction::Toast {
                message: msg,
                kind: "warning".to_owned(),
            });
        } else {
            let msg = tr!("brulion::shell::AppController", "Saved %n page(s)")
                .replace("%n", &count.to_string());
            self.actions.push(ShareAction::Toast {
                message: msg,
                kind: "success".to_owned(),
            });
        }
        SaveShareResult {
            ok: true,
            error: String::new(),
            path: first,
            count,
            skipped,
        }
    }

    /// Context exposed to extensions inside the share dialog (`AppController::sharedForExtensions`).
    pub fn shared_for_extensions(&self, edited_text: &str) -> Object {
        let Some(shown) = self.pending_share() else {
            return Object::new();
        };
        let mut files = Vec::new();
        let mut texts = Vec::new();
        for file in &self.files {
            if !file.error.is_empty() {
                continue;
            }
            let mut entry = Object::new();
            entry.insert("name", file.name.clone());
            entry.insert("title", file.title.clone());
            entry.insert("text", file.content.clone());
            files.push(Value::Object(entry));
            texts.push(file.content.clone());
        }
        let has_files = self.share_saves_files();
        let mut out = Object::new();
        out.insert("incoming", true);
        out.insert("title", shown.title);
        out.insert(
            "text",
            if has_files {
                texts.join("\n\n")
            } else {
                edited_text.to_owned()
            },
        );
        out.insert("files", Value::Array(files));
        out
    }

    pub fn dismiss_share(&mut self, fs: &dyn ShareFs) {
        self.clear_share(fs);
    }

    pub fn clear_share(&mut self, fs: &dyn ShareFs) {
        let Some(share) = self.share.take() else {
            return;
        };
        remove_share_copies(fs, &share.dir, &self.share_inbox_path());
        self.files.clear();
        self.actions.push(ShareAction::PendingShareChanged);
    }
}
