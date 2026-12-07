//! Publishing targets (docs/UI.md "Publishing"): where a site goes — GitHub Pages, a WebDAV
//! folder, Nextcloud with a public link, a folder on this device — what it holds
//! ([`PublishScope`]) and how the last publish went. Plain data with JSON for the store (no
//! secrets: passwords and tokens are kept in owner-only files, [`crate::store`]) — `target.h`,
//! `target.cpp`.

use brulion_crypto::{Base64Mode, decode_base64, encode_base64, random_bytes};
use brulion_github::{
    encode_path, is_valid_branch_name, is_valid_owner, is_valid_repo_name, normalize_folder,
};
use brulion_qt::{IsoDateTime, IsoZone, clean_path, date_from_iso, date_time_from_iso};
use brulion_qtjson::{Object, Value};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::{nextcloud_dav_url, trim_trailing_slashes};
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use jiff::civil::Date;

use crate::protect::PROTECT_SALT_SIZE;
use crate::selection::{PublishItem, PublishScope, item_kind_from_name, item_kind_name};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TargetKind {
    #[default]
    GitHubPages,
    WebDav,
    Nextcloud,
    Folder,
}

/// "github" | "webdav" | "nextcloud" | "folder".
pub fn kind_name(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::GitHubPages => "github",
        TargetKind::WebDav => "webdav",
        TargetKind::Nextcloud => "nextcloud",
        TargetKind::Folder => "folder",
    }
}

pub fn kind_from_name(name: &str) -> Option<TargetKind> {
    match name {
        "github" => Some(TargetKind::GitHubPages),
        "webdav" => Some(TargetKind::WebDav),
        "nextcloud" => Some(TargetKind::Nextcloud),
        "folder" => Some(TargetKind::Folder),
        _ => None,
    }
}

/// What is uploaded: the static website (a page per note, index, tags, search) or one HTML
/// document holding every page (`index.html`, the pictures inside).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SiteContent {
    #[default]
    Site,
    Document,
}

/// "site" | "document".
pub fn content_name(content: SiteContent) -> &'static str {
    match content {
        SiteContent::Site => "site",
        SiteContent::Document => "document",
    }
}

pub fn content_from_name(name: &str) -> SiteContent {
    if name == "document" {
        SiteContent::Document
    } else {
        SiteContent::Site
    }
}

/// How the last publish (or unpublish) of a target went.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PublishStatus {
    /// Local time; `None`: never.
    pub at: Option<IsoDateTime>,
    /// "publish" | "unpublish".
    pub operation: String,
    pub ok: bool,
    /// Where the site is.
    pub url: String,
    pub pages: i32,
    /// New and changed files.
    pub uploaded: i32,
    pub deleted: i32,
    pub unchanged: i32,
    pub conflicts: i32,
    /// GitHub: the commit made.
    pub commit: String,
    /// "" when it went well ([`crate::messages::error_text`]).
    pub error_code: String,
    /// The server's own words, when it gave any.
    pub error: String,
}

impl PublishStatus {
    pub fn is_valid(&self) -> bool {
        self.at.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishTarget {
    /// Stable, file-name safe ("t" + 12 hex digits: [`new_target_id`]).
    pub id: String,
    /// The user's name for it ("Blog", "Przepisy dla rodziny").
    pub name: String,
    pub kind: TargetKind,

    // GitHub Pages
    /// "owner/name".
    pub repository: String,
    /// Made (without history) when missing.
    pub branch: String,
    /// The folder in the branch ("" its root, "docs"). GitHub Pages serves a branch's root or its
    /// `docs` folder: another folder is published, but Pages is not turned on for it. Nextcloud:
    /// the folder in the user's files ("Publiczne/Przepisy").
    pub folder: String,

    // WebDAV
    /// The folder's WebDAV address ("https://example.com/dav/strona").
    pub url: String,

    // Nextcloud
    /// "cloud.example.com", "https://example.com/nextcloud".
    pub server: String,
    /// A public link to the folder.
    pub share: bool,
    /// The link's expiry date (`None`: none).
    pub share_expires: Option<Date>,
    /// The link asks for a password (the secret "share").
    pub share_password: bool,

    // WebDAV, Nextcloud
    pub username: String,

    // A folder on this device
    pub path: String,

    /// The address people open, when known beforehand (WebDAV, a folder served by a web server;
    /// GitHub: a custom domain — else GitHub's own). Nextcloud: the public link once made.
    pub site_url: String,
    /// The site's title ("" = the notebook's name).
    pub title: String,
    pub content: SiteContent,
    /// Password-protected pages ([`crate::protect`]): every page and file encrypted, opened with
    /// the password (the secret "pages") in the browser.
    pub protect: bool,
    /// The site's PBKDF2 salt (Base64, not secret; made by [`ensure_protect_salt`] when protection
    /// is turned on).
    pub protect_salt: String,
    pub scope: PublishScope,
    pub last: PublishStatus,
}

impl Default for PublishTarget {
    fn default() -> Self {
        PublishTarget {
            id: String::new(),
            name: String::new(),
            kind: TargetKind::GitHubPages,
            repository: String::new(),
            branch: "gh-pages".to_owned(),
            folder: String::new(),
            url: String::new(),
            server: String::new(),
            share: true,
            share_expires: None,
            share_password: false,
            username: String::new(),
            path: String::new(),
            site_url: String::new(),
            title: String::new(),
            content: SiteContent::Site,
            protect: false,
            protect_salt: String::new(),
            scope: PublishScope::default(),
            last: PublishStatus::default(),
        }
    }
}

// ---- dates in the store's JSON ----------------------------------------------------------------

/// `QDateTime::toString(Qt::ISODate)`: "2026-11-20T18:30:00", with "Z" or "+hh:mm" for a time
/// that has a zone; "" for none.
pub(crate) fn iso_date_time_text(at: &Option<IsoDateTime>) -> String {
    let Some(t) = at else {
        return String::new();
    };
    let zone = match t.zone {
        IsoZone::Local => String::new(),
        IsoZone::Utc => "Z".to_owned(),
        IsoZone::Offset(seconds) => {
            let sign = if seconds < 0 { '-' } else { '+' };
            let abs = seconds.abs();
            format!("{sign}{:02}:{:02}", abs / 3600, abs / 60 % 60)
        }
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{zone}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

/// `QDate::toString(Qt::ISODate)`; "" for none.
pub(crate) fn iso_date_text(date: &Option<Date>) -> String {
    match date {
        Some(d) => format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()),
        None => String::new(),
    }
}

/// `QDate::fromString(text, Qt::ISODate)`.
pub(crate) fn iso_date_from_text(text: &str) -> Option<Date> {
    let (y, m, d) = date_from_iso(text)?;
    Date::new(
        i16::try_from(y).ok()?,
        i8::try_from(m).ok()?,
        i8::try_from(d).ok()?,
    )
    .ok()
}

/// A local wall-clock time as the store keeps it.
pub fn local_time(time: jiff::civil::DateTime) -> IsoDateTime {
    IsoDateTime {
        year: i32::from(time.year()),
        month: time.month() as u8,
        day: time.day() as u8,
        hour: time.hour() as u8,
        minute: time.minute() as u8,
        second: time.second() as u8,
        msec: (time.subsec_nanosecond() / 1_000_000) as u16,
        zone: IsoZone::Local,
    }
}

// ---- JSON -------------------------------------------------------------------------------------

fn scope_to_json(scope: &PublishScope) -> Object {
    let items: Vec<Value> = scope
        .items
        .iter()
        .map(|item| {
            let mut o = Object::new();
            o.insert("kind", item_kind_name(item.kind));
            o.insert("value", item.value.as_str());
            Value::Object(o)
        })
        .collect();
    let mut out = Object::new();
    out.insert("items", items);
    if scope.linked_pages {
        out.insert("linkedPages", true);
    }
    if scope.only_marked {
        out.insert("onlyMarked", true);
    }
    if scope.extension_pages {
        out.insert("extensionPages", true);
    }
    if scope.ai_conversations {
        out.insert("aiConversations", true);
    }
    out
}

fn scope_from_json(object: &Value) -> PublishScope {
    let mut scope = PublishScope::default();
    if let Some(items) = object.get("items").as_array() {
        for v in items {
            let kind = item_kind_from_name(&v.get("kind").to_qstring());
            if let Some(kind) = kind {
                scope.add(PublishItem::new(kind, v.get("value").to_qstring()));
            }
        }
    }
    scope.linked_pages = object.get("linkedPages").to_bool();
    scope.only_marked = object.get("onlyMarked").to_bool();
    scope.extension_pages = object.get("extensionPages").to_bool();
    scope.ai_conversations = object.get("aiConversations").to_bool();
    scope
}

fn put_string(o: &mut Object, key: &str, value: &str) {
    if !value.is_empty() {
        o.insert(key, value);
    }
}

/// A `QJsonValue::toString(default)`: the text when the value is a string, else `default`.
fn string_or(value: &Value, default: &str) -> String {
    value.as_str().unwrap_or(default).to_owned()
}

pub fn status_to_json(status: &PublishStatus) -> Object {
    let mut o = Object::new();
    o.insert("at", iso_date_time_text(&status.at));
    o.insert("operation", status.operation.as_str());
    o.insert("ok", status.ok);
    put_string(&mut o, "url", &status.url);
    o.insert("pages", status.pages);
    o.insert("uploaded", status.uploaded);
    o.insert("deleted", status.deleted);
    o.insert("unchanged", status.unchanged);
    if status.conflicts > 0 {
        o.insert("conflicts", status.conflicts);
    }
    put_string(&mut o, "commit", &status.commit);
    put_string(&mut o, "errorCode", &status.error_code);
    put_string(&mut o, "error", &status.error);
    o
}

pub fn status_from_json(o: &Value) -> PublishStatus {
    PublishStatus {
        at: date_time_from_iso(&o.get("at").to_qstring()),
        operation: o.get("operation").to_qstring(),
        ok: o.get("ok").to_bool(),
        url: o.get("url").to_qstring(),
        pages: o.get("pages").to_int(),
        uploaded: o.get("uploaded").to_int(),
        deleted: o.get("deleted").to_int(),
        unchanged: o.get("unchanged").to_int(),
        conflicts: o.get("conflicts").to_int(),
        commit: o.get("commit").to_qstring(),
        error_code: o.get("errorCode").to_qstring(),
        error: o.get("error").to_qstring(),
    }
}

pub fn target_to_json(t: &PublishTarget) -> Object {
    let mut o = Object::new();
    o.insert("id", t.id.as_str());
    o.insert("name", t.name.as_str());
    o.insert("kind", kind_name(t.kind));
    match t.kind {
        TargetKind::GitHubPages => {
            o.insert("repository", t.repository.as_str());
            o.insert("branch", t.branch.as_str());
            put_string(&mut o, "folder", &t.folder);
        }
        TargetKind::WebDav => {
            o.insert("url", t.url.as_str());
            put_string(&mut o, "username", &t.username);
        }
        TargetKind::Nextcloud => {
            o.insert("server", t.server.as_str());
            o.insert("username", t.username.as_str());
            o.insert("folder", t.folder.as_str());
            o.insert("share", t.share);
            if t.share_expires.is_some() {
                o.insert("shareExpires", iso_date_text(&t.share_expires));
            }
            if t.share_password {
                o.insert("sharePassword", true);
            }
        }
        TargetKind::Folder => o.insert("path", t.path.as_str()),
    }
    put_string(&mut o, "siteUrl", &t.site_url);
    put_string(&mut o, "title", &t.title);
    o.insert("content", content_name(t.content));
    if t.protect {
        o.insert("protect", true);
    }
    put_string(&mut o, "protectSalt", &t.protect_salt);
    o.insert("scope", scope_to_json(&t.scope));
    if t.last.is_valid() {
        o.insert("last", status_to_json(&t.last));
    }
    o
}

pub fn target_from_json(o: &Value) -> PublishTarget {
    let mut t = PublishTarget {
        id: o.get("id").to_qstring(),
        name: o.get("name").to_qstring(),
        kind: kind_from_name(&o.get("kind").to_qstring()).unwrap_or(TargetKind::GitHubPages),
        ..PublishTarget::default()
    };
    t.repository = o.get("repository").to_qstring();
    t.branch = string_or(o.get("branch"), &t.branch);
    t.folder = o.get("folder").to_qstring();
    t.url = o.get("url").to_qstring();
    t.server = o.get("server").to_qstring();
    t.username = o.get("username").to_qstring();
    t.path = o.get("path").to_qstring();
    t.share = o.get("share").to_bool_or(true);
    t.share_expires = iso_date_from_text(&o.get("shareExpires").to_qstring());
    t.share_password = o.get("sharePassword").to_bool();
    t.site_url = o.get("siteUrl").to_qstring();
    t.title = o.get("title").to_qstring();
    t.content = content_from_name(&o.get("content").to_qstring());
    t.protect = o.get("protect").to_bool();
    t.protect_salt = o.get("protectSalt").to_qstring();
    t.scope = scope_from_json(o.get("scope"));
    if o.get("last").is_object() {
        t.last = status_from_json(o.get("last"));
    }
    t
}

/// A new target id: "t" and 12 random hex digits.
pub fn new_target_id() -> String {
    let mut id = String::from("t");
    for byte in random_bytes(12, None) {
        id.push(char::from_digit(u32::from(byte % 16), 16).unwrap_or('0'));
    }
    id
}

/// Give a protected target its salt when it has none (16 random bytes, Base64): true when it
/// changed.
pub fn ensure_protect_salt(target: &mut PublishTarget) -> bool {
    let has = decode_base64(&target.protect_salt, Base64Mode::Strict)
        .is_some_and(|salt| salt.len() >= PROTECT_SALT_SIZE);
    if !target.protect || has {
        return false;
    }
    target.protect_salt = encode_base64(&random_bytes(PROTECT_SALT_SIZE, None));
    true
}

// ---- checks and addresses ---------------------------------------------------------------------

fn is_http_url(text: &str) -> bool {
    let url = Url::parse(text.trim(), ParsingMode::Strict);
    url.is_valid() && (url.scheme() == "https" || url.scheme() == "http") && !url.host().is_empty()
}

/// A URL for show: scheme and user info removed, no trailing slash.
fn short_url(text: &str) -> String {
    let url = Url::new(text.trim());
    if !url.is_valid() || url.host().is_empty() {
        return text.trim().to_owned();
    }
    let out = url.host() + &url.path_pretty();
    out.trim_end_matches('/').to_owned()
}

/// `QDir::isAbsolutePath` where paths are POSIX's: a leading '/', or ':' (a resource).
fn is_absolute_path(path: &str) -> bool {
    path.starts_with('/') || path.starts_with(':')
}

/// What keeps the target from being used, as a code ("" = none): "no-name", "bad-repository",
/// "bad-branch", "bad-folder", "bad-url", "bad-server", "no-username", "no-folder", "no-path".
pub fn check_target(t: &PublishTarget) -> String {
    if t.name.trim().is_empty() {
        return "no-name".to_owned();
    }
    match t.kind {
        TargetKind::GitHubPages => {
            let repository = t.repository.trim();
            let parts: Vec<&str> = repository.split('/').collect();
            if parts.len() != 2 || !is_valid_owner(parts[0]) || !is_valid_repo_name(parts[1]) {
                return "bad-repository".to_owned();
            }
            if !is_valid_branch_name(t.branch.trim()) {
                return "bad-branch".to_owned();
            }
            if normalize_folder(&t.folder).is_none() {
                return "bad-folder".to_owned();
            }
        }
        TargetKind::WebDav => {
            if !is_http_url(&t.url) {
                return "bad-url".to_owned();
            }
        }
        TargetKind::Nextcloud => {
            if t.server.trim().is_empty() || !is_http_url(&nextcloud_dav_url(&t.server, "x", "")) {
                return "bad-server".to_owned();
            }
            if t.username.trim().is_empty() {
                return "no-username".to_owned();
            }
            let folder = paths::normalize(&t.folder);
            // A public link to the user's whole folder would publish every file of the account.
            if folder.is_empty() {
                return "no-folder".to_owned();
            }
            if normalize_folder(&folder).is_none() {
                return "bad-folder".to_owned();
            }
        }
        TargetKind::Folder => {
            if t.path.trim().is_empty() || !is_absolute_path(t.path.trim()) {
                return "no-path".to_owned();
            }
        }
    }
    if !t.site_url.trim().is_empty() && !is_http_url(&t.site_url) {
        return "bad-url".to_owned();
    }
    String::new()
}

/// The WebDAV folder a target writes to (WebDAV: `url`; Nextcloud: the user's `folder` on
/// `server`); "" for the others.
pub fn dav_url(t: &PublishTarget) -> String {
    match t.kind {
        TargetKind::WebDav => trim_trailing_slashes(t.url.trim()).to_owned(),
        TargetKind::Nextcloud => nextcloud_dav_url(
            t.server.trim(),
            t.username.trim(),
            &paths::normalize(&t.folder),
        ),
        TargetKind::GitHubPages | TargetKind::Folder => String::new(),
    }
}

/// Where the target publishes, as one string — a manifest made for another place does not apply:
/// "github:owner/name@gh-pages:docs", "webdav:https://…/strona", "nextcloud:https://…/remote.php/
/// dav/files/jan/Publiczne/Przepisy", "folder:/home/jan/www".
pub fn identity(t: &PublishTarget) -> String {
    match t.kind {
        TargetKind::GitHubPages => format!(
            "github:{}@{}:{}",
            to_lower(t.repository.trim()),
            t.branch.trim(),
            normalize_folder(&t.folder).unwrap_or_else(|| t.folder.clone())
        ),
        TargetKind::WebDav => format!("webdav:{}", dav_url(t)),
        TargetKind::Nextcloud => format!("nextcloud:{}", dav_url(t)),
        TargetKind::Folder => format!("folder:{}", clean_path(t.path.trim())),
    }
}

/// The place in a few words: "owner/name · gh-pages · docs", "example.com/dav/strona",
/// "cloud.example.com · Publiczne/Przepisy", "/home/jan/www". (A folder's path is written with
/// '/', as the host's native spelling is the facade's.)
pub fn describe(t: &PublishTarget) -> String {
    match t.kind {
        TargetKind::GitHubPages => {
            let mut out = format!("{} · {}", t.repository.trim(), t.branch.trim());
            let folder = normalize_folder(&t.folder).unwrap_or_default();
            if !folder.is_empty() {
                out.push_str(" · ");
                out.push_str(&folder);
            }
            out
        }
        TargetKind::WebDav => short_url(&t.url),
        TargetKind::Nextcloud => {
            let short = short_url(&nextcloud_dav_url(&t.server, "x", ""));
            format!(
                "{} · {}",
                short.split('/').next().unwrap_or(""),
                paths::normalize(&t.folder)
            )
        }
        TargetKind::Folder => clean_path(t.path.trim()),
    }
}

/// GitHub: the folder a Pages site serves for the target's folder ("/" for "", "/docs" for
/// "docs"); "" when Pages cannot serve it.
pub fn pages_path(t: &PublishTarget) -> String {
    if t.kind != TargetKind::GitHubPages {
        return String::new();
    }
    let folder = normalize_folder(&t.folder).unwrap_or_else(|| "-".to_owned());
    if folder.is_empty() {
        "/".to_owned()
    } else if folder == "docs" {
        "/docs".to_owned()
    } else {
        String::new()
    }
}

/// GitHub's address of a repository's Pages site: https://<owner>.github.io/<name>/ (the root for
/// a repository named <owner>.github.io).
pub fn default_pages_url(repository: &str) -> String {
    let mut fields = repository.split('/');
    let owner = to_lower(fields.next().unwrap_or("").trim());
    let name = fields.next().unwrap_or("").trim();
    if owner.is_empty() || name.is_empty() {
        return String::new();
    }
    let host = format!("{owner}.github.io");
    if to_lower(name) == host {
        return format!("https://{host}/");
    }
    format!("https://{host}/{name}/")
}

/// `QUrl::fromLocalFile(path).toString()` of a POSIX path: "file:///srv/www/index.html", a
/// relative path "file:www/index.html".
fn local_file_url(path: &str) -> String {
    let mut url = Url::new("file:");
    url.set_path_decoded(path);
    url.to_string_removing(false, false, false)
}

/// The address of the target's site after a publish: `site_url` when given; GitHub: `pages_url`
/// (what Pages reported, else [`default_pages_url`]) with the part of the target's folder below
/// the folder Pages serves; Nextcloud: `share_url`; a folder: its index.html as a file URL.
pub fn site_address(
    t: &PublishTarget,
    pages_url: &str,
    pages_folder: &str,
    share_url: &str,
) -> String {
    if !t.site_url.trim().is_empty() {
        return t.site_url.trim().to_owned();
    }
    match t.kind {
        TargetKind::GitHubPages => {
            let mut base = if pages_url.is_empty() {
                default_pages_url(&t.repository)
            } else {
                pages_url.to_owned()
            };
            if base.is_empty() {
                return String::new();
            }
            if !base.ends_with('/') {
                base.push('/');
            }
            // The target's folder below the one Pages serves ("/" serving "blog" → "blog/").
            let folder = normalize_folder(&t.folder).unwrap_or_default();
            // Unknown: Pages serves the folder it can (the root, docs/), else the branch's root.
            let served = if pages_folder.is_empty() {
                pages_path(t)
            } else {
                pages_folder.to_owned()
            };
            let served = served.trim_start_matches('/');
            if folder.is_empty() || folder == served {
                return base;
            }
            let below = if served.is_empty() {
                folder.as_str()
            } else {
                folder
                    .strip_prefix(served)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .unwrap_or("")
            };
            if below.is_empty() {
                base
            } else {
                format!("{base}{}/", encode_path(below))
            }
        }
        TargetKind::Nextcloud => share_url.to_owned(),
        TargetKind::Folder => local_file_url(&format!("{}/index.html", clean_path(t.path.trim()))),
        TargetKind::WebDav => String::new(),
    }
}

/// [`site_address`] without the optional parts.
pub fn site_address_of(t: &PublishTarget) -> String {
    site_address(t, "", "", "")
}
