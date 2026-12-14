//! What every download of the module shares (`downloads.h`, `Download`): the client, the warnings,
//! the files and their budget, the one `finished` or `failed` a start comes to — none after
//! [`Download::cancel`] — and the helpers the services use. Tokens stay in memory (registered with
//! `brulion_log`'s redaction while in use) and are never written or put into a message.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_io::files::FileEntry;
use brulion_log::redact;
use brulion_qtjson::{Object, Value, parse};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::http::TransportResponse;
use brulion_tr::tr;
use sha1::{Digest, Sha1};

use crate::apiclient::{ApiClient, ApiRequest, CloudHost};

/// Size budgets of the downloaded files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileBudget {
    pub max_file_bytes: i64,
    pub max_total_bytes: i64,
    pub max_files: usize,
}

impl Default for FileBudget {
    fn default() -> Self {
        FileBudget {
            max_file_bytes: 50 * 1024 * 1024,
            max_total_bytes: 300 * 1024 * 1024,
            max_files: 5000,
        }
    }
}

/// `done` of `total` steps (pages, tables, files); `what` says what is being downloaded.
pub type ProgressFn = Rc<dyn Fn(usize, usize, &str)>;
/// The input files for the importer and what was left out (translated).
pub type FinishedFn = Rc<dyn Fn(&[FileEntry], &[String])>;
/// "unauthorized", "forbidden", "network", "throttled", "server", "not-found"; translated.
pub type FailedFn = Rc<dyn Fn(&str, &str)>;

pub(crate) type JsonOk = Box<dyn FnOnce(Object)>;
pub(crate) type JsonFailure = Box<dyn FnOnce(&TransportResponse)>;

struct CoreState {
    budget: FileBudget,
    files: Vec<FileEntry>,
    warnings: Vec<String>,
    bytes: i64,
    service: String,
    active: bool,
    generation: u32,
}

/// The state and the signals of one download.
pub(crate) struct Core {
    pub client: ApiClient,
    st: RefCell<CoreState>,
    on_progress: RefCell<Option<ProgressFn>>,
    on_finished: RefCell<Option<FinishedFn>>,
    on_failed: RefCell<Option<FailedFn>>,
}

impl Core {
    pub fn new(host: CloudHost, service: &str) -> Rc<Core> {
        Rc::new(Core {
            client: ApiClient::new(host),
            st: RefCell::new(CoreState {
                budget: FileBudget::default(),
                files: Vec::new(),
                warnings: Vec::new(),
                bytes: 0,
                service: service.to_owned(),
                active: false,
                generation: 0,
            }),
            on_progress: RefCell::new(None),
            on_finished: RefCell::new(None),
            on_failed: RefCell::new(None),
        })
    }

    pub fn begin(&self, token: &str) {
        self.cancel();
        self.st.borrow_mut().active = true;
        self.client.set_token(token);
        let mut st = self.st.borrow_mut();
        st.files.clear();
        st.warnings.clear();
        st.bytes = 0;
    }

    pub fn cancel(&self) {
        {
            let mut st = self.st.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            st.active = false;
            st.files.clear();
        }
        self.client.cancel();
    }

    pub fn active(&self) -> bool {
        self.st.borrow().active
    }

    /// Stop without invalidating the answers of earlier requests (a listing that is over).
    pub fn stop_listing(&self) {
        self.st.borrow_mut().active = false;
        self.client.cancel();
    }

    /// Is this answer still wanted (not cancelled meanwhile)?
    pub fn current(&self, generation: u32) -> bool {
        let st = self.st.borrow();
        st.active && st.generation == generation
    }

    pub fn generation(&self) -> u32 {
        self.st.borrow().generation
    }

    pub fn set_budget(&self, budget: FileBudget) {
        self.st.borrow_mut().budget = budget;
    }

    pub fn service(&self) -> String {
        self.st.borrow().service.clone()
    }

    pub fn files_len(&self) -> usize {
        self.st.borrow().files.len()
    }

    pub fn warn(&self, message: String) {
        let mut st = self.st.borrow_mut();
        if !st.warnings.contains(&message) {
            st.warnings.push(message);
        }
    }

    pub fn emit_progress(&self, done: usize, total: usize, what: &str) {
        let listener = self.on_progress.borrow().clone();
        if let Some(f) = listener {
            f(done, total, what);
        }
    }

    pub fn fail(&self, code: &str, message: &str) {
        let text = redact(message);
        self.cancel();
        let listener = self.on_failed.borrow().clone();
        if let Some(f) = listener {
            f(code, &text);
        }
    }

    /// The general failure of an answer.
    pub fn fail_with(&self, response: &TransportResponse) {
        let service = self.service();
        let status = response.status;
        let (code, message) = if status == 0 {
            (
                "network",
                if response.timed_out {
                    tr!(
                        "CloudMessages",
                        "%1 did not answer in time. Try again.",
                        service
                    )
                } else {
                    tr!(
                        "CloudMessages",
                        "%1 cannot be reached. Check the internet connection.",
                        service
                    )
                },
            )
        } else if status == 401 {
            (
                "unauthorized",
                tr!(
                    "CloudMessages",
                    "%1 did not accept the sign-in or the token (it may be wrong or expired).",
                    service
                ),
            )
        } else if status == 403 {
            (
                "forbidden",
                tr!(
                    "CloudMessages",
                    "%1 does not let Brulion read this data: check the token's or the app's permissions.",
                    service
                ),
            )
        } else if status == 404 {
            (
                "not-found",
                tr!(
                    "CloudMessages",
                    "%1 does not know what Brulion asked for (HTTP 404).",
                    service
                ),
            )
        } else if matches!(status, 429 | 503 | 504) {
            (
                "throttled",
                tr!(
                    "CloudMessages",
                    "%1 is limiting requests right now. Try again in a few minutes.",
                    service
                ),
            )
        } else {
            (
                "server",
                tr!(
                    "CloudMessages",
                    "%1 answered with an error (HTTP %2).",
                    service,
                    status
                ),
            )
        };
        self.fail(code, &message);
    }

    pub fn finish(&self) {
        let (files, warnings) = {
            let mut st = self.st.borrow_mut();
            (std::mem::take(&mut st.files), st.warnings.clone())
        };
        self.cancel();
        let listener = self.on_finished.borrow().clone();
        if let Some(f) = listener {
            f(&files, &warnings);
        }
    }

    /// Whether a file of `bytes` fits the budget, with no warning: the caller says what was left
    /// out (a file that grows while it is downloaded, such as Todoist's completed tasks).
    pub fn fits_quietly(&self, bytes: i64) -> bool {
        let st = self.st.borrow();
        bytes <= st.budget.max_file_bytes
            && st.bytes.saturating_add(bytes) <= st.budget.max_total_bytes
            && st.files.len() < st.budget.max_files
    }

    /// Whether a file of `bytes` fits the budget (a warning when not).
    pub fn fits(&self, bytes: i64) -> bool {
        let (budget, total, count) = {
            let st = self.st.borrow();
            (st.budget, st.bytes, st.files.len())
        };
        if bytes > budget.max_file_bytes {
            // (`%n` is the number of megabytes: filled here, the translation is the catalog's.)
            let text = tr!("CloudMessages", "Files larger than %n MB were left out.");
            self.warn(text.replace("%n", &(budget.max_file_bytes >> 20).to_string()));
            return false;
        }
        if total.saturating_add(bytes) > budget.max_total_bytes || count >= budget.max_files {
            self.warn(tr!(
                "CloudMessages",
                "Some files were left out: together they are too large to import at once."
            ));
            return false;
        }
        true
    }

    pub fn add_file(&self, path: &str, data: &[u8]) {
        let mut st = self.st.borrow_mut();
        st.bytes += data.len() as i64;
        st.files.push(FileEntry::new(path, data));
    }

    /// The manifest first, before every file added.
    pub fn prepend_file(&self, path: &str, data: &[u8]) {
        self.st
            .borrow_mut()
            .files
            .insert(0, FileEntry::new(path, data));
    }

    /// GET `url` as JSON: `ok` gets the object; other answers `failure` (default `fail_with`).
    pub fn get_json(self: &Rc<Core>, url: Url, ok: JsonOk, failure: Option<JsonFailure>) {
        let request = ApiRequest::get(url).with_header("Accept", "application/json");
        let generation = self.generation();
        let weak = Rc::downgrade(self);
        self.client.send(
            request,
            Box::new(move |response| {
                let Some(core) = weak.upgrade() else {
                    return;
                };
                if !core.current(generation) {
                    return;
                }
                if (200..300).contains(&response.status) {
                    match parse(&response.body) {
                        Ok(Value::Object(o)) => ok(o),
                        _ => core.fail(
                            "server",
                            &tr!(
                                "CloudMessages",
                                "%1 sent an answer Brulion does not understand.",
                                core.service()
                            ),
                        ),
                    }
                    return;
                }
                match failure {
                    Some(f) => f(&response),
                    None => core.fail_with(&response),
                }
            }),
        );
    }

    pub fn set_on_progress(&self, f: ProgressFn) {
        *self.on_progress.borrow_mut() = Some(f);
    }

    pub fn set_on_finished(&self, f: FinishedFn) {
        *self.on_finished.borrow_mut() = Some(f);
    }

    pub fn set_on_failed(&self, f: FailedFn) {
        *self.on_failed.borrow_mut() = Some(f);
    }
}

/// What every download offers: the client, the budget, cancelling, the three signals.
#[derive(Clone)]
pub struct Download {
    pub(crate) core: Rc<Core>,
}

impl std::fmt::Debug for Download {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Download")
            .field("active", &self.core.active())
            .finish()
    }
}

impl Download {
    pub(crate) fn new(core: Rc<Core>) -> Download {
        Download { core }
    }

    pub fn client(&self) -> &ApiClient {
        &self.core.client
    }

    pub fn set_budget(&self, budget: FileBudget) {
        self.core.set_budget(budget);
    }

    /// Stop: no signal of this run comes after it.
    pub fn cancel(&self) {
        self.core.cancel();
    }

    pub fn active(&self) -> bool {
        self.core.active()
    }

    /// `progress(done, total, what)`.
    pub fn on_progress(&self, f: impl Fn(usize, usize, &str) + 'static) {
        self.core.set_on_progress(Rc::new(f));
    }

    /// `finished(files, warnings)`: exactly one of this and `on_failed` per start.
    pub fn on_finished(&self, f: impl Fn(&[FileEntry], &[String]) + 'static) {
        self.core.set_on_finished(Rc::new(f));
    }

    /// `failed(code, message)`.
    pub fn on_failed(&self, f: impl Fn(&str, &str) + 'static) {
        self.core.set_on_failed(Rc::new(f));
    }
}

// ---- helpers of the services -------------------------------------------------------------------

/// `QUrl::toPercentEncoding(id)`: everything but the unreserved characters.
pub(crate) fn segment(id: &str) -> String {
    brulion_qt::percent_encoded(id)
}

/// A URL given as encoded text, parsed strictly.
pub(crate) fn strict_url(text: &str) -> Url {
    Url::parse(text, ParsingMode::Strict)
}

/// A file extension for a MIME type (".png"), "" when unknown. (`QMimeDatabase`'s preferred
/// suffixes for the types the services give; any other type has none.)
pub(crate) fn extension_for(mime: &str) -> String {
    let m = brulion_util::unicode::to_lower(mime.split(';').next().unwrap_or("").trim());
    let suffix = match m.as_str() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/svg+xml" => "svg",
        "image/heic" => "heic",
        "image/avif" => "avif",
        "image/vnd.microsoft.icon" | "image/x-icon" => "ico",
        "application/pdf" => "pdf",
        "application/json" => "json",
        "application/zip" => "zip",
        "application/rtf" => "rtf",
        "application/msword" => "doc",
        "application/vnd.ms-excel" => "xls",
        "application/vnd.ms-powerpoint" => "ppt",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
        "application/vnd.oasis.opendocument.text" => "odt",
        "application/vnd.oasis.opendocument.spreadsheet" => "ods",
        "application/x-onenote" => "one",
        "application/octet-stream" => "bin",
        "text/plain" => "txt",
        "text/html" => "html",
        "text/csv" => "csv",
        "text/markdown" => "md",
        "audio/mpeg" => "mp3",
        "audio/ogg" => "oga",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/mp4" => "m4a",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        _ => return String::new(),
    };
    format!(".{suffix}")
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The value of `name="…"` in the attributes of a tag: `\bNAME\s*=\s*"([^"]*)"`, letter case
/// aside, the first place it fits ("data-src" is also a place for "src"); "" when there is none.
pub(crate) fn attribute_value(attrs: &str, name: &str) -> String {
    let b = attrs.as_bytes();
    let n = name.as_bytes();
    if n.is_empty() || n.len() > b.len() {
        return String::new();
    }
    let blank = |c: u8| matches!(c, b' ' | b'\t'..=b'\r');
    for start in 0..=b.len() - n.len() {
        if !b[start..start + n.len()].eq_ignore_ascii_case(n) {
            continue;
        }
        if start > 0 && is_word(b[start - 1]) {
            continue;
        }
        let mut i = start + n.len();
        while i < b.len() && blank(b[i]) {
            i += 1;
        }
        if b.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while i < b.len() && blank(b[i]) {
            i += 1;
        }
        if b.get(i) != Some(&b'"') {
            continue;
        }
        i += 1;
        if let Some(len) = b[i..].iter().position(|&c| c == b'"') {
            return attrs[i..i + len].to_owned();
        }
    }
    String::new()
}

/// The five entities the services' HTML uses, decoded one after the other (as the C++ does).
pub(crate) fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// Where a downloaded file of a CSV cell's address goes as an input of the importer:
/// `_attachments/<the first 16 hex digits of the address's SHA-1>/<name>`
/// (`io::csvAttachmentInputPath`; the function is brulion-io part B's `csv_attachment_input_path`).
pub fn attachment_input_path(url: &str, name: &str) -> String {
    let hash = Sha1::digest(url.trim().as_bytes());
    let hex = brulion_qt::to_hex(&hash[..8]);
    let name = name.trim();
    let mut file = brulion_util::paths::basename(name).to_owned();
    if file.is_empty() {
        file = "attachment".to_owned();
    }
    format!("_attachments/{hex}/{file}")
}

/// `Object` of a value (`toObject()`): empty when it is no object.
pub(crate) fn object_of(v: &Value) -> Object {
    v.as_object().cloned().unwrap_or_default()
}

/// `QJsonObject::insert`: a member that is undefined is no member.
pub(crate) fn insert_defined(o: &mut Object, key: &str, value: &Value) {
    if value.is_undefined() {
        o.remove(key);
    } else {
        o.insert(key, value.clone());
    }
}
