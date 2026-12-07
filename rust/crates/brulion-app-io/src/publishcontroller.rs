//! Publish controller — the "Publish" tab of Import and export (`publishcontroller.h`,
//! `publishcontroller.cpp`): the notebook's publishing targets on this device (`PublishStore`),
//! scope editing, dry-run planning, chunked file reading, site building, publishing, and
//! unpublishing over `brulion-publish`.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_dates::{DateSpec, UiLocale, format_human};
use brulion_github::parse_repo_address;
use brulion_host::{Clock, Http};
use brulion_io::FileEntry;
use brulion_publish::{
    FileAction, ItemKind, LeftOutReason, PublishCredentials, PublishItem, PublishManifest,
    PublishReport, PublishSelection, PublishStatus, PublishStore, PublishTarget, Publisher,
    SiteBuild, TargetKind, action_name, action_text, build_site, check_target, content_from_name,
    content_name, describe, error_text, files_to_read, github_token_file, item_kind_from_name,
    item_kind_name, kind_from_name, kind_name, kind_text, local_time, new_target_id, read_secret,
    reason_text, secret_file, select_files, site_input_for, warning_text, write_secret,
};
use brulion_qt::{IsoDateTime, eq_ignoring_case};
use brulion_qurl::Url;
use brulion_sync::Post;
use brulion_sync::http::HttpTransport;
use brulion_tr::tr;
use brulion_util::paths;
use jiff::civil::{Date, DateTime, Time};

use crate::host::{
    PlatformKind, WorkspaceHost, data_size_text, format_iso_date, fuzzy_rank_list, parse_iso_date,
    plural,
};

const MAX_FILE_ROWS: usize = 300;

fn kind_icon(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::GitHubPages => "git-branch",
        TargetKind::WebDav => "server",
        TargetKind::Nextcloud => "cloud",
        TargetKind::Folder => "folder",
    }
}

fn item_icon(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Page => "file-text",
        ItemKind::Folder => "folder",
        ItemKind::Tag => "hash",
        ItemKind::Notebook => "notebook-pen",
    }
}

fn action_icon(action: FileAction) -> &'static str {
    match action {
        FileAction::Upload => "plus",
        FileAction::Update => "pencil",
        FileAction::Unchanged => "check",
        FileAction::Delete => "trash-2",
        FileAction::Conflict => "triangle-alert",
    }
}

/// Order of a file row in the plan: what changes first.
fn action_rank(action: FileAction) -> u8 {
    match action {
        FileAction::Conflict => 0,
        FileAction::Upload => 1,
        FileAction::Update => 2,
        FileAction::Delete => 3,
        FileAction::Unchanged => 4,
    }
}

fn iso_to_date_spec(at: &IsoDateTime) -> Option<DateSpec> {
    let date = Date::new(
        i16::try_from(at.year).ok()?,
        i8::try_from(at.month).ok()?,
        i8::try_from(at.day).ok()?,
    )
    .ok()?;
    let time = Time::new(
        i8::try_from(at.hour).ok()?,
        i8::try_from(at.minute).ok()?,
        0,
        0,
    )
    .ok()?;
    Some(DateSpec::new(date, Some(time)))
}

/// Lifecycle state of [`PublishController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PublishState {
    #[default]
    Idle,
    Preparing,
    Checking,
    Previewed,
    Publishing,
    Published,
    Conflicts,
    Unpublishing,
    Unpublished,
    Error,
}

impl PublishState {
    pub fn as_str(self) -> &'static str {
        match self {
            PublishState::Idle => "idle",
            PublishState::Preparing => "preparing",
            PublishState::Checking => "checking",
            PublishState::Previewed => "previewed",
            PublishState::Publishing => "publishing",
            PublishState::Published => "published",
            PublishState::Conflicts => "conflicts",
            PublishState::Unpublishing => "unpublishing",
            PublishState::Unpublished => "unpublished",
            PublishState::Error => "error",
        }
    }

    pub fn is_busy(self) -> bool {
        matches!(
            self,
            PublishState::Preparing
                | PublishState::Checking
                | PublishState::Publishing
                | PublishState::Unpublishing
        )
    }
}

/// One scope item row shown inside a target card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishItemRow {
    pub kind: String,
    pub value: String,
    pub label: String,
    pub icon: String,
}

/// One target row exposed in [`PublishController::targets`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishTargetRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub kind_text: String,
    pub icon: String,
    pub address: String,
    pub site_url: String,
    pub url: String,
    pub items: Vec<PublishItemRow>,
    pub item_count: usize,
    pub linked_pages: bool,
    pub only_marked: bool,
    pub extension_pages: bool,
    pub ai_conversations: bool,
    pub content: String,
    pub published: bool,
    pub last_text: String,
    pub last_ok: bool,
    pub last_error: String,
    pub needs_password: bool,
    pub needs_share_password: bool,
    pub needs_token: bool,
    pub protect: bool,
    pub needs_pages_password: bool,
}

/// One available target kind shown in the target creation picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishKindInfo {
    pub value: String,
    pub text: String,
    pub icon: String,
    pub description: String,
}

/// Form fields for creating or editing a publishing target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishTargetFields {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub repository: String,
    pub branch: String,
    pub folder: String,
    pub url: String,
    pub server: String,
    pub username: String,
    pub path: String,
    pub site_url: String,
    pub title: String,
    pub content: String,
    pub share: bool,
    pub share_password: bool,
    pub share_expires: String,
    pub protect: Option<bool>,
    pub has_password: bool,
    pub has_share_password: bool,
    pub has_pages_password: bool,
    /// Optional form hint checked by [`PublishController::check_fields`] when `protect == Some(true)`.
    pub pages_password_given: Option<bool>,
    pub forget_password: bool,
    pub forget_share_password: bool,
    pub forget_pages_password: bool,
}

impl Default for PublishTargetFields {
    fn default() -> Self {
        PublishTargetFields {
            id: String::new(),
            name: String::new(),
            kind: "github".to_owned(),
            repository: String::new(),
            branch: "gh-pages".to_owned(),
            folder: String::new(),
            url: String::new(),
            server: String::new(),
            username: String::new(),
            path: String::new(),
            site_url: String::new(),
            title: String::new(),
            content: "site".to_owned(),
            share: true,
            share_password: false,
            share_expires: String::new(),
            protect: None,
            has_password: false,
            has_share_password: false,
            has_pages_password: false,
            pages_password_given: None,
            forget_password: false,
            forget_share_password: false,
            forget_pages_password: false,
        }
    }
}

/// Route payload passed to [`PublishController::add_from_route`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublishRoute {
    pub add: String,
    pub path: String,
    pub folder: String,
    pub tag: String,
}

/// Tag picker row returned by [`PublishController::tag_rows`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishTagRow {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub path: String,
}

/// Counts section of [`PublishPlanView`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PublishPlanCounts {
    pub upload: usize,
    pub update: usize,
    pub unchanged: usize,
    pub delete: usize,
    pub conflict: usize,
}

/// One planned file row in [`PublishPlanView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishPlanFileRow {
    pub path: String,
    pub action: String,
    pub action_text: String,
    pub icon: String,
    pub size_text: String,
}

/// One left-out file row in [`PublishPlanView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishLeftOutRow {
    pub path: String,
    pub title: String,
    pub reason_text: String,
}

/// One conflict row in [`PublishPlanView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishConflictRow {
    pub path: String,
    pub action_text: String,
}

/// Dry-run or post-publish plan summary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublishPlanView {
    pub counts: PublishPlanCounts,
    pub summary: String,
    pub pages_text: String,
    pub pages: usize,
    pub attachments: usize,
    pub size_text: String,
    pub remote_checked: bool,
    pub remote_text: String,
    pub url: String,
    pub files: Vec<PublishPlanFileRow>,
    pub more_files: usize,
    pub left_out: Vec<PublishLeftOutRow>,
    pub left_out_count: usize,
    pub conflicts: Vec<PublishConflictRow>,
    pub warnings: Vec<String>,
    pub fragments_removed: usize,
    pub protected_pages: bool,
    pub has_changes: bool,
    pub conflict_count: usize,
}

/// Events emitted by [`PublishController`].
#[derive(Debug, Clone, PartialEq)]
pub enum PublishEvent {
    TargetsChanged,
    CurrentChanged,
    StateChanged(PublishState),
    ProgressChanged {
        progress: f64,
        text: String,
    },
    /// Host should drive [`PublishController::step`] on the next turn.
    NeedsStep,
    Finished {
        message: String,
        tone: String,
    },
    CopyToClipboard(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operation {
    Preview,
    Publish,
    Unpublish,
}

#[derive(Default)]
struct PublishSink {
    progress: Vec<(String, usize, usize)>,
    finished: Option<(u64, PublishReport, SiteBuild)>,
}

fn target_from_fields(fields: &PublishTargetFields, base: &PublishTarget) -> PublishTarget {
    let mut t = base.clone();
    t.name = fields.name.trim().to_owned();
    t.kind = kind_from_name(fields.kind.trim()).unwrap_or(TargetKind::GitHubPages);
    t.repository = fields.repository.trim().to_owned();
    if let Some(parsed) = parse_repo_address(&t.repository) {
        t.repository = format!("{}/{}", parsed.owner, parsed.name);
    }
    let branch = fields.branch.trim();
    t.branch = if branch.is_empty() {
        "gh-pages".to_owned()
    } else {
        branch.to_owned()
    };
    t.folder = fields.folder.trim().to_owned();
    t.url = fields.url.trim().to_owned();
    t.server = fields.server.trim().to_owned();
    t.username = fields.username.trim().to_owned();
    t.path = fields.path.trim().to_owned();
    if t.path.starts_with("file:") {
        let local = Url::new(&t.path).to_local_file();
        if !local.is_empty() {
            t.path = local;
        }
    }
    t.site_url = fields.site_url.trim().to_owned();
    t.title = fields.title.trim().to_owned();
    t.content = content_from_name(fields.content.trim());
    t.share = fields.share;
    t.share_password = fields.share_password;
    t.share_expires = parse_iso_date(&fields.share_expires);
    if let Some(protect) = fields.protect {
        t.protect = protect;
    }
    t
}

/// UI-free port of `brulion::ioviews::PublishController`.
pub struct PublishController {
    platform: PlatformKind,
    http: Option<Rc<dyn Http>>,
    transport: Option<Rc<dyn HttpTransport>>,
    post: Post,
    clock: Arc<dyn Clock>,
    publisher: Option<Publisher>,
    sink: Rc<RefCell<PublishSink>>,
    memory_store: PublishStore,
    app_data_dir_override: String,
    protect_iterations: u32,
    targets: Vec<PublishTargetRow>,
    current: String,
    state: PublishState,
    progress: f64,
    progress_text: String,
    plan: Option<PublishPlanView>,
    result_text: String,
    url: String,
    error_text: String,
    generation: u64,
    read_chunk: usize,
    operation: Operation,
    force: bool,
    active_target: PublishTarget,
    selection: PublishSelection,
    read_queue: Vec<String>,
    read_index: usize,
    read_files: Vec<FileEntry>,
    unreadable: Vec<String>,
    pending_kind: String,
    pending_value: String,
    events: Vec<PublishEvent>,
}

impl fmt::Debug for PublishController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublishController")
            .field("platform", &self.platform)
            .field("current", &self.current)
            .field("state", &self.state)
            .field("targets", &self.targets.len())
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl PublishController {
    pub fn new(platform: PlatformKind, post: Post, clock: Arc<dyn Clock>) -> Self {
        PublishController {
            platform,
            http: None,
            transport: None,
            post,
            clock,
            publisher: None,
            sink: Rc::new(RefCell::new(PublishSink::default())),
            memory_store: PublishStore::new(""),
            app_data_dir_override: String::new(),
            protect_iterations: 0,
            targets: Vec::new(),
            current: String::new(),
            state: PublishState::Idle,
            progress: 0.0,
            progress_text: String::new(),
            plan: None,
            result_text: String::new(),
            url: String::new(),
            error_text: String::new(),
            generation: 0,
            read_chunk: 64,
            operation: Operation::Preview,
            force: false,
            active_target: PublishTarget::default(),
            selection: PublishSelection::default(),
            read_queue: Vec::new(),
            read_index: 0,
            read_files: Vec::new(),
            unreadable: Vec::new(),
            pending_kind: String::new(),
            pending_value: String::new(),
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<PublishEvent> {
        std::mem::take(&mut self.events)
    }

    /// Set the HTTP client used by GitHub Pages (and, unless [`Self::set_transport`] overrides it,
    /// by WebDAV and Nextcloud via `HostTransport`).
    pub fn set_http(&mut self, http: Option<Rc<dyn Http>>) {
        self.http = http;
        self.publisher = None;
    }

    /// Set a dedicated WebDAV/OCS `HttpTransport` (tests: in-memory servers).
    pub fn set_transport(&mut self, transport: Option<Rc<dyn HttpTransport>>) {
        self.transport = transport;
        self.publisher = None;
    }

    pub fn set_clock(&mut self, clock: Arc<dyn Clock>) {
        self.clock = clock;
        self.publisher = None;
    }

    pub fn set_read_chunk(&mut self, files: usize) {
        self.read_chunk = files.max(1);
    }

    pub fn set_app_data_dir(&mut self, dir: impl Into<String>) {
        self.app_data_dir_override = dir.into();
    }

    pub fn app_data_dir(&self, workspace: &dyn WorkspaceHost) -> String {
        if !self.app_data_dir_override.is_empty() {
            return self.app_data_dir_override.clone();
        }
        workspace.app_data_dir()
    }

    /// Override PBKDF2 rounds for password-protected sites (`0` = default `PROTECT_ITERATIONS`).
    pub fn set_protect_iterations(&mut self, iterations: u32) {
        self.protect_iterations = iterations;
    }

    /// Whether local folder targets are available on this platform (desktop only).
    pub fn folder_targets(&self) -> bool {
        self.platform.is_desktop()
    }

    // ---- getters -------------------------------------------------------------------------------

    pub fn targets(&self) -> &[PublishTargetRow] {
        &self.targets
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    pub fn current_target(&self) -> Option<&PublishTargetRow> {
        self.targets.iter().find(|r| r.id == self.current)
    }

    pub fn state(&self) -> PublishState {
        self.state
    }

    pub fn busy(&self) -> bool {
        self.state.is_busy()
    }

    pub fn progress(&self) -> f64 {
        self.progress
    }

    pub fn progress_text(&self) -> &str {
        &self.progress_text
    }

    pub fn plan(&self) -> Option<&PublishPlanView> {
        self.plan.as_ref()
    }

    pub fn result_text(&self) -> &str {
        &self.result_text
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn error_text(&self) -> &str {
        &self.error_text
    }

    pub fn kinds(&self) -> Vec<PublishKindInfo> {
        let mut out = vec![
            PublishKindInfo {
                value: "github".to_owned(),
                text: kind_text(TargetKind::GitHubPages),
                icon: kind_icon(TargetKind::GitHubPages).to_owned(),
                description: tr!(
                    "brulion::ioviews::PublishController",
                    "A free website at <you>.github.io from a repository of yours."
                ),
            },
            PublishKindInfo {
                value: "nextcloud".to_owned(),
                text: kind_text(TargetKind::Nextcloud),
                icon: kind_icon(TargetKind::Nextcloud).to_owned(),
                description: tr!(
                    "brulion::ioviews::PublishController",
                    "A folder of your Nextcloud and a public link to it, with a password if you like."
                ),
            },
            PublishKindInfo {
                value: "webdav".to_owned(),
                text: kind_text(TargetKind::WebDav),
                icon: kind_icon(TargetKind::WebDav).to_owned(),
                description: tr!(
                    "brulion::ioviews::PublishController",
                    "A folder on your own web server that takes WebDAV."
                ),
            },
        ];
        if self.folder_targets() {
            out.push(PublishKindInfo {
                value: "folder".to_owned(),
                text: kind_text(TargetKind::Folder),
                icon: kind_icon(TargetKind::Folder).to_owned(),
                description: tr!(
                    "brulion::ioviews::PublishController",
                    "A folder a web server or a sync app takes from this computer."
                ),
            });
        }
        out
    }

    pub fn folders(&self, workspace: &dyn WorkspaceHost) -> Vec<String> {
        if !workspace.is_open() {
            return Vec::new();
        }
        workspace.folders()
    }

    pub fn tag_rows(&self, query: &str, workspace: &dyn WorkspaceHost) -> Vec<PublishTagRow> {
        let Some(index) = workspace.index() else {
            return Vec::new();
        };
        let all = index.tags();
        let mut tags = Vec::with_capacity(all.len());
        let mut counts = Vec::with_capacity(all.len());
        for t in all.iter() {
            tags.push(if t.display.is_empty() {
                t.tag.clone()
            } else {
                t.display.clone()
            });
            counts.push(t.paths.len() as i64);
        }
        let ranked = fuzzy_rank_list(query, &tags, 100, &[]);
        let mut out = Vec::with_capacity(ranked.len());
        for r in ranked {
            if let Some(tag) = tags.get(r.index) {
                let count = counts.get(r.index).copied().unwrap_or(0);
                out.push(PublishTagRow {
                    title: format!("#{tag}"),
                    subtitle: plural("brulion::ioviews::PublishController", "%n page(s)", count),
                    icon: "hash".to_owned(),
                    path: tag.clone(),
                });
            }
        }
        out
    }

    pub fn copy_url(&mut self) -> bool {
        if self.url.is_empty() {
            return false;
        }
        self.events
            .push(PublishEvent::CopyToClipboard(self.url.clone()));
        true
    }

    // ---- lifecycle / store access --------------------------------------------------------------

    /// Call when the active notebook opens, closes, or switches.
    pub fn on_workspace_changed(&mut self, workspace: &dyn WorkspaceHost) {
        self.cancel();
        self.memory_store = PublishStore::new("");
        self.current.clear();
        self.dismiss();
        self.reload(workspace);
    }

    /// Re-read targets from the notebook's `PublishStore` (e.g. after CLI edits or language change).
    pub fn reload(&mut self, workspace: &dyn WorkspaceHost) {
        self.refresh_targets(workspace);
    }

    pub fn set_current(&mut self, id: &str) {
        if id == self.current {
            return;
        }
        self.cancel();
        self.dismiss();
        self.current = id.to_owned();
        self.events.push(PublishEvent::CurrentChanged);
    }

    fn read_targets(&self, workspace: &dyn WorkspaceHost) -> Vec<PublishTarget> {
        if !workspace.is_open() {
            return Vec::new();
        }
        let state_dir = workspace.state_dir();
        if state_dir.is_empty() {
            self.memory_store.targets()
        } else {
            PublishStore::new(&state_dir).targets()
        }
    }

    fn read_target(&self, id: &str, workspace: &dyn WorkspaceHost) -> Option<PublishTarget> {
        if id.is_empty() || !workspace.is_open() {
            return None;
        }
        let state_dir = workspace.state_dir();
        if state_dir.is_empty() {
            self.memory_store.target(id)
        } else {
            PublishStore::new(&state_dir).target(id)
        }
    }

    fn read_manifest(&self, id: &str, workspace: &dyn WorkspaceHost) -> PublishManifest {
        if !workspace.is_open() {
            return PublishManifest::default();
        }
        let state_dir = workspace.state_dir();
        if state_dir.is_empty() {
            self.memory_store.manifest(id)
        } else {
            PublishStore::new(&state_dir).manifest(id)
        }
    }

    fn save_target_to_store(
        &mut self,
        target: &PublishTarget,
        workspace: &dyn WorkspaceHost,
    ) -> bool {
        if !workspace.is_open() {
            return false;
        }
        let state_dir = workspace.state_dir();
        if state_dir.is_empty() {
            self.memory_store.save_target(target)
        } else {
            PublishStore::new(&state_dir).save_target(target)
        }
    }

    fn remove_target_from_store(&mut self, id: &str, workspace: &dyn WorkspaceHost) -> bool {
        if !workspace.is_open() {
            return false;
        }
        let state_dir = workspace.state_dir();
        if state_dir.is_empty() {
            self.memory_store.remove_target(id)
        } else {
            PublishStore::new(&state_dir).remove_target(id)
        }
    }

    fn save_manifest_to_store(
        &mut self,
        id: &str,
        manifest: &PublishManifest,
        workspace: &dyn WorkspaceHost,
    ) -> bool {
        if !workspace.is_open() {
            return false;
        }
        let state_dir = workspace.state_dir();
        if state_dir.is_empty() {
            self.memory_store.save_manifest(id, manifest)
        } else {
            PublishStore::new(&state_dir).save_manifest(id, manifest)
        }
    }

    fn set_status_in_store(
        &mut self,
        id: &str,
        status: &PublishStatus,
        workspace: &dyn WorkspaceHost,
    ) -> bool {
        if !workspace.is_open() {
            return false;
        }
        let state_dir = workspace.state_dir();
        if state_dir.is_empty() {
            self.memory_store.set_status(id, status)
        } else {
            PublishStore::new(&state_dir).set_status(id, status)
        }
    }

    fn now(&self, workspace: &dyn WorkspaceHost) -> DateTime {
        let _ = workspace;
        self.clock.now_local()
    }

    fn human(&self, at: &Option<IsoDateTime>, workspace: &dyn WorkspaceHost) -> String {
        let Some(at) = at else {
            return String::new();
        };
        let Some(spec) = iso_to_date_spec(at) else {
            return String::new();
        };
        format_human(
            &spec,
            workspace.ui_locale(),
            Some(self.now(workspace).date()),
        )
    }

    fn status_text(&self, status: &PublishStatus, workspace: &dyn WorkspaceHost) -> String {
        if !status.is_valid() {
            return tr!("brulion::ioviews::PublishController", "Not published yet");
        }
        let when = self.human(&status.at, workspace);
        if status.operation == "unpublish" {
            return if status.ok {
                tr!(
                    "brulion::ioviews::PublishController",
                    "Unpublished %1",
                    when
                )
            } else {
                tr!(
                    "brulion::ioviews::PublishController",
                    "Unpublishing failed %1",
                    when
                )
            };
        }
        if !status.ok {
            return tr!(
                "brulion::ioviews::PublishController",
                "Publishing failed %1",
                when
            );
        }
        tr!("brulion::ioviews::PublishController", "Published %1", when)
    }

    fn target_row(&self, t: &PublishTarget, workspace: &dyn WorkspaceHost) -> PublishTargetRow {
        let mut items = Vec::with_capacity(t.scope.items.len());
        for item in &t.scope.items {
            let label = match item.kind {
                ItemKind::Page => paths::page_title(&item.value).to_owned(),
                ItemKind::Folder => item.value.clone(),
                ItemKind::Tag => format!("#{}", item.value),
                ItemKind::Notebook => {
                    tr!("brulion::ioviews::PublishController", "The whole notebook")
                }
            };
            items.push(PublishItemRow {
                kind: item_kind_name(item.kind).to_owned(),
                value: item.value.clone(),
                label,
                icon: item_icon(item.kind).to_owned(),
            });
        }
        let data = self.app_data_dir(workspace);
        let dav = matches!(t.kind, TargetKind::WebDav | TargetKind::Nextcloud);
        let published = t.last.is_valid() && t.last.operation == "publish" && t.last.ok;
        let item_count = items.len();
        PublishTargetRow {
            id: t.id.clone(),
            name: t.name.clone(),
            kind: kind_name(t.kind).to_owned(),
            kind_text: kind_text(t.kind),
            icon: kind_icon(t.kind).to_owned(),
            address: describe(t),
            site_url: t.site_url.clone(),
            url: if published {
                t.last.url.clone()
            } else {
                String::new()
            },
            items,
            item_count,
            linked_pages: t.scope.linked_pages,
            only_marked: t.scope.only_marked,
            extension_pages: t.scope.extension_pages,
            ai_conversations: t.scope.ai_conversations,
            content: content_name(t.content).to_owned(),
            published,
            last_text: self.status_text(&t.last, workspace),
            last_ok: !t.last.is_valid() || t.last.ok,
            last_error: if !t.last.is_valid() || t.last.ok {
                String::new()
            } else {
                error_text(&t.last.error_code, &t.last.error)
            },
            needs_password: dav
                && t.kind == TargetKind::Nextcloud
                && read_secret(&secret_file(&data, &t.id, "password")).is_empty(),
            needs_share_password: t.kind == TargetKind::Nextcloud
                && t.share_password
                && read_secret(&secret_file(&data, &t.id, "share")).is_empty(),
            needs_token: t.kind == TargetKind::GitHubPages
                && read_secret(&github_token_file(&data)).is_empty(),
            protect: t.protect,
            needs_pages_password: t.protect
                && read_secret(&secret_file(&data, &t.id, "pages")).is_empty(),
        }
    }

    fn refresh_targets(&mut self, workspace: &dyn WorkspaceHost) {
        let all = self.read_targets(workspace);
        let mut rows = Vec::with_capacity(all.len());
        let mut current_found = false;
        for t in &all {
            if t.id == self.current {
                current_found = true;
            }
            rows.push(self.target_row(t, workspace));
        }
        let current_lost = !self.current.is_empty() && !current_found;
        if rows != self.targets {
            self.targets = rows;
            self.events.push(PublishEvent::TargetsChanged);
        }
        if current_lost || (self.current.is_empty() && !self.targets.is_empty()) {
            self.current = self
                .targets
                .first()
                .map(|r| r.id.clone())
                .unwrap_or_default();
        }
        self.events.push(PublishEvent::CurrentChanged);
    }

    // ---- target CRUD ---------------------------------------------------------------------------

    /// Populate form fields for target `id` (defaults for a new target when `id` is empty).
    pub fn target_fields(&self, id: &str, workspace: &dyn WorkspaceHost) -> PublishTargetFields {
        let t = self
            .read_target(id, workspace)
            .unwrap_or_else(|| PublishTarget {
                kind: TargetKind::GitHubPages,
                ..PublishTarget::default()
            });
        let data = self.app_data_dir(workspace);
        PublishTargetFields {
            id: t.id.clone(),
            name: t.name,
            kind: kind_name(t.kind).to_owned(),
            repository: t.repository,
            branch: t.branch,
            folder: t.folder,
            url: t.url,
            server: t.server,
            username: t.username,
            path: t.path,
            site_url: t.site_url,
            title: t.title,
            content: content_name(t.content).to_owned(),
            share: t.share,
            share_password: t.share_password,
            share_expires: t.share_expires.map(format_iso_date).unwrap_or_default(),
            protect: Some(t.protect),
            has_password: !t.id.is_empty()
                && !read_secret(&secret_file(&data, &t.id, "password")).is_empty(),
            has_share_password: !t.id.is_empty()
                && !read_secret(&secret_file(&data, &t.id, "share")).is_empty(),
            has_pages_password: !t.id.is_empty()
                && !read_secret(&secret_file(&data, &t.id, "pages")).is_empty(),
            pages_password_given: None,
            forget_password: false,
            forget_share_password: false,
            forget_pages_password: false,
        }
    }

    /// Validate form fields; returns `""` when valid or a translated error message otherwise.
    pub fn check_fields(
        &self,
        fields: &PublishTargetFields,
        workspace: &dyn WorkspaceHost,
    ) -> String {
        let base = PublishTarget {
            id: "t000000000000".to_owned(),
            ..PublishTarget::default()
        };
        let t = target_from_fields(fields, &base);
        let problem = check_target(&t);
        if !problem.is_empty() {
            return error_text(&problem, "");
        }
        if !fields.share_expires.trim().is_empty() && t.share_expires.is_none() {
            return tr!(
                "brulion::ioviews::PublishController",
                "Write the expiry date as YYYY-MM-DD."
            );
        }
        let id = fields.id.as_str();
        if t.protect
            && fields.pages_password_given == Some(false)
            && (id.is_empty()
                || read_secret(&secret_file(&self.app_data_dir(workspace), id, "pages")).is_empty())
        {
            return tr!(
                "brulion::ioviews::PublishController",
                "Type the pages' password."
            );
        }
        for row in &self.targets {
            if row.id != id && eq_ignoring_case(&row.name, &t.name) {
                return tr!(
                    "brulion::ioviews::PublishController",
                    "Another target has this name."
                );
            }
        }
        String::new()
    }

    /// Save a target from form fields and optional secrets (`""` keeps existing; `forget_*` clears).
    /// Returns the saved target id, or `""` when invalid or the notebook is closed.
    pub fn save_target(
        &mut self,
        fields: &PublishTargetFields,
        password: &str,
        share_password: &str,
        pages_password: &str,
        workspace: &dyn WorkspaceHost,
    ) -> String {
        if !workspace.is_open() || !self.check_fields(fields, workspace).is_empty() {
            return String::new();
        }
        let base = if let Some(existing) = self.read_target(&fields.id, workspace) {
            existing
        } else {
            PublishTarget {
                id: new_target_id(),
                ..PublishTarget::default()
            }
        };
        let t = target_from_fields(fields, &base);
        if !self.save_target_to_store(&t, workspace) {
            return String::new();
        }
        let data = self.app_data_dir(workspace);
        if !password.is_empty() || fields.forget_password {
            write_secret(&secret_file(&data, &t.id, "password"), password);
        }
        if !share_password.is_empty() || fields.forget_share_password || !t.share_password {
            let value = if t.share_password { share_password } else { "" };
            write_secret(&secret_file(&data, &t.id, "share"), value);
        }
        if !pages_password.is_empty() || fields.forget_pages_password || !t.protect {
            let value = if t.protect { pages_password } else { "" };
            write_secret(&secret_file(&data, &t.id, "pages"), value);
        }
        self.current = t.id.clone();
        self.refresh_targets(workspace);
        self.dismiss();
        t.id
    }

    pub fn remove_target(&mut self, id: &str, workspace: &dyn WorkspaceHost) {
        if self.busy() {
            return;
        }
        self.remove_target_from_store(id, workspace);
        let data = self.app_data_dir(workspace);
        write_secret(&secret_file(&data, id, "password"), "");
        write_secret(&secret_file(&data, id, "share"), "");
        write_secret(&secret_file(&data, id, "pages"), "");
        if self.current == id {
            self.current.clear();
        }
        self.dismiss();
        self.refresh_targets(workspace);
    }

    // ---- scope & route helpers -----------------------------------------------------------------

    fn save_scope(&mut self, target: &PublishTarget, workspace: &dyn WorkspaceHost) {
        self.save_target_to_store(target, workspace);
        self.refresh_targets(workspace);
    }

    pub fn add_item(&mut self, kind: &str, value: &str, workspace: &dyn WorkspaceHost) {
        let Some(mut t) = self.read_target(&self.current, workspace) else {
            return;
        };
        let Some(k) = item_kind_from_name(kind) else {
            return;
        };
        if self.busy() {
            return;
        }
        if !t.scope.add(PublishItem::new(k, value)) {
            self.preview(workspace);
            return;
        }
        self.save_scope(&t, workspace);
        self.preview(workspace);
    }

    /// Add an item named by a route. Returns `true` when there is no target yet (the item is kept
    /// pending until [`Self::add_pending`] or [`Self::clear_pending`]).
    pub fn add_from_route(&mut self, route: &PublishRoute, workspace: &dyn WorkspaceHost) -> bool {
        let kind = route.add.as_str();
        if item_kind_from_name(kind).is_none() {
            return false;
        }
        let value = match kind {
            "folder" => route.folder.clone(),
            "tag" => route.tag.clone(),
            "notebook" => String::new(),
            _ => route.path.clone(),
        };
        if !self.current.is_empty() {
            self.add_item(kind, &value, workspace);
            return false;
        }
        self.pending_kind = kind.to_owned();
        self.pending_value = value;
        true
    }

    pub fn add_pending(&mut self, workspace: &dyn WorkspaceHost) {
        if self.pending_kind.is_empty() {
            return;
        }
        let kind = std::mem::take(&mut self.pending_kind);
        let value = std::mem::take(&mut self.pending_value);
        self.add_item(&kind, &value, workspace);
    }

    pub fn clear_pending(&mut self) {
        self.pending_kind.clear();
        self.pending_value.clear();
    }

    pub fn remove_item(&mut self, index: usize, workspace: &dyn WorkspaceHost) {
        let Some(mut t) = self.read_target(&self.current, workspace) else {
            return;
        };
        if index >= t.scope.items.len() || self.busy() {
            return;
        }
        t.scope.items.remove(index);
        self.save_scope(&t, workspace);
        self.dismiss();
    }

    pub fn set_option(&mut self, name: &str, on: bool, workspace: &dyn WorkspaceHost) {
        let Some(mut t) = self.read_target(&self.current, workspace) else {
            return;
        };
        if self.busy() {
            return;
        }
        let field = match name {
            "linkedPages" => &mut t.scope.linked_pages,
            "onlyMarked" => &mut t.scope.only_marked,
            "extensionPages" => &mut t.scope.extension_pages,
            "aiConversations" => &mut t.scope.ai_conversations,
            _ => return,
        };
        if *field == on {
            return;
        }
        *field = on;
        self.save_scope(&t, workspace);
        self.dismiss();
    }

    pub fn set_content(&mut self, content: &str, workspace: &dyn WorkspaceHost) {
        let Some(mut t) = self.read_target(&self.current, workspace) else {
            return;
        };
        if self.busy() || content_name(t.content) == content {
            return;
        }
        t.content = content_from_name(content);
        self.save_scope(&t, workspace);
        self.dismiss();
    }

    // ---- operations ----------------------------------------------------------------------------

    pub fn preview(&mut self, workspace: &dyn WorkspaceHost) {
        self.start(Operation::Preview, false, workspace);
    }

    pub fn publish(&mut self, force: bool, workspace: &dyn WorkspaceHost) {
        self.start(Operation::Publish, force, workspace);
    }

    pub fn unpublish(&mut self, force: bool, workspace: &dyn WorkspaceHost) {
        self.start(Operation::Unpublish, force, workspace);
    }

    pub fn cancel(&mut self) {
        if !self.busy() {
            return;
        }
        self.generation += 1;
        self.read_queue.clear();
        self.read_files.clear();
        if let Some(publisher) = self.publisher.as_ref() {
            publisher.cancel();
        }
        *self.sink.borrow_mut() = PublishSink::default();
        self.set_state(PublishState::Idle, String::new());
    }

    pub fn dismiss(&mut self) {
        if self.busy() {
            return;
        }
        self.plan = None;
        self.result_text.clear();
        self.url.clear();
        self.state = PublishState::Idle;
        self.error_text.clear();
        self.events.push(PublishEvent::StateChanged(self.state));
    }

    fn set_state(&mut self, state: PublishState, error: String) {
        if state == self.state && error == self.error_text {
            return;
        }
        self.state = state;
        self.error_text = error;
        self.events.push(PublishEvent::StateChanged(state));
    }

    fn set_progress(&mut self, value: f64, text: String) {
        self.progress = value;
        self.progress_text = text.clone();
        self.events.push(PublishEvent::ProgressChanged {
            progress: value,
            text,
        });
    }

    fn start(&mut self, operation: Operation, force: bool, workspace: &dyn WorkspaceHost) {
        if self.busy() {
            return;
        }
        let Some(target) = (if workspace.is_open() {
            self.read_target(&self.current, workspace)
        } else {
            None
        }) else {
            self.set_state(
                PublishState::Error,
                tr!(
                    "brulion::ioviews::PublishController",
                    "Choose a target first."
                ),
            );
            return;
        };
        let Some(index) = workspace.index() else {
            self.set_state(
                PublishState::Error,
                tr!(
                    "brulion::ioviews::PublishController",
                    "Choose a target first."
                ),
            );
            return;
        };
        self.generation += 1;
        self.operation = operation;
        self.force = force;
        self.active_target = target;
        self.plan = None;
        self.result_text.clear();
        self.url.clear();
        self.read_files.clear();
        self.unreadable.clear();
        self.read_index = 0;

        if operation == Operation::Unpublish {
            self.selection = PublishSelection::default();
            self.read_queue.clear();
            self.set_state(PublishState::Unpublishing, String::new());
            self.set_progress(
                -1.0,
                tr!(
                    "brulion::ioviews::PublishController",
                    "Removing what was published…"
                ),
            );
            self.run_publisher(SiteBuild::default(), workspace);
            return;
        }

        if self.active_target.protect
            && read_secret(&secret_file(
                &self.app_data_dir(workspace),
                &self.active_target.id,
                "pages",
            ))
            .is_empty()
        {
            self.set_state(PublishState::Error, error_text("no-page-password", ""));
            return;
        }

        let config = workspace.config();
        self.selection = select_files(index, &config, &self.active_target.scope);
        if self.selection.pages.is_empty() {
            self.plan = Some(self.build_plan_view(
                &PublishReport::default(),
                &SiteBuild::default(),
                workspace.ui_locale(),
            ));
            self.set_state(PublishState::Error, error_text("nothing", ""));
            return;
        }
        self.read_queue = files_to_read(&self.selection);
        self.set_state(PublishState::Preparing, String::new());
        self.set_progress(
            0.0,
            tr!("brulion::ioviews::PublishController", "Reading the pages…"),
        );
        self.events.push(PublishEvent::NeedsStep);
    }

    /// Read one chunk of vault files (up to `read_chunk`). Returns `true` while more chunks
    /// remain; when the last chunk finishes, builds the site and launches the publisher.
    pub fn step(&mut self, workspace: &dyn WorkspaceHost) -> bool {
        if !workspace.is_open() || self.state != PublishState::Preparing {
            return false;
        }
        let mut read = 0usize;
        while self.read_index < self.read_queue.len() && read < self.read_chunk {
            let path = self.read_queue[self.read_index].clone();
            self.read_index += 1;
            read += 1;
            if !workspace.exists(&path) {
                continue;
            }
            match workspace.read_binary(&path) {
                Some(data) => self.read_files.push(FileEntry::new(path, data)),
                None => self.unreadable.push(path),
            }
        }
        let total = self.read_queue.len();
        let ratio = if total > 0 {
            0.5 * (self.read_index as f64) / (total as f64)
        } else {
            0.5
        };
        self.set_progress(
            ratio,
            tr!(
                "brulion::ioviews::PublishController",
                "Reading %1 of %2 files…",
                self.read_index,
                total
            ),
        );
        if self.read_index < total {
            self.events.push(PublishEvent::NeedsStep);
            return true;
        }
        self.build_and_run(workspace);
        false
    }

    fn build_and_run(&mut self, workspace: &dyn WorkspaceHost) {
        let files = std::mem::take(&mut self.read_files);
        let notebook = workspace.vault_name();
        let config = workspace.config();
        let now = self.now(workspace);
        let mut input = site_input_for(&self.active_target, files, &config, &notebook, Some(now));
        if input.protect {
            input.protection.password = read_secret(&secret_file(
                &self.app_data_dir(workspace),
                &self.active_target.id,
                "pages",
            ));
            if self.protect_iterations > 0 {
                input.protection.iterations = self.protect_iterations;
            }
        }
        input.calc_locale = workspace.ui_locale();
        self.read_queue.clear();
        self.set_progress(
            -1.0,
            tr!("brulion::ioviews::PublishController", "Making the pages…"),
        );

        let site = build_site(&input);
        if !site.error_code.is_empty() {
            self.set_state(PublishState::Error, error_text(&site.error_code, ""));
            return;
        }
        let next_state = if self.operation == Operation::Preview {
            PublishState::Checking
        } else {
            PublishState::Publishing
        };
        self.set_state(next_state, String::new());
        self.run_publisher(site, workspace);
    }

    fn credentials(
        &self,
        target: &PublishTarget,
        workspace: &dyn WorkspaceHost,
    ) -> PublishCredentials {
        let data = self.app_data_dir(workspace);
        PublishCredentials::new(
            read_secret(&github_token_file(&data)),
            read_secret(&secret_file(&data, &target.id, "password")),
            read_secret(&secret_file(&data, &target.id, "share")),
        )
    }

    fn ensure_publisher(&mut self) {
        if self.publisher.is_some() {
            return;
        }
        let publisher = if self.transport.is_some() {
            Publisher::with_transport(
                self.http.clone(),
                self.transport.clone(),
                self.post.clone(),
                Arc::clone(&self.clock),
            )
        } else {
            Publisher::new(
                self.http.clone(),
                self.post.clone(),
                Arc::clone(&self.clock),
            )
        };
        publisher.set_browser(self.platform.is_web());
        let sink = Rc::clone(&self.sink);
        publisher.on_progress(move |phase, done, total| {
            sink.borrow_mut()
                .progress
                .push((phase.to_owned(), done, total));
        });
        self.publisher = Some(publisher);
    }

    fn run_publisher(&mut self, site: SiteBuild, workspace: &dyn WorkspaceHost) {
        self.ensure_publisher();
        let manifest = self.read_manifest(&self.active_target.id, workspace);
        let creds = self.credentials(&self.active_target, workspace);
        let generation = self.generation;
        let sink = Rc::clone(&self.sink);
        let site_for_done = site.clone();
        let done = Box::new(move |report: PublishReport| {
            sink.borrow_mut().finished = Some((generation, report, site_for_done));
        });
        if self.state == PublishState::Checking || self.operation == Operation::Preview {
            self.set_progress(
                -1.0,
                tr!(
                    "brulion::ioviews::PublishController",
                    "Looking at the target…"
                ),
            );
        }
        let target = self.active_target.clone();
        let force = self.force;
        let operation = self.operation;
        if operation == Operation::Publish {
            self.set_progress(
                -1.0,
                tr!(
                    "brulion::ioviews::PublishController",
                    "Looking at the target…"
                ),
            );
        }
        if let Some(publisher) = self.publisher.as_ref() {
            match operation {
                Operation::Preview => publisher.preview(&target, &site, &manifest, &creds, done),
                Operation::Publish => {
                    publisher.publish(&target, &site, &manifest, &creds, force, done)
                }
                Operation::Unpublish => {
                    publisher.unpublish(&target, &manifest, &creds, force, done)
                }
            }
        }
        self.poll(workspace);
    }

    /// Drain progress updates and any completed `Publisher` report. Call after pumping the host
    /// event loop / HTTP transport. Returns `true` if a report was processed.
    pub fn poll(&mut self, workspace: &dyn WorkspaceHost) -> bool {
        let progress_items: Vec<(String, usize, usize)> = {
            let mut s = self.sink.borrow_mut();
            std::mem::take(&mut s.progress)
        };
        for (phase, done, total) in progress_items {
            if !self.busy() {
                break;
            }
            let text = match phase.as_str() {
                "uploading" => tr!(
                    "brulion::ioviews::PublishController",
                    "Uploading %1 of %2…",
                    done,
                    total
                ),
                "deleting" => tr!(
                    "brulion::ioviews::PublishController",
                    "Removing %1 of %2…",
                    done,
                    total
                ),
                "committing" => tr!("brulion::ioviews::PublishController", "Making the commit…"),
                "sharing" => tr!(
                    "brulion::ioviews::PublishController",
                    "Making the public link…"
                ),
                "pages" => tr!(
                    "brulion::ioviews::PublishController",
                    "Checking GitHub Pages…"
                ),
                _ => tr!(
                    "brulion::ioviews::PublishController",
                    "Looking at the target…"
                ),
            };
            let ratio = if total > 0 {
                0.5 + 0.5 * (done as f64) / (total as f64)
            } else {
                -1.0
            };
            self.set_progress(ratio, text);
        }

        let finished = self.sink.borrow_mut().finished.take();
        if let Some((generation, report, site)) = finished
            && generation == self.generation
        {
            self.on_report(&report, &site, workspace);
            return true;
        }
        false
    }

    fn build_plan_view(
        &self,
        r: &PublishReport,
        site: &SiteBuild,
        locale: UiLocale,
    ) -> PublishPlanView {
        let plan = &r.plan;
        let mut files = plan.files.clone();
        files.sort_by_key(|f| action_rank(f.action));
        let mut rows = Vec::with_capacity(files.len().min(MAX_FILE_ROWS));
        for f in &files {
            if rows.len() >= MAX_FILE_ROWS {
                break;
            }
            rows.push(PublishPlanFileRow {
                path: f.path.clone(),
                action: action_name(f.action).to_owned(),
                action_text: action_text(f.action, f.deletion),
                icon: action_icon(f.action).to_owned(),
                size_text: if f.action == FileAction::Delete {
                    String::new()
                } else {
                    data_size_text(f.size, locale)
                },
            });
        }

        let mut left_out = Vec::new();
        for item in &self.selection.left_out {
            left_out.push(PublishLeftOutRow {
                path: item.path.clone(),
                title: if paths::is_markdown(&item.path) {
                    paths::page_title(&item.path)
                } else {
                    paths::basename(&item.path)
                }
                .to_owned(),
                reason_text: reason_text(item.reason),
            });
        }
        for path in &site.encrypted_pages {
            left_out.push(PublishLeftOutRow {
                path: path.clone(),
                title: paths::page_title(path).to_owned(),
                reason_text: reason_text(LeftOutReason::Encrypted),
            });
        }
        for path in &self.unreadable {
            left_out.push(PublishLeftOutRow {
                path: path.clone(),
                title: paths::basename(path).to_owned(),
                reason_text: tr!("brulion::ioviews::PublishController", "Could not be read"),
            });
        }

        let conflicts: Vec<PublishConflictRow> = r
            .conflicts
            .iter()
            .map(|c| PublishConflictRow {
                path: c.path.clone(),
                action_text: action_text(FileAction::Conflict, c.deletion),
            })
            .collect();

        let mut warnings = Vec::new();
        for (i, code) in r.warning_codes.iter().enumerate() {
            let detail = r.warning_details.get(i).map_or("", String::as_str);
            warnings.push(warning_text(code, detail));
        }
        for item in &self.selection.missing_items {
            let label = if item.kind == ItemKind::Tag {
                format!("#{}", item.value)
            } else {
                item.value.clone()
            };
            warnings.push(tr!(
                "brulion::ioviews::PublishController",
                "“%1” is not in the notebook any more.",
                label
            ));
        }
        if site.fragments_removed > 0 {
            warnings.push(plural(
                "brulion::ioviews::PublishController",
                "%n encrypted fragment(s) are left out of the pages.",
                site.fragments_removed as i64,
            ));
        }

        let is_preview = r.operation == "preview";
        let up = if is_preview {
            plan.count(FileAction::Upload)
        } else {
            r.uploaded
        };
        let changed = if is_preview {
            plan.count(FileAction::Update)
        } else {
            r.updated
        };
        let removed = if is_preview {
            plan.count(FileAction::Delete)
        } else {
            r.deleted
        };
        let conflict_count = plan.count(FileAction::Conflict);
        let unchanged_count = plan.count(FileAction::Unchanged);

        let mut parts = Vec::new();
        if up > 0 {
            parts.push(plural(
                "brulion::ioviews::PublishController",
                "%n new",
                up as i64,
            ));
        }
        if changed > 0 {
            parts.push(plural(
                "brulion::ioviews::PublishController",
                "%n changed",
                changed as i64,
            ));
        }
        if removed > 0 {
            parts.push(plural(
                "brulion::ioviews::PublishController",
                "%n to remove",
                removed as i64,
            ));
        }
        if conflict_count > 0 {
            parts.push(plural(
                "brulion::ioviews::PublishController",
                "%n changed there",
                conflict_count as i64,
            ));
        }
        if unchanged_count > 0 {
            parts.push(plural(
                "brulion::ioviews::PublishController",
                "%n unchanged",
                unchanged_count as i64,
            ));
        }

        let summary = if parts.is_empty() {
            tr!("brulion::ioviews::PublishController", "Nothing to send")
        } else {
            parts.join(" · ")
        };
        let remote_text = if !plan.remote_checked && is_preview {
            tr!(
                "brulion::ioviews::PublishController",
                "The target could not be checked (%1) – this is what the last publish recorded.",
                error_text(&r.remote_error_code, &r.remote_error)
            )
        } else {
            String::new()
        };
        let pages_text = format!(
            "{}, {} · {}",
            plural(
                "brulion::ioviews::PublishController",
                "%n page(s)",
                site.pages as i64
            ),
            plural(
                "brulion::ioviews::PublishController",
                "%n attachment(s)",
                site.attachments as i64
            ),
            data_size_text(site.bytes, locale)
        );
        let more_files = files.len().saturating_sub(rows.len());
        let left_out_count = left_out.len();

        PublishPlanView {
            counts: PublishPlanCounts {
                upload: plan.count(FileAction::Upload),
                update: plan.count(FileAction::Update),
                unchanged: unchanged_count,
                delete: plan.count(FileAction::Delete),
                conflict: conflict_count,
            },
            summary,
            pages_text,
            pages: site.pages,
            attachments: site.attachments,
            size_text: data_size_text(
                plan.bytes(FileAction::Upload) + plan.bytes(FileAction::Update),
                locale,
            ),
            remote_checked: plan.remote_checked,
            remote_text,
            url: r.url.clone(),
            files: rows,
            more_files,
            left_out,
            left_out_count,
            conflicts,
            warnings,
            fragments_removed: site.fragments_removed,
            protected_pages: site.protected_pages,
            has_changes: plan.has_changes(),
            conflict_count,
        }
    }

    fn on_report(&mut self, r: &PublishReport, site: &SiteBuild, workspace: &dyn WorkspaceHost) {
        if r.operation != "preview" {
            let target_id = self.active_target.id.clone();
            if r.manifest_changed {
                self.save_manifest_to_store(&target_id, &r.manifest, workspace);
            }
            let status = PublishStatus {
                at: Some(local_time(self.now(workspace))),
                operation: r.operation.clone(),
                ok: r.ok,
                url: r.url.clone(),
                pages: i32::try_from(site.pages).unwrap_or(i32::MAX),
                uploaded: i32::try_from(r.uploaded + r.updated).unwrap_or(i32::MAX),
                deleted: i32::try_from(r.deleted).unwrap_or(i32::MAX),
                unchanged: i32::try_from(r.unchanged).unwrap_or(i32::MAX),
                conflicts: i32::try_from(r.conflicts.len()).unwrap_or(i32::MAX),
                commit: r.commit.clone(),
                error_code: r.error_code.clone(),
                error: r.error.clone(),
            };
            self.set_status_in_store(&target_id, &status, workspace);
            self.refresh_targets(workspace);
        }

        let plan_view = self.build_plan_view(r, site, workspace.ui_locale());
        let plan_summary = plan_view.summary.clone();
        self.plan = Some(plan_view);
        self.url = r.url.clone();
        self.set_progress(1.0, String::new());

        if r.error_code == "cancelled" {
            self.set_state(PublishState::Idle, String::new());
            return;
        }
        if r.operation == "preview" {
            self.set_state(PublishState::Previewed, String::new());
            return;
        }
        if !r.ok && r.error_code == "conflicts" && r.operation == "publish" && !r.manifest_changed {
            self.set_state(PublishState::Conflicts, error_text(&r.error_code, ""));
            return;
        }
        if !r.ok {
            let message = error_text(&r.error_code, &r.error);
            self.set_state(PublishState::Error, message.clone());
            self.events.push(PublishEvent::Finished {
                message,
                tone: "error".to_owned(),
            });
            return;
        }
        if r.operation == "unpublish" {
            self.result_text = tr!(
                "brulion::ioviews::PublishController",
                "“%1” is no longer published.",
                self.active_target.name
            );
            self.set_state(PublishState::Unpublished, String::new());
            self.events.push(PublishEvent::Finished {
                message: self.result_text.clone(),
                tone: "success".to_owned(),
            });
            return;
        }
        self.result_text = if r.uploaded + r.updated + r.deleted == 0 {
            tr!(
                "brulion::ioviews::PublishController",
                "“%1” was up to date already.",
                self.active_target.name
            )
        } else {
            tr!(
                "brulion::ioviews::PublishController",
                "Published “%1”: %2.",
                self.active_target.name,
                plan_summary
            )
        };
        self.set_state(PublishState::Published, String::new());
        self.events.push(PublishEvent::Finished {
            message: self.result_text.clone(),
            tone: "success".to_owned(),
        });
    }
}
