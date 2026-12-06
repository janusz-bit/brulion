//! `FolderDavTransport` (`foldertransport.h`): a folder of this device ([`FolderStorage`])
//! answering a WebDAV client's requests as a WebDAV server would, so that the engine keeps a
//! notebook in sync with it exactly as with Nextcloud: three-way merges, conflict copies, the
//! guards against mass deletions and empty sides, moves, history (docs/ANDROID.md "A folder
//! picked in the system's dialog").
//!
//! The client's base URL is [`device_folder_url`] ("brulion-folder://device/<id>"): no request
//! ever leaves the process. Supported: PROPFIND (Depth 0 and 1), GET, PUT (If-Match,
//! If-None-Match; 409 without the parent folder), DELETE (If-Match), MKCOL (405 when it exists,
//! 409 without the parent), MOVE (Destination, Overwrite; 405 when the storage cannot move —
//! the engine then copies and deletes). A file's ETag is its modification time and size
//! ("<ms hex>-<size hex>"): a change that keeps both (the same size within one tick of a coarse
//! clock) goes unseen until the next one, as with rsync's quick check.
//!
//! Storage failures become HTTP statuses: NotFound 404 (409 for a missing parent), NotAllowed
//! 403, Unavailable 503, Unsupported 405, Exists 405 / 412, Failed 500 — the message in the body.
//!
//! Differences from the C++: the transport answers from the host's event loop on the thread the
//! core runs on — the C++ ran the storage on a worker thread of its own (Android's document
//! providers block, sometimes long) and handed each piece of a stream over to the owner; a host
//! that must not block runs the storage on a thread it owns and answers through its own
//! [`FolderStorage`] (that is not the core's: threads are the host's, R7). A sync over it should
//! send one request at a time (`set_concurrency(1)`, `set_list_concurrency(1)`).

use std::io::Read;
use std::rc::Rc;

use brulion_qt::to_percent_encoding;

use crate::davxml::{DavResource, write_multistatus};
use crate::folderstorage::{FolderEntry, FolderError, FolderErrorCode, FolderStorage};
use crate::http::{
    BodyReader, HttpTransport, STREAM_PIECE_BYTES, TransportRequest, TransportResponse,
};
use crate::remote::{Callback, Post};
use crate::url::{
    encode_path, normalize_etag, quote_etag, relative_to, trim_trailing_slashes, url_pathname,
};

/// The scheme of [`device_folder_url`]: no network transport answers it.
pub const DEVICE_FOLDER_SCHEME: &str = "brulion-folder";

/// The base URL of the device folder `id` for a WebDAV client: "brulion-folder://device/<id>"
/// (`id` is percent-encoded; [`device_folder_id`] makes one from the folder's address).
pub fn device_folder_url(id: &str) -> String {
    format!(
        "{DEVICE_FOLDER_SCHEME}://device/{}",
        to_percent_encoding(id.as_bytes(), b"", b"")
    )
}

/// A short id for a folder's address (an Android tree URI, a path): 16 hex digits of its
/// SHA-256.
pub fn device_folder_id(address: &str) -> String {
    brulion_crypto::sha256_hex(address.as_bytes())[..16].to_owned()
}

/// `url` is a device folder's (its scheme).
pub fn is_device_folder_url(url: &str) -> bool {
    let prefix = format!("{DEVICE_FOLDER_SCHEME}://");
    url.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(&prefix))
}

fn hex(value: i64) -> String {
    if value < 0 {
        format!("-{:x}", value.unsigned_abs())
    } else {
        format!("{value:x}")
    }
}

/// "<ms hex>-<size hex>" for a file, "d<ms hex>" for a folder.
pub fn etag_of(entry: &FolderEntry) -> String {
    if entry.is_dir {
        return format!("d{}", hex(entry.mtime));
    }
    format!("{}-{}", hex(entry.mtime), hex(entry.size))
}

fn respond(status: i32, body: &[u8], headers: &[(&str, &str)]) -> TransportResponse {
    TransportResponse::with_headers(status, body, headers)
}

/// A storage failure as the status a WebDAV server would answer; `missing` for NotFound.
fn failure(error: &FolderError, missing: i32) -> TransportResponse {
    let status = match error.code {
        FolderErrorCode::None | FolderErrorCode::Failed => 500,
        FolderErrorCode::NotFound => missing,
        FolderErrorCode::Exists | FolderErrorCode::Unsupported => 405,
        FolderErrorCode::NotAllowed => 403,
        FolderErrorCode::Unavailable => 503,
    };
    respond(
        status,
        error.message.as_bytes(),
        &[("content-type", "text/plain; charset=utf-8")],
    )
}

fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |slash| &path[..slash])
}

fn child_of(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// The path of `url` relative to the base folder (decoded), `None` outside it.
fn relative_of(url: &str, base_pathname: &str) -> Option<String> {
    relative_to(&url_pathname(url), base_pathname)
}

/// One resource of a multistatus answer.
fn dav_resource(base_pathname: &str, path: &str, entry: &FolderEntry) -> DavResource {
    let mut href = format!("{base_pathname}/{}", encode_path(path));
    if entry.is_dir && !href.ends_with('/') {
        href.push('/');
    }
    DavResource {
        href,
        is_collection: entry.is_dir,
        etag: etag_of(entry),
        mtime: entry.mtime,
        size: if entry.is_dir { 0 } else { entry.size },
        ..DavResource::default()
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0')
}

fn propfind(
    storage: &dyn FolderStorage,
    base_pathname: &str,
    request: &TransportRequest,
    path: &str,
) -> TransportResponse {
    let depth = if request.has_header("depth") {
        request.header("depth").trim().to_owned()
    } else {
        "infinity".to_owned()
    };
    if depth != "0" && depth != "1" {
        return respond(403, b"Depth infinity not allowed", &[]);
    }
    let own = storage.stat(path);
    if own.error.is_error() {
        return failure(&own.error, 404);
    }
    let Some(entry) = own.entry else {
        return respond(404, b"Not found", &[]);
    };
    let mut resources = vec![dav_resource(base_pathname, path, &entry)];
    if depth == "1" && entry.is_dir {
        // (Names no WebDAV path can carry are left out.)
        let children = storage.list(path);
        for child in &children.entries {
            if valid_name(&child.name) {
                resources.push(dav_resource(
                    base_pathname,
                    &child_of(path, &child.name),
                    child,
                ));
            }
        }
        if children.error.is_error() {
            return failure(&children.error, 404);
        }
    }
    respond(
        207,
        &write_multistatus(&resources),
        &[("content-type", "application/xml; charset=utf-8")],
    )
}

/// The headers of a file's body read whole or in pieces: its length, and the ETag of the entry
/// stat() saw — unless the file changed meanwhile (then none, and the engine asks again before
/// it trusts this version).
fn body_headers(entry: &FolderEntry, read: i64) -> Vec<(String, String)> {
    let mut headers = vec![("content-length".to_owned(), read.to_string())];
    if read == entry.size {
        headers.push(("etag".to_owned(), quote_etag(&etag_of(entry))));
    }
    headers
}

fn respond_with(status: i32, body: &[u8], headers: &[(String, String)]) -> TransportResponse {
    let pairs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .collect();
    respond(status, body, &pairs)
}

/// GET into the request's body sink: the response's body stays empty.
fn get_in_pieces(
    storage: &dyn FolderStorage,
    request: &TransportRequest,
    path: &str,
    entry: &FolderEntry,
) -> TransportResponse {
    let Some(sink) = &request.body_sink else {
        return respond(500, b"No sink", &[]);
    };
    let mut read: i64 = 0;
    let mut refused = false;
    let error = storage.read_into(path, request.body_limit(), &mut |piece: &[u8]| {
        read += piece.len() as i64;
        refused = !sink(piece);
        !refused
    });
    if refused {
        return TransportResponse {
            network_error: "The answer could not be kept".to_owned(),
            ..TransportResponse::default()
        };
    }
    if error.is_error() {
        return failure(&error, 404);
    }
    respond_with(200, b"", &body_headers(entry, read))
}

/// The pieces of the request's body reader, exactly its size in bytes: `None` when it ends sooner
/// or cannot be read.
fn body_pieces(reader: &mut BodyReader) -> impl FnMut() -> Option<Vec<u8>> + '_ {
    let mut left = reader.size;
    move || {
        if left <= 0 {
            return Some(Vec::new());
        }
        let want = usize::try_from(left)
            .unwrap_or(usize::MAX)
            .min(STREAM_PIECE_BYTES);
        let mut piece = vec![0u8; want];
        let n = loop {
            match reader.reader.read(&mut piece) {
                Ok(n) => break n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        };
        if n == 0 {
            return None;
        }
        piece.truncate(n);
        left -= n as i64;
        Some(piece)
    }
}

fn get(storage: &dyn FolderStorage, request: &TransportRequest, path: &str) -> TransportResponse {
    let own = storage.stat(path);
    if own.error.is_error() {
        return failure(&own.error, 404);
    }
    let Some(entry) = own.entry else {
        return respond(404, b"Not found", &[]);
    };
    if entry.is_dir {
        return respond(405, b"A folder", &[]);
    }
    if entry.size > request.body_limit() {
        return TransportResponse::oversized(&request.method, &request.url, request.max_body_bytes);
    }
    if request.body_sink.is_some() {
        return get_in_pieces(storage, request, path, &entry);
    }
    let read = storage.read(path, request.body_limit());
    if read.error.is_error() {
        return failure(&read.error, 404);
    }
    respond_with(
        200,
        &read.data,
        &body_headers(&entry, read.data.len() as i64),
    )
}

/// A PUT's folder is not there (409, as a WebDAV server answers), `None` when it is.
fn parent_missing(storage: &dyn FolderStorage, path: &str) -> Option<TransportResponse> {
    let parent = storage.stat(parent_of(path));
    if parent.error.is_error() {
        return Some(failure(&parent.error, 409));
    }
    if !parent.entry.as_ref().is_some_and(|e| e.is_dir) {
        return Some(respond(409, b"Parent missing", &[]));
    }
    None
}

/// The request's If-Match / If-None-Match does not hold for what is there (412).
fn condition_fails(
    request: &TransportRequest,
    current: &Option<FolderEntry>,
) -> Option<TransportResponse> {
    if request.has_header("if-match") {
        let wanted = normalize_etag(&request.header("if-match"));
        if current
            .as_ref()
            .is_none_or(|entry| etag_of(entry) != wanted)
        {
            return Some(respond(412, b"Changed meanwhile", &[]));
        }
    }
    if request.header("if-none-match").trim() == "*" && current.is_some() {
        return Some(respond(412, b"Exists", &[]));
    }
    None
}

fn put(
    storage: &dyn FolderStorage,
    request: &mut TransportRequest,
    path: &str,
) -> TransportResponse {
    if path.is_empty() {
        return respond(405, b"The folder itself", &[]);
    }
    if let Some(missing) = parent_missing(storage, path) {
        return missing;
    }
    let current = storage.stat(path);
    if current.error.is_error() {
        return failure(&current.error, 404);
    }
    if current.entry.as_ref().is_some_and(|e| e.is_dir) {
        return respond(405, b"A folder", &[]);
    }
    if let Some(refusal) = condition_fails(request, &current.entry) {
        return refusal;
    }
    let written = match request.body_reader.as_mut() {
        Some(reader) => storage.write_from(path, &mut body_pieces(reader)),
        None => storage.write(path, &request.body),
    };
    if written.error.is_error() {
        return failure(&written.error, 409);
    }
    let mut headers = Vec::new();
    if let Some(entry) = &written.entry {
        headers.push(("etag".to_owned(), quote_etag(&etag_of(entry))));
    }
    respond_with(
        if current.entry.is_some() { 204 } else { 201 },
        b"",
        &headers,
    )
}

fn del(storage: &dyn FolderStorage, request: &TransportRequest, path: &str) -> TransportResponse {
    if path.is_empty() {
        return respond(403, b"The folder itself", &[]);
    }
    let current = storage.stat(path);
    if current.error.is_error() {
        return failure(&current.error, 404);
    }
    let Some(entry) = current.entry else {
        return respond(404, b"Not found", &[]);
    };
    if request.has_header("if-match")
        && etag_of(&entry) != normalize_etag(&request.header("if-match"))
    {
        return respond(412, b"Changed meanwhile", &[]);
    }
    let error = storage.remove(path);
    if error.is_error() && !error.is(FolderErrorCode::NotFound) {
        return failure(&error, 404);
    }
    respond(204, b"", &[])
}

fn mkcol(storage: &dyn FolderStorage, path: &str) -> TransportResponse {
    let current = storage.stat(path);
    if current.error.is_error() {
        return failure(&current.error, 404);
    }
    if current.entry.is_some() {
        return respond(405, b"Exists", &[]);
    }
    if !path.is_empty()
        && let Some(missing) = parent_missing(storage, path)
    {
        return missing;
    }
    let error = storage.make_folder(path);
    if error.is(FolderErrorCode::Exists) {
        return respond(405, b"Exists", &[]);
    }
    if error.is_error() {
        return failure(&error, 409);
    }
    respond(201, b"", &[])
}

fn move_answer(
    storage: &dyn FolderStorage,
    base_pathname: &str,
    request: &TransportRequest,
    path: &str,
) -> TransportResponse {
    let destination = request.header("destination");
    if destination.is_empty() {
        return respond(400, b"Destination missing", &[]);
    }
    let Some(target) = relative_of(&destination, base_pathname) else {
        return respond(502, b"Destination outside the folder", &[]);
    };
    if path.is_empty() || target.is_empty() {
        return respond(403, b"The folder itself", &[]);
    }
    if target == path || target.starts_with(&format!("{path}/")) {
        return respond(403, b"Cannot move into itself", &[]);
    }
    let source = storage.stat(path);
    if source.error.is_error() {
        return failure(&source.error, 404);
    }
    if source.entry.is_none() {
        return respond(404, b"Not found", &[]);
    }
    if let Some(missing) = parent_missing(storage, &target) {
        return missing;
    }
    let overwrite = request.header("overwrite").trim().to_uppercase() != "F";
    let existing = storage.stat(&target);
    if existing.error.is_error() {
        return failure(&existing.error, 404);
    }
    // (On storage that ignores letter case a rename "a.md" -> "A.md" finds its own source there.)
    let taken = existing.entry.is_some() && target.to_lowercase() != path.to_lowercase();
    if taken && !overwrite {
        return respond(412, b"Destination exists", &[]);
    }
    let error = storage.move_path(path, &target, overwrite);
    if error.is(FolderErrorCode::Exists) {
        return respond(412, b"Destination exists", &[]);
    }
    if error.is_error() {
        return failure(&error, 409);
    }
    respond(if taken { 204 } else { 201 }, b"", &[])
}

/// The answer to one request (what the transport runs).
pub fn answer(
    storage: &dyn FolderStorage,
    base_pathname: &str,
    request: &mut TransportRequest,
) -> TransportResponse {
    let Some(path) = relative_of(&request.url, base_pathname) else {
        return respond(403, b"Outside the folder", &[]);
    };
    match request.method.as_str() {
        "PROPFIND" => propfind(storage, base_pathname, request, &path),
        "GET" => get(storage, request, &path),
        "PUT" => put(storage, request, &path),
        "DELETE" => del(storage, request, &path),
        "MKCOL" => mkcol(storage, &path),
        "MOVE" => move_answer(storage, base_pathname, request, &path),
        _ => respond(405, b"Method not allowed", &[]),
    }
}

/// A folder of this device behind a WebDAV client's transport.
pub struct FolderDavTransport {
    storage: Option<Rc<dyn FolderStorage>>,
    base_url: String,
    base_pathname: String,
    post: Post,
}

impl std::fmt::Debug for FolderDavTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderDavTransport")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl FolderDavTransport {
    /// `base_url`: the WebDAV client's ([`device_folder_url`]); requests outside it are refused
    /// (403). A transport without a storage fails every request ("No folder").
    pub fn new(storage: Option<Rc<dyn FolderStorage>>, base_url: &str, post: Post) -> Self {
        let base_url = trim_trailing_slashes(base_url.trim()).to_owned();
        let base_pathname = url_pathname(&base_url);
        Self {
            storage,
            base_url,
            base_pathname,
            post,
        }
    }

    pub fn storage(&self) -> Option<&Rc<dyn FolderStorage>> {
        self.storage.as_ref()
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }
}

impl HttpTransport for FolderDavTransport {
    /// The storage streams (`LocalFolderStorage` does): a GET with a body sink and a PUT with a
    /// body reader hold no more than a piece of the file.
    fn streams(&self) -> bool {
        self.storage.as_ref().is_some_and(|s| s.streams())
    }

    fn send(&self, mut request: TransportRequest, done: Callback<TransportResponse>) {
        let storage = self.storage.clone();
        let base = self.base_pathname.clone();
        (self.post)(Box::new(move || {
            let response = match &storage {
                Some(storage) => answer(storage.as_ref(), &base, &mut request),
                None => TransportResponse {
                    network_error: "No folder".to_owned(),
                    ..TransportResponse::default()
                },
            };
            done(response);
        }));
    }
}
