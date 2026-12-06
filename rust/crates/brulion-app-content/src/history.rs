//! The device-local versions of one page for the History view (`historymodel.h/.cpp`;
//! `vault/history.h` through the host), newest first. Each version is the text a change
//! replaced; `reason` says what replaced it (your edit, another program, sync, an import, the
//! command line — `brulion-cli`, e.g. an AI agent —, Brulion itself).
//!
//! Roles: `id`, `time` ("YYYY-MM-DDTHH:mm:ss"), `when` ("today 09:12"), `clock` ("09:12"), `day`
//! (section label: "Today", "Yesterday", "Fri, Oct 17", "Oct 17, 2025"), `size` (bytes),
//! `sizeLabel` ("1.2 kB"), `reason` ("user" | "external" | "sync" | "import" | "system" | "cli" |
//! other), `reasonLabel` (translated), `reasonIcon` (Lucide name), `newest` (the first row).
//! `current_text` / `exists`: the page as it is now (a deleted page has versions but no file).
//!
//! A notebook kept in a plain Nextcloud folder adds the earlier versions the server keeps
//! (reason "server", `reasonLabel` "On the server, by <who>", icon cloud) and a notebook linked
//! to a GitHub repository the commits that changed the page (reason "github", `reasonLabel`
//! "In the repository: <its message>", `sizeLabel` its author and short id), in time order among
//! this device's; their text is fetched when first asked for ([`HistoryModel::text_at`] gives
//! "" until then; `text_serial` changes when one came).
//!
//! Differences: the host answers the remote versions at once (the C++ asked and was answered
//! later, a refresh of its own each time); they are asked for again when the page changes.

use std::collections::HashMap;

use brulion_dates::{add_days, format_date_short, ui_locale_or};
use brulion_tr::tr;
use brulion_util::paths;

use crate::events::{ListView, ModelEvent, Roles};
use crate::host::RemoteVersion;
use crate::listcore::{ListBase, WorkspaceList};
use crate::util::{effective_today, human_size, human_time};

pub const ROLES: &[&str] = &[
    "id",
    "time",
    "when",
    "clock",
    "day",
    "size",
    "sizeLabel",
    "reason",
    "reasonLabel",
    "reasonIcon",
    "newest",
];
const NEWEST: usize = 10;

/// How many versions of the page on GitHub are asked for at most.
pub const MAX_GITHUB_VERSIONS: usize = 30;

/// A row: a version of the page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Version {
    pub id: String,
    /// When the version was made, ms since the epoch.
    pub time_ms: i64,
    pub size: i64,
    pub reason: String,
    /// A version elsewhere: its id there (a GitHub commit, a Nextcloud version).
    pub remote: String,
    /// The commit's message (first line).
    pub message: String,
    /// Who wrote it.
    pub author: String,
}

impl Version {
    fn remote_version(&self) -> RemoteVersion {
        RemoteVersion {
            id: self.remote.clone(),
            reason: self.reason.clone(),
            time_ms: self.time_ms,
            size: self.size,
            message: self.message.clone(),
            author: self.author.clone(),
        }
    }
}

/// Translated label of a reason ("user" → "Replaced by your edit").
pub fn reason_label(reason: &str) -> String {
    match reason {
        "user" => tr!("brulion::content::HistoryModel", "Replaced by your edit"),
        "external" => tr!(
            "brulion::content::HistoryModel",
            "Replaced by another program"
        ),
        "sync" => tr!("brulion::content::HistoryModel", "Replaced by sync"),
        "import" => tr!("brulion::content::HistoryModel", "Replaced by an import"),
        "restore" => tr!(
            "brulion::content::HistoryModel",
            "Replaced by a restored version"
        ),
        // brulion-cli, e.g. an AI agent
        "cli" => tr!(
            "brulion::content::HistoryModel",
            "Replaced from the command line (agent)"
        ),
        "replace" => tr!(
            "brulion::content::HistoryModel",
            "Replaced by Find and replace in the notebook"
        ),
        _ => tr!("brulion::content::HistoryModel", "Replaced by Brulion"),
    }
}

/// The Lucide name of a reason's icon.
pub fn reason_icon(reason: &str) -> &'static str {
    match reason {
        "user" => "pencil",
        "external" => "file-text",
        "sync" => "refresh-cw",
        "import" => "import",
        "restore" => "history",
        "cli" => "terminal",
        "replace" => "search",
        "github" => "git-commit",
        "server" => "cloud",
        _ => "settings",
    }
}

/// A row's label: a remote version's (GitHub's commit message, the server's author), else its
/// reason's.
fn label_of(v: &Version) -> String {
    if v.reason == "github" {
        return tr!(
            "brulion::content::HistoryModel",
            "In the repository: %1",
            v.message
        );
    }
    if v.reason == "server" {
        return if v.author.is_empty() {
            tr!("brulion::content::HistoryModel", "On the server")
        } else {
            tr!(
                "brulion::content::HistoryModel",
                "On the server, by %1",
                v.author
            )
        };
    }
    reason_label(&v.reason)
}

#[derive(Debug)]
pub struct HistoryModel {
    base: ListBase,
    rows: Vec<Version>,
    /// The page's versions on GitHub and on the server (`remote_path`'s).
    github: Vec<Version>,
    server: Vec<Version>,
    /// The page they were asked for ("" none).
    remote_path: String,
    /// A remote version's id → its text of the page.
    texts: HashMap<String, String>,
    text_serial: u32,
    path: String,
    locale: String,
    today: String,
    current: String,
    exists: bool,
}

impl Default for HistoryModel {
    fn default() -> Self {
        HistoryModel::new()
    }
}

impl HistoryModel {
    pub fn new() -> Self {
        HistoryModel {
            base: ListBase::new(120),
            rows: Vec::new(),
            github: Vec::new(),
            server: Vec::new(),
            remote_path: String::new(),
            texts: HashMap::new(),
            text_serial: 0,
            path: String::new(),
            locale: "pl".to_string(),
            today: String::new(),
            current: String::new(),
            exists: false,
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn set_path(&mut self, path: &str) {
        let p = paths::normalize(path);
        if self.path == p {
            return;
        }
        self.path = p;
        self.base.core.signal("pathChanged");
        self.schedule_refresh(0);
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_string();
        self.base.core.signal("localeChanged");
        let n = self.rows.len();
        self.base.core.changed_all(n, Roles::All);
    }

    pub fn today(&self) -> &str {
        &self.today
    }

    pub fn set_today(&mut self, today: &str) {
        if self.today == today {
            return;
        }
        self.today = today.to_string();
        self.base.core.signal("todayChanged");
        let n = self.rows.len();
        self.base.core.changed_all(n, Roles::All);
    }

    /// The page as it is now.
    pub fn current_text(&self) -> &str {
        &self.current
    }

    /// The page exists (a deleted page has versions but no file).
    pub fn exists(&self) -> bool {
        self.exists
    }

    /// Changes when a remote version's text came ([`Self::text_at`] of it is no longer "").
    pub fn text_serial(&self) -> u32 {
        self.text_serial
    }

    pub fn version(&self, row: usize) -> Option<&Version> {
        self.rows.get(row)
    }

    /// The row of version `id`, `None` when it is not (or no longer) listed.
    pub fn row_of(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|v| v.id == id)
    }

    /// The text of the version in `row` ("" for a bad row; a remote version's not fetched yet:
    /// "", and fetched — `text_serial`).
    pub fn text_at(&mut self, row: usize) -> String {
        let Some(host) = self.host() else {
            return String::new();
        };
        let Some(v) = self.rows.get(row).cloned() else {
            return String::new();
        };
        if v.remote.is_empty() {
            return host.history_text(&v.id);
        }
        // (Asked for once; text_serial says when it came.)
        if !self.texts.contains_key(&v.id)
            && let Some(text) = host.remote_version_text(&self.path, &v.remote_version())
        {
            self.texts.insert(v.id.clone(), text);
            self.text_serial += 1;
            self.base.core.signal("textsChanged");
        }
        self.texts.get(&v.id).cloned().unwrap_or_default()
    }

    /// Writes the version in `row` back to the page (the current text is kept as a version
    /// first).
    pub fn restore(&mut self, row: usize) -> bool {
        let Some(host) = self.host() else {
            return false;
        };
        let Some(v) = self.rows.get(row).cloned() else {
            return false;
        };
        // (A version elsewhere: its text, once fetched, written as the page — this text kept as
        // a version.)
        if !v.remote.is_empty() && !self.texts.contains_key(&v.id) {
            return false;
        }
        let ok = if v.remote.is_empty() {
            host.restore_version(&self.path, &v.id)
        } else {
            host.write_file(&self.path, &self.texts[&v.id])
        };
        self.refresh_now();
        ok
    }

    fn fetch_remote(&mut self, host: &dyn crate::host::ContentHost) {
        self.remote_path = self.path.clone();
        self.github.clear();
        self.server.clear();
        if self.path.is_empty() {
            return;
        }
        for v in host.github_versions(&self.path, MAX_GITHUB_VERSIONS) {
            self.github.push(Version {
                id: format!("github:{}", v.id),
                time_ms: v.time_ms,
                size: 0,
                reason: "github".to_string(),
                remote: v.id,
                message: v.message,
                author: v.author,
            });
        }
        for v in host.server_versions(&self.path) {
            self.server.push(Version {
                id: format!("server:{}", v.id),
                time_ms: v.time_ms,
                size: v.size,
                reason: "server".to_string(),
                remote: v.id,
                message: String::new(),
                author: v.author,
            });
        }
    }

    fn today_date(&self) -> Option<brulion_dates::Date> {
        self.host().map(|h| effective_today(&self.today, h.now()))
    }
}

impl WorkspaceList for HistoryModel {
    fn base(&self) -> &ListBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ListBase {
        &mut self.base
    }

    fn rows(&self) -> usize {
        self.rows.len()
    }

    fn refresh(&mut self) {
        let mut next: Vec<Version> = Vec::new();
        let mut current = String::new();
        let mut exists = false;
        let host = self.host();
        if let Some(host) = host.as_ref()
            && host.is_open()
            && !self.path.is_empty()
        {
            exists = host.exists(&self.path);
            current = if exists {
                host.read_file(&self.path)
            } else {
                String::new()
            };
            for e in host.history_list(&self.path) {
                next.push(Version {
                    id: e.id,
                    time_ms: e.time_ms,
                    size: e.size,
                    reason: e.reason,
                    ..Version::default()
                });
            }
        }
        // The page's versions on GitHub and the server, in time order among this device's.
        if let Some(host) = host.as_ref()
            && self.remote_path != self.path
        {
            self.fetch_remote(host.as_ref());
        }
        next.extend(self.github.iter().cloned());
        next.extend(self.server.iter().cloned());
        next.sort_by_key(|a| std::cmp::Reverse(a.time_ms));
        self.base
            .core
            .apply_rows(&mut self.rows, next, |v| v.id.clone(), |a, b| a == b);
        // "newest" moves with new versions.
        if !self.rows.is_empty() {
            let last = 1usize.min(self.rows.len() - 1);
            self.base.core.push(ModelEvent::Changed {
                first: 0,
                last,
                roles: Roles::Some(vec![NEWEST]),
            });
        }
        if current != self.current || exists != self.exists {
            self.current = current;
            self.exists = exists;
            self.base.core.signal("currentChanged");
        }
    }
}

impl ListView for HistoryModel {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn role_names(&self) -> &'static [&'static str] {
        ROLES
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(v) = self.rows.get(row) else {
            return String::new();
        };
        let locale = ui_locale_or(&self.locale);
        let local = self.host().and_then(|h| h.local_datetime(v.time_ms));
        match role {
            0 => v.id.clone(),
            1 => local
                .map(|t| {
                    format!(
                        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                        t.year(),
                        t.month(),
                        t.day(),
                        t.hour(),
                        t.minute(),
                        t.second()
                    )
                })
                .unwrap_or_default(),
            2 => {
                if local.is_some() {
                    human_time(v.time_ms, local, self.today_date(), locale)
                } else {
                    String::new()
                }
            }
            3 => local
                .map(|t| format!("{:02}:{:02}", t.hour(), t.minute()))
                .unwrap_or_default(),
            4 => {
                let (Some(t), Some(today)) = (local, self.today_date()) else {
                    return String::new();
                };
                let d = t.date();
                if d == today {
                    tr!("brulion::content::HistoryModel", "Today")
                } else if add_days(today, -1) == Some(d) {
                    tr!("brulion::content::HistoryModel", "Yesterday")
                } else {
                    format_date_short(d, locale, Some(i32::from(today.year())))
                }
            }
            5 => v.size.to_string(),
            6 => {
                if v.reason == "github" {
                    let short: String = v.remote.chars().take(7).collect();
                    if v.author.is_empty() {
                        short
                    } else {
                        format!("{} · {short}", v.author)
                    }
                } else {
                    human_size(v.size, locale)
                }
            }
            7 => v.reason.clone(),
            8 => label_of(v),
            9 => reason_icon(&v.reason).to_string(),
            NEWEST => (row == 0).to_string(),
            _ => String::new(),
        }
    }

    fn events(&self) -> &[ModelEvent] {
        self.base.core.events()
    }
}
