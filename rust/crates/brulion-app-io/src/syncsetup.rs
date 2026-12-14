//! Nextcloud and Syncthing sync setup view models (`src/app/io/syncsetup.{h,cpp}`).
//!
//! Pure validation and error explanation ([`validate_server_url`], [`is_unencrypted_url`],
//! [`validate_user_name`], [`validate_server_folder`], [`nextcloud_security_url`],
//! [`describe_connection_error`], [`stignore_state`], [`merge_stignore`], [`same_nextcloud_account`])
//! plus [`NextcloudSetup`] and [`SyncthingSetup`].

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_qt::{HostAddress, Protocol, contains_ignoring_case};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::errors::{WebDavError, WebDavErrorCode, web_dav_error_code_name};
use brulion_sync::http::HttpTransport;
use brulion_sync::remote::{Post, Remote};
use brulion_sync::request::NowMs;
use brulion_sync::syncthing::{stignore_template, syncthing_default_url};
use brulion_sync::url::{nextcloud_dav_url, trim_trailing_slashes};
use brulion_sync::webdavclient::WebDavClient;
use brulion_tr::tr;
use brulion_util::unicode::{is_space, to_lower};
use brulion_vault::types::ChangeSource;

use crate::host::{IoSettingsHost, WorkspaceHost, plural};

fn server_url(server: &str) -> Url {
    let trimmed = server.trim();
    let full = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    Url::parse(&full, ParsingMode::Strict)
}

fn is_private_or_link_local(addr: &HostAddress) -> bool {
    if addr.is_null() {
        return false;
    }
    if addr.is_loopback() {
        return true;
    }
    match addr.protocol() {
        Protocol::IPv4 => {
            addr.is_in_subnet(&HostAddress::parse("10.0.0.0"), 8)
                || addr.is_in_subnet(&HostAddress::parse("172.16.0.0"), 12)
                || addr.is_in_subnet(&HostAddress::parse("192.168.0.0"), 16)
                || addr.is_in_subnet(&HostAddress::parse("169.254.0.0"), 16)
        }
        Protocol::IPv6 => {
            if let Some(v4) = addr.to_ipv4_address() {
                let mapped = HostAddress::from_ipv4(v4);
                return is_private_or_link_local(&mapped);
            }
            addr.is_in_subnet(&HostAddress::parse("fc00::"), 7)
                || addr.is_in_subnet(&HostAddress::parse("fe80::"), 10)
        }
        Protocol::Unknown => false,
    }
}

fn is_local_host(host: &str) -> bool {
    let lower = to_lower(host);
    if lower == "localhost"
        || lower.ends_with(".local")
        || lower.ends_with(".lan")
        || lower.ends_with(".home")
    {
        return true;
    }
    let addr = HostAddress::parse(host);
    is_private_or_link_local(&addr)
}

fn contains_any_ci(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| contains_ignoring_case(text, w))
}

fn stignore_rules(text: &str) -> Vec<String> {
    text.split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//") && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

fn missing_rules(existing: &str, recommended: &str) -> Vec<String> {
    let have: HashSet<String> = stignore_rules(existing).into_iter().collect();
    stignore_rules(recommended)
        .into_iter()
        .filter(|rule| !have.contains(rule))
        .collect()
}

// ---- Pure validation & helpers ----------------------------------------------------------------

/// Compare two Nextcloud account tuples (`shell::sameNextcloudAccount`).
pub fn same_nextcloud_account(url: &str, user: &str, other_url: &str, other_user: &str) -> bool {
    if user.trim() != other_user.trim() {
        return false;
    }
    let normalize = |address: &str| -> (String, String, i32, String) {
        let trimmed = address.trim();
        let mut u = Url::parse(trimmed, ParsingMode::Tolerant);
        if u.scheme().is_empty() && !trimmed.is_empty() {
            u = Url::parse(&format!("https://{trimmed}"), ParsingMode::Tolerant);
        }
        let scheme = to_lower(u.scheme());
        let host = to_lower(&u.host());
        let default_port = if scheme == "http" { 80 } else { 443 };
        let port = if u.port() >= 0 {
            u.port()
        } else {
            default_port
        };
        let path = trim_trailing_slashes(&u.normalized_path_fully_encoded()).to_owned();
        (scheme, host, port, path)
    };
    !url.trim().is_empty() && normalize(url) == normalize(other_url)
}

/// Validate a Nextcloud server address (`""` when valid).
pub fn validate_server_url(url: &str) -> String {
    let s = url.trim();
    if s.is_empty() {
        return tr!(
            "brulion::ioviews::NextcloudSetup",
            "Enter the address of your Nextcloud server."
        );
    }
    if s.chars().any(is_space) {
        return tr!(
            "brulion::ioviews::NextcloudSetup",
            "The address cannot contain spaces."
        );
    }
    let u = server_url(s);
    if !u.is_valid() || u.host().is_empty() {
        return tr!(
            "brulion::ioviews::NextcloudSetup",
            "This is not a server address. Enter it like https://cloud.example.com."
        );
    }
    if u.scheme() != "https" && u.scheme() != "http" {
        return tr!(
            "brulion::ioviews::NextcloudSetup",
            "The address must start with https://."
        );
    }
    String::new()
}

/// True when `url` uses plain `http://` to a non-local host.
pub fn is_unencrypted_url(url: &str) -> bool {
    let u = server_url(url);
    u.is_valid() && u.scheme() == "http" && !is_local_host(&u.host())
}

/// Validate a Nextcloud user name (`""` when valid).
pub fn validate_user_name(user: &str) -> String {
    let s = user.trim();
    if s.is_empty() {
        return tr!(
            "brulion::ioviews::NextcloudSetup",
            "Enter your Nextcloud user name."
        );
    }
    if s.contains('/') || s.contains('\\') {
        return tr!(
            "brulion::ioviews::NextcloudSetup",
            "A user name cannot contain slashes."
        );
    }
    String::new()
}

/// Validate a Nextcloud server folder (`""` when valid).
pub fn validate_server_folder(folder: &str) -> String {
    let s = folder.trim();
    if s.is_empty() || s == "/" || s == "." {
        return tr!(
            "brulion::ioviews::NextcloudSetup",
            "Enter a folder for the notes – an empty one would sync all your Nextcloud files."
        );
    }
    for seg in s.split('/').filter(|p| !p.is_empty()) {
        if seg == ".." {
            return tr!(
                "brulion::ioviews::NextcloudSetup",
                "The folder cannot contain “..”."
            );
        }
        if seg
            .chars()
            .any(|c| matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        {
            return tr!(
                "brulion::ioviews::NextcloudSetup",
                "The folder name cannot contain \\ : * ? \" < > |."
            );
        }
    }
    String::new()
}

/// URL of Nextcloud's Settings → Security page for creating an app password (`""` when invalid).
pub fn nextcloud_security_url(server: &str) -> String {
    if !validate_server_url(server).is_empty() {
        return String::new();
    }
    let dav = nextcloud_dav_url(server, "x", "");
    let Some(at) = dav.find("/remote.php/") else {
        return String::new();
    };
    format!("{}/index.php/settings/user/security", &dav[..at])
}

/// User-facing result of a Nextcloud connection test or folder creation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub code: String,
    pub title: String,
    pub message: String,
    pub hint: String,
    pub details: String,
    pub can_create_folder: bool,
    pub security_url: String,
}

/// Explain a failed WebDAV probe in plain language (`describeConnectionError`).
pub fn describe_connection_error(
    error: &WebDavError,
    browser: bool,
    server: &str,
) -> ConnectionTestResult {
    let host = server_url(server).host();
    let mut code = web_dav_error_code_name(error.code).to_owned();
    let title;
    let message;
    let mut hint = String::new();

    match error.code {
        WebDavErrorCode::Auth => {
            code = "auth".to_owned();
            title = tr!(
                "brulion::ioviews::NextcloudSetup",
                "Wrong user name or password"
            );
            message = tr!(
                "brulion::ioviews::NextcloudSetup",
                "Nextcloud did not accept the user name or the password."
            );
            hint = tr!(
                "brulion::ioviews::NextcloudSetup",
                "Use an app password, not your account password: in Nextcloud open Settings → Security, enter a name such as “Brulion – phone” under “Devices & sessions” and click “Create new app password”. Copy the password shown and paste it here."
            );
        }
        WebDavErrorCode::Forbidden => {
            title = tr!("brulion::ioviews::NextcloudSetup", "Access denied");
            message = tr!(
                "brulion::ioviews::NextcloudSetup",
                "The server refused access to the folder (HTTP 403)."
            );
            hint = tr!(
                "brulion::ioviews::NextcloudSetup",
                "After many failed attempts Nextcloud blocks logins for a while. Check that the folder is yours or shared with you with permission to edit."
            );
        }
        WebDavErrorCode::NotFound => {
            title = tr!("brulion::ioviews::NextcloudSetup", "Folder not found");
            message = tr!(
                "brulion::ioviews::NextcloudSetup",
                "The server has no such folder."
            );
        }
        WebDavErrorCode::Timeout => {
            title = tr!("brulion::ioviews::NextcloudSetup", "No answer");
            message = tr!(
                "brulion::ioviews::NextcloudSetup",
                "The server did not answer in time."
            );
            hint = tr!(
                "brulion::ioviews::NextcloudSetup",
                "Try again in a moment. A slow mobile connection or an overloaded server can cause this."
            );
        }
        WebDavErrorCode::Parse => {
            code = "not-webdav".to_owned();
            title = tr!(
                "brulion::ioviews::NextcloudSetup",
                "This is not a Nextcloud address"
            );
            message = tr!(
                "brulion::ioviews::NextcloudSetup",
                "The server answered, but not like Nextcloud's file access (WebDAV)."
            );
            hint = tr!(
                "brulion::ioviews::NextcloudSetup",
                "Enter the address you open Nextcloud with in a web browser, for example https://cloud.example.com or https://example.com/nextcloud."
            );
        }
        WebDavErrorCode::InsufficientStorage => {
            title = tr!("brulion::ioviews::NextcloudSetup", "No space on the server");
            message = tr!(
                "brulion::ioviews::NextcloudSetup",
                "Your Nextcloud storage is full."
            );
            hint = tr!(
                "brulion::ioviews::NextcloudSetup",
                "Free some space or ask the server administrator for a larger quota."
            );
        }
        WebDavErrorCode::Server => {
            title = tr!("brulion::ioviews::NextcloudSetup", "Server error");
            message = tr!(
                "brulion::ioviews::NextcloudSetup",
                "The server reported an error (HTTP %1).",
                error.status
            );
            hint = tr!(
                "brulion::ioviews::NextcloudSetup",
                "This is a problem on the server side. Try again later."
            );
        }
        WebDavErrorCode::Network => {
            let detail = &error.message;
            if browser {
                code = "cors".to_owned();
                title = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "The browser blocked the connection"
                );
                message = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "A web page may only talk to a Nextcloud server that allows it (CORS), and Nextcloud does not allow it by default. The server may also be unreachable."
                );
                hint = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "Ways that work: use the Brulion app for Linux or Android (no such limit there); host Brulion's web version on the same server as Nextcloud (on NixOS the module services.brulion-web with its Nextcloud proxy); or add CORS headers for this site on the server. See docs/WASM.md."
                );
            } else if contains_any_ci(
                detail,
                &["ssl", "tls", "certificate", "certyfikat", "handshake"],
            ) {
                code = "tls".to_owned();
                title = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "Secure connection failed"
                );
                message = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "The server's certificate is not trusted: it may have expired, be self-signed or be issued for another name than “%1”.",
                    host
                );
                hint = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "Use the exact address the certificate is for, renew the certificate (for example with Let's Encrypt), or install your own certificate authority on this device. Brulion never sends your password to an untrusted server."
                );
            } else if (contains_ignoring_case(detail, "host")
                && contains_ignoring_case(detail, "not found"))
                || contains_any_ci(
                    detail,
                    &[
                        "not known",
                        "unknown host",
                        "no address",
                        "name resolution",
                        "nie znaleziono",
                    ],
                )
            {
                code = "dns".to_owned();
                title = tr!("brulion::ioviews::NextcloudSetup", "Server not found");
                message = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "No server answers to the name “%1”.",
                    host
                );
                hint = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "Check the address for typos and that this device is online."
                );
            } else if contains_any_ci(detail, &["refused", "odmowa"]) {
                code = "refused".to_owned();
                title = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "The server does not answer"
                );
                message = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "“%1” refused the connection.",
                    host
                );
                hint = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "Is the server running, and is the port in the address right?"
                );
            } else {
                title = tr!("brulion::ioviews::NextcloudSetup", "No connection");
                message = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "Cannot reach the server."
                );
                hint = tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "Check the address and the internet connection of this device."
                );
            }
        }
        WebDavErrorCode::Cancelled => {
            title = tr!("brulion::ioviews::NextcloudSetup", "Cancelled");
            message = tr!(
                "brulion::ioviews::NextcloudSetup",
                "The test was cancelled."
            );
        }
        _ => {
            title = tr!("brulion::ioviews::NextcloudSetup", "Unexpected answer");
            message = if error.status > 0 {
                tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "The server answered with HTTP %1.",
                    error.status
                )
            } else {
                tr!(
                    "brulion::ioviews::NextcloudSetup",
                    "The connection test failed."
                )
            };
        }
    }

    ConnectionTestResult {
        ok: false,
        code,
        title,
        message,
        hint,
        details: error.message.clone(),
        can_create_folder: false,
        security_url: String::new(),
    }
}

/// State of the vault's `.stignore` (`"missing"` | `"outdated"` | `"current"`).
pub fn stignore_state(existing: &str, exists: bool, recommended: &str) -> &'static str {
    if !exists {
        return "missing";
    }
    if missing_rules(existing, recommended).is_empty() {
        "current"
    } else {
        "outdated"
    }
}

/// Merge missing recommended rules onto an existing `.stignore`, preserving EOL style.
pub fn merge_stignore(existing: &str, recommended: &str) -> String {
    if existing.trim().is_empty() {
        return recommended.to_owned();
    }
    let missing = missing_rules(existing, recommended);
    if missing.is_empty() {
        return existing.to_owned();
    }
    let eol = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trimmed = existing.trim_end_matches(['\n', '\r', ' ']);
    format!(
        "{trimmed}{eol}{eol}// Brulion — dopisane zalecane reguły (patrz Synchronizacja → Syncthing).{eol}{}{eol}",
        missing.join(eol)
    )
}

// ---- NextcloudSetup ---------------------------------------------------------------------------

/// One sync-interval choice (`NextcloudSetup::intervalOptions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntervalOption {
    pub value: i32,
    pub text: String,
}

/// Events emitted by [`NextcloudSetup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextcloudSetupEvent {
    SettingsChanged,
    DraftChanged,
    TestingChanged,
    TestResultChanged,
    Saved,
    ErrorOccurred(String),
}

struct NextcloudProbeSink {
    testing: usize,
    generation: u64,
    completed: Vec<(u64, ConnectionTestResult)>,
    /// Keep active `WebDavClient` instances alive until their callback finishes.
    active_clients: Vec<(u64, Rc<WebDavClient>)>,
    next_client_id: u64,
}

impl Default for NextcloudProbeSink {
    fn default() -> Self {
        Self {
            testing: 0,
            generation: 0,
            completed: Vec::new(),
            active_clients: Vec::new(),
            next_client_id: 1,
        }
    }
}

/// Nextcloud sync setup wizard view model (`NextcloudSetup`).
pub struct NextcloudSetup {
    enabled: bool,
    url: String,
    user: String,
    password: String,
    folder: String,
    interval: i32,
    device_name: String,
    show_errors: bool,
    browser: bool,
    test_result: Option<ConnectionTestResult>,
    transport: Option<Rc<dyn HttpTransport>>,
    post: Post,
    now_ms: NowMs,
    sink: Rc<RefCell<NextcloudProbeSink>>,
    events: Vec<NextcloudSetupEvent>,
}

impl std::fmt::Debug for NextcloudSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NextcloudSetup")
            .field("enabled", &self.enabled)
            .field("url", &self.url)
            .field("user", &self.user)
            .field("folder", &self.folder)
            .field("interval", &self.interval)
            .field("testing", &self.testing())
            .finish_non_exhaustive()
    }
}

impl NextcloudSetup {
    pub fn new(transport: Option<Rc<dyn HttpTransport>>, post: Post, now_ms: NowMs) -> Self {
        Self {
            enabled: false,
            url: String::new(),
            user: String::new(),
            password: String::new(),
            folder: String::new(),
            interval: 15,
            device_name: String::new(),
            show_errors: false,
            browser: false,
            test_result: None,
            transport,
            post,
            now_ms,
            sink: Rc::new(RefCell::new(NextcloudProbeSink::default())),
            events: Vec::new(),
        }
    }

    pub fn set_transport(&mut self, transport: Option<Rc<dyn HttpTransport>>) {
        self.transport = transport;
    }

    pub fn reload(&mut self, settings: Option<&dyn IoSettingsHost>) {
        if let Some(s) = settings {
            self.enabled = s.nextcloud_enabled();
            self.url = s.nextcloud_server();
            self.user = s.nextcloud_user();
            self.folder = s.proposed_nextcloud_folder();
            self.interval = s.nextcloud_interval_minutes();
            self.device_name = s.nextcloud_device_name();
        }
        self.password.clear();
        self.show_errors = false;
        self.events.push(NextcloudSetupEvent::DraftChanged);
        self.clear_test_result();
    }

    // ---- draft fields --------------------------------------------------------------------------

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            self.enabled = on;
            self.events.push(NextcloudSetupEvent::DraftChanged);
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn set_url(&mut self, url: &str) {
        if self.url != url {
            self.url = url.to_owned();
            self.events.push(NextcloudSetupEvent::DraftChanged);
        }
    }

    pub fn user(&self) -> &str {
        &self.user
    }

    pub fn set_user(&mut self, user: &str) {
        if self.user != user {
            self.user = user.to_owned();
            self.events.push(NextcloudSetupEvent::DraftChanged);
        }
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    pub fn set_password(&mut self, password: &str) {
        if self.password != password {
            self.password = password.to_owned();
            self.events.push(NextcloudSetupEvent::DraftChanged);
        }
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn set_folder(&mut self, folder: &str) {
        if self.folder != folder {
            self.folder = folder.to_owned();
            self.events.push(NextcloudSetupEvent::DraftChanged);
        }
    }

    pub fn interval(&self) -> i32 {
        self.interval
    }

    pub fn set_interval(&mut self, minutes: i32) {
        let clamped = minutes.clamp(0, 24 * 60);
        if self.interval != clamped {
            self.interval = clamped;
            self.events.push(NextcloudSetupEvent::DraftChanged);
        }
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub fn set_device_name(&mut self, name: &str) {
        if self.device_name != name {
            self.device_name = name.to_owned();
            self.events.push(NextcloudSetupEvent::DraftChanged);
        }
    }

    pub fn show_errors(&self) -> bool {
        self.show_errors
    }

    pub fn set_show_errors(&mut self, on: bool) {
        if self.show_errors != on {
            self.show_errors = on;
            self.events.push(NextcloudSetupEvent::DraftChanged);
        }
    }

    pub fn browser(&self) -> bool {
        self.browser
    }

    pub fn set_browser(&mut self, on: bool) {
        if self.browser != on {
            self.browser = on;
            self.events.push(NextcloudSetupEvent::SettingsChanged);
        }
    }

    // ---- derived status & validation -----------------------------------------------------------

    pub fn has_stored_password(&self, settings: Option<&dyn IoSettingsHost>) -> bool {
        settings.is_some_and(IoSettingsHost::nextcloud_password_set)
    }

    pub fn same_account(&self, settings: Option<&dyn IoSettingsHost>) -> bool {
        settings.is_some_and(|s| {
            same_nextcloud_account(
                &self.url,
                &self.user,
                &s.nextcloud_server(),
                &s.nextcloud_user(),
            )
        })
    }

    pub fn stored_password_applies(&self, settings: Option<&dyn IoSettingsHost>) -> bool {
        self.has_stored_password(settings) && self.same_account(settings)
    }

    pub fn configured(&self, settings: Option<&dyn IoSettingsHost>) -> bool {
        settings.is_some_and(|s| {
            s.nextcloud_enabled()
                && !s.nextcloud_server().is_empty()
                && !s.nextcloud_user().is_empty()
                && s.nextcloud_password_set()
        })
    }

    pub fn dirty(&self, settings: Option<&dyn IoSettingsHost>) -> bool {
        let Some(s) = settings else {
            return false;
        };
        self.enabled != s.nextcloud_enabled()
            || self.url.trim() != s.nextcloud_server()
            || self.user.trim() != s.nextcloud_user()
            || !self.password.is_empty()
            || self.folder.trim() != s.proposed_nextcloud_folder()
            || self.interval != s.nextcloud_interval_minutes()
            || self.device_name.trim() != s.nextcloud_device_name()
    }

    pub fn url_error(&self) -> String {
        if self.show_errors {
            validate_server_url(&self.url)
        } else {
            String::new()
        }
    }

    pub fn url_warning(&self) -> String {
        if is_unencrypted_url(&self.url) {
            tr!(
                "brulion::ioviews::NextcloudSetup",
                "This address is not encrypted: the password would travel openly. Use https:// unless the server is in your home network."
            )
        } else {
            String::new()
        }
    }

    pub fn user_error(&self) -> String {
        if self.show_errors {
            validate_user_name(&self.user)
        } else {
            String::new()
        }
    }

    pub fn password_error(&self, settings: Option<&dyn IoSettingsHost>) -> String {
        if !self.show_errors || !self.password.is_empty() || self.stored_password_applies(settings)
        {
            return String::new();
        }
        if self.has_stored_password(settings) {
            return tr!(
                "brulion::ioviews::NextcloudSetup",
                "The server or user has changed: enter the app password of this account."
            );
        }
        tr!(
            "brulion::ioviews::NextcloudSetup",
            "Enter an app password (Nextcloud: Settings → Security)."
        )
    }

    pub fn folder_conflict(&self, settings: Option<&dyn IoSettingsHost>) -> String {
        let Some(s) = settings else {
            return String::new();
        };
        if !self.enabled || !self.same_account(Some(s)) {
            return String::new();
        }
        let other = s.nextcloud_folder_user(&self.folder);
        if other.is_empty() {
            return String::new();
        }
        let name = other
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&other);
        tr!(
            "brulion::ioviews::NextcloudSetup",
            "The notebook “%1” already syncs with this folder. Choose another folder, or turn sync off in that notebook first.",
            name
        )
    }

    pub fn folder_error(&self, settings: Option<&dyn IoSettingsHost>) -> String {
        let invalid = validate_server_folder(&self.folder);
        if !invalid.is_empty() {
            return if self.show_errors {
                invalid
            } else {
                String::new()
            };
        }
        self.folder_conflict(settings)
    }

    pub fn valid(&self, settings: Option<&dyn IoSettingsHost>) -> bool {
        validate_server_url(&self.url).is_empty()
            && validate_user_name(&self.user).is_empty()
            && validate_server_folder(&self.folder).is_empty()
            && (!self.password.is_empty() || self.stored_password_applies(settings))
            && self.folder_conflict(settings).is_empty()
    }

    pub fn dav_url(&self) -> String {
        if !validate_server_url(&self.url).is_empty() || !validate_user_name(&self.user).is_empty()
        {
            return String::new();
        }
        nextcloud_dav_url(self.url.trim(), self.user.trim(), self.folder.trim())
    }

    pub fn security_url(&self) -> String {
        nextcloud_security_url(&self.url)
    }

    pub fn interval_options(&self) -> Vec<IntervalOption> {
        let mut out = Vec::with_capacity(6);
        for minutes in [5, 15, 30, 60, 240] {
            let text = if minutes < 60 {
                plural(
                    "brulion::ioviews::NextcloudSetup",
                    "Every %n minute(s)",
                    i64::from(minutes),
                )
            } else {
                plural(
                    "brulion::ioviews::NextcloudSetup",
                    "Every %n hour(s)",
                    i64::from(minutes / 60),
                )
            };
            out.push(IntervalOption {
                value: minutes,
                text,
            });
        }
        out.push(IntervalOption {
            value: 0,
            text: tr!(
                "brulion::ioviews::NextcloudSetup",
                "Only after changes and once a day"
            ),
        });
        out
    }

    pub fn interval_text(&self) -> String {
        for opt in self.interval_options() {
            if opt.value == self.interval {
                return opt.text;
            }
        }
        plural(
            "brulion::ioviews::NextcloudSetup",
            "Every %n minute(s)",
            i64::from(self.interval),
        )
    }

    pub fn testing(&self) -> bool {
        self.sink.borrow().testing > 0
    }

    pub fn test_result(&self) -> Option<&ConnectionTestResult> {
        self.test_result.as_ref()
    }

    pub fn take_events(&mut self) -> Vec<NextcloudSetupEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- actions -------------------------------------------------------------------------------

    pub fn save(&mut self, settings: &mut dyn IoSettingsHost) -> bool {
        self.set_show_errors(true);
        if self.enabled && !self.valid(Some(&*settings)) {
            return false;
        }
        let other_account = !self.same_account(Some(&*settings))
            && !(self.url.trim().is_empty() && settings.nextcloud_server().is_empty());
        let typed_password = self.password.clone();
        if !typed_password.is_empty() && !self.store_password(settings, &typed_password) {
            return false;
        }
        if self.password.is_empty()
            && self.has_stored_password(Some(&*settings))
            && !self.stored_password_applies(Some(&*settings))
            && !self.store_password(settings, "")
        {
            return false;
        }
        self.password.clear();
        if other_account {
            settings.disable_nextcloud_everywhere(true);
        }
        settings.set_nextcloud_settings(
            self.enabled,
            self.url.trim(),
            self.user.trim(),
            self.folder.trim(),
            self.interval,
            self.device_name.trim(),
        );
        self.show_errors = false;
        self.events.push(NextcloudSetupEvent::DraftChanged);
        self.events.push(NextcloudSetupEvent::Saved);
        true
    }

    pub fn disconnect_account(&mut self, settings: &mut dyn IoSettingsHost) {
        settings.disable_nextcloud_everywhere(false);
        let _ = self.store_password(settings, "");
        self.reload(Some(&*settings));
    }

    fn store_password(&mut self, settings: &mut dyn IoSettingsHost, password: &str) -> bool {
        if settings.set_nextcloud_password(password) {
            return true;
        }
        let msg = if password.is_empty() {
            tr!(
                "brulion::ioviews::NextcloudSetup",
                "The saved app password could not be deleted."
            )
        } else {
            tr!(
                "brulion::ioviews::NextcloudSetup",
                "The app password could not be saved."
            )
        };
        self.events.push(NextcloudSetupEvent::ErrorOccurred(msg));
        false
    }

    fn effective_password(&self, settings: Option<&dyn IoSettingsHost>) -> String {
        if !self.password.is_empty() {
            return self.password.clone();
        }
        if self.stored_password_applies(settings) {
            settings
                .map(IoSettingsHost::nextcloud_password)
                .unwrap_or_default()
        } else {
            String::new()
        }
    }

    fn form_problem(&self, password: &str) -> String {
        for problem in [
            validate_server_url(&self.url),
            validate_user_name(&self.user),
            validate_server_folder(&self.folder),
        ] {
            if !problem.is_empty() {
                return problem;
            }
        }
        if password.is_empty() {
            tr!(
                "brulion::ioviews::NextcloudSetup",
                "Enter an app password (Nextcloud: Settings → Security)."
            )
        } else {
            String::new()
        }
    }

    pub fn clear_test_result(&mut self) {
        self.sink.borrow_mut().generation += 1;
        self.set_test_result(None);
    }

    fn set_test_result(&mut self, result: Option<ConnectionTestResult>) {
        if self.test_result != result {
            self.test_result = result;
            self.events.push(NextcloudSetupEvent::TestResultChanged);
        }
    }

    /// Start an async WebDAV connection test (including 404 root probe for `no-folder` vs `no-user`).
    /// Call [`Self::poll`] after pumping the host event loop / transport.
    pub fn test_connection(&mut self, settings: Option<&dyn IoSettingsHost>) {
        self.set_show_errors(true);
        let password = self.effective_password(settings);
        let problem = self.form_problem(&password);
        let generation = {
            let mut s = self.sink.borrow_mut();
            s.generation += 1;
            s.generation
        };
        if !problem.is_empty() {
            self.set_test_result(Some(ConnectionTestResult {
                ok: false,
                code: "invalid".to_owned(),
                title: tr!("brulion::ioviews::NextcloudSetup", "Check the form"),
                message: problem,
                ..ConnectionTestResult::default()
            }));
            return;
        }
        self.set_test_result(None);

        let server = self.url.trim().to_owned();
        let user = self.user.trim().to_owned();
        let folder = self.folder.trim().to_owned();
        let browser = self.browser;
        let dav = nextcloud_dav_url(&server, &user, &folder);

        let client = Rc::new(WebDavClient::new(
            &dav,
            &user,
            &password,
            self.transport.clone(),
            Rc::clone(&self.post),
            Rc::clone(&self.now_ms),
        ));
        let cid = {
            let mut s = self.sink.borrow_mut();
            s.testing += 1;
            let id = s.next_client_id;
            s.next_client_id += 1;
            s.active_clients.push((id, Rc::clone(&client)));
            id
        };
        self.events.push(NextcloudSetupEvent::TestingChanged);

        let sink = Rc::clone(&self.sink);
        let transport = self.transport.clone();
        let post = Rc::clone(&self.post);
        let now_ms = Rc::clone(&self.now_ms);
        client.test(Box::new(move |r| {
            let still_current = {
                let mut s = sink.borrow_mut();
                s.active_clients.retain(|(id, _)| *id != cid);
                s.generation == generation
            };
            if r.ok {
                let mut s = sink.borrow_mut();
                s.testing = s.testing.saturating_sub(1);
                s.completed.push((
                    generation,
                    ConnectionTestResult {
                        ok: true,
                        code: "ok".to_owned(),
                        title: tr!("brulion::ioviews::NextcloudSetup", "Connected"),
                        message: tr!(
                            "brulion::ioviews::NextcloudSetup",
                            "The folder “%1” is ready for syncing.",
                            folder
                        ),
                        ..ConnectionTestResult::default()
                    },
                ));
                return;
            }
            if !r.error.is(WebDavErrorCode::NotFound) || !still_current {
                let mut res = describe_connection_error(&r.error, browser, &server);
                if res.code == "auth" {
                    res.security_url = nextcloud_security_url(&server);
                }
                let mut s = sink.borrow_mut();
                s.testing = s.testing.saturating_sub(1);
                s.completed.push((generation, res));
                return;
            }

            // 404: probe the user's root folder to tell missing folder from wrong user name.
            let root_dav = nextcloud_dav_url(&server, &user, "");
            let root_client = Rc::new(WebDavClient::new(
                &root_dav,
                &user,
                &password,
                transport,
                post,
                now_ms,
            ));
            let root_cid = {
                let mut s = sink.borrow_mut();
                let id = s.next_client_id;
                s.next_client_id += 1;
                s.active_clients.push((id, Rc::clone(&root_client)));
                id
            };
            let sink_root = Rc::clone(&sink);
            root_client.test(Box::new(move |rr| {
                let mut s = sink_root.borrow_mut();
                s.active_clients.retain(|(id, _)| *id != root_cid);
                s.testing = s.testing.saturating_sub(1);
                let res = if rr.ok {
                    ConnectionTestResult {
                        ok: false,
                        code: "no-folder".to_owned(),
                        title: tr!(
                            "brulion::ioviews::NextcloudSetup",
                            "The folder does not exist yet"
                        ),
                        message: tr!(
                            "brulion::ioviews::NextcloudSetup",
                            "Your account works, but there is no folder “%1” on the server.",
                            folder
                        ),
                        hint: tr!(
                            "brulion::ioviews::NextcloudSetup",
                            "Brulion can create it now. The first sync would create it as well."
                        ),
                        can_create_folder: true,
                        ..ConnectionTestResult::default()
                    }
                } else if rr.error.is(WebDavErrorCode::NotFound) {
                    ConnectionTestResult {
                        ok: false,
                        code: "no-user".to_owned(),
                        title: tr!("brulion::ioviews::NextcloudSetup", "Account not found"),
                        message: tr!(
                            "brulion::ioviews::NextcloudSetup",
                            "The server has no files for the user “%1”.",
                            user
                        ),
                        hint: tr!(
                            "brulion::ioviews::NextcloudSetup",
                            "Use the user name shown in Nextcloud under Settings → Personal info – it can differ from your e-mail address."
                        ),
                        ..ConnectionTestResult::default()
                    }
                } else {
                    describe_connection_error(&rr.error, browser, &server)
                };
                s.completed.push((generation, res));
            }));
        }));
        self.poll();
    }

    /// Create the missing remote folder via `Remote::ensure_base`.
    pub fn create_folder(&mut self, settings: Option<&dyn IoSettingsHost>) {
        if self.testing() {
            return;
        }
        let password = self.effective_password(settings);
        if !self.form_problem(&password).is_empty() {
            return;
        }
        let server = self.url.trim().to_owned();
        let user = self.user.trim().to_owned();
        let folder = self.folder.trim().to_owned();
        let browser = self.browser;
        let dav = nextcloud_dav_url(&server, &user, &folder);

        let client = Rc::new(WebDavClient::new(
            &dav,
            &user,
            &password,
            self.transport.clone(),
            Rc::clone(&self.post),
            Rc::clone(&self.now_ms),
        ));
        let (generation, cid) = {
            let mut s = self.sink.borrow_mut();
            s.generation += 1;
            s.testing += 1;
            let id = s.next_client_id;
            s.next_client_id += 1;
            s.active_clients.push((id, Rc::clone(&client)));
            (s.generation, id)
        };
        self.events.push(NextcloudSetupEvent::TestingChanged);

        let sink = Rc::clone(&self.sink);
        client.ensure_base(Box::new(move |error| {
            let mut s = sink.borrow_mut();
            s.active_clients.retain(|(id, _)| *id != cid);
            s.testing = s.testing.saturating_sub(1);
            let res = if error.is_error() {
                describe_connection_error(&error, browser, &server)
            } else {
                ConnectionTestResult {
                    ok: true,
                    code: "created".to_owned(),
                    title: tr!("brulion::ioviews::NextcloudSetup", "Folder created"),
                    message: tr!(
                        "brulion::ioviews::NextcloudSetup",
                        "“%1” was created on the server and is ready for syncing.",
                        folder
                    ),
                    ..ConnectionTestResult::default()
                }
            };
            s.completed.push((generation, res));
        }));
        self.poll();
    }

    /// Apply completed WebDAV callbacks to controller state and emit events.
    pub fn poll(&mut self) {
        let (completed, current_gen) = {
            let mut s = self.sink.borrow_mut();
            (std::mem::take(&mut s.completed), s.generation)
        };
        for (gen_id, res) in completed {
            self.events.push(NextcloudSetupEvent::TestingChanged);
            if gen_id == current_gen {
                self.set_test_result(Some(res));
            }
        }
    }
}

// ---- SyncthingSetup ---------------------------------------------------------------------------

/// Events emitted by [`SyncthingSetup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncthingSetupEvent {
    DraftChanged,
    StignoreChanged,
    ErrorOccurred(String),
}

/// Syncthing setup and `.stignore` view model (`SyncthingSetup`).
#[derive(Debug, Default)]
pub struct SyncthingSetup {
    api_key: String,
    url: String,
    stignore_state: String,
    events: Vec<SyncthingSetupEvent>,
}

impl SyncthingSetup {
    pub fn new() -> Self {
        Self {
            api_key: String::new(),
            url: String::new(),
            stignore_state: "unavailable".to_owned(),
            events: Vec::new(),
        }
    }

    pub fn reload(&mut self, settings: Option<&dyn IoSettingsHost>) {
        if let Some(s) = settings {
            self.api_key = s.syncthing_api_key();
            self.url = s.syncthing_url();
        }
        self.events.push(SyncthingSetupEvent::DraftChanged);
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    pub fn set_api_key(&mut self, key: &str) {
        if self.api_key != key {
            self.api_key = key.to_owned();
            self.events.push(SyncthingSetupEvent::DraftChanged);
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn set_url(&mut self, url: &str) {
        if self.url != url {
            self.url = url.to_owned();
            self.events.push(SyncthingSetupEvent::DraftChanged);
        }
    }

    pub fn url_error(&self) -> String {
        let s = self.url.trim();
        if s.is_empty() {
            return String::new();
        }
        let u = Url::parse(s, ParsingMode::Strict);
        if !u.is_valid() || u.host().is_empty() || (u.scheme() != "http" && u.scheme() != "https") {
            return tr!(
                "brulion::ioviews::SyncthingSetup",
                "Enter an address like http://127.0.0.1:8384."
            );
        }
        String::new()
    }

    pub fn dirty(&self, settings: Option<&dyn IoSettingsHost>) -> bool {
        let Some(s) = settings else {
            return false;
        };
        self.api_key.trim() != s.syncthing_api_key() || self.url.trim() != s.syncthing_url()
    }

    pub fn default_url() -> String {
        syncthing_default_url()
    }

    pub fn stignore_template() -> String {
        stignore_template()
    }

    pub fn stignore_path(workspace: Option<&dyn WorkspaceHost>) -> String {
        let Some(ws) = workspace.filter(|w| w.is_open()) else {
            return String::new();
        };
        let root = ws.vault_root();
        if root.is_empty() {
            ".stignore".to_owned()
        } else {
            format!("{}/.stignore", root.trim_end_matches('/'))
        }
    }

    pub fn stignore_state(&self) -> &str {
        &self.stignore_state
    }

    pub fn save(&mut self, settings: &mut dyn IoSettingsHost) -> bool {
        if !self.url_error().is_empty() {
            return false;
        }
        let saved_key = if self.api_key.trim().is_empty() {
            settings.clear_syncthing_api_key()
        } else {
            settings.set_syncthing_api_key(self.api_key.trim())
        };
        if !saved_key {
            self.events.push(SyncthingSetupEvent::ErrorOccurred(tr!(
                "brulion::ioviews::SyncthingSetup",
                "The API key could not be saved."
            )));
            return false;
        }
        settings.set_syncthing_url(self.url.trim());
        self.reload(Some(&*settings));
        true
    }

    pub fn refresh_stignore(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        let state = match workspace.filter(|w| w.is_open()) {
            Some(ws) => {
                let exists = ws.exists(".stignore");
                let text = if exists {
                    ws.read_text(".stignore").unwrap_or_default()
                } else {
                    String::new()
                };
                stignore_state(&text, exists, &stignore_template()).to_owned()
            }
            None => "unavailable".to_owned(),
        };
        if self.stignore_state != state {
            self.stignore_state = state;
            self.events.push(SyncthingSetupEvent::StignoreChanged);
        }
    }

    pub fn write_stignore(&mut self, workspace: &mut dyn WorkspaceHost) -> bool {
        if !workspace.is_open() {
            return false;
        }
        let existing = if workspace.exists(".stignore") {
            match workspace.read_text(".stignore") {
                Some(text) => text,
                None => {
                    self.events.push(SyncthingSetupEvent::ErrorOccurred(tr!(
                        "brulion::ioviews::SyncthingSetup",
                        "The existing .stignore could not be read: %1",
                        "read failed"
                    )));
                    return false;
                }
            }
        } else {
            String::new()
        };
        let merged = merge_stignore(&existing, &stignore_template());
        if merged != existing
            && let Err(err) = workspace.write_text(".stignore", &merged, ChangeSource::User)
        {
            self.events.push(SyncthingSetupEvent::ErrorOccurred(tr!(
                "brulion::ioviews::SyncthingSetup",
                ".stignore could not be saved: %1",
                err
            )));
            return false;
        }
        self.refresh_stignore(Some(&*workspace));
        true
    }

    pub fn take_events(&mut self) -> Vec<SyncthingSetupEvent> {
        std::mem::take(&mut self.events)
    }
}
