//! What the sync engine needs of the server and of the host (R7: the core does no I/O of its
//! own). [`Remote`] is the WebDAV client's interface (`webdavclient.h`): every operation answers
//! through its callback exactly once, never inside the call, and only while the client lives.
//! The event loop the engine continues on is the host's ([`Post`]); so are the clocks.
//!
//! The C++ engine talks to a `WebDavClient` over an `HttpTransport`; here it talks to the trait,
//! which the host implements (the C++ client while the app is Qt; a Rust client over an `Http`
//! trait later) and the tests implement in memory.

use std::rc::Rc;

use brulion_qt::IsoDateTime;
use brulion_vault::types::VaultPath;

use crate::errors::WebDavError;
use crate::synctypes::RemoteEntry;

/// A task for the host's event loop.
pub type Task = Box<dyn FnOnce()>;
/// Runs a task from the event loop, never inside the call.
pub type Post = Rc<dyn Fn(Task)>;
/// A callback that runs once.
pub type Callback<T> = Box<dyn FnOnce(T)>;

/// The time as the engine needs it: the local wall clock (report times, conflict copy names)
/// and ms since the epoch (sync states).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncTime {
    pub local: IsoDateTime,
    pub ms: i64,
}

/// Says whether a folder is not worth descending into.
pub type SkipDir = Box<dyn Fn(&str) -> bool>;
/// Folders answered, folders found so far, entries found so far.
pub type ListProgress = Box<dyn Fn(i32, i32, i32)>;

/// `ListOptions`.
#[derive(Default)]
pub struct ListOptions {
    /// True: do not descend into a folder (it is still listed itself).
    pub skip_dir: Option<SkipDir>,
    /// Polled before each folder request; true stops listing (error Cancelled).
    pub cancelled: Option<Box<dyn Fn() -> bool>>,
    /// After each folder answered: folders answered, folders found so far, entries found so far.
    pub on_progress: Option<ListProgress>,
}

impl std::fmt::Debug for ListOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListOptions").finish_non_exhaustive()
    }
}

/// `ListResult`: everything below the base folder (not the base), sorted by path.
#[derive(Debug, Clone, Default)]
pub struct ListResult {
    pub entries: Vec<RemoteEntry>,
    pub error: WebDavError,
}

/// `StatResult`.
#[derive(Debug, Clone, Default)]
pub struct StatResult {
    pub entry: Option<RemoteEntry>,
    pub error: WebDavError,
}

/// A piece of a download; false stops it (Cancelled).
pub type Sink = Box<dyn FnMut(&[u8]) -> bool>;

/// `GetOptions`.
#[derive(Default)]
pub struct GetOptions {
    /// Expected size in bytes (from the listing).
    pub size: Option<i64>,
    /// The body goes here piece by piece instead of into [`GetResult::data`].
    pub sink: Option<Sink>,
}

impl std::fmt::Debug for GetOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GetOptions")
            .field("size", &self.size)
            .field("sink", &self.sink.is_some())
            .finish()
    }
}

/// `GetResult`.
#[derive(Debug, Clone, Default)]
pub struct GetResult {
    pub data: Vec<u8>,
    /// Normalised ETag of the downloaded version ("" when not sent).
    pub etag: String,
    pub error: WebDavError,
}

/// `PutOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PutOptions {
    /// Replace only this version (412 Precondition otherwise).
    pub if_match: String,
    /// Create only, never replace.
    pub if_none_match: bool,
    /// ms since epoch, stored by Nextcloud (X-OC-MTime).
    pub mtime: Option<i64>,
}

/// An upload's bytes for [`Remote::put_from`]: a reader at its start, made anew for each attempt;
/// an error when it cannot be opened (the upload then fails, it never sends nothing in its place).
pub type UploadSource = Box<dyn Fn() -> Result<Box<dyn std::io::Read>, String>>;

/// `PutResult`.
#[derive(Debug, Clone, Default)]
pub struct PutResult {
    /// New ETag when the server reports one, else "".
    pub etag: String,
    pub error: WebDavError,
}

/// `RemoveOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoveOptions {
    pub if_match: String,
}

/// `MoveOptions`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MoveOptions {
    pub folder: bool,
    pub overwrite: bool,
}

/// One finished request, for statistics (`HttpExchange`, no headers, no bodies).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpExchange {
    pub method: String,
    /// Relative to the base folder ("" = the base).
    pub path: String,
    /// 0: no HTTP answer.
    pub status: i32,
    pub timed_out: bool,
    pub elapsed_ms: i64,
    pub bytes_sent: i64,
    pub bytes_received: i64,
    pub protocol: String,
}

/// The WebDAV client (`WebDavClient`).
pub trait Remote {
    /// "user@baseUrl" — identifies account + folder (the engine starts over when it changes).
    fn identity(&self) -> String;
    /// Prefix of the client's log lines ("#42").
    fn set_log_tag(&self, _tag: &str) {}
    /// Requests sent and not answered yet.
    fn requests_in_flight(&self) -> i32 {
        0
    }
    /// ms since the last answer while requests are open.
    fn idle_ms(&self) -> i64 {
        0
    }
    /// The open requests as "PROPFIND Dziennik/", oldest first.
    fn in_flight(&self, _max: usize) -> Vec<String> {
        Vec::new()
    }
    /// Recursive listing of everything below the base folder; NotFound when it does not exist.
    fn list(&self, options: ListOptions, done: Callback<ListResult>);
    /// Properties of one file or folder; no entry when it does not exist.
    fn stat(&self, path: &str, done: Callback<StatResult>);
    fn get(&self, path: &str, options: GetOptions, done: Callback<GetResult>);
    /// Upload, creating missing parent folders first.
    fn put(&self, path: &str, data: Vec<u8>, options: PutOptions, done: Callback<PutResult>);
    /// [`Remote::put`] of what `source` reads, `size` bytes.
    fn put_from(
        &self,
        path: &str,
        size: i64,
        source: UploadSource,
        options: PutOptions,
        done: Callback<PutResult>,
    );
    /// Delete a file or folder; a missing path is not an error.
    fn remove(&self, path: &str, options: RemoveOptions, done: Callback<WebDavError>);
    /// WebDAV MOVE (creating the missing parents of `to`).
    fn move_path(&self, from: &str, to: &str, options: MoveOptions, done: Callback<WebDavError>);
    /// The direct children of a folder; NotFound when it does not exist.
    fn list_folder(&self, path: &str, done: Callback<ListResult>);
    /// Create a folder and its missing parents.
    fn mkdirs(&self, path: &str, done: Callback<WebDavError>);
    /// Make sure the base folder exists.
    fn ensure_base(&self, done: Callback<WebDavError>);
}

/// A sync lock on the store's file shared by the processes of this device (`QLockFile` on
/// "<store file>.sync-lock"; the host's).
pub enum LockAttempt {
    /// Taken: held while the value lives.
    Held(Box<dyn std::any::Any>),
    /// Another process holds it.
    Busy,
    /// No lock file can be made there (read-only, gone): syncing without one.
    Unavailable,
}

impl std::fmt::Debug for LockAttempt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            LockAttempt::Held(_) => "Held",
            LockAttempt::Busy => "Busy",
            LockAttempt::Unavailable => "Unavailable",
        })
    }
}

/// Takes the lock of the store file at the given path.
pub type StoreLocker = Rc<dyn Fn(&str) -> LockAttempt>;

/// Paths are vault paths.
pub type Path = VaultPath;
