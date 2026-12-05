//! Errors of the sync module (`errors.h`): typed WebDAV failures (by HTTP status or transport
//! failure) and engine-level refusals (e.g. a side that suddenly looks empty). Nothing in the
//! module panics on bad input; failures travel as values in reports.

/// Machine-readable category of a failed WebDAV request; the UI translates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WebDavErrorCode {
    #[default]
    None,
    /// 401 — wrong user name or (app) password.
    Auth,
    /// 403.
    Forbidden,
    /// 404, 410.
    NotFound,
    /// 405.
    NotAllowed,
    /// 409 — typically a missing parent folder.
    Conflict,
    /// 412 — If-Match / If-None-Match failed: changed meanwhile.
    Precondition,
    /// 413.
    TooLarge,
    /// 423.
    Locked,
    /// 507 — quota exceeded.
    InsufficientStorage,
    /// Any other 5xx.
    Server,
    /// Any other unexpected status.
    Http,
    /// No HTTP answer at all (DNS, refused connection, TLS, offline).
    Network,
    /// No answer within the time limit.
    Timeout,
    /// The answer is not a WebDAV multistatus (e.g. an HTML login page).
    Parse,
    /// The caller cancelled the operation.
    Cancelled,
    /// The answer is larger than its request accepts, or a listing has no end.
    Oversized,
}

/// A failed WebDAV request. `code == None` means success.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WebDavError {
    pub code: WebDavErrorCode,
    /// HTTP status; 0 when there was no HTTP answer.
    pub status: i32,
    /// Technical details (English) for logs and a "details" view.
    pub message: String,
    /// The request URL, when known.
    pub url: String,
}

impl WebDavError {
    pub fn is_error(&self) -> bool {
        self.code != WebDavErrorCode::None
    }

    pub fn is(&self, code: WebDavErrorCode) -> bool {
        self.code == code
    }

    /// Failures after which continuing with other files is pointless: Auth, Network, Timeout.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self.code,
            WebDavErrorCode::Auth | WebDavErrorCode::Network | WebDavErrorCode::Timeout
        )
    }

    /// The error for an unexpected HTTP status ([`code_for_status`]).
    pub fn from_status(status: i32, message: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            code: code_for_status(status),
            status,
            message: message.into(),
            url: url.into(),
        }
    }

    pub fn make(code: WebDavErrorCode, message: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            code,
            status: 0,
            message: message.into(),
            url: url.into(),
        }
    }
}

/// Category of an HTTP status: 401 Auth, 403 Forbidden, 404/410 NotFound, 405 NotAllowed,
/// 409 Conflict, 412 Precondition, 413 TooLarge, 423 Locked, 507 InsufficientStorage,
/// other >= 500 Server, everything else Http.
pub fn code_for_status(status: i32) -> WebDavErrorCode {
    match status {
        401 => WebDavErrorCode::Auth,
        403 => WebDavErrorCode::Forbidden,
        404 | 410 => WebDavErrorCode::NotFound,
        405 => WebDavErrorCode::NotAllowed,
        409 => WebDavErrorCode::Conflict,
        412 => WebDavErrorCode::Precondition,
        413 => WebDavErrorCode::TooLarge,
        423 => WebDavErrorCode::Locked,
        507 => WebDavErrorCode::InsufficientStorage,
        s if s >= 500 => WebDavErrorCode::Server,
        _ => WebDavErrorCode::Http,
    }
}

/// Stable lower-case name ("auth", "not-found", "insufficient-storage", …) for logs, settings
/// and the UI's translation table; "" for None.
pub fn web_dav_error_code_name(code: WebDavErrorCode) -> &'static str {
    match code {
        WebDavErrorCode::None => "",
        WebDavErrorCode::Auth => "auth",
        WebDavErrorCode::Forbidden => "forbidden",
        WebDavErrorCode::NotFound => "not-found",
        WebDavErrorCode::NotAllowed => "not-allowed",
        WebDavErrorCode::Conflict => "conflict",
        WebDavErrorCode::Precondition => "precondition",
        WebDavErrorCode::TooLarge => "too-large",
        WebDavErrorCode::Locked => "locked",
        WebDavErrorCode::InsufficientStorage => "insufficient-storage",
        WebDavErrorCode::Server => "server",
        WebDavErrorCode::Http => "http",
        WebDavErrorCode::Network => "network",
        WebDavErrorCode::Timeout => "timeout",
        WebDavErrorCode::Parse => "parse",
        WebDavErrorCode::Cancelled => "cancelled",
        WebDavErrorCode::Oversized => "oversized",
    }
}

/// Why the sync engine refused to run, or why a file could not be synced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SyncErrorCode {
    #[default]
    None,
    /// None of the files synced before exist locally (vault storage lost?).
    LocalEmpty,
    /// None of them exist on the server any more (wrong folder? wiped server?).
    RemoteEmpty,
    /// A file kept changing on the server while merging (per file; retried later).
    RemoteBusy,
    /// No open vault, client or store.
    NotReady,
    /// The vault folder is missing or on another storage.
    VaultUnavailable,
    /// Another process of this device syncs the notebook right now.
    OtherProcess,
}

/// An engine-level failure. `code == None` means success.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncError {
    pub code: SyncErrorCode,
    pub message: String,
}

impl SyncError {
    pub fn new(code: SyncErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn is_error(&self) -> bool {
        self.code != SyncErrorCode::None
    }

    pub fn is(&self, code: SyncErrorCode) -> bool {
        self.code == code
    }
}

/// "local-empty", "remote-empty", "remote-busy", "not-ready", "vault-unavailable",
/// "other-process"; "" for None.
pub fn sync_error_code_name(code: SyncErrorCode) -> &'static str {
    match code {
        SyncErrorCode::None => "",
        SyncErrorCode::LocalEmpty => "local-empty",
        SyncErrorCode::RemoteEmpty => "remote-empty",
        SyncErrorCode::RemoteBusy => "remote-busy",
        SyncErrorCode::NotReady => "not-ready",
        SyncErrorCode::VaultUnavailable => "vault-unavailable",
        SyncErrorCode::OtherProcess => "other-process",
    }
}
