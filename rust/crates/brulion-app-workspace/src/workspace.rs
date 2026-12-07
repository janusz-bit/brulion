//! Core UI-free Workspace coordinator (`src/app/shell/workspace.{h,cpp}`): opens a vault, builds
//! and maintains its incremental index and index cache, handles reads/writes/attachments/drawings/
//! config/favorites/recents/fold state/routes/journals/periodic notes/capture, and implements
//! [`EditorHost`] via [`SharedWorkspace`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{Cursor, Read};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use brulion_app_content::util::human_size;
use brulion_app_editor::host::{
    AsyncWrite, BlockSuggestion, EditorHost, EmbeddableView, HostEvent, IndexChanges,
    MacroSuggestion, PageSuggestion, PdfThumbnail, PropertyKeyInfo, PropertyValueCount,
    TagSuggestion, TaskPlace as EditorTaskPlace, TemplateInfo, ValueMap, WebPicture, WriteResult,
};
use brulion_app_editor::inputrules::InputRule;
use brulion_attachments::{
    DocumentFormat, DocumentLimits, DocumentStatus, document_format_of, extract_document_text,
};
use brulion_canvas::canvas::empty_canvas_text;
use brulion_dates::{Now, UiLocale, format_human, iso_date, parse_iso_date, ui_locale_or};
use brulion_drawing::drawingfile::{looks_like_drawing_file, read_drawing_file};
use brulion_drawing::excalidraw::HEAD_BYTES;
use brulion_drawing::excalidrawmd::{
    EXCALIDRAW_PLUGIN_KEY, EmbeddedFile, embedded_files, looks_like_excalidraw_markdown,
};
use brulion_drawing::svgwrite::picture_rect;
use brulion_encryption::meld::read_note_file;
use brulion_extensions::appapi::tag_style_key;
use brulion_index::query::{QueryView, parse_query};
use brulion_index::vaultindex::PreparedNote;
use brulion_index::{Links, VaultIndex, reads_text};
use brulion_markdown::edit::ensure_block_id_with;
use brulion_markdown::encrypted::is_encrypted_note_path;
use brulion_markdown::inlines::LinkPartTargetKind;
use brulion_markdown::journal::{journal_date_from_path, journal_path_for_date};
use brulion_markdown::notemode::parse_note_mode;
use brulion_markdown::pagelook::{PageIcon, PageIconKind, page_look};
use brulion_markdown::tasks::tasks_ignored;
use brulion_markdown::{LinkPartTarget, MacroSpan, MacroView, TagStyle, TaskDependencyView, Value};
use brulion_notebook::capture::{CaptureKind, build_capture_line, capture_kind_name};
use brulion_notebook::dialect_config;
use brulion_notebook::follow::index_file;
use brulion_notebook::indexcachekeeper::{IndexCacheKeeper, KeeperPolicy};
use brulion_notebook::indexloader::{IndexLoader, LoaderOptions, LoaderStep};
use brulion_notebook::journals::{append_block, block_from_text, ensure_journal, journal_file_for};
use brulion_notebook::pages::{create_page, delete_path, new_page_path};
use brulion_notebook::periodicnotes::periodic_file_for;
use brulion_notebook::pool::WorkerPool;
use brulion_notebook::tasktools::{
    dependency_candidates, first_task_with_id, running_clock_places, task_relations,
};
use brulion_periodic::{
    Period, date_from_path, is_usable_format, iso_week, parse_period_name, parse_period_phrase,
    period_end, period_label, period_name, period_start, periodic_note_from_path, template_path,
};
use brulion_qt::{base64, simplified};
use brulion_qtjson::Value as JsonValue;
use brulion_qurl::{Url, encode_query_value};
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_uilayout::block_of;
use brulion_util::paths;
use brulion_util::pictureheader::read_picture_header;
use brulion_util::unicode::nfc;
use brulion_vault::config::{apply_flashcards_config, is_usable_journal_format, same_vault_config};
use brulion_vault::fs::{SystemClock, VaultClock, VaultFs, local_time};
use brulion_vault::settingsnote::{migrated_note, note_name, note_names};
use brulion_vault::types::{ChangeSource, ChangeType, FileStat, VaultChange};
use brulion_vault::{AsyncTextWrite, StdFs, Vault, VaultEvent, WriteOutcome};
use brulion_webpicture::{CacheFs, FetchEvent, PictureHttp};
use jiff::civil::{DateTime, Time, Weekday};
use jiff::tz::TimeZone;

use crate::folders::{ImpactCache, PendingImpact};
use crate::host::{
    AiImage, ApplicationState, NullPlatform, WorkspaceEvent, WorkspacePlatform, WorkspaceSubsystems,
};
use crate::pictures::{
    MemoryCacheFs, NullPictureHttp, WebPicturesManager, file_url_from_local_path,
    picture_mime_for_format, prepare_ai_picture,
};
use crate::query::{ListCaches, qtjson_object_to_value_map};

/// Maximum attachment size opened in browser / imported (`Workspace::MaxAttachmentBytes`, 50 MiB).
pub const MAX_ATTACHMENT_BYTES: u64 = 50 * 1024 * 1024;
/// Maximum recent pages tracked in the sidebar (`MaxRecentPages`).
pub const MAX_RECENT_PAGES: usize = 10;
/// Slice budget in ms for one background indexing tick.
pub const INDEX_SLICE_MS: i64 = 12;
/// Delay in ms before coalescing background-load revision notifications.
pub const LOAD_NOTIFY_MS: u64 = 250;

const KEY_FAVORITES: &str = "favorites";
const KEY_RECENT_PAGES: &str = "recentPages";

fn fold_state_key(path: &str) -> String {
    format!("folds/{path}")
}

fn stat_version(st: &FileStat) -> String {
    format!("{}-{}", st.mtime, st.size)
}

/// Length of `bytes` excluding any trailing truncated UTF-8 multibyte sequence
/// (`utf8CompletePrefix`).
pub fn utf8_complete_prefix(bytes: &[u8]) -> usize {
    let n = bytes.len();
    let start = n.saturating_sub(4);
    for i in (start..n).rev() {
        let b = bytes[i];
        if (b & 0xC0) == 0x80 {
            continue;
        }
        let length = if b >= 0xF0 {
            4
        } else if b >= 0xE0 {
            3
        } else if b >= 0xC0 {
            2
        } else {
            1
        };
        return if i + length > n && (0xC0..0xF8).contains(&b) {
            i
        } else {
            n
        };
    }
    n
}

/// Strip URL query/fragment/path from a picked file name.
fn picked_file_name(raw: &str) -> String {
    let clean = raw.replace('\\', "/");
    paths::basename(&clean).trim().to_owned()
}

/// Guess a MIME type from a file's extension (for `data:` URLs in browser mode).
fn mime_for_extension(path: &str) -> String {
    let ext = paths::extension(path)
        .trim_start_matches('.')
        .to_lowercase();
    match ext.as_str() {
        "png" => "image/png".into(),
        "jpg" | "jpeg" => "image/jpeg".into(),
        "gif" => "image/gif".into(),
        "webp" => "image/webp".into(),
        "svg" => "image/svg+xml".into(),
        "bmp" => "image/bmp".into(),
        "ico" => "image/x-icon".into(),
        "avif" => "image/avif".into(),
        "pdf" => "application/pdf".into(),
        "mp3" => "audio/mpeg".into(),
        "m4a" => "audio/mp4".into(),
        "ogg" | "oga" | "opus" => "audio/ogg".into(),
        "wav" => "audio/wav".into(),
        "flac" => "audio/flac".into(),
        "mp4" | "m4v" => "video/mp4".into(),
        "mov" => "video/quicktime".into(),
        "webm" => "video/webm".into(),
        "mkv" => "video/x-matroska".into(),
        "txt" | "md" => "text/plain".into(),
        "json" | "canvas" | "excalidraw" => "application/json".into(),
        _ => "application/octet-stream".into(),
    }
}

/// Sniff a file extension from magic bytes when a pasted file has no extension.
fn sniff_extension_from_bytes(data: &[u8]) -> Option<&'static str> {
    let pic = brulion_webpicture::sniff_format(data);
    if !pic.is_empty() {
        return Some(pic);
    }
    if data.starts_with(b"%PDF-") {
        return Some("pdf");
    }
    if data.starts_with(b"OggS") {
        return Some("ogg");
    }
    if data.starts_with(b"fLaC") {
        return Some("flac");
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WAVE" {
        return Some("wav");
    }
    None
}

/// Parse `"H:mm"` / `"HH:mm"` wall-clock time (`setConfig`'s `defaultReminderTime`).
fn parse_hh_mm(raw: &str) -> Option<Time> {
    let trimmed = raw.trim();
    let (h_str, m_str) = trimmed.split_once(':')?;
    if h_str.is_empty() || h_str.len() > 2 || m_str.len() != 2 {
        return None;
    }
    if !h_str.bytes().all(|b| b.is_ascii_digit()) || !m_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hour: i8 = h_str.parse().ok()?;
    let minute: i8 = m_str.parse().ok()?;
    Time::new(hour, minute, 0, 0).ok()
}

/// Parse `"yyyy-MM-dd"` / `"H:mm"` and compute a relative path of `absolute` under `root`.
fn relative_under(root: &str, absolute: &str) -> Option<String> {
    let root = root.replace('\\', "/");
    let root = root.trim_end_matches('/');
    let abs = absolute.replace('\\', "/");
    if abs == root {
        return Some(String::new());
    }
    let rest = abs.strip_prefix(root)?;
    let rest = rest.strip_prefix('/')?;
    if rest.starts_with("../") || rest == ".." || rest.starts_with('/') {
        return None;
    }
    Some(rest.to_owned())
}

/// Check if a file holds non-UTF-8 bytes (so appending text won't corrupt binary/legacy files).
fn is_not_utf8(vault: &mut Vault, path: &str, decoded: &str) -> bool {
    if !decoded.contains('\u{FFFD}') {
        return false;
    }
    let Some(raw) = vault.read_binary(path) else {
        return false;
    };
    let body = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw);
    std::str::from_utf8(body).is_err()
}

/// Extract a single-line excerpt for block suggestions (`lineOf`).
fn line_of(text: &str) -> String {
    let first = text.split('\n').next().unwrap_or("");
    simplified(first)
}

/// Boxed [`CacheFs`] wrapper so [`Workspace`] stays non-generic while accepting custom caches.
struct BoxCacheFs(Box<dyn CacheFs>);

impl fmt::Debug for BoxCacheFs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BoxCacheFs(..)")
    }
}

impl CacheFs for BoxCacheFs {
    fn file_names(&self, dir: &str) -> Vec<String> {
        self.0.file_names(dir)
    }
    fn exists(&self, path: &str) -> bool {
        self.0.exists(path)
    }
    fn make_path(&mut self, dir: &str) -> bool {
        self.0.make_path(dir)
    }
    fn write(&mut self, path: &str, data: &[u8]) -> bool {
        self.0.write(path, data)
    }
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.read(path)
    }
    fn remove(&mut self, path: &str) -> bool {
        self.0.remove(path)
    }
    fn size(&self, path: &str) -> i64 {
        self.0.size(path)
    }
    fn modified(&self, path: &str) -> i64 {
        self.0.modified(path)
    }
    fn last_read(&self, path: &str) -> Option<i64> {
        self.0.last_read(path)
    }
    fn set_modified(&mut self, path: &str, time: i64) {
        self.0.set_modified(path, time)
    }
}

struct PendingAsyncWrite {
    path: String,
    prepared: Arc<Mutex<Option<PreparedNote>>>,
}

impl fmt::Debug for PendingAsyncWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingAsyncWrite")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// One entry returned by [`Workspace::favorites`] or [`Workspace::recent_pages`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageEntry {
    pub path: String,
    pub title: String,
}

/// One entry returned by [`Workspace::switcher_pages`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SwitcherEntry {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub emoji: String,
    pub path: String,
}

/// One picture attachment entry returned by [`Workspace::picture_attachments`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PictureAttachmentRow {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub url: String,
}

/// Result of [`Workspace::read_text_start`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextStart {
    pub text: String,
    pub truncated: bool,
    pub bytes: u64,
    pub size: u64,
    pub bytes_text: String,
    pub size_text: String,
    pub ok: bool,
}

/// Core UI-free Workspace coordinator (`brulion::shell::Workspace`).
pub struct Workspace {
    pub(crate) vault: Option<Vault>,
    pub(crate) index: Option<VaultIndex>,
    loader: Option<IndexLoader>,
    cache_keeper: Option<IndexCacheKeeper>,
    worker_pool: WorkerPool,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn VaultClock>,
    pub(crate) timezone: TimeZone,
    pub(crate) language: String,
    pub(crate) platform: Box<dyn WorkspacePlatform>,
    pub(crate) subsystems: WorkspaceSubsystems,
    web_pictures: WebPicturesManager<BoxCacheFs>,
    picture_http: Box<dyn PictureHttp>,
    pub(crate) revision: i64,
    names_revision: i64,
    properties_revision: i64,
    pub(crate) trash_count: Option<usize>,
    pub(crate) data_url_assets: bool,
    data_urls: HashMap<String, String>,
    data_url_sizes: HashMap<String, (u32, u32)>,
    drawing_pictures: HashMap<String, (String, Vec<EmbeddedFile>)>,
    imported_copies: HashSet<String>,
    editor_files: HashMap<String, usize>,
    pub(crate) pdf_asked: HashMap<String, String>,
    pub(crate) task_status_history: bool,
    pub(crate) list_caches: Option<ListCaches>,
    pub(crate) impacts: ImpactCache,
    pub(crate) pending_impact: Option<PendingImpact>,
    pub(crate) next_impact_id: u64,
    input_rules: Vec<InputRule>,
    tag_styles: HashMap<String, TagStyle>,
    pending_async_writes: HashMap<u64, PendingAsyncWrite>,
    async_write_results: HashMap<u64, WriteResult>,
    prepared_writes: HashMap<String, (u64, PreparedNote)>,
    index_cache_enabled: bool,
    index_cache_dir: String,
    index_cache_policy: KeeperPolicy,
    follows_outside_links: bool,
    was_inactive: bool,
    load_changed_pending: bool,
    load_changed_names: bool,
    load_changed_properties: bool,
    events: Vec<WorkspaceEvent>,
}

impl fmt::Debug for Workspace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Workspace")
            .field("open", &self.is_open())
            .field("root_path", &self.root_path())
            .field("indexing", &self.indexing())
            .field("revision", &self.revision)
            .field("names_revision", &self.names_revision)
            .field("properties_revision", &self.properties_revision)
            .finish_non_exhaustive()
    }
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    /// Create a closed workspace using [`StdFs`], [`SystemClock`], and [`NullPlatform`].
    pub fn new() -> Self {
        Self::with_fs_and_clock(Arc::new(StdFs::new()), Arc::new(SystemClock))
    }

    /// Create a closed workspace backed by custom [`VaultFs`] and [`VaultClock`] (e.g. `MemFs`
    /// and a fake clock in tests).
    pub fn with_fs_and_clock(fs: Arc<dyn VaultFs>, clock: Arc<dyn VaultClock>) -> Self {
        let timezone = clock.time_zone();
        let web_pictures = WebPicturesManager::new(BoxCacheFs(Box::new(MemoryCacheFs::new())), "");
        Self {
            vault: None,
            index: None,
            loader: None,
            cache_keeper: None,
            worker_pool: WorkerPool::default(),
            fs,
            clock,
            timezone,
            language: "en".into(),
            platform: Box::new(NullPlatform),
            subsystems: WorkspaceSubsystems::default(),
            web_pictures,
            picture_http: Box::new(NullPictureHttp::default()),
            revision: 0,
            names_revision: 0,
            properties_revision: 0,
            trash_count: None,
            data_url_assets: false,
            data_urls: HashMap::new(),
            data_url_sizes: HashMap::new(),
            drawing_pictures: HashMap::new(),
            imported_copies: HashSet::new(),
            editor_files: HashMap::new(),
            pdf_asked: HashMap::new(),
            task_status_history: false,
            list_caches: None,
            impacts: ImpactCache::default(),
            pending_impact: None,
            next_impact_id: 0,
            input_rules: Vec::new(),
            tag_styles: HashMap::new(),
            pending_async_writes: HashMap::new(),
            async_write_results: HashMap::new(),
            prepared_writes: HashMap::new(),
            index_cache_enabled: true,
            index_cache_dir: String::new(),
            index_cache_policy: KeeperPolicy::default(),
            follows_outside_links: false,
            was_inactive: false,
            load_changed_pending: false,
            load_changed_names: false,
            load_changed_properties: false,
            events: Vec::new(),
        }
    }

    // ---- Configuration & dependency injection --------------------------------------------------

    pub fn set_platform(&mut self, platform: Box<dyn WorkspacePlatform>) {
        self.platform = platform;
    }

    pub fn platform(&self) -> &dyn WorkspacePlatform {
        self.platform.as_ref()
    }

    pub fn subsystems(&self) -> &WorkspaceSubsystems {
        &self.subsystems
    }

    pub fn subsystems_mut(&mut self) -> &mut WorkspaceSubsystems {
        &mut self.subsystems
    }

    pub fn set_worker_pool(&mut self, pool: WorkerPool) {
        self.worker_pool = pool;
    }

    pub fn set_clock(&mut self, clock: Arc<dyn VaultClock>) {
        self.timezone = clock.time_zone();
        if let Some(vault) = self.vault.as_mut() {
            vault.set_clock(Arc::clone(&clock));
        }
        self.clock = clock;
    }

    pub fn set_timezone(&mut self, timezone: TimeZone) {
        self.timezone = timezone;
    }

    pub fn timezone(&self) -> &TimeZone {
        &self.timezone
    }

    pub fn set_language(&mut self, language: &str) {
        if self.language == language {
            return;
        }
        self.language = language.to_owned();
        self.subsystems.sync.set_language(language);
        self.subsystems.reminders.set_language(language);
        self.subsystems.extensions.set_language(language);
        self.subsystems.backups.set_language(language);
        self.subsystems.calendars.set_language(language);
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn ui_locale(&self) -> UiLocale {
        ui_locale_or(&self.language)
    }

    pub fn set_index_cache_enabled(&mut self, enabled: bool) {
        self.index_cache_enabled = enabled;
    }

    pub fn set_index_cache_dir(&mut self, dir: &str) {
        self.index_cache_dir = dir.to_owned();
    }

    /// Override the [`KeeperPolicy`] used for the index cache (`Workspace::setIndexCachePolicy`).
    pub fn set_index_cache_policy(&mut self, policy: KeeperPolicy) {
        self.index_cache_policy = policy;
    }

    pub fn set_follows_outside_links(&mut self, follow: bool) {
        if self.follows_outside_links == follow {
            return;
        }
        self.follows_outside_links = follow;
        if let Some(vault) = self.vault.as_mut() {
            vault.set_follows_outside_links(follow);
        }
        self.process_vault_events();
        self.emit(WorkspaceEvent::FollowsOutsideLinksChanged(follow));
    }

    pub fn follows_outside_links(&self) -> bool {
        self.follows_outside_links
    }

    pub fn skipped_outside_links(&self) -> bool {
        self.vault
            .as_ref()
            .is_some_and(|v| v.skipped_outside_links())
    }

    pub fn set_data_url_assets(&mut self, enabled: bool) {
        self.data_url_assets = enabled;
        self.web_pictures.set_data_url_assets(enabled);
    }

    pub fn data_url_assets(&self) -> bool {
        self.data_url_assets
    }

    pub fn set_web_picture_cache_fs(&mut self, fs: Box<dyn CacheFs>, dir: &str) {
        let shown = self.web_pictures.web_pictures_shown();
        let scheme = self.web_pictures.web_page_scheme().to_owned();
        let data_urls = self.web_pictures.data_url_assets();
        self.web_pictures = WebPicturesManager::new(BoxCacheFs(fs), dir);
        self.web_pictures.set_data_url_assets(data_urls);
        self.web_pictures.set_web_page_scheme(&scheme);
        if shown {
            let _ = self
                .web_pictures
                .set_web_pictures_shown(true, self.picture_http.as_mut());
        }
    }

    pub fn set_picture_http(&mut self, http: Box<dyn PictureHttp>) {
        self.picture_http = http;
    }

    pub fn set_web_picture_cache_dir(&mut self, dir: &str) {
        self.web_pictures.set_cache_dir(dir);
    }

    pub fn set_web_picture_cache_bytes(&mut self, bytes: i64) {
        self.web_pictures.set_cache_bytes(bytes);
    }

    pub fn set_web_page_scheme(&mut self, scheme: &str) {
        self.web_pictures.set_web_page_scheme(scheme);
    }

    pub fn set_web_picture_host_check(&mut self, check: Option<fn(&str) -> bool>) {
        self.web_pictures.set_host_check(check);
    }

    pub fn is_private_web_host(&self, host: &str) -> bool {
        self.web_pictures.is_private_host(host)
    }

    pub fn web_pictures_shown(&self) -> bool {
        self.web_pictures.web_pictures_shown()
    }

    pub fn set_web_pictures_shown(&mut self, shown: bool) {
        if self
            .web_pictures
            .set_web_pictures_shown(shown, self.picture_http.as_mut())
        {
            self.emit(WorkspaceEvent::WebPicturesShownChanged(shown));
            self.emit_host(HostEvent::WebPictureChanged(String::new()));
        }
    }

    pub fn web_picture(&mut self, url: &str) -> WebPicture {
        let now_secs = self.clock.now_ms() / 1000;
        let (pic, changed) =
            self.web_pictures
                .web_picture(url, now_secs, self.picture_http.as_mut());
        for w in changed {
            self.emit_host(HostEvent::WebPictureChanged(w));
        }
        pic
    }

    pub fn load_web_picture(&mut self, url: &str, for_download: bool) {
        let now_secs = self.clock.now_ms() / 1000;
        let changed = self.web_pictures.load_web_picture(
            url,
            for_download,
            now_secs,
            self.picture_http.as_mut(),
        );
        for w in changed {
            self.emit_host(HostEvent::WebPictureChanged(w));
        }
    }

    pub fn web_picture_data(&mut self, url: &str) -> Option<(Vec<u8>, String)> {
        let now_secs = self.clock.now_ms() / 1000;
        self.web_pictures.web_picture_data(url, now_secs)
    }

    /// Feed [`FetchEvent`]s from [`PictureFetcher::on_finished`] into the workspace.
    pub fn handle_web_picture_events(&mut self, events: &[FetchEvent]) {
        for w in self.web_pictures.handle_fetch_events(events) {
            self.emit_host(HostEvent::WebPictureChanged(w));
        }
    }

    /// Access the underlying fetcher to forward HTTP callbacks (`on_redirected`, `on_finished`).
    pub fn picture_fetcher_mut(&mut self) -> &mut brulion_webpicture::PictureFetcher {
        self.web_pictures.fetcher_mut()
    }

    /// Access the configured HTTP transport.
    pub fn picture_http_mut(&mut self) -> &mut dyn PictureHttp {
        self.picture_http.as_mut()
    }

    /// Prepare a vault picture for an AI model (`Workspace::aiPicture`).
    pub fn ai_picture(&mut self, name: &str) -> Result<AiImage, String> {
        if self.vault.is_none() {
            return Err("no notebook is open".into());
        }
        let mut path = paths::normalize(name);
        if path.is_empty() || !self.exists(&path) {
            path = self.resolve_link(name.trim(), "");
        }
        let reaches = !path.is_empty()
            && self.exists(&path)
            && self.vault.as_ref().is_some_and(|v| v.reaches(&path));
        if !reaches {
            return Err("no such picture in the notebook".into());
        }
        let size = self
            .file_stat(&path)
            .map_or(0, |st| u64::try_from(st.size).unwrap_or(0));
        let bytes = self.read_attachment(&path);
        prepare_ai_picture(&path, size, &bytes, self.platform.as_ref())
    }

    // ---- Events & state getters ----------------------------------------------------------------

    pub(crate) fn emit(&mut self, event: WorkspaceEvent) {
        self.events.push(event);
    }

    pub(crate) fn emit_host(&mut self, event: HostEvent) {
        self.events.push(WorkspaceEvent::Host(event));
    }

    /// Drain all queued [`WorkspaceEvent`]s since the last call.
    pub fn take_events(&mut self) -> Vec<WorkspaceEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn is_open(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| v.is_open())
    }

    pub fn indexing(&self) -> bool {
        self.loader.as_ref().is_some_and(|l| !l.is_done())
    }

    pub fn ready(&self) -> bool {
        self.is_open() && !self.indexing()
    }

    pub fn index_progress(&self) -> f64 {
        match &self.loader {
            Some(loader) if !loader.is_done() => loader.progress(),
            _ => 1.0,
        }
    }

    pub fn root_path(&self) -> String {
        self.vault
            .as_ref()
            .map(|v| v.root_path().to_owned())
            .unwrap_or_default()
    }

    pub fn vault_id(&self) -> String {
        self.vault
            .as_ref()
            .map(|v| v.id().to_owned())
            .unwrap_or_default()
    }

    pub fn vault(&self) -> Option<&Vault> {
        self.vault.as_ref()
    }

    pub fn vault_mut(&mut self) -> Option<&mut Vault> {
        self.vault.as_mut()
    }

    pub fn index(&self) -> Option<&VaultIndex> {
        self.index.as_ref()
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    pub fn names_revision(&self) -> i64 {
        self.names_revision
    }

    pub fn properties_revision(&self) -> i64 {
        self.properties_revision
    }

    pub fn now(&self) -> DateTime {
        local_time(self.clock.now_ms(), &self.timezone).unwrap_or_default()
    }

    pub fn now_with_zone(&self) -> Now {
        Now::new(self.now(), self.timezone.clone())
    }

    pub(crate) fn bump_revisions(&mut self, names: bool, properties: bool) {
        if names {
            self.names_revision += 1;
            self.emit(WorkspaceEvent::NamesRevisionChanged(self.names_revision));
        }
        if properties {
            self.properties_revision += 1;
            self.emit(WorkspaceEvent::PropertiesRevisionChanged(
                self.properties_revision,
            ));
        }
    }

    // ---- Opening, closing & indexing -----------------------------------------------------------

    /// Open the vault at `root_path` with device-local state in `device_state_path` (`""` for
    /// in-memory state). Starts incremental indexing (`Workspace::open`).
    pub fn open(&mut self, root_path: &str, device_state_path: &str) -> Result<(), String> {
        self.close();
        let mut vault = Vault::new(
            root_path,
            device_state_path,
            Arc::clone(&self.fs),
            Arc::clone(&self.clock),
        );
        vault.set_follows_outside_links(self.follows_outside_links);
        if let Err(err) = vault.open() {
            self.emit(WorkspaceEvent::ErrorOccurred(err.clone()));
            return Err(err);
        }
        let vault_id = vault.id().to_owned();
        let root = vault.root_path().to_owned();
        let first_folder = vault.config().journals_folder.clone();
        let files = vault.files();
        let mut index = VaultIndex::new(dialect_config(vault.config()));

        let cache_path = if self.index_cache_enabled {
            let base = if !self.index_cache_dir.is_empty() {
                self.index_cache_dir.clone()
            } else {
                self.platform.cache_dir()
            };
            if base.is_empty() || vault_id.is_empty() {
                String::new()
            } else {
                format!("{}/index-{vault_id}.bin", base.trim_end_matches('/'))
            }
        } else {
            String::new()
        };

        let loader_opts = LoaderOptions {
            cache_path: cache_path.clone(),
            first_folder,
            ..LoaderOptions::default()
        };
        let mut loader = IndexLoader::new(self.worker_pool.clone(), loader_opts);
        loader.start(&mut vault, &mut index, &files);

        let cache_keeper = (!cache_path.is_empty()).then(|| {
            IndexCacheKeeper::new(
                self.worker_pool.clone(),
                &cache_path,
                self.index_cache_policy.clone(),
                None,
            )
        });

        self.vault = Some(vault);
        self.index = Some(index);
        self.loader = Some(loader);
        self.cache_keeper = cache_keeper;
        self.revision = 0;
        self.names_revision = 0;
        self.properties_revision = 0;
        self.trash_count = None;
        self.list_caches = None;
        self.data_urls.clear();
        self.data_url_sizes.clear();
        self.drawing_pictures.clear();
        self.imported_copies.clear();
        self.pdf_asked.clear();
        self.pending_async_writes.clear();
        self.async_write_results.clear();
        self.prepared_writes.clear();
        self.was_inactive = false;

        // Re-attach any open editor file watches.
        let watched: Vec<String> = self.editor_files.keys().cloned().collect();
        if let Some(v) = self.vault.as_mut() {
            for path in watched {
                v.watch_file_itself(&path);
            }
        }

        // Attach sibling sub-controllers.
        let notebook_name = paths::basename(&root).to_owned();
        let att_dir = if !self.index_cache_dir.is_empty() {
            self.index_cache_dir.clone()
        } else {
            self.platform.cache_dir()
        };
        let manifest = if att_dir.is_empty() {
            String::new()
        } else {
            format!(
                "{}/{}",
                att_dir.trim_end_matches('/'),
                brulion_attachments::manifest_file_name(&vault_id)
            )
        };
        self.subsystems.sync.attach(&vault_id, &root);
        self.subsystems.reminders.attach(&vault_id, &root);
        self.subsystems.extensions.attach(&vault_id, &root);
        self.subsystems
            .backups
            .attach(&vault_id, &notebook_name, "");
        self.subsystems.calendars.attach(&vault_id, &root);
        self.subsystems.chats.reset();
        self.subsystems.github.attach(&vault_id, &root);
        self.subsystems.comments.attach(&vault_id, &root);
        self.subsystems
            .attachments
            .attach(&vault_id, &root, &att_dir, &manifest);
        self.subsystems.semantic.attach(&vault_id);
        self.subsystems.notifications.attach(&vault_id);
        self.follow_extension_styles();

        self.emit(WorkspaceEvent::OpenChanged(true));
        self.emit(WorkspaceEvent::ConfigChanged);
        self.emit(WorkspaceEvent::FavoritesChanged);
        self.emit(WorkspaceEvent::RecentPagesChanged);
        self.emit(WorkspaceEvent::TrashChanged);

        let done = self.loader.as_ref().is_none_or(|l| l.is_done());
        if done {
            self.complete_indexing();
        } else {
            self.emit(WorkspaceEvent::IndexingChanged(true));
            self.emit(WorkspaceEvent::IndexProgressChanged(self.index_progress()));
            self.emit(WorkspaceEvent::StartIndexTimer(0));
        }
        self.process_vault_events();
        Ok(())
    }

    /// Close the currently open vault, saving dirty index cache first (`Workspace::close`).
    pub fn close(&mut self) {
        let was_open = self.is_open();
        let was_indexing = self.indexing();
        self.cancel_move_impact();
        self.emit(WorkspaceEvent::StopIndexTimer);
        self.emit(WorkspaceEvent::StopLoadNotifyTimer);
        self.load_changed_pending = false;

        if let Some(vault) = self.vault.as_mut() {
            vault.wait_for_writes();
        }
        if let (Some(keeper), Some(vault), Some(index)) = (
            self.cache_keeper.as_mut(),
            self.vault.as_mut(),
            self.index.as_mut(),
        ) {
            keeper.save_if_dirty(vault, index);
        }

        // Detach sibling sub-controllers.
        self.subsystems.sync.detach();
        self.subsystems.reminders.detach();
        self.subsystems.extensions.detach();
        self.subsystems.backups.detach();
        self.subsystems.calendars.detach();
        self.subsystems.chats.reset();
        self.subsystems.github.detach();
        self.subsystems.comments.detach();
        self.subsystems.attachments.detach();
        self.subsystems.semantic.detach();
        self.subsystems.notifications.detach();

        self.loader = None;
        self.cache_keeper = None;
        self.index = None;
        self.vault = None;
        self.list_caches = None;
        self.data_urls.clear();
        self.data_url_sizes.clear();
        self.drawing_pictures.clear();
        self.imported_copies.clear();
        self.pdf_asked.clear();
        self.pending_async_writes.clear();
        self.async_write_results.clear();
        self.prepared_writes.clear();
        self.trash_count = None;

        if was_indexing {
            self.emit(WorkspaceEvent::IndexingChanged(false));
        }
        if was_open {
            self.emit(WorkspaceEvent::OpenChanged(false));
            self.emit(WorkspaceEvent::ConfigChanged);
            self.emit(WorkspaceEvent::FavoritesChanged);
            self.emit(WorkspaceEvent::RecentPagesChanged);
            self.emit(WorkspaceEvent::TrashChanged);
        }
    }

    /// Run one slice of background indexing (`Workspace::indexChunk`). Returns `true` while
    /// indexing is still in progress.
    pub fn index_chunk(&mut self) -> bool {
        let (Some(vault), Some(index), Some(loader)) = (
            self.vault.as_mut(),
            self.index.as_mut(),
            self.loader.as_mut(),
        ) else {
            self.emit(WorkspaceEvent::StopIndexTimer);
            return false;
        };
        let before_version = index.version();
        let start = Instant::now();
        let step = loader.step(vault, index, &mut || {
            start.elapsed().as_millis() as i64 >= INDEX_SLICE_MS
        });
        let changed = index.take_changed() || index.version() != before_version;
        let progress = loader.progress();
        if changed {
            self.load_changed_pending = true;
            self.load_changed_names = true;
            self.load_changed_properties = true;
            self.emit(WorkspaceEvent::StartLoadNotifyTimer(LOAD_NOTIFY_MS));
        }
        match step {
            LoaderStep::Done => {
                self.complete_indexing();
                false
            }
            LoaderStep::More => {
                self.emit(WorkspaceEvent::IndexProgressChanged(progress));
                self.emit(WorkspaceEvent::StartIndexTimer(0));
                true
            }
            LoaderStep::Waiting => {
                self.emit(WorkspaceEvent::IndexProgressChanged(progress));
                self.emit(WorkspaceEvent::StopIndexTimer);
                true
            }
        }
    }

    /// Complete all remaining background indexing synchronously (`Workspace::finishIndexing`).
    pub fn finish_indexing(&mut self) {
        if !self.indexing() {
            return;
        }
        if let (Some(vault), Some(index), Some(loader)) = (
            self.vault.as_mut(),
            self.index.as_mut(),
            self.loader.as_mut(),
        ) {
            loader.finish(vault, index);
            let _ = index.take_changed();
        }
        self.complete_indexing();
    }

    /// Flush coalesced revision events accumulated during background loading.
    pub fn flush_load_changes(&mut self) {
        if !self.load_changed_pending {
            return;
        }
        self.load_changed_pending = false;
        let names = std::mem::take(&mut self.load_changed_names);
        let props = std::mem::take(&mut self.load_changed_properties);
        self.emit(WorkspaceEvent::StopLoadNotifyTimer);
        self.revision += 1;
        self.emit(WorkspaceEvent::RevisionChanged(self.revision));
        self.bump_revisions(names, props);
        self.emit_host(HostEvent::IndexChanged);
    }

    fn complete_indexing(&mut self) {
        self.emit(WorkspaceEvent::StopIndexTimer);
        self.emit(WorkspaceEvent::StopLoadNotifyTimer);
        self.load_changed_pending = false;
        self.load_changed_names = false;
        self.load_changed_properties = false;

        if let (Some(keeper), Some(loader), Some(vault), Some(index)) = (
            self.cache_keeper.as_mut(),
            self.loader.as_ref(),
            self.vault.as_ref(),
            self.index.as_ref(),
        ) {
            let stats = loader.stats(vault);
            keeper.loaded(index, &stats);
        }
        self.loader = None;
        self.revision += 1;
        self.emit(WorkspaceEvent::IndexProgressChanged(1.0));
        self.emit(WorkspaceEvent::IndexingChanged(false));
        self.emit(WorkspaceEvent::RevisionChanged(self.revision));
        self.bump_revisions(true, true);
        self.emit_host(HostEvent::IndexChanged);
    }

    /// Flush index cache keeper if dirty (`IndexCacheKeeper::save_if_dirty`).
    pub fn save_index_cache_if_dirty(&mut self) {
        if let (Some(keeper), Some(vault), Some(index)) = (
            self.cache_keeper.as_mut(),
            self.vault.as_mut(),
            self.index.as_mut(),
        ) {
            keeper.save_if_dirty(vault, index);
        }
    }

    /// Whether the index cache keeper has written a cache file at least once.
    pub fn index_cache_has_saved(&self) -> bool {
        self.cache_keeper.as_ref().is_some_and(|k| k.has_saved())
    }

    /// Drain and apply all queued [`VaultEvent`]s from the underlying [`Vault`].
    pub fn process_vault_events(&mut self) {
        let events = match self.vault.as_mut() {
            Some(v) => v.take_events(),
            None => return,
        };
        for event in events {
            match event {
                VaultEvent::WriteDone {
                    ticket,
                    outcome,
                    error,
                } => {
                    let result = match outcome {
                        WriteOutcome::Written => WriteResult::Written,
                        WriteOutcome::Changed => WriteResult::Changed,
                        WriteOutcome::Failed => WriteResult::Failed,
                    };
                    if let Some(pending) = self.pending_async_writes.remove(&ticket) {
                        if outcome == WriteOutcome::Written
                            && let Ok(mut guard) = pending.prepared.lock()
                            && let Some(note) = guard.take()
                        {
                            self.prepared_writes
                                .insert(pending.path.clone(), (ticket, note));
                        }
                        if outcome == WriteOutcome::Failed && self.is_open() {
                            self.emit(WorkspaceEvent::ErrorOccurred(
                                tr!("brulion::shell::Workspace", "Could not save %1: %2")
                                    .replace("%1", &pending.path)
                                    .replace("%2", &error),
                            ));
                        }
                    }
                    self.async_write_results.insert(ticket, result);
                    self.emit_host(HostEvent::WritesCompleted);
                }
                VaultEvent::Changed { changes, ticket } => {
                    self.on_vault_changed(&changes, ticket);
                }
                VaultEvent::ConfigChanged => {
                    if let (Some(vault), Some(index)) = (self.vault.as_ref(), self.index.as_mut()) {
                        index.set_config(dialect_config(vault.config()));
                        if let Some(loader) = self.loader.as_mut() {
                            loader.config_changed(index);
                        }
                        let _ = index.take_changed();
                    }
                    self.list_caches = None;
                    self.revision += 1;
                    self.emit(WorkspaceEvent::ConfigChanged);
                    self.emit(WorkspaceEvent::RevisionChanged(self.revision));
                    self.bump_revisions(true, true);
                    self.emit_host(HostEvent::IndexChanged);
                }
                VaultEvent::ScanStatusChanged
                | VaultEvent::StartTimer { .. }
                | VaultEvent::StopTimer { .. } => {}
            }
        }
    }

    fn on_vault_changed(&mut self, changes: &[VaultChange], ticket: u64) {
        if changes.is_empty() {
            return;
        }
        let mut changed_paths: Vec<String> = Vec::new();
        let mut list_changed = false;
        let mut names_changed = false;
        let mut props_changed = false;
        let mut user_change = false;

        if let Some(index) = self.index.as_mut() {
            index.begin_batch(Links::Now);
        }

        for c in changes {
            if c.source == ChangeSource::User {
                user_change = true;
            }
            if let Some(loader) = self.loader.as_mut() {
                loader.forget(&c.path);
                if !c.old_path.is_empty() {
                    loader.forget(&c.old_path);
                }
            }
            self.data_urls.remove(&c.path);
            self.data_url_sizes.remove(&c.path);
            self.drawing_pictures.remove(&c.path);
            if !c.old_path.is_empty() {
                self.data_urls.remove(&c.old_path);
                self.data_url_sizes.remove(&c.old_path);
                self.drawing_pictures.remove(&c.old_path);
            }
            self.pdf_file_changed(&c.path, &c.old_path);

            match c.kind {
                ChangeType::Created => {
                    list_changed = true;
                    names_changed = true;
                    props_changed = true;
                    if let (Some(vault), Some(index)) = (self.vault.as_mut(), self.index.as_mut()) {
                        index_file(vault, index, &c.path);
                    }
                    changed_paths.push(c.path.clone());
                }
                ChangeType::Modified => {
                    props_changed = true;
                    let used_prepared = if ticket != 0
                        && let Some((t, _)) = self.prepared_writes.get(&c.path)
                        && *t == ticket
                    {
                        self.prepared_writes.remove(&c.path).map(|(_, p)| p)
                    } else {
                        None
                    };
                    if let Some(prepared) = used_prepared {
                        if let Some(index) = self.index.as_mut() {
                            let before_version = index.version();
                            index.update_prepared(prepared, None);
                            let diff = index.changes_since(before_version);
                            if diff.names {
                                names_changed = true;
                            }
                        }
                    } else if let (Some(vault), Some(index)) =
                        (self.vault.as_mut(), self.index.as_mut())
                    {
                        let before_version = index.version();
                        index_file(vault, index, &c.path);
                        let diff = index.changes_since(before_version);
                        if diff.names {
                            names_changed = true;
                        }
                    }
                    changed_paths.push(c.path.clone());
                }
                ChangeType::Deleted => {
                    list_changed = true;
                    names_changed = true;
                    props_changed = true;
                    if let Some(index) = self.index.as_mut() {
                        index.remove(&c.path);
                    }
                    self.forget_path(&c.path);
                    changed_paths.push(c.path.clone());
                }
                ChangeType::Renamed => {
                    list_changed = true;
                    names_changed = true;
                    props_changed = true;
                    if let (Some(vault), Some(index)) = (self.vault.as_mut(), self.index.as_mut()) {
                        if paths::is_ignored(&c.path) {
                            index.remove(&c.old_path);
                        } else {
                            let content = if reads_text(&c.path) {
                                vault.read_text(&c.path).unwrap_or_default()
                            } else {
                                String::new()
                            };
                            index.rename(&c.old_path, &c.path, &content);
                        }
                    }
                    self.rename_path_in_lists(&c.old_path, &c.path);
                    changed_paths.push(c.old_path.clone());
                    changed_paths.push(c.path.clone());
                }
            }
        }

        let index_changed = self
            .index
            .as_mut()
            .is_some_and(|idx| idx.end_batch(Links::Now));
        if index_changed {
            if let Some(keeper) = self.cache_keeper.as_mut() {
                keeper.on_index_changed();
            }
            self.revision += 1;
            self.emit(WorkspaceEvent::RevisionChanged(self.revision));
            self.bump_revisions(names_changed, props_changed);
            self.emit_host(HostEvent::IndexChanged);
        }

        if list_changed {
            self.trash_count = None;
            self.emit(WorkspaceEvent::TrashChanged);
        }
        for c in changes {
            match c.kind {
                ChangeType::Renamed => {
                    self.emit(WorkspaceEvent::PathRenamed {
                        old_path: c.old_path.clone(),
                        new_path: c.path.clone(),
                    });
                }
                ChangeType::Deleted => {
                    self.emit(WorkspaceEvent::PathRemoved(c.path.clone()));
                }
                _ => {}
            }
        }
        changed_paths.sort();
        changed_paths.dedup();
        for p in &changed_paths {
            self.emit_host(HostEvent::FileChanged(p.clone()));
        }
        if !changed_paths.is_empty() {
            self.subsystems.extensions.notes_changed(&changed_paths);
            self.follow_extension_styles();
            self.emit(WorkspaceEvent::FilesChanged(changed_paths));
            if list_changed {
                self.emit(WorkspaceEvent::FileListChanged);
            }
        }
        if user_change {
            self.subsystems.sync.notify_local_change();
        }
    }

    // ---- EditorHost: files ---------------------------------------------------------------------

    /// Read a note's text, or extract text from an office/ebook document attachment
    /// (`Workspace::read`).
    pub fn read(&mut self, path: &str) -> Option<String> {
        let _ = self.vault.as_ref()?;
        if let Some(format) = document_format_of(path) {
            return self.document_text(&paths::normalize(path), format);
        }
        self.read_vault_text(path)
    }

    /// Read raw note text straight from the vault (without office document extraction).
    pub fn read_vault_text(&mut self, path: &str) -> Option<String> {
        let text = self.vault.as_mut()?.read_text(path);
        self.process_vault_events();
        text
    }

    fn document_text(&mut self, path: &str, format: DocumentFormat) -> Option<String> {
        let bytes = self.vault.as_mut()?.read_binary(path)?;
        let mut cursor = Cursor::new(bytes);
        let limits = DocumentLimits::default();
        let text = extract_document_text(&mut cursor, format, &limits, &mut || false);
        match text {
            Some(doc) if doc.status == DocumentStatus::Ok => Some(doc.pages.join("\n\n")),
            _ => Some(tr!(
                "brulion::shell::Workspace",
                "The text of this file cannot be read (protected, damaged or too large): open it in another app."
            )),
        }
    }

    fn refuses_plaintext(&mut self, path: &str, content: &str) -> bool {
        if !is_encrypted_note_path(path) || content.is_empty() || read_note_file(content).is_ok() {
            return false;
        }
        self.emit(WorkspaceEvent::ErrorOccurred(
            tr!(
                "brulion::shell::Workspace",
                "“%1” is an encrypted page: it is changed only while it is unlocked."
            )
            .replace("%1", paths::basename(path)),
        ));
        true
    }

    /// Write `content` to `path` atomically, recording history and updating the index
    /// (`Workspace::write`).
    pub fn write(&mut self, path: &str, content: &str) -> bool {
        if self.vault.is_none() || self.refuses_plaintext(path, content) {
            return false;
        }
        self.subsystems
            .extensions
            .saved_by_editor(path, content, None);
        let ok = self
            .vault
            .as_mut()
            .unwrap()
            .write_text(path, content, ChangeSource::User);
        self.process_vault_events();
        if !ok {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!("brulion::shell::Workspace", "Could not save %1: %2")
                    .replace("%1", path)
                    .replace("%2", &err),
            ));
        }
        ok
    }

    /// Compare-and-swap write (`Workspace::writeIfUnchanged`).
    pub fn write_if_unchanged(&mut self, path: &str, content: &str, expected: &str) -> WriteResult {
        if self.vault.is_none() || self.refuses_plaintext(path, content) {
            return WriteResult::Failed;
        }
        self.subsystems
            .extensions
            .saved_by_editor(path, content, Some(expected));
        let outcome = self.vault.as_mut().unwrap().write_text_if_unchanged(
            path,
            content,
            expected,
            ChangeSource::User,
        );
        self.process_vault_events();
        match outcome {
            WriteOutcome::Written => WriteResult::Written,
            WriteOutcome::Changed => WriteResult::Changed,
            WriteOutcome::Failed => {
                let err = self
                    .vault
                    .as_ref()
                    .map(|v| v.error_string().to_owned())
                    .unwrap_or_default();
                self.emit(WorkspaceEvent::ErrorOccurred(
                    tr!("brulion::shell::Workspace", "Could not save %1: %2")
                        .replace("%1", path)
                        .replace("%2", &err),
                ));
                WriteResult::Failed
            }
        }
    }

    /// Async compare-and-swap write (`Workspace::writeIfUnchangedAsync`), pre-parsing Markdown
    /// off the UI thread via `after_write`.
    pub fn write_if_unchanged_async(
        &mut self,
        path: &str,
        content: &str,
        expected: &str,
    ) -> AsyncWrite {
        if self.vault.is_none() || self.refuses_plaintext(path, content) {
            return AsyncWrite::Done(WriteResult::Failed);
        }
        self.subsystems
            .extensions
            .saved_by_editor(path, content, Some(expected));
        let prepared: Arc<Mutex<Option<PreparedNote>>> = Arc::new(Mutex::new(None));
        let mut job = AsyncTextWrite::new(path, content, expected);
        job.source = ChangeSource::User;
        if paths::is_markdown(path) && !paths::is_ignored(path) {
            let prep_slot = Arc::clone(&prepared);
            let note_path = paths::normalize(path);
            let config = dialect_config(self.vault.as_ref().unwrap().config());
            let zone = self.timezone.clone();
            job.after_write = Some(Box::new(move |written_text: &str| {
                let note = VaultIndex::prepare_save(&note_path, written_text, &config, &zone);
                if let Ok(mut guard) = prep_slot.lock() {
                    *guard = Some(note);
                }
            }));
        }
        let ticket = self
            .vault
            .as_mut()
            .unwrap()
            .write_text_if_unchanged_async(job);
        self.pending_async_writes.insert(
            ticket,
            PendingAsyncWrite {
                path: paths::normalize(path),
                prepared,
            },
        );
        self.process_vault_events();
        if let Some(done) = self.async_write_results.remove(&ticket) {
            AsyncWrite::Done(done)
        } else {
            AsyncWrite::Pending(ticket)
        }
    }

    /// Take the finished result of an async write ticket.
    pub fn take_write_result(&mut self, ticket: u64) -> Option<WriteResult> {
        self.merge_finished_writes();
        self.async_write_results.remove(&ticket)
    }

    /// Merge finished async writes from the vault and emit their events.
    pub fn merge_finished_writes(&mut self) {
        if let Some(vault) = self.vault.as_mut() {
            vault.merge_finished_writes();
        }
        self.process_vault_events();
    }

    /// Block until all in-flight async writes finish (`Workspace::waitForWrites`).
    pub fn wait_for_writes(&mut self) {
        if let Some(vault) = self.vault.as_mut() {
            vault.wait_for_writes();
        }
        self.process_vault_events();
    }

    /// True if the vault already knows `path` holds `text` without re-reading disk.
    pub fn holds_text(&self, path: &str, text: &str) -> bool {
        let Some(vault) = self.vault.as_ref() else {
            return false;
        };
        let norm = paths::normalize(path);
        vault.cached_text(&norm).is_some_and(|c| c.as_ref() == text)
    }

    /// Track an editor opening `raw_path`, installing a direct file watch on the first editor.
    pub fn editor_opened(&mut self, raw_path: &str) {
        let path = paths::normalize(raw_path);
        if path.is_empty() {
            return;
        }
        let count = self.editor_files.entry(path.clone()).or_insert(0);
        let first = *count == 0;
        *count += 1;
        if first && let Some(vault) = self.vault.as_mut() {
            vault.watch_file_itself(&path);
        }
    }

    /// Track an editor closing `raw_path`, removing the direct watch on the last editor.
    pub fn editor_closed(&mut self, raw_path: &str) {
        let path = paths::normalize(raw_path);
        let Some(count) = self.editor_files.get_mut(&path) else {
            return;
        };
        *count = count.saturating_sub(1);
        if *count > 0 {
            return;
        }
        self.editor_files.remove(&path);
        if let Some(vault) = self.vault.as_mut() {
            vault.unwatch_file(&path);
        }
    }

    /// Read at most `max_bytes` from the start of a file without breaking trailing UTF-8
    /// (`Workspace::readTextStart`).
    pub fn read_text_start(&mut self, path: &str, max_bytes: usize) -> TextStart {
        if self.vault.is_none() || path.is_empty() {
            return TextStart::default();
        }
        let norm = paths::normalize(path);
        let Some(stat) = self.file_stat(&norm) else {
            return TextStart::default();
        };
        let size = u64::try_from(stat.size).unwrap_or(0);
        let Some(mut reader) = self.vault.as_mut().and_then(|v| v.open_for_reading(&norm)) else {
            return TextStart::default();
        };
        let mut bytes = vec![0u8; max_bytes.min(size as usize)];
        let mut read_total = 0usize;
        while read_total < bytes.len() {
            match reader.read(&mut bytes[read_total..]) {
                Ok(0) => break,
                Ok(n) => read_total += n,
                Err(_) => return TextStart::default(),
            }
        }
        bytes.truncate(read_total);
        let truncated = (bytes.len() as u64) < size;
        if truncated {
            bytes.truncate(utf8_complete_prefix(&bytes));
        }
        let slice = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        let text = brulion_qt::from_utf8(slice);
        let locale = self.ui_locale();
        let read_len = bytes.len() as u64;
        TextStart {
            text,
            truncated,
            bytes: read_len,
            size,
            bytes_text: human_size(read_len as i64, locale),
            size_text: human_size(size as i64, locale),
            ok: true,
        }
    }

    pub fn exists(&mut self, path: &str) -> bool {
        self.vault.as_mut().is_some_and(|v| v.exists(path))
    }

    pub fn tasks_ignored(&self, path: &str) -> bool {
        let norm = paths::normalize(path);
        self.index
            .as_ref()
            .and_then(|idx| idx.note(&norm))
            .is_some_and(tasks_ignored)
    }

    pub fn page_title(&self, path: &str) -> String {
        paths::page_title(path).to_owned()
    }

    pub fn folder_of(&self, path: &str) -> String {
        paths::dirname(path).to_owned()
    }

    pub fn is_picture(&self, path: &str) -> bool {
        paths::is_picture_path(path)
    }

    pub fn is_media(&self, path: &str) -> bool {
        paths::is_media_path(path)
    }

    pub fn is_video(&self, path: &str) -> bool {
        paths::is_video_path(path)
    }

    pub fn can_decode_picture(&self, path: &str) -> bool {
        paths::is_picture_path(path) && self.platform.can_decode_picture_format(path)
    }

    /// True when `raw_path` is an Excalidraw SVG, `.excalidraw`, or `.excalidraw.md` drawing
    /// (`Workspace::isDrawing`).
    pub fn is_drawing(&mut self, raw_path: &str) -> bool {
        if self.vault.is_none() || raw_path.is_empty() {
            return false;
        }
        let path = paths::normalize(raw_path);
        let is_md = brulion_qt::ends_with_ignoring_case(&path, ".md");
        if !is_md
            && !brulion_qt::ends_with_ignoring_case(&path, ".svg")
            && !brulion_qt::ends_with_ignoring_case(&path, ".excalidraw")
        {
            return false;
        }
        if is_md && let Some(note) = self.index.as_ref().and_then(|idx| idx.note(&path)) {
            return note.frontmatter.contains_key(EXCALIDRAW_PLUGIN_KEY);
        }
        if !self.exists(&path) {
            return false;
        }
        let bytes = self.read_attachment(&path);
        let head = &bytes[..bytes.len().min(HEAD_BYTES)];
        looks_like_drawing_file(&path, head)
    }

    /// Natural pixel size of a drawing (`Workspace::drawingSize`).
    pub fn drawing_size(&mut self, path: &str) -> Option<(u32, u32)> {
        if path.is_empty() || !self.vault.as_ref().is_some_and(|v| v.reaches(path)) {
            return None;
        }
        let bytes = self.read_attachment(path);
        let df = read_drawing_file(&bytes).ok()?;
        let rect = picture_rect(&df.drawing);
        let w = rect.width().round() as i64;
        let h = rect.height().round() as i64;
        if w > 0 && h > 0 {
            Some((w as u32, h as u32))
        } else {
            None
        }
    }

    pub fn read_attachment(&mut self, path: &str) -> Vec<u8> {
        if path.is_empty() {
            return Vec::new();
        }
        let norm = paths::normalize(path);
        self.vault
            .as_mut()
            .and_then(|v| v.read_binary(&norm))
            .unwrap_or_default()
    }

    pub fn write_attachment(&mut self, raw_path: &str, data: &[u8]) -> bool {
        if self.vault.is_none() || raw_path.is_empty() || data.is_empty() {
            return false;
        }
        let path = paths::normalize(raw_path);
        let abs = self.vault.as_ref().unwrap().absolute_path(&path);
        if !self.fs.metadata(&abs).is_some_and(|m| m.is_file()) {
            let _ = self.vault.as_mut().unwrap().read_binary(&path);
            self.process_vault_events();
            return false;
        }
        self.release_pdf_readers(&path);
        let ok = self
            .vault
            .as_mut()
            .unwrap()
            .write_binary(&path, data, ChangeSource::User);
        self.process_vault_events();
        if !ok {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not save the drawing %1: %2"
                )
                .replace("%1", paths::basename(&path))
                .replace("%2", &err),
            ));
        }
        ok
    }

    pub fn create_attachment(&mut self, raw_path: &str, data: &[u8]) -> String {
        if self.vault.is_none() || raw_path.is_empty() || data.is_empty() {
            return String::new();
        }
        let path = paths::normalize(raw_path);
        let created = self
            .vault
            .as_mut()
            .unwrap()
            .create_binary(&path, data, ChangeSource::User);
        self.process_vault_events();
        if created.is_empty() {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not save the drawing %1: %2"
                )
                .replace("%1", paths::basename(&path))
                .replace("%2", &err),
            ));
        }
        created
    }

    /// Create an empty `.canvas` file in `folder` (or `newPagesFolder`) (`Workspace::createCanvas`).
    pub fn create_canvas(&mut self, folder: &str) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let base = if folder.is_empty() {
            paths::normalize(&self.vault.as_ref().unwrap().config().new_pages_folder)
        } else {
            paths::normalize(folder)
        };
        let name = format!(
            "{}.canvas",
            paths::sanitize_file_name(&tr!("brulion::shell::Workspace", "Untitled canvas"))
        );
        let wanted = paths::join(&base, &name);
        let path = {
            let vault = self.vault.as_mut().unwrap();
            paths::unique_path(&wanted, |p| vault.exists(p))
        };
        let bytes = empty_canvas_text().into_bytes();
        let created = self
            .vault
            .as_mut()
            .unwrap()
            .create_binary(&path, &bytes, ChangeSource::User);
        self.process_vault_events();
        if created.is_empty() {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not create the canvas %1: %2"
                )
                .replace("%1", paths::basename(&path))
                .replace("%2", &err),
            ));
        }
        created
    }

    /// Create a new untitled Markdown page in `folder` (`Workspace::createUntitledPage`).
    pub fn create_untitled_page(&mut self, folder: &str, mode: &str) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let base = if folder.is_empty() {
            paths::normalize(&self.vault.as_ref().unwrap().config().new_pages_folder)
        } else {
            paths::normalize(folder)
        };
        let name = format!(
            "{}.md",
            paths::sanitize_file_name(&tr!("brulion::shell::Workspace", "Untitled"))
        );
        let wanted = paths::join(&base, &name);
        let path = {
            let vault = self.vault.as_mut().unwrap();
            paths::unique_path(&wanted, |p| vault.exists(p))
        };
        self.create_page(paths::page_title(&path), Some(&base), mode)
    }

    /// ISO date if `path` is a journal file (`Workspace::journalDate`).
    pub fn journal_date(&self, path: &str) -> String {
        let Some(vault) = self.vault.as_ref() else {
            return String::new();
        };
        let cfg = dialect_config(vault.config());
        journal_date_from_path(path, &cfg)
            .map(iso_date)
            .unwrap_or_default()
    }

    // ---- EditorHost: index-backed helpers ------------------------------------------------------

    pub fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        index
            .suggest_pages(prefix, limit)
            .into_iter()
            .map(|s| PageSuggestion {
                folder: paths::dirname(&s.path).to_owned(),
                path: s.path.to_string(),
                title: s.title,
                alias: (!s.alias.is_empty()).then_some(s.alias),
            })
            .collect()
    }

    pub fn suggest_blocks(&self, text: &str, limit: usize) -> Vec<BlockSuggestion> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for r in index.suggest_blocks(text, limit) {
            let Some(note) = index.note(&r.path) else {
                continue;
            };
            let Some(block) = note.blocks.get(r.block) else {
                continue;
            };
            out.push(BlockSuggestion {
                path: r.path.to_string(),
                line: block.line,
                text: line_of(&block.text),
                block_id: block.id.clone(),
            });
        }
        out
    }

    pub fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        if limit == 0 {
            return Vec::new();
        }
        index
            .suggest_tags(prefix, limit)
            .into_iter()
            .map(|s| TagSuggestion {
                tag: s.tag,
                count: s.count,
                kind: if s.page { "page" } else { "tag" }.into(),
                page: s.path.map(|p| {
                    let ps = p.to_string();
                    let title = paths::page_title(&ps).to_owned();
                    let folder = paths::dirname(&ps).to_owned();
                    (ps, title, folder)
                }),
            })
            .collect()
    }

    pub fn property_keys(&self) -> Vec<PropertyKeyInfo> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        index
            .property_keys()
            .iter()
            .map(|k| PropertyKeyInfo {
                key: k.key.clone(),
                count: k.count,
                type_name: k.type_name.clone(),
            })
            .collect()
    }

    pub fn property_values(
        &self,
        key: &str,
        prefix: &str,
        limit: usize,
    ) -> Vec<PropertyValueCount> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        index
            .property_values(key, prefix, limit)
            .into_iter()
            .map(|v| PropertyValueCount {
                value: v.value,
                count: v.count,
            })
            .collect()
    }

    pub fn resolve_link(&self, target: &str, from_path: &str) -> String {
        self.index
            .as_ref()
            .and_then(|idx| idx.resolve_link(target, from_path))
            .map(|p| p.to_string())
            .unwrap_or_default()
    }

    pub fn page_icon(&self, path: &str) -> PageIcon {
        let Some(note) = self.index.as_ref().and_then(|idx| {
            if path.is_empty() {
                None
            } else {
                idx.note(path)
            }
        }) else {
            return PageIcon::default();
        };
        let icon = page_look(&note.properties).icon;
        if icon.kind == PageIconKind::App && !self.platform.has_app_icon(&icon.name) {
            PageIcon::default()
        } else {
            icon
        }
    }

    pub fn page_icon_of(&self, path: &str) -> PageIcon {
        self.page_icon(&paths::normalize(path))
    }

    pub fn picture_attachments(&mut self, query: &str, limit: usize) -> Vec<PictureAttachmentRow> {
        if self.index.is_none() || limit == 0 {
            return Vec::new();
        }
        let words: Vec<String> = fold_key(query)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let candidates: Vec<String> = {
            let index = self.index.as_ref().unwrap();
            index
                .attachments()
                .iter()
                .filter(|path| {
                    !paths::is_ignored(path)
                        && paths::is_picture_path(path)
                        && self.platform.can_decode_picture_format(path)
                        && {
                            let key = fold_key(path);
                            words.iter().all(|w| key.contains(w.as_str()))
                        }
                })
                .take(limit)
                .map(|p| p.to_string())
                .collect()
        };
        candidates
            .into_iter()
            .map(|path| {
                let url = self.asset_url(&path);
                let title = paths::basename(&path).to_owned();
                let folder = paths::dirname(&path).to_owned();
                PictureAttachmentRow {
                    path,
                    title,
                    folder,
                    url,
                }
            })
            .collect()
    }

    pub fn link_part(&self, target: &str, part: usize, from_path: &str) -> Option<LinkPartTarget> {
        self.index
            .as_ref()?
            .resolve_link_part(target, part, from_path)
    }

    pub fn block_text(&self, block_id: &str) -> String {
        let Some(index) = self.index.as_ref() else {
            return String::new();
        };
        let Some(r) = index.block_by_id(block_id) else {
            return String::new();
        };
        index
            .note(&r.path)
            .and_then(|n| n.blocks.get(r.block))
            .map(|b| b.text.to_string())
            .unwrap_or_default()
    }

    pub fn block_id_taken(&self, block_id: &str) -> bool {
        !block_id.is_empty()
            && self
                .index
                .as_ref()
                .is_some_and(|idx| idx.block_by_id(block_id).is_some())
    }

    pub fn linked_block_text(&self, path: &str, block_id: &str) -> String {
        let Some(index) = self.index.as_ref() else {
            return String::new();
        };
        let Some(note) = index.note(path) else {
            return String::new();
        };
        if let Some(&idx) = note.block_ids.get(block_id)
            && let Some(block) = note.blocks.get(idx)
        {
            return block.text.to_string();
        }
        self.block_text(block_id)
    }

    /// Ensure block at `line` of `path` has a `^id`, writing one if absent
    /// (`Workspace::ensureBlockId`).
    pub fn ensure_block_id(&mut self, path: &str, line: usize) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let Some(content) = self.read_vault_text(path) else {
            return String::new();
        };
        self.finish_indexing();
        let result = ensure_block_id_with(&content, line, |id| self.block_id_taken(id));
        if result.id.is_empty() {
            return String::new();
        }
        if result.content != content {
            let non_utf8 = self
                .vault
                .as_mut()
                .is_some_and(|v| is_not_utf8(v, path, &content));
            if non_utf8 {
                log::warn!("Not adding a block id to {path} - it is not UTF-8 text");
                return String::new();
            }
            let ok =
                self.vault
                    .as_mut()
                    .unwrap()
                    .write_text(path, &result.content, ChangeSource::User);
            self.process_vault_events();
            if !ok {
                return String::new();
            }
        }
        result.id
    }

    /// List templates inside `templatesFolder`, sorted case-insensitively by page title.
    pub fn templates(&self) -> Vec<TemplateInfo> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        let folder = paths::normalize(&vault.config().templates_folder);
        if folder.is_empty() {
            return Vec::new();
        }
        let prefix = format!("{folder}/");
        let mut found: Vec<String> = vault
            .markdown_files()
            .into_iter()
            .filter(|f| brulion_qt::starts_with_ignoring_case(&f.path, &prefix))
            .map(|f| f.path)
            .collect();
        found.sort_by(|a, b| {
            paths::page_title(a)
                .to_lowercase()
                .cmp(&paths::page_title(b).to_lowercase())
        });
        found
            .into_iter()
            .map(|path| TemplateInfo {
                title: paths::page_title(&path).to_owned(),
                path,
            })
            .collect()
    }

    /// Refresh cached editor input rules and block tag styles from the extensions hook.
    pub fn follow_extension_styles(&mut self) {
        self.input_rules = self.subsystems.extensions.input_rules();
        let mut styles: HashMap<String, TagStyle> = HashMap::new();
        for (tag, style) in self.subsystems.extensions.tag_styles() {
            styles.insert(tag_style_key(&tag), style);
        }
        if styles != self.tag_styles {
            self.tag_styles = styles;
            self.emit_host(HostEvent::TagStylesChanged);
        }
    }

    pub fn input_rules(&self) -> Vec<InputRule> {
        self.input_rules.clone()
    }

    pub fn tag_styles(&self) -> HashMap<String, TagStyle> {
        self.tag_styles.clone()
    }

    // ---- EditorHost: assets --------------------------------------------------------------------

    pub fn asset_url(&mut self, path: &str) -> String {
        if self.vault.is_none() || path.is_empty() {
            return String::new();
        }
        let key = paths::normalize(path);
        if !self.vault.as_ref().unwrap().reaches(&key) {
            return String::new();
        }
        if !self.data_url_assets {
            let abs = self.vault.as_ref().unwrap().absolute_path(&key);
            let mut url = file_url_from_local_path(&abs);
            if brulion_qt::ends_with_ignoring_case(&key, ".svg")
                && self.is_drawing(&key)
                && let Some(st) = self.vault.as_mut().and_then(|v| v.stat(&key))
            {
                url.push_str("?v=");
                url.push_str(&stat_version(&st));
            }
            return url;
        }
        if let Some(cached) = self.data_urls.get(&key) {
            return cached.clone();
        }
        let Some(bytes) = self.vault.as_mut().and_then(|v| v.read_binary(&key)) else {
            return String::new();
        };
        let mime = mime_for_extension(&key);
        let url = format!("data:{mime};base64,{}", base64::encode(&bytes));
        self.data_urls.insert(key.clone(), url.clone());
        if mime.starts_with("image/") {
            let header = read_picture_header(&bytes);
            if header.is_valid() {
                self.data_url_sizes
                    .insert(key, (header.shown_width(), header.shown_height()));
            }
        }
        url
    }

    /// URL for the drawing image provider (`image://drawing/<path>?v=...&dark=0|1...`).
    pub fn drawing_url(&mut self, path: &str, dark: bool) -> String {
        if self.vault.is_none() || path.is_empty() || !self.vault.as_ref().unwrap().reaches(path) {
            return String::new();
        }
        let key = paths::normalize(path);
        let version = self
            .vault
            .as_mut()
            .and_then(|v| v.stat(&key))
            .map(|st| stat_version(&st))
            .unwrap_or_default();
        let mut pictures = String::new();
        if paths::is_markdown(&key) {
            let files = if let Some((cached_v, cached_files)) = self.drawing_pictures.get(&key)
                && *cached_v == version
            {
                cached_files.clone()
            } else {
                let bytes = self.read_attachment(&key);
                let head = &bytes[..bytes.len().min(HEAD_BYTES)];
                let found = if looks_like_excalidraw_markdown(head) {
                    embedded_files(&bytes)
                } else {
                    Vec::new()
                };
                self.drawing_pictures
                    .insert(key.clone(), (version.clone(), found.clone()));
                found
            };
            for f in files {
                let picture = self.attachment_path_of(&f.link, &key);
                if picture.is_empty() {
                    continue;
                }
                let Some(pic_stat) = self.vault.as_mut().and_then(|v| v.stat(&picture)) else {
                    continue;
                };
                let abs = self
                    .vault
                    .as_ref()
                    .unwrap()
                    .absolute_path(&picture)
                    .replace('\\', "/");
                let pair = format!("{}:{abs}", f.file_id);
                pictures.push_str("&f=");
                pictures.push_str(&encode_query_value(&pair));
                pictures.push_str("&fv=");
                pictures.push_str(&stat_version(&pic_stat));
            }
        }
        let abs_drawing = self
            .vault
            .as_ref()
            .unwrap()
            .absolute_path(&key)
            .replace('\\', "/");
        let dark_flag = if dark { '1' } else { '0' };
        format!(
            "image://drawing/{}?v={}&dark={dark_flag}{pictures}",
            encode_query_value(&abs_drawing),
            encode_query_value(&version)
        )
    }

    pub fn asset_pixel_size(&mut self, path: &str) -> Option<(u32, u32)> {
        if !self.data_url_assets || self.vault.is_none() || path.is_empty() {
            return None;
        }
        let key = paths::normalize(path);
        if !self.data_urls.contains_key(&key) {
            let _ = self.asset_url(path);
        }
        self.data_url_sizes.get(&key).copied()
    }

    /// Natural pixel size of a picture or drawing (`Workspace::pictureSize`).
    pub fn picture_size(&mut self, path: &str) -> Option<(u32, u32)> {
        if self.vault.is_none() || path.is_empty() {
            return None;
        }
        if (brulion_qt::ends_with_ignoring_case(path, ".md")
            || brulion_qt::ends_with_ignoring_case(path, ".excalidraw"))
            && self.is_drawing(path)
        {
            return self.drawing_size(path);
        }
        if let Some(size) = self.asset_pixel_size(path) {
            return Some(size);
        }
        let bytes = self.read_attachment(path);
        let header = read_picture_header(&bytes);
        header
            .is_valid()
            .then(|| (header.shown_width(), header.shown_height()))
    }

    /// Save raw attachment bytes into `attachmentsFolder` (`Workspace::saveAttachment`).
    pub fn save_attachment(&mut self, file_name: &str, data: &[u8]) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let mut name = picked_file_name(file_name);
        if name.is_empty() {
            let dt = self.now();
            name = format!(
                "attachment-{:04}{:02}{:02}-{:02}{:02}{:02}",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute(),
                dt.second()
            );
        }
        name = paths::sanitize_file_name(&name);
        if paths::extension(&name).is_empty()
            && let Some(ext) = sniff_extension_from_bytes(data)
        {
            name.push('.');
            name.push_str(ext);
        }
        let folder = paths::normalize(&self.vault.as_ref().unwrap().config().attachments_folder);
        let created = self.vault.as_mut().unwrap().create_binary(
            &paths::join(&folder, &name),
            data,
            ChangeSource::User,
        );
        self.process_vault_events();
        if created.is_empty() {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not save the attachment %1: %2"
                )
                .replace("%1", &name)
                .replace("%2", &err),
            ));
        }
        created
    }

    /// Import bytes with deduplication against existing attachments (`Workspace::importAttachment`).
    pub fn import_attachment(&mut self, file_name: &str, data: &[u8]) -> String {
        if self.vault.is_none() || data.is_empty() {
            return String::new();
        }
        let folder = paths::normalize(&self.vault.as_ref().unwrap().config().attachments_folder);
        let base_path = paths::join(
            &folder,
            &paths::sanitize_file_name(&picked_file_name(file_name)),
        );
        let ext = paths::extension(&base_path).to_owned();
        let stem = base_path[..base_path.len() - ext.len()].to_owned();
        for i in 1..=50 {
            let raw = if i == 1 {
                base_path.clone()
            } else {
                format!("{stem} {i}{ext}")
            };
            let candidate = self.vault.as_ref().unwrap().existing_case(&raw);
            let Some(st) = self.vault.as_mut().unwrap().stat(&candidate) else {
                break;
            };
            if !st.is_dir
                && st.size == data.len() as i64
                && self
                    .vault
                    .as_mut()
                    .unwrap()
                    .read_binary(&candidate)
                    .is_some_and(|existing| existing == data)
            {
                self.imported_copies.remove(&candidate);
                return candidate;
            }
        }
        let stored = self.save_attachment(file_name, data);
        if !stored.is_empty() {
            self.imported_copies.insert(stored.clone());
        }
        stored
    }

    /// Import a picked local file or `file://` / `content://` URL (`Workspace::importAttachment(QUrl)`).
    pub fn import_attachment_url(&mut self, url_str: &str, max_bytes: u64) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let parsed = Url::new(url_str);
        let root_raw = self.vault.as_ref().unwrap().root_path().to_owned();
        let root = self.platform.canonical_path(&root_raw).unwrap_or(root_raw);
        let local = if parsed.is_local_file() {
            parsed.to_local_file()
        } else if parsed.scheme() == "content" {
            self.platform
                .local_path_of_document(url_str, &root)
                .unwrap_or_default()
        } else {
            String::new()
        };
        if !local.is_empty()
            && !root.is_empty()
            && let Some(abs) = self.platform.canonical_path(&local)
            && let Some(rel) = relative_under(&root, &abs)
            && !rel.is_empty()
            && (self.platform.local_file_exists(&abs)
                || self.fs.metadata(&abs).is_some_and(|m| m.is_file()))
        {
            let path = self
                .vault
                .as_ref()
                .unwrap()
                .existing_case(&paths::normalize(&rel));
            self.imported_copies.remove(&path);
            return path;
        }
        let fs_path = if !local.is_empty() {
            local
        } else if parsed.is_local_file() {
            parsed.to_local_file()
        } else {
            url_str.to_owned()
        };
        if fs_path.is_empty() {
            return String::new();
        }
        let Some(data) = self.platform.read_local_file(&fs_path, max_bytes) else {
            return String::new();
        };
        let mut name = paths::basename(&fs_path).to_owned();
        if name.is_empty() {
            name = paths::basename(&parsed.path_decoded()).to_owned();
        }
        if data.is_empty() {
            String::new()
        } else {
            self.import_attachment(&name, &data)
        }
    }

    /// Import a local file path directly (used by camera capture).
    pub fn import_attachment_local_file(&mut self, file_path: &str, max_bytes: u64) -> String {
        let url = file_url_from_local_path(file_path);
        self.import_attachment_url(&url, max_bytes)
    }

    /// Permanently delete an attachment that was newly copied by [`Self::import_attachment`] and
    /// then abandoned (`Workspace::discardImport`).
    pub fn discard_import(&mut self, path: &str) {
        if self.vault.is_none() || !self.imported_copies.remove(path) {
            return;
        }
        self.release_pdf_readers(path);
        let ok = self
            .vault
            .as_mut()
            .unwrap()
            .remove_permanently(path, ChangeSource::User);
        self.process_vault_events();
        if !ok {
            log::warn!(
                "could not remove the abandoned attachment {path}: {}",
                self.vault.as_ref().unwrap().error_string()
            );
        }
    }

    pub fn absolute_file_path(&self, path: &str) -> String {
        let Some(vault) = self.vault.as_ref() else {
            return String::new();
        };
        if path.is_empty() || !vault.reaches(path) {
            return String::new();
        }
        vault.absolute_path(&paths::normalize(path))
    }

    // ---- Vault configuration & settings note ---------------------------------------------------

    pub fn vault_config(&self) -> ValueMap {
        let cfg = self
            .vault
            .as_ref()
            .map(|v| v.config().clone())
            .unwrap_or_default();
        qtjson_object_to_value_map(&brulion_notebook::json::vault_config_json(&cfg))
    }

    /// Apply a partial settings update map (`Workspace::setConfig`).
    pub fn set_config(&mut self, map: &ValueMap) -> bool {
        let Some(vault) = self.vault.as_ref() else {
            return false;
        };
        let mut c = vault.config().clone();
        let set_folder = |key: &str, field: &mut String| {
            if let Some(val) = map.get(key) {
                *field = paths::normalize(&val.to_qstring());
            }
        };
        set_folder("journalsFolder", &mut c.journals_folder);
        set_folder("newPagesFolder", &mut c.new_pages_folder);
        set_folder("attachmentsFolder", &mut c.attachments_folder);
        set_folder("templatesFolder", &mut c.templates_folder);
        set_folder("journalTemplate", &mut c.journal_template);
        set_folder("weeklyFolder", &mut c.weekly_folder);
        set_folder("weeklyTemplate", &mut c.weekly_template);
        set_folder("monthlyFolder", &mut c.monthly_folder);
        set_folder("monthlyTemplate", &mut c.monthly_template);

        if let Some(val) = map.get("weeklyFileFormat") {
            let fmt = val.to_qstring().trim().to_owned();
            if !is_usable_format(Period::Week, &fmt) {
                return false;
            }
            c.weekly_file_format = fmt;
        }
        if let Some(val) = map.get("monthlyFileFormat") {
            let fmt = val.to_qstring().trim().to_owned();
            if !is_usable_format(Period::Month, &fmt) {
                return false;
            }
            c.monthly_file_format = fmt;
        }
        if let Some(val) = map.get("journalFileFormat") {
            let fmt = val.to_qstring().trim().to_owned();
            if !is_usable_journal_format(&fmt) {
                return false;
            }
            c.journal_file_format = fmt;
        }
        if let Some(val) = map.get("defaultReminderTime") {
            let Some(t) = parse_hh_mm(&val.to_qstring()) else {
                return false;
            };
            c.default_reminder_time = t;
        }
        if let Some(val) = map.get("weekStartsOn") {
            let day = match val {
                Value::Int(n) => *n,
                Value::Double(d) => *d as i64,
                Value::String(s) => s.trim().parse::<i64>().unwrap_or(0),
                _ => 0,
            };
            if !(1..=7).contains(&day) {
                return false;
            }
            c.week_starts_on = day as u8;
        }
        if let Some(val) = map.get("journalMode") {
            let Some(mode) = parse_note_mode(&val.to_qstring()) else {
                return false;
            };
            c.journal_mode = mode;
        }
        if let Some(val) = map.get("pageMode") {
            let Some(mode) = parse_note_mode(&val.to_qstring()) else {
                return false;
            };
            c.page_mode = mode;
        }
        if let Some(val) = map.get("flashcards") {
            let Value::Map(fc_map) = val else {
                return false;
            };
            if !apply_flashcards_config(&mut c.flashcards, fc_map) {
                return false;
            }
        }
        if let Some(val) = map.get("themePage") {
            let theme = paths::normalize(&val.to_qstring());
            if !theme.is_empty() && (!paths::is_markdown(&theme) || paths::is_ignored(&theme)) {
                return false;
            }
            c.theme_page = theme;
        }
        if same_vault_config(&c, vault.config()) {
            return true;
        }
        let ok = self.vault.as_mut().unwrap().save_config(&c);
        self.process_vault_events();
        if !ok {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not save the notebook settings: %1"
                )
                .replace("%1", &err),
            ));
            return false;
        }
        true
    }

    pub fn config_warnings(&self) -> Vec<String> {
        self.vault
            .as_ref()
            .map(|v| v.config_warnings().to_vec())
            .unwrap_or_default()
    }

    pub fn config_from_obsidian(&self) -> Vec<String> {
        self.vault
            .as_ref()
            .map(|v| v.config_adopted_from_obsidian().to_vec())
            .unwrap_or_default()
    }

    pub fn settings_note(&self) -> String {
        self.vault
            .as_ref()
            .map(|v| v.settings_note().to_owned())
            .unwrap_or_default()
    }

    pub fn notebook_layout(&self) -> String {
        self.vault
            .as_ref()
            .map(|v| block_of(v.settings_note_text()))
            .unwrap_or_default()
    }

    /// Move `.brulion/config.json` settings into the notebook's settings note
    /// (`Workspace::moveSettingsToNote`).
    pub fn move_settings_to_note(&mut self) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let mut path = self.vault.as_ref().unwrap().settings_note().to_owned();
        let mut names: Vec<&'static str> = note_names().to_vec();
        let preferred = note_name(&self.language);
        if let Some(pos) = names.iter().position(|&n| n == preferred) {
            names.remove(pos);
            names.insert(0, preferred);
        }
        if path.is_empty() {
            for candidate in &names {
                if !self.exists(candidate) {
                    path = (*candidate).to_owned();
                    break;
                }
            }
        }
        if path.is_empty() {
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Pages named “%1” are there already: rename one to move the settings into a note."
                )
                .replace("%1", &names.join("”, “")),
            ));
            return String::new();
        }
        let before = if self.exists(&path) {
            self.read_vault_text(&path).unwrap_or_default()
        } else {
            String::new()
        };
        let config_json = self.vault.as_ref().unwrap().config_json();
        let note = migrated_note(&config_json, &before, &self.language);
        if note != before && !self.write(&path, &note) {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not save the notebook settings: %1"
                )
                .replace("%1", &err),
            ));
            return String::new();
        }
        path
    }

    /// Persist settings adopted from `.obsidian/` into `.brulion/config.json`.
    pub fn save_adopted_config(&mut self) -> bool {
        let Some(cfg) = self.vault.as_ref().map(|v| v.config().clone()) else {
            return false;
        };
        let ok = self.vault.as_mut().unwrap().save_config(&cfg);
        self.process_vault_events();
        if !ok {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not save the notebook settings: %1"
                )
                .replace("%1", &err),
            ));
            return false;
        }
        true
    }

    pub fn undo_mark(&mut self, path: &str, mark: &str, on: bool) -> bool {
        match mark {
            "pinned" => self.subsystems.chats.set_pinned(path, !on),
            "archived" => self.subsystems.chats.set_archived(path, !on),
            "settled" => {
                if on {
                    self.subsystems.code_threads.unsettle(path)
                } else {
                    self.subsystems.code_threads.settle(path)
                }
            }
            "snoozed" => self.subsystems.code_threads.wake(path),
            _ => false,
        }
    }

    // ---- Navigation & routes -------------------------------------------------------------------

    pub fn navigate(&mut self, route: &ValueMap, new_pane: bool) {
        let resolved = self.resolve_route(route);
        self.emit(WorkspaceEvent::NavigationRequested {
            route: resolved,
            new_pane,
        });
    }

    /// Resolve a route map (`tag` → page, moved `blockId`, `linkPart`, unresolved `target`)
    /// (`Workspace::resolveRoute`).
    pub fn resolve_route(&mut self, route: &ValueMap) -> ValueMap {
        let view = route.get("view").map(Value::to_qstring).unwrap_or_default();
        let overview = matches!(route.get("overview"), Some(Value::Bool(true)));
        if view == "tag" && !overview && self.vault.is_some() {
            let tag = route.get("tag").map(Value::to_qstring).unwrap_or_default();
            let path = self.tag_page(&tag);
            if !path.is_empty() {
                let mut out = ValueMap::new();
                out.insert("view".into(), Value::String("page".into()));
                out.insert("path".into(), Value::String(path));
                out.insert("fromTag".into(), Value::String(tag));
                return out;
            }
            return route.clone();
        }
        if view != "page" || self.vault.is_none() {
            return route.clone();
        }
        let block_id = route
            .get("blockId")
            .map(Value::to_qstring)
            .unwrap_or_default();
        let path = route.get("path").map(Value::to_qstring).unwrap_or_default();
        if !path.is_empty() {
            if block_id.is_empty() || self.index.is_none() {
                return route.clone();
            }
            self.finish_indexing();
            let index = self.index.as_ref().unwrap();
            let Some(note) = index.note(&path) else {
                return route.clone();
            };
            if note.block_ids.contains_key(&block_id) {
                return route.clone();
            }
            if let Some(r) = index.block_by_id(&block_id)
                && r.path.as_ref() != path
            {
                let mut moved = route.clone();
                moved.insert("path".into(), Value::String(r.path.to_string()));
                moved.remove("target");
                return moved;
            }
            return route.clone();
        }

        self.finish_indexing();

        if let Some(part_val) = route.get("linkPart") {
            let part_num = match part_val {
                Value::Int(n) => usize::try_from(*n).unwrap_or(0),
                Value::Double(d) if *d >= 0.0 => *d as usize,
                _ => 0,
            };
            let target = route
                .get("linkTarget")
                .map(Value::to_qstring)
                .unwrap_or_default();
            let from = route.get("from").map(Value::to_qstring).unwrap_or_default();
            let Some(part) = self
                .index
                .as_ref()
                .and_then(|idx| idx.resolve_link_part(&target, part_num, &from))
            else {
                return ValueMap::new();
            };
            let mut out = ValueMap::new();
            match part.kind {
                LinkPartTargetKind::Page => {
                    out.insert("view".into(), Value::String("page".into()));
                    out.insert("path".into(), Value::String(part.path));
                }
                LinkPartTargetKind::Folder => {
                    out.insert("view".into(), Value::String("allPages".into()));
                    out.insert("path".into(), Value::String(part.path));
                }
                LinkPartTargetKind::New => {
                    let new_path = self.new_page_path(&part.prefix);
                    if new_path.is_empty() {
                        return ValueMap::new();
                    }
                    out.insert("view".into(), Value::String("page".into()));
                    out.insert("path".into(), Value::String(new_path));
                    out.insert("target".into(), Value::String(part.prefix));
                }
            }
            return out;
        }

        let mut out = route.clone();
        if !block_id.is_empty()
            && let Some(r) = self
                .index
                .as_ref()
                .and_then(|idx| idx.block_by_id(&block_id))
        {
            out.insert("path".into(), Value::String(r.path.to_string()));
            return out;
        }
        let target = route
            .get("target")
            .map(Value::to_qstring)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if target.is_empty() {
            return out;
        }
        let mut resolved = self.resolve_link(&target, "");
        if resolved.is_empty() {
            resolved = self.new_page_path(&target);
        }
        if !resolved.is_empty() {
            out.insert("path".into(), Value::String(resolved));
        }
        out
    }

    /// Resolve a `#tag` (or `[[tag]]`) to its page path (`Workspace::tagPage`).
    pub fn tag_page(&mut self, raw_tag: &str) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let mut tag = raw_tag.trim().to_owned();
        if let Some(stripped) = tag.strip_prefix('#') {
            tag = stripped.to_owned();
        }
        if tag.starts_with("[[") && tag.ends_with("]]") && tag.len() >= 4 {
            tag = tag[2..tag.len() - 2].trim().to_owned();
        }
        while tag.ends_with('/') {
            tag.pop();
        }
        if tag.trim().is_empty() {
            return String::new();
        }
        self.finish_indexing();
        if let Some(index) = self.index.as_ref() {
            if let Some(page) = index.resolve_tag(&tag) {
                return page.to_string();
            }
            let key = nfc(&tag).to_lowercase();
            let tags = index.tags();
            if let Some(found) = tags.iter().find(|t| t.tag == key)
                && !found.display.is_empty()
            {
                tag = found.display.clone();
            }
        }
        self.new_page_path(&tag)
    }

    pub fn new_page_path(&self, target: &str) -> String {
        self.vault
            .as_ref()
            .map(|v| new_page_path(v, target))
            .unwrap_or_default()
    }

    /// Open an external URL or emit an automation URI event (`Workspace::openUrl`).
    pub fn open_url(&mut self, url_str: &str) {
        let parsed = Url::new(url_str);
        let scheme = parsed.scheme().to_lowercase();
        if scheme == "brulion" || scheme == "web+brulion" {
            self.emit(WorkspaceEvent::AutomationUriRequested(parsed.to_encoded()));
            return;
        }
        if !parsed.is_valid() || !matches!(scheme.as_str(), "http" | "https" | "mailto") {
            log::warn!("Refusing to open {scheme} link");
            return;
        }
        self.platform.open_url(&parsed.to_encoded());
    }

    // ---- Pages ---------------------------------------------------------------------------------

    /// Create a page `title` in `folder` (`None`: `newPagesFolder`, `Some("")`: root) with optional
    /// mode (`"outline"` / `"document"` / `""`) (`Workspace::createPage`).
    pub fn create_page(&mut self, title: &str, folder: Option<&str>, mode: &str) -> String {
        let Some(vault) = self.vault.as_mut() else {
            return String::new();
        };
        let page = create_page(
            vault,
            title,
            folder,
            parse_note_mode(mode),
            "",
            ChangeSource::User,
        );
        self.process_vault_events();
        if page.existing {
            self.emit(WorkspaceEvent::NoticeOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "“%1” is the page “%2” (names that differ only in letter case are the same page)."
                )
                .replace("%1", paths::page_title(&page.wanted))
                .replace("%2", paths::page_title(&page.path)),
            ));
        } else if page.problem.kind == brulion_notebook::pages::PathProblemKind::Failed {
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!("brulion::shell::Workspace", "Could not create the page: %1")
                    .replace("%1", &page.problem.detail),
            ));
        }
        page.path
    }

    /// Move a page or folder to the trash (`Workspace::deletePage`).
    pub fn delete_page(&mut self, raw_path: &str) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let path = paths::normalize(raw_path);
        if path.is_empty() || !self.exists(&path) {
            return String::new();
        }
        self.release_pdf_readers(&path);
        let deleted = delete_path(self.vault.as_mut().unwrap(), &path, ChangeSource::User);
        self.process_vault_events();
        if deleted.trash_path.is_empty() {
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not move “%1” to the trash: %2"
                )
                .replace("%1", paths::page_title(&path))
                .replace("%2", &deleted.problem.detail),
            ));
            return String::new();
        }
        self.forget_path(&path);
        if deleted.folder {
            self.notify_folder_change(vec![path], true);
        }
        deleted.trash_path
    }

    /// Restore a file or folder from the trash (`Workspace::restore`).
    pub fn restore(&mut self, trash_path: &str) -> String {
        let Some(vault) = self.vault.as_mut() else {
            return String::new();
        };
        let path = vault.restore(trash_path, ChangeSource::User);
        self.process_vault_events();
        if path.is_empty() {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not restore the file: %1"
                )
                .replace("%1", &err),
            ));
        } else if let Some(st) = self.vault.as_mut().and_then(|v| v.stat(&path))
            && st.is_dir
        {
            self.notify_folder_change(vec![path.clone()], true);
        }
        path
    }

    // ---- Journals, periodic notes & capture ----------------------------------------------------

    pub fn journal_path(&self, date: &str) -> String {
        let Some(d) = parse_iso_date(date) else {
            return String::new();
        };
        let cfg = self
            .vault
            .as_ref()
            .map(|v| dialect_config(v.config()))
            .unwrap_or_default();
        journal_path_for_date(d, &cfg, brulion_dates::QtLocale::C)
    }

    pub fn journal_file_for(&mut self, date: &str) -> String {
        let (Some(vault), Some(d)) = (self.vault.as_mut(), parse_iso_date(date)) else {
            return String::new();
        };
        journal_file_for(vault, d)
    }

    pub fn periodic_note(&mut self, period: &str, date: &str) -> ValueMap {
        let (Some(p), Some(d)) = (parse_period_name(period), parse_iso_date(date)) else {
            return ValueMap::new();
        };
        if self.vault.is_none() {
            return ValueMap::new();
        }
        let Some(start) = period_start(p, d) else {
            return ValueMap::new();
        };
        let path = periodic_file_for(self.vault.as_mut().unwrap(), p, d);
        if path.is_empty() {
            return ValueMap::new();
        }
        let periodic_cfg = self.vault.as_ref().unwrap().config().periodic();
        let tpl = template_path(p, &periodic_cfg);
        let tpl_exists = !tpl.is_empty() && self.exists(&tpl);
        let abs = self.vault.as_ref().unwrap().absolute_path(&path);
        let exists = self.exists(&path) || self.fs.metadata(&abs).is_some_and(|m| m.exists());

        let mut out = ValueMap::new();
        out.insert("period".into(), Value::String(period_name(p).into()));
        out.insert("start".into(), Value::String(iso_date(start)));
        out.insert(
            "end".into(),
            Value::String(period_end(p, d).map(iso_date).unwrap_or_default()),
        );
        out.insert(
            "week".into(),
            Value::Int(if p == Period::Week {
                i64::from(iso_week(start).week)
            } else {
                0
            }),
        );
        out.insert("path".into(), Value::String(path));
        out.insert("exists".into(), Value::Bool(exists));
        out.insert(
            "label".into(),
            Value::String(period_label(p, start, self.ui_locale())),
        );
        out.insert(
            "template".into(),
            Value::String(if tpl_exists { tpl } else { String::new() }),
        );
        out
    }

    pub fn periodic_note_of(&mut self, path: &str) -> ValueMap {
        if self.vault.is_none() || path.is_empty() {
            return ValueMap::new();
        }
        let periodic_cfg = self.vault.as_ref().unwrap().config().periodic();
        let Some(note) = periodic_note_from_path(path, &periodic_cfg) else {
            return ValueMap::new();
        };
        let mut out = self.periodic_note(period_name(note.period), &iso_date(note.start));
        let norm = paths::normalize(path);
        let abs = self.vault.as_ref().unwrap().absolute_path(&norm);
        let exists = self.exists(&norm) || self.fs.metadata(&abs).is_some_and(|m| m.exists());
        out.insert("path".into(), Value::String(norm));
        out.insert("exists".into(), Value::Bool(exists));
        out
    }

    pub fn parse_period(&self, period: &str, text: &str) -> String {
        let Some(p) = parse_period_name(period) else {
            return String::new();
        };
        let cfg = self
            .vault
            .as_ref()
            .map(|v| v.config().clone())
            .unwrap_or_default();
        let week_start = dialect_config(&cfg).week_starts_on;
        let periodic_cfg = cfg.periodic();
        parse_period_phrase(
            p,
            text,
            &self.now_with_zone(),
            week_start,
            self.ui_locale(),
            Some(&periodic_cfg),
        )
        .map(iso_date)
        .unwrap_or_default()
    }

    pub fn periodic_note_starts(&self, period: &str, from: &str, to: &str) -> Vec<String> {
        let (Some(vault), Some(p), Some(a), Some(b)) = (
            self.vault.as_ref(),
            parse_period_name(period),
            parse_iso_date(from),
            parse_iso_date(to),
        ) else {
            return Vec::new();
        };
        if a > b {
            return Vec::new();
        }
        let Some(first) = period_start(p, a) else {
            return Vec::new();
        };
        let periodic_cfg = vault.config().periodic();
        let mut out: Vec<String> = vault
            .markdown_files()
            .into_iter()
            .filter_map(|f| date_from_path(p, &f.path, &periodic_cfg))
            .filter(|&start| start >= first && start <= b)
            .map(iso_date)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    pub fn ensure_journal(&mut self, date: &str) -> String {
        let Some(d) = parse_iso_date(date) else {
            return String::new();
        };
        if self.vault.is_none() {
            return String::new();
        }
        let now = self.now_with_zone();
        let locale = self.ui_locale();
        let journal = ensure_journal(
            self.vault.as_mut().unwrap(),
            d,
            &now,
            locale,
            ChangeSource::User,
        );
        self.process_vault_events();
        if journal.path.is_empty() {
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not create the journal page: %1"
                )
                .replace("%1", &journal.error),
            ));
        }
        journal.path
    }

    pub fn capture_to_journal(&mut self, text: &str) -> String {
        let block = block_from_text(text);
        if block.is_empty() || self.vault.is_none() {
            return String::new();
        }
        self.append_to_todays_journal(&block)
    }

    pub fn quick_capture(&mut self, text: &str) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let now = self.now_with_zone();
        let week_start = dialect_config(self.vault.as_ref().unwrap().config()).week_starts_on;
        let line = build_capture_line(text, Some(&now), week_start, self.ui_locale());
        if line.kind == CaptureKind::Empty {
            return String::new();
        }
        self.append_to_todays_journal(&line.block)
    }

    pub fn quick_capture_preview(&self, text: &str) -> ValueMap {
        let locale = self.ui_locale();
        let now = self.now_with_zone();
        let week_start = self
            .vault
            .as_ref()
            .map(|v| dialect_config(v.config()).week_starts_on)
            .unwrap_or(Weekday::Monday);
        let line = build_capture_line(text, Some(&now), week_start, locale);
        let first_line = line.block.split('\n').next().unwrap_or("").to_owned();
        let mut out = ValueMap::new();
        out.insert(
            "kind".into(),
            Value::String(capture_kind_name(line.kind).into()),
        );
        out.insert("text".into(), Value::String(line.text));
        if let Some(when) = line.when {
            out.insert("date".into(), Value::String(iso_date(when.date)));
            out.insert(
                "time".into(),
                Value::String(
                    when.time
                        .map(|t| format!("{:02}:{:02}", t.hour(), t.minute()))
                        .unwrap_or_default(),
                ),
            );
            out.insert(
                "when".into(),
                Value::String(format_human(&when, locale, Some(now.datetime.date()))),
            );
        } else {
            out.insert("date".into(), Value::String(String::new()));
            out.insert("time".into(), Value::String(String::new()));
            out.insert("when".into(), Value::String(String::new()));
        }
        out.insert("line".into(), Value::String(first_line));
        out
    }

    pub fn append_journal_blocks(&mut self, blocks: &str) -> String {
        self.append_to_todays_journal(blocks)
    }

    fn append_to_todays_journal(&mut self, block: &str) -> String {
        if self.vault.is_none() || block.trim().is_empty() {
            return String::new();
        }
        let today = iso_date(self.now().date());
        let path = self.ensure_journal(&today);
        if path.is_empty() {
            return String::new();
        }
        let Some(text) = self.read_vault_text(&path) else {
            return String::new();
        };
        if is_not_utf8(self.vault.as_mut().unwrap(), &path, &text) {
            log::warn!("Not appending to {path} - it is not UTF-8 text");
            return String::new();
        }
        let content = append_block(&text, block);
        if self.write(&path, &content) {
            path
        } else {
            String::new()
        }
    }

    // ---- Sidebar lists & fold state ------------------------------------------------------------

    fn stored_list(&self, key: &str) -> Vec<String> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        match vault.store_ref().get(key) {
            JsonValue::Array(items) => items
                .into_iter()
                .filter_map(|v| match v {
                    JsonValue::String(s) => Some(s.as_str().to_owned()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn store_list(&mut self, key: &str, list: &[String]) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let arr: Vec<JsonValue> = list.iter().map(|s| JsonValue::from(s.as_str())).collect();
        vault.store().set(key, JsonValue::Array(arr));
    }

    fn existing_page_entries(&mut self, paths_list: &[String]) -> Vec<PageEntry> {
        let mut out = Vec::new();
        for p in paths_list {
            if self.exists(p) {
                out.push(PageEntry {
                    path: p.clone(),
                    title: paths::page_title(p).to_owned(),
                });
            }
        }
        out
    }

    pub fn favorites(&mut self) -> Vec<PageEntry> {
        let list = self.stored_list(KEY_FAVORITES);
        self.existing_page_entries(&list)
    }

    pub fn recent_pages(&mut self) -> Vec<PageEntry> {
        let list = self.stored_list(KEY_RECENT_PAGES);
        self.existing_page_entries(&list)
    }

    pub fn is_favorite(&self, path: &str) -> bool {
        let norm = paths::normalize(path);
        self.stored_list(KEY_FAVORITES).contains(&norm)
    }

    pub fn set_favorite(&mut self, raw_path: &str, favorite: bool) {
        let path = paths::normalize(raw_path);
        if path.is_empty() {
            return;
        }
        let mut list = self.stored_list(KEY_FAVORITES);
        if list.contains(&path) == favorite {
            return;
        }
        if favorite {
            list.push(path);
        } else {
            list.retain(|p| p != &path);
        }
        self.store_list(KEY_FAVORITES, &list);
        self.emit(WorkspaceEvent::FavoritesChanged);
    }

    pub fn toggle_favorite(&mut self, path: &str) {
        let fav = self.is_favorite(path);
        self.set_favorite(path, !fav);
    }

    pub fn note_page_opened(&mut self, raw_path: &str) {
        let path = paths::normalize(raw_path);
        if path.is_empty() || !self.exists(&path) {
            return;
        }
        let mut list = self.stored_list(KEY_RECENT_PAGES);
        if list.first().is_some_and(|p| p == &path) {
            return;
        }
        list.retain(|p| p != &path);
        list.insert(0, path);
        list.truncate(MAX_RECENT_PAGES);
        self.store_list(KEY_RECENT_PAGES, &list);
        self.emit(WorkspaceEvent::RecentPagesChanged);
    }

    pub fn fold_state(&self, path: &str) -> Vec<usize> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        let key = fold_state_key(&paths::normalize(path));
        match vault.store_ref().get(&key) {
            JsonValue::Array(items) => items
                .into_iter()
                .filter_map(|v| match v {
                    JsonValue::Integer(n) if n >= 0 => usize::try_from(n).ok(),
                    JsonValue::Double(d) if d.is_finite() && d >= 0.0 => Some(d as usize),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn set_fold_state(&mut self, raw_path: &str, lines: &[usize]) {
        let path = paths::normalize(raw_path);
        if self.vault.is_none() || path.is_empty() {
            return;
        }
        let mut sorted: Vec<usize> = lines.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let key = fold_state_key(&path);
        let store = self.vault.as_mut().unwrap().store();
        if sorted.is_empty() {
            store.remove(&key);
            return;
        }
        let arr: Vec<JsonValue> = sorted
            .into_iter()
            .map(|l| JsonValue::Integer(l as i64))
            .collect();
        store.set(&key, JsonValue::Array(arr));
    }

    pub(crate) fn forget_path(&mut self, path: &str) {
        let prefix = format!("{path}/");
        if let Some(vault) = self.vault.as_mut() {
            let store = vault.store();
            store.remove(&fold_state_key(path));
            store.remove_prefix(&fold_state_key(&prefix));
        }
        for (key, is_fav) in [(KEY_FAVORITES, true), (KEY_RECENT_PAGES, false)] {
            let mut list = self.stored_list(key);
            let before = list.len();
            list.retain(|p| p != path && !p.starts_with(&prefix));
            if list.len() != before {
                self.store_list(key, &list);
                self.emit(if is_fav {
                    WorkspaceEvent::FavoritesChanged
                } else {
                    WorkspaceEvent::RecentPagesChanged
                });
            }
        }
    }

    fn rename_path_in_lists(&mut self, old_path: &str, new_path: &str) {
        if let Some(vault) = self.vault.as_mut() {
            let store = vault.store();
            let old_key = fold_state_key(old_path);
            let folds = store.get(&old_key);
            if !matches!(folds, JsonValue::Undefined) {
                store.remove(&old_key);
                store.set(&fold_state_key(new_path), folds);
            }
        }
        for (key, is_fav) in [(KEY_FAVORITES, true), (KEY_RECENT_PAGES, false)] {
            let mut list = self.stored_list(key);
            let Some(pos) = list.iter().position(|p| p == old_path) else {
                continue;
            };
            list[pos] = new_path.to_owned();
            let mut seen = HashSet::new();
            list.retain(|p| seen.insert(p.clone()));
            self.store_list(key, &list);
            self.emit(if is_fav {
                WorkspaceEvent::FavoritesChanged
            } else {
                WorkspaceEvent::RecentPagesChanged
            });
        }
    }

    /// React to foreground/background lifecycle transitions (`Workspace::applicationStateChanged`).
    pub fn application_state_changed(&mut self, state: ApplicationState) {
        let active = state == ApplicationState::Active;
        self.subsystems.github.set_app_active(active);
        self.subsystems.calendars.set_app_active(active);
        if !active {
            if self.cache_keeper.is_some() {
                self.emit_host(HostEvent::SaveOpenEditorsRequested);
                self.wait_for_writes();
                self.save_index_cache_if_dirty();
            }
            self.was_inactive = true;
            return;
        }
        self.subsystems.backups.application_active();
        if !self.platform.is_wasm() && std::mem::take(&mut self.was_inactive) {
            if let Some(vault) = self.vault.as_mut() {
                let _ = vault.rescan();
            }
            self.process_vault_events();
            self.subsystems.reminders.resend_soon();
        }
    }

    /// Quick-switcher page suggestions (`Workspace::switcherPages`).
    pub fn switcher_pages(&mut self, query: &str, limit: usize) -> Vec<SwitcherEntry> {
        if self.vault.is_none() || limit == 0 {
            return Vec::new();
        }
        let mut out: Vec<SwitcherEntry> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut candidates: Vec<(String, String)> = Vec::new();

        let q = query.trim();
        if q.is_empty() {
            for path in self.stored_list(KEY_RECENT_PAGES) {
                if self.exists(&path) {
                    candidates.push((path, String::new()));
                }
            }
        }
        if let Some(index) = self.index.as_ref() {
            for s in index.suggest_pages(q, limit) {
                candidates.push((s.path.to_string(), s.alias));
            }
            if !q.is_empty() {
                let key = fold_key(q);
                for path in index.attachments().iter() {
                    if is_encrypted_note_path(path)
                        && fold_key(paths::basename(path)).contains(&key)
                    {
                        candidates.push((path.to_string(), String::new()));
                    }
                }
            }
        }

        for (path, alias) in candidates {
            if out.len() >= limit || !seen.insert(path.clone()) || paths::is_ignored(&path) {
                continue;
            }
            let folder = paths::dirname(&path).to_owned();
            let subtitle = if alias.is_empty() {
                folder
            } else if folder.is_empty() {
                alias
            } else {
                format!("{alias} · {folder}")
            };
            let is_journal = !self.journal_date(&path).is_empty();
            let icon = self.page_icon(&path);
            let encrypted = is_encrypted_note_path(&path);
            let title = if encrypted {
                self.subsystems.encryption.page_name(&path)
            } else {
                paths::page_title(&path).to_owned()
            };
            let default_icon = if is_journal {
                "calendar"
            } else if encrypted {
                "lock"
            } else {
                "file-text"
            };
            let (icon_name, emoji) = match icon.kind {
                PageIconKind::App => (icon.name, String::new()),
                PageIconKind::Emoji => (default_icon.into(), icon.name),
                PageIconKind::None => (default_icon.into(), String::new()),
            };
            out.push(SwitcherEntry {
                title,
                subtitle,
                icon: icon_name,
                emoji,
                path,
            });
        }
        out
    }

    /// Expose `picture_mime_for_format` convenience check.
    pub fn picture_mime(format: &str) -> String {
        picture_mime_for_format(format)
    }
}

// ---- SharedWorkspace: Rc<RefCell<Workspace>> implementing EditorHost ---------------------------

/// Shared handle to a [`Workspace`] that implements [`EditorHost`] for
/// [`brulion_app_editor::controller::PageController`].
#[derive(Debug, Clone)]
pub struct SharedWorkspace(pub Rc<RefCell<Workspace>>);

impl SharedWorkspace {
    pub fn new(workspace: Workspace) -> Self {
        Self(Rc::new(RefCell::new(workspace)))
    }

    pub fn borrow(&self) -> std::cell::Ref<'_, Workspace> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> std::cell::RefMut<'_, Workspace> {
        self.0.borrow_mut()
    }
}

impl EditorHost for SharedWorkspace {
    fn read(&self, path: &str) -> Option<String> {
        self.0.borrow_mut().read(path)
    }

    fn write(&self, path: &str, content: &str) -> bool {
        self.0.borrow_mut().write(path, content)
    }

    fn write_if_unchanged(&self, path: &str, content: &str, expected: &str) -> WriteResult {
        self.0
            .borrow_mut()
            .write_if_unchanged(path, content, expected)
    }

    fn write_if_unchanged_async(&self, path: &str, content: &str, expected: &str) -> AsyncWrite {
        self.0
            .borrow_mut()
            .write_if_unchanged_async(path, content, expected)
    }

    fn take_write_result(&self, ticket: u64) -> Option<WriteResult> {
        self.0.borrow_mut().take_write_result(ticket)
    }

    fn wait_for_writes(&self) {
        self.0.borrow_mut().wait_for_writes();
    }

    fn holds_text(&self, path: &str, text: &str) -> bool {
        self.0.borrow().holds_text(path, text)
    }

    fn request_save_open_editors(&self) {
        self.0
            .borrow_mut()
            .emit_host(HostEvent::SaveOpenEditorsRequested);
    }

    fn editor_opened(&self, path: &str) {
        self.0.borrow_mut().editor_opened(path);
    }

    fn editor_closed(&self, path: &str) {
        self.0.borrow_mut().editor_closed(path);
    }

    fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion> {
        self.0.borrow().suggest_pages(prefix, limit)
    }

    fn suggest_blocks(&self, text: &str, limit: usize) -> Vec<BlockSuggestion> {
        self.0.borrow().suggest_blocks(text, limit)
    }

    fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
        self.0.borrow().suggest_tags(prefix, limit)
    }

    fn property_keys(&self) -> Vec<PropertyKeyInfo> {
        self.0.borrow().property_keys()
    }

    fn property_values(&self, key: &str, prefix: &str, limit: usize) -> Vec<PropertyValueCount> {
        self.0.borrow().property_values(key, prefix, limit)
    }

    fn resolve_link(&self, target: &str, from_path: &str) -> String {
        self.0.borrow().resolve_link(target, from_path)
    }

    fn page_icon(&self, path: &str) -> PageIcon {
        self.0.borrow().page_icon(path)
    }

    fn link_target(&self, path: &str, from_path: &str) -> String {
        self.0.borrow().link_target(path, from_path)
    }

    fn link_part(&self, target: &str, part: usize, from_path: &str) -> Option<LinkPartTarget> {
        self.0.borrow().link_part(target, part, from_path)
    }

    fn block_text(&self, block_id: &str) -> String {
        self.0.borrow().block_text(block_id)
    }

    fn block_id_taken(&self, block_id: &str) -> bool {
        self.0.borrow().block_id_taken(block_id)
    }

    fn linked_block_text(&self, path: &str, block_id: &str) -> String {
        self.0.borrow().linked_block_text(path, block_id)
    }

    fn finish_indexing(&self) {
        self.0.borrow_mut().finish_indexing();
    }

    fn ensure_block_id(&self, path: &str, line: usize) -> String {
        self.0.borrow_mut().ensure_block_id(path, line)
    }

    fn templates(&self) -> Vec<TemplateInfo> {
        self.0.borrow().templates()
    }

    fn has_task_index(&self) -> bool {
        self.0.borrow().index.is_some()
    }

    fn task_dependency(&self, id: &str) -> Option<TaskDependencyView> {
        let ws = self.0.borrow();
        let index = ws.index.as_ref()?;
        let task = first_task_with_id(index, id)?;
        Some(TaskDependencyView {
            text: task.task.text.clone(),
            open: !matches!(
                task.task.status,
                brulion_markdown::TaskStatus::Done | brulion_markdown::TaskStatus::Cancelled
            ),
        })
    }

    fn index_state(&self) -> Option<(u64, i64)> {
        let ws = self.0.borrow();
        ws.index.as_ref().map(|idx| (idx.serial(), idx.version()))
    }

    fn index_changes_since(&self, version: i64) -> IndexChanges {
        let ws = self.0.borrow();
        let Some(index) = ws.index.as_ref() else {
            return IndexChanges::default();
        };
        let diff = index.changes_since(version);
        IndexChanges {
            complete: diff.complete,
            notes: diff.notes.into_iter().map(|p| p.to_string()).collect(),
            names: diff.names,
        }
    }

    fn task_status_history(&self) -> bool {
        self.0.borrow().task_status_history()
    }

    fn has_task_id(&self, id: &str) -> bool {
        self.0
            .borrow()
            .index
            .as_ref()
            .is_some_and(|idx| idx.has_task_id(id))
    }

    fn first_task_with_id(&self, id: &str) -> Option<EditorTaskPlace> {
        let ws = self.0.borrow();
        let place = first_task_with_id(ws.index.as_ref()?, id)?;
        Some(EditorTaskPlace {
            path: place.path,
            line: place.line,
        })
    }

    fn running_clock_paths(&self) -> Vec<String> {
        let ws = self.0.borrow();
        let Some(index) = ws.index.as_ref() else {
            return Vec::new();
        };
        running_clock_places(index)
            .into_iter()
            .map(|p| p.path)
            .collect()
    }

    fn task_relations(&self, path: &str, line: usize) -> ValueMap {
        let ws = self.0.borrow();
        let Some(index) = ws.index.as_ref() else {
            return ValueMap::new();
        };
        task_relations(index, path, line)
    }

    fn dependency_candidates(
        &self,
        text: &str,
        exclude_path: &str,
        exclude_line: Option<usize>,
        limit: usize,
    ) -> Vec<ValueMap> {
        let ws = self.0.borrow();
        let Some(index) = ws.index.as_ref() else {
            return Vec::new();
        };
        let exclude = exclude_line
            .filter(|_| !exclude_path.is_empty())
            .map(|line| (exclude_path, line));
        dependency_candidates(index, text, exclude, limit)
            .into_iter()
            .filter_map(|v| match v {
                Value::Map(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn asset_url(&self, path: &str) -> String {
        self.0.borrow_mut().asset_url(path)
    }

    fn drawing_url(&self, path: &str, dark: bool) -> String {
        self.0.borrow_mut().drawing_url(path, dark)
    }

    fn asset_pixel_size(&self, path: &str) -> Option<(u32, u32)> {
        self.0.borrow_mut().asset_pixel_size(path)
    }

    fn can_decode_picture(&self, path: &str) -> bool {
        self.0.borrow().can_decode_picture(path)
    }

    fn can_decode_format(&self, file_name: &str) -> bool {
        self.0
            .borrow()
            .platform
            .can_decode_picture_format(file_name)
    }

    fn has_app_icon(&self, name: &str) -> bool {
        self.0.borrow().platform.has_app_icon(name)
    }

    fn is_drawing(&self, path: &str) -> bool {
        self.0.borrow_mut().is_drawing(path)
    }

    fn drawing_size(&self, path: &str) -> Option<(u32, u32)> {
        self.0.borrow_mut().drawing_size(path)
    }

    fn save_attachment(&self, file_name: &str, data: &[u8]) -> String {
        self.0.borrow_mut().save_attachment(file_name, data)
    }

    fn import_attachment(&self, file_name: &str, data: &[u8]) -> String {
        self.0.borrow_mut().import_attachment(file_name, data)
    }

    fn discard_import(&self, path: &str) {
        self.0.borrow_mut().discard_import(path);
    }

    fn read_local_file(&self, file: &str, max_bytes: u64) -> Option<Vec<u8>> {
        self.0.borrow().platform.read_local_file(file, max_bytes)
    }

    fn local_file_exists(&self, file: &str) -> bool {
        self.0.borrow().platform.local_file_exists(file)
    }

    fn remove_local_file(&self, file: &str) {
        let _ = self.0.borrow().platform.remove_local_file(file);
    }

    fn import_attachment_file(&self, url: &str, max_bytes: u64) -> String {
        self.0.borrow_mut().import_attachment_url(url, max_bytes)
    }

    fn web_picture(&self, url: &str) -> WebPicture {
        self.0.borrow_mut().web_picture(url)
    }

    fn load_web_picture(&self, url: &str, for_download: bool) {
        self.0.borrow_mut().load_web_picture(url, for_download);
    }

    fn web_picture_data(&self, url: &str) -> Option<(Vec<u8>, String)> {
        self.0.borrow_mut().web_picture_data(url)
    }

    fn pdf_thumbnail(&self, path: &str, page: u32) -> PdfThumbnail {
        self.0.borrow_mut().pdf_thumbnail(path, page)
    }

    fn pdf_viewable(&self) -> bool {
        self.0.borrow().pdf_viewable()
    }

    fn open_in_other_app(&self, path: &str) -> bool {
        self.0.borrow_mut().open_in_other_app(path)
    }

    fn now(&self) -> DateTime {
        self.0.borrow().now()
    }

    fn vault_config(&self) -> ValueMap {
        self.0.borrow().vault_config()
    }

    fn render_html(&self, markdown: &str, from_path: &str) -> String {
        self.0.borrow().render_html(markdown, from_path)
    }

    fn html_to_markdown(&self, html: &str) -> String {
        self.0.borrow().html_to_markdown(html)
    }

    fn renders_macros(&self) -> bool {
        true
    }

    fn macro_view(&self, macro_span: &MacroSpan, path: &str) -> MacroView {
        self.0
            .borrow()
            .subsystems
            .extensions
            .macro_view(macro_span, path)
    }

    fn suggest_macros(&self, prefix: &str, limit: usize) -> Vec<MacroSuggestion> {
        self.0
            .borrow()
            .subsystems
            .extensions
            .macro_suggestions(prefix, limit)
    }

    fn embeddable_views(&self) -> Vec<EmbeddableView> {
        self.0.borrow().subsystems.extensions.embeddable_views()
    }

    fn template_variable(
        &self,
        extension: &str,
        name: &str,
        arguments: &str,
        context: &ValueMap,
    ) -> Option<String> {
        self.0
            .borrow_mut()
            .subsystems
            .extensions
            .template_variable(extension, name, arguments, context)
    }

    fn input_rules(&self) -> Vec<InputRule> {
        self.0.borrow().input_rules()
    }

    fn tag_styles(&self) -> HashMap<String, TagStyle> {
        self.0.borrow().tag_styles()
    }

    fn navigate(&self, route: &ValueMap, new_pane: bool) {
        self.0.borrow_mut().navigate(route, new_pane);
    }

    fn open_url(&self, url: &str) {
        self.0.borrow_mut().open_url(url);
    }

    fn queries_available(&self) -> bool {
        true
    }

    fn query_has_view(&self, source: &str) -> bool {
        parse_query(source).is_ok_and(|q| q.view != QueryView::None)
    }

    fn is_calendar_query(&self, source: &str) -> bool {
        brulion_dataview::is_calendar_query(source)
    }

    fn run_query(&self, source: &str, current_path: &str) -> ValueMap {
        self.0.borrow_mut().run_query(source, current_path)
    }

    fn run_dataview(&self, source: &str, current_path: &str) -> ValueMap {
        self.0.borrow_mut().run_dataview(source, current_path)
    }

    fn evaluate_dataview(&self, expression: &str, current_path: &str) -> ValueMap {
        self.0
            .borrow_mut()
            .evaluate_dataview(expression, current_path)
    }

    fn run_view(
        &self,
        language: &str,
        source: &str,
        current_path: &str,
        state: &ValueMap,
    ) -> ValueMap {
        self.0
            .borrow_mut()
            .run_view(language, source, current_path, state)
    }

    fn set_task_status(&self, path: &str, line: usize, status: &str) -> bool {
        self.0.borrow_mut().set_task_status(path, line, status)
    }
}
