//! The Web Clipper in `brulion-cli` (`commands_clip.cpp`, `cliphost.cpp`, `clipinstall.cpp`,
//! docs/CLIPPER.md, docs/CLI.md "Commands"):
//!
//! * `clip save` — a page's HTML (an article, a selection, the whole page), a screenshot, a
//!   picture or a link as a new page of the notebook, a block of today's journal or of a heading's
//!   section, filled into a template, its pictures saved as attachments;
//! * `clip host` — the native messaging host (`serve_clip_host`), also started directly when a
//!   browser passes its origin / manifest arguments (`run.rs`);
//! * `clip install`, `clip uninstall`, `clip status`, `clip manifest` — the host manifests for
//!   Chrome, Chromium, Brave, Edge and Firefox.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{BufRead, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use brulion_clipper::{
    BatchEvent, Browser, ClipKind, ClipPicture, ClipPlace, ClipRequest, ClipValues, Environment,
    FrameDecoder, FrameError, HostLocation, HostSetup, MAX_INCOMING_BYTES, MAX_OUTGOING_BYTES,
    MAX_TEMPLATE_CHARS, MAX_TITLE_CHARS, NoRegistry, Os, PictureBatch, PictureLimits, PictureList,
    PlaceKind, RequestProblem, Scope, TemplateFill, all_browsers, browser_id, browser_name,
    builtin_template, builtin_templates, chrome_extension_id, clean_line, clip_kind_name,
    convert_html, current_os, default_host_program_in, default_template_for, encode_frame,
    family_of, fill_clip_template, firefox_extension_id, frame_error_code,
    frontmatter_as_block_properties, host_manifest, host_name, host_state, install_host, is_nix_os,
    os_id, parse_browser, parse_clip_request, picture_file_name, place_kind_name,
    replace_picture_tokens, uninstall_host, without_token_chars,
};
use brulion_dates::UiLocale;
use brulion_io::htmlmarkdown::escape_markdown_text;
use brulion_markdown::{BlockDocument, journal_date_from_path};
use brulion_notebook::{
    CreatedPage, PathProblem, PathProblemKind, WriteOptions, append_block, block_from_text,
    create_page, day_note, dialect_config, docs_notebook_language, folder_paths, new_page_text,
    planned_page,
};
use brulion_qt::{clean_path, eq_ignoring_case, starts_with_ignoring_case, to_percent_encoding};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_qurl::Url;
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::case_fold;
use brulion_vault::{ChangeSource, StdFs, Vault};
use brulion_webpicture::{
    Finished, NetworkError, PictureHttp, PictureRequest, is_private_host, is_web_url,
};
use jiff::civil::DateTime;
use regex::Regex;

use crate::commands::common::{
    appended_line, creating_journal, fail_with, insert_under, int, problem_error,
};
use crate::context::{Call, Context};
use crate::notes::{line_ref, trimmed, unreadable_error};
use crate::output::unified_diff;
use crate::registry::find_command;
use crate::types::{
    CommandResult, EXIT_NOT_FOUND, EXIT_OK, EXIT_REFUSED, EXIT_UNAVAILABLE, EXIT_USAGE,
};

/// The longest file name of a clipped page (UTF-16 units, without ".md"): a Polish title of this
/// length stays below the 255 bytes file systems allow.
const MAX_FILE_NAME_CHARS: usize = 100;
/// The longest Markdown a preview shows (UTF-16 units).
const MAX_PREVIEW_CHARS: usize = 200 * 1024;
/// The version of the native messaging protocol (`hello`'s `protocol`).
const PROTOCOL: i64 = 1;
/// Maximum HTTP response headers block read for a picture fetch.
const MAX_HEADER_BYTES: usize = 64 * 1024;

static WANTS_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\{\{\s*(?:content|selection)\s*:\s*text\s*\}\}")
        .expect("wants_text regex is valid")
});
static WANTS_IMAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\{\{\s*image\s*\}\}").expect("wants_image regex is valid"));
static WANTS_SCREENSHOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\{\{\s*screenshot\s*\}\}").expect("wants_screenshot regex is valid")
});

/// Pictures downloaded so far: `done` of `total`.
type ClipProgress<'a> = &'a mut dyn FnMut(usize, usize);

fn host_of(url: &str) -> String {
    let host = Url::new(url).host();
    host.strip_prefix("www.").unwrap_or(&host).to_owned()
}

/// A text cut at `max` UTF-16 units, never inside a surrogate pair.
fn cut_text(text: &str, max: usize) -> String {
    if utf16_len(text) <= max {
        return text.to_owned();
    }
    text[..cut_length(text, max)].to_owned()
}

fn native_separators(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path.to_owned()
    }
}

fn from_native_separators(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

fn folder_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_owned()
}

/// `QFileInfo::completeBaseName`: the file name up to (not including) the last dot (or the whole
/// name if there is none).
fn complete_base_name(path: &str) -> String {
    let name = folder_name(path);
    match name.rfind('.') {
        Some(dot) => name[..dot].to_owned(),
        None => name,
    }
}

/// `QFileInfo::isExecutable`: any execute bit on Unix; existing file on Windows.
fn is_executable(path: &str) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// The title of a clip the page gave none: a link's text, the address's host and path, else
/// "Wycinek 2026-11-20 18-30" (in the notebook's language).
fn fallback_title(r: &ClipRequest, now: DateTime, locale: UiLocale) -> String {
    if r.kind == ClipKind::Link && !r.link_text.is_empty() {
        return r.link_text.clone();
    }
    let raw_url = if r.kind == ClipKind::Link {
        &r.link_url
    } else {
        &r.url
    };
    let url = Url::new(raw_url);
    if !url.host().is_empty() {
        let path = url.path_decoded();
        let path = path.trim_end_matches('/');
        let combined = format!("{}{path}", host_of(&url.to_display_string()));
        return clean_line(&combined, MAX_TITLE_CHARS);
    }
    if url.is_local_file() {
        return clean_line(&complete_base_name(&url.to_local_file()), MAX_TITLE_CHARS);
    }
    let stamp = format!(
        "{:04}-{:02}-{:02} {:02}-{:02}",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute()
    );
    let prefix = if locale == UiLocale::Polish {
        "Wycinek "
    } else {
        "Clip "
    };
    format!("{prefix}{stamp}")
}

/// Plain text as Markdown lines (escaped).
fn text_as_markdown(text: &str) -> String {
    trimmed(text)
        .split('\n')
        .map(|line| {
            let clean = line.replace('\r', "");
            escape_markdown_text(trimmed(&clean), true, false)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

struct Built {
    title: String,
    text: String,
    pictures: PictureList,
    template_id: String,
}

fn template_text(call: &mut Call<'_>, r: &ClipRequest) -> Option<(String, String)> {
    if !r.templ.text.is_empty() {
        return Some(("text".to_owned(), r.templ.text.clone()));
    }
    if !r.templ.page.is_empty() {
        let path = call.vault_path(&r.templ.page)?;
        let current = call.read_note(&path)?;
        if !current.exists {
            let mut details = Object::new();
            details.insert("path", path.as_str());
            call.set_error(
                EXIT_NOT_FOUND,
                "template_not_found",
                &tr!("brulion::cli", "No template page %1", path),
                details,
            );
            return None;
        }
        return Some((path, cut_text(&current.text, MAX_TEMPLATE_CHARS)));
    }
    let name = if r.templ.builtin.is_empty() {
        default_template_for(r.place.kind == PlaceKind::Page)
    } else {
        r.templ.builtin.as_str()
    };
    let Some(t) = builtin_template(name) else {
        let known: Vec<Value> = builtin_templates()
            .iter()
            .map(|b| Value::from(b.id))
            .collect();
        let mut details = Object::new();
        details.insert("template", name);
        details.insert("templates", known);
        call.set_error(
            EXIT_USAGE,
            "unknown_template",
            &tr!("brulion::cli", "No built-in template %1", name),
            details,
        );
        return None;
    };
    Some((t.id.to_owned(), t.text.to_owned()))
}

/// The indexes of the picture tokens in `text`.
fn used_pictures(text: &str) -> HashSet<usize> {
    let used = RefCell::new(HashSet::new());
    let _ = replace_picture_tokens(text, &|index, in_link| {
        if !in_link {
            used.borrow_mut().insert(index);
        }
        String::new()
    });
    used.into_inner()
}

fn build(call: &mut Call<'_>, r: &ClipRequest) -> Option<Built> {
    let now = call.ctx.now().datetime;
    let locale = call.ctx.locale();
    let base = Url::new(if r.base_url.is_empty() {
        &r.url
    } else {
        &r.base_url
    });
    let (template_id, tpl) = template_text(call, r)?;
    let plain = WANTS_TEXT.is_match(&tpl);

    let mut pictures = PictureList::new();
    let fallback;
    let raw_title = if r.title.is_empty() {
        fallback = fallback_title(r, now, locale);
        fallback.as_str()
    } else {
        &r.title
    };
    let mut v = ClipValues {
        url: if r.kind == ClipKind::Link {
            r.link_url.clone()
        } else {
            r.url.clone()
        },
        title: without_token_chars(raw_title),
        site: without_token_chars(if r.kind == ClipKind::Link {
            ""
        } else {
            &r.site
        }),
        author: without_token_chars(&r.author),
        published: without_token_chars(&r.published),
        description: without_token_chars(&r.description),
        tags: r.tags.clone(),
        ..ClipValues::default()
    };
    if r.kind == ClipKind::Link && !r.link_text.is_empty() {
        v.title = without_token_chars(&r.link_text);
    }
    v.domain = host_of(&v.url);

    if !trimmed(&r.selection_html).is_empty() {
        let selection = convert_html(&r.selection_html, &base, &mut pictures, plain);
        v.selection = trimmed(&selection.markdown).to_owned();
        v.selection_text = selection.plain_text;
    }
    if v.selection.is_empty() && !trimmed(&r.selection_text).is_empty() {
        let clean_sel = without_token_chars(&r.selection_text);
        v.selection = text_as_markdown(&clean_sel);
        v.selection_text = trimmed(&clean_sel).to_owned();
    }
    match r.kind {
        ClipKind::Article | ClipKind::Page => {
            if !trimmed(&r.html).is_empty() {
                let content = convert_html(&r.html, &base, &mut pictures, plain);
                v.content = trimmed(&content.markdown).to_owned();
                v.content_text = content.plain_text;
            }
            if v.content.is_empty() {
                v.content = v.selection.clone();
                v.content_text = v.selection_text.clone();
            }
        }
        ClipKind::Selection | ClipKind::Bookmark => {
            v.content = v.selection.clone();
            v.content_text = v.selection_text.clone();
        }
        ClipKind::Screenshot => {
            v.content = pictures.add(&r.screenshot, &v.title);
        }
        ClipKind::Picture => {
            v.content = pictures.add(&r.picture_url, &v.title);
        }
        ClipKind::Link => {}
    }
    if !r.screenshot.is_empty() && WANTS_SCREENSHOT.is_match(&tpl) {
        v.screenshot = pictures.add(&r.screenshot, &v.title);
    }
    if !r.image.is_empty() && WANTS_IMAGE.is_match(&tpl) {
        v.image = pictures.add(&r.image, &v.title);
    }

    let title = v.title.clone();
    let mut text = fill_clip_template(&tpl, &v, &TemplateFill { now, locale });
    if r.place.kind != PlaceKind::Page {
        text = frontmatter_as_block_properties(&text);
    }
    Some(Built {
        title,
        text,
        pictures,
        template_id,
    })
}

/// A Markdown image of an address (a picture left on the internet).
fn remote_picture(picture: &ClipPicture) -> String {
    if !is_web_url(&picture.source) {
        return if picture.alt.is_empty() {
            String::new()
        } else {
            escape_markdown_text(&picture.alt, false, false)
        };
    }
    let destination = picture
        .source
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29");
    format!(
        "![{}]({destination})",
        escape_markdown_text(&picture.alt, false, true)
    )
}

/// The page's file name for a title: file-name-safe, at most [`MAX_FILE_NAME_CHARS`] characters.
fn page_name(title: &str) -> String {
    paths::sanitize_file_name(&cut_text(title, MAX_FILE_NAME_CHARS))
}

/// A link to `path` for the journal: `[[Title]]` when no other page has that title, else the path.
fn page_link(v: &Vault, path: &str) -> String {
    let title = paths::page_title(path);
    let same = v
        .markdown_files()
        .iter()
        .filter(|f| eq_ignoring_case(paths::page_title(&f.path), title) && f.path != path)
        .count();
    let target = if same == 0 {
        title
    } else {
        paths::strip_markdown_extension(path)
    };
    format!("[[{target}]]")
}

/// The folder a clip's page goes to, as it will be made: a new folder's name sanitised like a
/// page title (docs/SYNTAX.md §1 "Folders"); `None`: the notebook's folder for new pages.
fn clip_folder(v: &mut Vault, place: &ClipPlace) -> Option<String> {
    (!place.default_folder).then(|| brulion_notebook::pages::destination_folder(v, &place.folder))
}

/// The page a clip of `title` becomes in `folder`: never an existing page (a name differing only
/// in letter case is one), never a daily note (a title that is a date).
fn planned_clip_page(v: &mut Vault, title: &str, place: &ClipPlace, suffix: &str) -> CreatedPage {
    let folder = clip_folder(v, place);
    let folder = folder.as_deref();
    let mut name = page_name(title);
    let mut n = 1i32;
    while n <= 50 {
        let candidate = if n == 1 {
            name.clone()
        } else {
            format!("{name} {n}")
        };
        let planned = planned_page(v, &candidate, folder);
        if planned.path.is_empty() {
            return planned;
        }
        let dialect = dialect_config(v.config());
        if journal_date_from_path(&planned.wanted, &dialect).is_some() && n == 1 {
            name.push_str(" – ");
            name.push_str(suffix);
            continue;
        }
        if !planned.existing {
            return planned;
        }
        n += 1;
    }
    planned_page(v, &name, folder)
}

fn reason_text(reason: &str) -> String {
    match reason {
        "too_many" => tr!("brulion::cli", "more pictures than one clip saves"),
        "total_size" => tr!("brulion::cli", "the clip's pictures are too large together"),
        "private_host" => tr!(
            "brulion::cli",
            "on this computer or its network, while the page is on the internet"
        ),
        "too_large" => tr!("brulion::cli", "too large"),
        "not_picture" => tr!("brulion::cli", "not a picture"),
        "timeout" => tr!("brulion::cli", "no answer in time"),
        "http" => tr!("brulion::cli", "the server refused it"),
        "redirect" => tr!("brulion::cli", "a redirect that is not allowed"),
        "bad_data" => tr!("brulion::cli", "malformed data"),
        "cancelled" => tr!("brulion::cli", "cancelled"),
        _ => tr!("brulion::cli", "network error"),
    }
}

// ---- synchronous HTTP/1.1 transport for PictureBatch ----------------------------------------------

struct QueueHttp {
    next_id: u64,
    queued: VecDeque<(u64, PictureRequest)>,
    aborted: HashSet<u64>,
}

impl QueueHttp {
    fn new() -> Self {
        Self {
            next_id: 0,
            queued: VecDeque::new(),
            aborted: HashSet::new(),
        }
    }
}

impl PictureHttp for QueueHttp {
    fn start(&mut self, request: &PictureRequest) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.queued.push_back((id, request.clone()));
        id
    }

    fn abort(&mut self, id: u64) {
        self.aborted.insert(id);
    }
}

/// Sends a single HTTP/1.1 GET (following redirects allowed by `batch.on_redirected`) over
/// `std::net::TcpStream` without any third-party networking crate.
fn fetch_http_picture(
    batch: &mut PictureBatch,
    http: &mut QueueHttp,
    id: u64,
    req: &PictureRequest,
    deadline_at: Instant,
) -> Finished {
    let mut current_url = req.url.clone();
    let mut redirects = 0u32;

    loop {
        if http.aborted.contains(&id) {
            return Finished {
                error: NetworkError::OperationCanceled,
                ..Finished::default()
            };
        }
        let now = Instant::now();
        if now >= deadline_at {
            return Finished {
                error: NetworkError::Timeout,
                error_string: "timed out".into(),
                ..Finished::default()
            };
        }
        let scheme = current_url.scheme();
        if !scheme.eq_ignore_ascii_case("http") {
            return Finished {
                error: NetworkError::Other,
                error_string: format!("unsupported scheme: {scheme}"),
                ..Finished::default()
            };
        }
        let host = current_url.host();
        let port: u16 = if current_url.port() > 0 {
            u16::try_from(current_url.port()).unwrap_or(80)
        } else {
            80
        };
        let remaining = deadline_at.saturating_duration_since(now);
        let stall =
            Duration::from_millis(u64::try_from(req.timeout_ms.max(1000)).unwrap_or(10_000));
        let step_timeout = remaining.min(stall);

        let Ok(mut addrs) = (host.as_str(), port).to_socket_addrs() else {
            return Finished {
                error: NetworkError::Other,
                error_string: "host lookup failed".into(),
                ..Finished::default()
            };
        };
        let Some(addr) = addrs.next() else {
            return Finished {
                error: NetworkError::Other,
                error_string: "no address for host".into(),
                ..Finished::default()
            };
        };
        let mut stream = match TcpStream::connect_timeout(&addr, step_timeout) {
            Ok(s) => s,
            Err(e) => {
                let err = if e.kind() == std::io::ErrorKind::TimedOut {
                    NetworkError::Timeout
                } else {
                    NetworkError::Other
                };
                return Finished {
                    error: err,
                    error_string: e.to_string(),
                    ..Finished::default()
                };
            }
        };
        let _ = stream.set_read_timeout(Some(step_timeout));
        let _ = stream.set_write_timeout(Some(step_timeout));

        let mut target_path = current_url.path_fully_encoded();
        if target_path.is_empty() {
            target_path = "/".to_owned();
        }
        if let Some(q) = current_url.query_pretty() {
            target_path.push('?');
            target_path.push_str(&q);
        }
        let host_header = if host.contains(':') {
            if port == 80 {
                format!("[{host}]")
            } else {
                format!("[{host}]:{port}")
            }
        } else if port == 80 {
            host.clone()
        } else {
            format!("{host}:{port}")
        };
        let mut head =
            format!("GET {target_path} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n");
        for (k, v) in &req.headers {
            head.push_str(k);
            head.push_str(": ");
            head.push_str(v);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        if let Err(e) = stream.write_all(head.as_bytes()) {
            return Finished {
                error: NetworkError::Other,
                error_string: e.to_string(),
                ..Finished::default()
            };
        }

        // Read response header block up to `\r\n\r\n`.
        let mut raw = Vec::new();
        let mut buf = [0u8; 8192];
        let mut header_end = None;
        while header_end.is_none() {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(pos) = find_crlf_crlf(&raw) {
                        header_end = Some(pos);
                        break;
                    }
                    if raw.len() > MAX_HEADER_BYTES {
                        return Finished {
                            error: NetworkError::Other,
                            error_string: "response headers too large".into(),
                            ..Finished::default()
                        };
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    return Finished {
                        error: NetworkError::Timeout,
                        error_string: e.to_string(),
                        ..Finished::default()
                    };
                }
                Err(e) => {
                    return Finished {
                        error: NetworkError::Other,
                        error_string: e.to_string(),
                        ..Finished::default()
                    };
                }
            }
        }
        let Some(end_pos) = header_end else {
            return Finished {
                error: NetworkError::Other,
                error_string: "incomplete HTTP response".into(),
                ..Finished::default()
            };
        };
        let header_str = String::from_utf8_lossy(&raw[..end_pos]);
        let mut lines = header_str.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let status: i32 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        let mut content_length: Option<i64> = None;
        let mut content_type = String::new();
        let mut location = String::new();
        let mut chunked = false;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                if key.eq_ignore_ascii_case("content-length") {
                    content_length = val.parse::<i64>().ok();
                } else if key.eq_ignore_ascii_case("content-type") {
                    content_type = val.to_owned();
                } else if key.eq_ignore_ascii_case("location") {
                    location = val.to_owned();
                } else if key.eq_ignore_ascii_case("transfer-encoding")
                    && val.to_ascii_lowercase().contains("chunked")
                {
                    chunked = true;
                }
            }
        }

        if matches!(status, 301 | 302 | 303 | 307 | 308) && !location.is_empty() {
            if redirects >= req.max_redirects {
                return Finished {
                    error: NetworkError::TooManyRedirects,
                    status,
                    error_string: "too many redirects".into(),
                    ..Finished::default()
                };
            }
            let target = current_url.resolved(&Url::new(&location));
            if !batch.on_redirected(http, id, &target) {
                return Finished {
                    error: NetworkError::OperationCanceled,
                    status,
                    ..Finished::default()
                };
            }
            current_url = target;
            redirects += 1;
            continue;
        }

        if let Some(len) = content_length {
            batch.on_content_length(http, id, len);
            if http.aborted.contains(&id) {
                return Finished {
                    error: NetworkError::OperationCanceled,
                    status,
                    content_type,
                    ..Finished::default()
                };
            }
        }

        let initial = raw[end_pos + 4..].to_vec();
        let body = if chunked {
            let mut rest = initial;
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        rest.extend_from_slice(&buf[..n]);
                        batch.on_progress(http, id, i64::try_from(rest.len()).unwrap_or(i64::MAX));
                        if http.aborted.contains(&id) {
                            return Finished {
                                error: NetworkError::OperationCanceled,
                                status,
                                content_type,
                                ..Finished::default()
                            };
                        }
                        if Instant::now() >= deadline_at {
                            return Finished {
                                error: NetworkError::Timeout,
                                status,
                                error_string: "timed out".into(),
                                ..Finished::default()
                            };
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                        ) =>
                    {
                        return Finished {
                            error: NetworkError::Timeout,
                            status,
                            error_string: e.to_string(),
                            ..Finished::default()
                        };
                    }
                    Err(e) => {
                        return Finished {
                            error: NetworkError::Other,
                            status,
                            error_string: e.to_string(),
                            ..Finished::default()
                        };
                    }
                }
            }
            decode_chunked(&rest)
        } else {
            let mut body = initial;
            if !body.is_empty() {
                batch.on_progress(http, id, i64::try_from(body.len()).unwrap_or(i64::MAX));
                if http.aborted.contains(&id) {
                    return Finished {
                        error: NetworkError::OperationCanceled,
                        status,
                        content_type,
                        ..Finished::default()
                    };
                }
            }
            let expected = content_length.and_then(|l| usize::try_from(l).ok());
            while expected.is_none_or(|want| body.len() < want) {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        body.extend_from_slice(&buf[..n]);
                        batch.on_progress(http, id, i64::try_from(body.len()).unwrap_or(i64::MAX));
                        if http.aborted.contains(&id) {
                            return Finished {
                                error: NetworkError::OperationCanceled,
                                status,
                                content_type,
                                ..Finished::default()
                            };
                        }
                        if Instant::now() >= deadline_at {
                            return Finished {
                                error: NetworkError::Timeout,
                                status,
                                error_string: "timed out".into(),
                                ..Finished::default()
                            };
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                        ) =>
                    {
                        return Finished {
                            error: NetworkError::Timeout,
                            status,
                            error_string: e.to_string(),
                            ..Finished::default()
                        };
                    }
                    Err(e) => {
                        return Finished {
                            error: NetworkError::Other,
                            status,
                            error_string: e.to_string(),
                            ..Finished::default()
                        };
                    }
                }
            }
            if let Some(want) = expected
                && body.len() > want
            {
                body.truncate(want);
            }
            body
        };

        let error = if !(200..300).contains(&status) {
            NetworkError::Other
        } else {
            NetworkError::None
        };
        return Finished {
            error,
            status,
            data: body,
            content_type,
            error_string: String::new(),
        };
    }
}

fn find_crlf_crlf(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|w| w == b"\r\n\r\n")
}

fn decode_chunked(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < raw.len() {
        let Some(rel_end) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let line = std::str::from_utf8(&raw[pos..pos + rel_end]).unwrap_or("");
        let hex = line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(hex, 16) else {
            break;
        };
        pos += rel_end + 2;
        if size == 0 || pos + size > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[pos..pos + size]);
        pos += size;
        if raw.get(pos..pos + 2) == Some(b"\r\n") {
            pos += 2;
        }
    }
    out
}

fn drive_picture_batch(
    wanted: &[ClipPicture],
    limits: &PictureLimits,
    mut progress: Option<ClipProgress<'_>>,
) -> PictureBatch {
    let mut batch = PictureBatch::new();
    let mut http = QueueHttp::new();
    let emit = |events: &[BatchEvent], cb: &mut Option<ClipProgress<'_>>| {
        if let Some(f) = cb.as_mut() {
            for e in events {
                if let BatchEvent::Progress { done, total } = *e {
                    f(done, total);
                }
            }
        }
    };

    let events = batch.start(&mut http, wanted, limits);
    emit(&events, &mut progress);
    if batch.has_posted() {
        let events = batch.run_posted();
        emit(&events, &mut progress);
    }

    let timeout_ms = u64::try_from(limits.timeout_ms.max(1000)).unwrap_or(90_000);
    let deadline_at = Instant::now() + Duration::from_millis(timeout_ms);

    while !batch.is_finished() {
        if Instant::now() >= deadline_at {
            let events = batch.on_deadline(&mut http);
            emit(&events, &mut progress);
            break;
        }
        let Some((id, req)) = http.queued.pop_front() else {
            if batch.has_posted() {
                let events = batch.run_posted();
                emit(&events, &mut progress);
            }
            break;
        };
        let reply = fetch_http_picture(&mut batch, &mut http, id, &req, deadline_at);
        let events = batch.on_finished(&mut http, id, reply);
        emit(&events, &mut progress);
        if batch.has_posted() {
            let events = batch.run_posted();
            emit(&events, &mut progress);
        }
    }
    batch
}

// ---- clip execution (`commands_clip.cpp`) ---------------------------------------------------------

/// A request problem as the command line's error (exit 2).
fn request_failure(call: &Call<'_>, problem: &RequestProblem) -> CommandResult {
    let mut details = Object::new();
    details.insert("field", problem.field.as_str());
    call.fail(EXIT_USAGE, &problem.code, &problem.message, details)
}

/// Templates the notebook offers for clips: the built-ins and the pages of its templates folder
/// `[{id | page, name, builtin}]`.
fn clip_templates(call: &mut Call<'_>) -> Vec<Value> {
    let mut out = Vec::new();
    for t in builtin_templates() {
        let mut o = Object::new();
        o.insert("id", t.id);
        o.insert("name", t.name);
        o.insert("builtin", true);
        out.push(Value::Object(o));
    }
    let Some(nb) = call.nb() else {
        return out;
    };
    let config = nb.vault().config().clone();
    let folder = paths::normalize(&config.templates_folder);
    if folder.is_empty() {
        return out;
    }
    let prefix = format!("{folder}/");
    for f in nb.vault().markdown_files() {
        if !f.path.starts_with(&prefix) {
            continue;
        }
        // The journal's and periodic notes' templates fill days, not clips.
        if f.path == config.journal_template
            || f.path == config.weekly_template
            || f.path == config.monthly_template
        {
            continue;
        }
        let mut o = Object::new();
        o.insert("page", f.path.as_str());
        o.insert("name", paths::page_title(&f.path));
        o.insert("builtin", false);
        out.push(Value::Object(o));
        if out.len() >= 200 {
            break;
        }
    }
    out
}

/// Write the clip `r` into the call's notebook (or, with `preview`, only compute what would be
/// written: no picture is downloaded, nothing written).
fn run_clip(
    call: &mut Call<'_>,
    r: &ClipRequest,
    preview: bool,
    progress: Option<ClipProgress<'_>>,
) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let Some(built) = build(call, r) else {
        return call.failed();
    };
    let now_date = call.ctx.today();
    let attachments = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        paths::normalize(&nb.vault().config().attachments_folder)
    };
    let pictures = built.pictures.pictures();
    let used = used_pictures(&built.text);

    // Where it goes (checked before anything is downloaded or written).
    let mut planned = CreatedPage::default();
    let target = match r.place.kind {
        PlaceKind::Page => {
            let suffix = host_of(&r.url);
            let Some(nb) = call.nb() else {
                return call.failed();
            };
            let journal = day_note(nb.vault(), now_date).to_open().to_owned();
            planned = planned_clip_page(nb.vault(), &built.title, &r.place, &suffix);
            // Before the page is made: its link could not go into the day afterwards.
            if r.place.journal_link && call.is_encrypted(&journal) {
                return call.failed();
            }
            if planned.path.is_empty() {
                return fail_with(problem_error(&planned.problem));
            }
            if planned.existing {
                let prob = PathProblem {
                    kind: PathProblemKind::PageExists,
                    name: paths::page_title(&planned.wanted).to_owned(),
                    detail: String::new(),
                };
                return fail_with(problem_error(&prob));
            }
            planned.path.clone()
        }
        PlaceKind::Journal => {
            let Some(nb) = call.nb() else {
                return call.failed();
            };
            let path = day_note(nb.vault(), now_date).to_open().to_owned();
            if call.is_encrypted(&path) {
                return call.failed();
            }
            path
        }
        PlaceKind::Heading => {
            let Some(path) = call.vault_path(&r.place.page) else {
                return call.failed();
            };
            let Some(current) = call.read_note(&path) else {
                return call.failed();
            };
            if !current.exists {
                let mut details = Object::new();
                details.insert("path", path.as_str());
                return call.fail(
                    EXIT_NOT_FOUND,
                    "page_not_found",
                    &tr!("brulion::cli", "No page %1", path),
                    details,
                );
            }
            path
        }
    };

    // The pictures: downloaded and saved (not in a preview or a dry run), else left on the internet.
    let mut saved: HashMap<usize, String> = HashMap::new();
    let mut failed: Vec<Value> = Vec::new();
    let download = r.download_pictures && !preview && !call.dry_run() && !used.is_empty();
    if download {
        if !call.lock() {
            return call.failed();
        }
        let mut wanted = Vec::new();
        let mut indexes = Vec::new();
        for (i, pic) in pictures.iter().enumerate() {
            if used.contains(&i) {
                wanted.push(pic.clone());
                indexes.push(i);
            }
        }
        let page_url = Url::new(&r.url);
        let limits = PictureLimits {
            private_hosts: !call.ctx.serving
                && (page_url.is_local_file() || is_private_host(&page_url.host())),
            ..PictureLimits::default()
        };
        let batch = drive_picture_batch(&wanted, &limits, progress);
        let stem = page_name(&built.title);
        let mut data_number = 0usize;
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let v = nb.vault();
        for (k, picture) in wanted.iter().enumerate() {
            let result = &batch.results()[k];
            if result.error.is_empty() {
                let is_data = starts_with_ignoring_case(&picture.source, "data:");
                let num = if is_data {
                    data_number += 1;
                    data_number
                } else {
                    0
                };
                let name = picture_file_name(picture, &result.format, &stem, num);
                let path = v.create_binary(
                    &paths::join(&attachments, &name),
                    &result.data,
                    ChangeSource::User,
                );
                if !path.is_empty() {
                    saved.insert(indexes[k], path);
                    continue;
                }
                let mut fo = Object::new();
                fo.insert("source", cut_text(&picture.source, 300));
                fo.insert("reason", "io_error");
                fo.insert("message", v.error_string());
                failed.push(Value::Object(fo));
                continue;
            }
            let mut fo = Object::new();
            fo.insert("source", cut_text(&picture.source, 300));
            fo.insert("reason", result.error.as_str());
            fo.insert("message", reason_text(&result.error));
            failed.push(Value::Object(fo));
        }
    }

    // Saved pictures by name when no other file of the notebook has it (as the editor embeds a
    // pasted picture), else by path.
    let mut names: HashMap<String, usize> = HashMap::new();
    if !saved.is_empty()
        && let Some(nb) = call.nb()
    {
        for f in nb.vault().files() {
            *names
                .entry(case_fold(paths::basename(&f.path)))
                .or_insert(0) += 1;
        }
    }
    let kept = Cell::new(0usize);
    let embed = |index: usize, in_link: bool| -> String {
        let Some(picture) = pictures.get(index) else {
            return String::new();
        };
        let Some(saved_path) = saved.get(&index) else {
            if !in_link {
                kept.set(kept.get() + 1);
            }
            return if in_link {
                String::new()
            } else {
                remote_picture(picture)
            };
        };
        if in_link {
            // Inside a link only Markdown's picture syntax works: the vault path, encoded.
            return format!(
                "![{}]({})",
                escape_markdown_text(&picture.alt, false, true),
                to_percent_encoding(saved_path.as_bytes(), b"/", b"")
            );
        }
        let name = paths::basename(saved_path);
        let count = names.get(&case_fold(name)).copied().unwrap_or(0);
        let target_ref = if count <= 1 {
            name
        } else {
            saved_path.as_str()
        };
        format!("![[{target_ref}]]")
    };
    let text = replace_picture_tokens(&built.text, &embed);

    let mut picture_json = Object::new();
    picture_json.insert("total", int(used.len()));
    picture_json.insert("saved", int(saved.len()));
    picture_json.insert("kept", int(kept.get()));
    picture_json.insert("failed", failed);

    let mut out = Object::new();
    out.insert("title", built.title.as_str());
    out.insert("kind", clip_kind_name(r.kind));
    out.insert("place", place_kind_name(r.place.kind));
    out.insert("template", built.template_id.as_str());
    out.insert("pictures", picture_json);

    if preview {
        out.insert("path", target.as_str());
        out.insert("markdown", cut_text(&text, MAX_PREVIEW_CHARS));
        out.insert("truncated", utf16_len(&text) > MAX_PREVIEW_CHARS);
        return call.ok(out, &text);
    }

    if r.place.kind == PlaceKind::Page {
        if call.dry_run() {
            let new_text = {
                let Some(nb) = call.nb() else {
                    return call.failed();
                };
                new_page_text(nb.vault(), &planned.path, None, &text)
            };
            out.insert("path", planned.path.as_str());
            out.insert("created", false);
            out.insert("dryRun", true);
            out.insert("diff", unified_diff("", &new_text, &planned.path, ""));
            return call.ok(out, "");
        }
        if !call.lock() {
            return call.failed();
        }
        let page = {
            let Some(nb) = call.nb() else {
                return call.failed();
            };
            let folder = clip_folder(nb.vault(), &r.place);
            create_page(
                nb.vault(),
                paths::page_title(&planned.path),
                folder.as_deref(),
                None,
                &text,
                ChangeSource::User,
            )
        };
        if page.path.is_empty() || page.existing {
            let prob = if page.problem.is_ok() {
                PathProblem {
                    kind: PathProblemKind::PageExists,
                    name: paths::page_title(&page.path).to_owned(),
                    detail: String::new(),
                }
            } else {
                page.problem
            };
            return fail_with(problem_error(&prob));
        }
        let (page_text, page_hash, journal_path, link_block) = {
            let Some(nb) = call.nb() else {
                return call.failed();
            };
            let current = nb.read(&page.path);
            let j_path = if r.place.journal_link {
                day_note(nb.vault(), now_date).to_open().to_owned()
            } else {
                String::new()
            };
            let j_block = if r.place.journal_link {
                block_from_text(&page_link(nb.vault(), &page.path))
            } else {
                String::new()
            };
            (current.text, current.hash, j_path, j_block)
        };
        out.insert("path", page.path.as_str());
        out.insert("created", true);
        out.insert("line", 0i64);
        out.insert("ref", line_ref(&page.path, &page_text, 0));
        out.insert("hash", page_hash.as_str());
        let mut open = Object::new();
        open.insert("path", page.path.as_str());
        open.insert("line", 0i64);
        out.insert("open", open);
        if r.place.journal_link {
            let mut line = -1i64;
            let options = creating_journal(call, &journal_path);
            let Some(written) = call.edit(&journal_path, options, &mut |current, _, _| {
                let next = append_block(current, &link_block);
                line = appended_line(&next, &link_block);
                Some(next)
            }) else {
                return call.failed();
            };
            let mut jo = Object::new();
            jo.insert("path", journal_path.as_str());
            jo.insert("line", line);
            jo.insert("ref", line_ref(&journal_path, &written.after, line));
            out.insert("journal", jo);
        }
        return call.ok(out, &page.path);
    }

    let block = block_from_text(&text);
    if block.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "empty_clip",
            &tr!("brulion::cli", "The template left nothing to write"),
            Object::new(),
        );
    }
    let mut line = -1i64;
    let options = if r.place.kind == PlaceKind::Journal {
        creating_journal(call, &target)
    } else {
        WriteOptions::default()
    };
    let heading = r.place.heading.clone();
    let place_kind = r.place.kind;
    let Some(written) = call.edit(&target, options, &mut |current, _, diag| {
        if place_kind == PlaceKind::Journal {
            let next = append_block(current, &block);
            line = appended_line(&next, &block);
            return Some(next);
        }
        match insert_under(current, &heading, &block) {
            Ok((next, inserted)) => {
                line = inserted;
                Some(next)
            }
            Err(err) => {
                diag.error = Some(err);
                None
            }
        }
    }) else {
        return call.failed();
    };
    let w = call.write_json(&written);
    for (k, v) in w.iter() {
        out.insert(k.clone(), v.clone());
    }
    out.insert("line", line);
    out.insert("ref", line_ref(&target, &written.after, line));
    let mut open = Object::new();
    open.insert("path", target.as_str());
    open.insert("line", line);
    out.insert("open", open);
    call.ok(out, &target)
}

/// `clip save`: the arguments as a request.
pub(crate) fn clip_save(call: &mut Call<'_>) -> CommandResult {
    let mut request = Object::new();
    for key in [
        "url",
        "title",
        "author",
        "site",
        "published",
        "description",
        "linkUrl",
        "linkText",
        "pictureUrl",
        "baseUrl",
    ] {
        if call.has(key) {
            request.insert(key, call.str(key));
        }
    }
    let html = call.text("html");
    if !html.is_empty() {
        request.insert("html", html.as_str());
    }
    if call.has("selection") {
        request.insert("selectionHtml", call.str("selection"));
    }
    let mut kind = if call.has("kind") {
        call.str("kind")
    } else {
        String::new()
    };
    if kind.is_empty() {
        kind = if !html.is_empty() {
            "article".into()
        } else if call.has("selection") {
            "selection".into()
        } else if call.has("pictureUrl") {
            "picture".into()
        } else if call.has("linkUrl") {
            "link".into()
        } else {
            "bookmark".into()
        };
    }
    request.insert("kind", kind.as_str());
    if call.has("tags") {
        request.insert("tags", call.str("tags"));
    }
    request.insert("downloadPictures", !call.flag("noPictures"));

    let mut place = Object::new();
    place.insert(
        "kind",
        if call.has("place") {
            call.str("place")
        } else {
            "page".into()
        },
    );
    if call.has("folder") {
        let f = call.str("folder");
        place.insert("folder", if f == "." { "" } else { f.as_str() });
    }
    if call.has("page") {
        // A page as the command line names pages: a path, a title, an alias.
        let p = call.str("page");
        let Some(page_ref) = call.page(&p, true) else {
            return call.failed();
        };
        place.insert("page", page_ref.path.as_str());
        if !call.has("place") {
            place.insert("kind", "heading");
        }
    }
    if call.has("heading") {
        place.insert("heading", call.str("heading"));
    }
    if call.flag("journalLink") {
        place.insert("journalLink", true);
    }
    request.insert("place", place);

    if call.has("template") {
        let name = trimmed(&call.str("template")).to_owned();
        let mut tpl = Object::new();
        if builtin_template(&name).is_some() {
            tpl.insert("builtin", name.as_str());
        } else {
            let Some(page_ref) = call.page(&name, true) else {
                return call.failed();
            };
            tpl.insert("page", page_ref.path.as_str());
        }
        request.insert("template", tpl);
    }

    let parsed = match parse_clip_request(&request) {
        Ok(p) => p,
        Err(problem) => return request_failure(call, &problem),
    };
    let preview = call.flag("preview");
    run_clip(call, &parsed, preview, None)
}

pub(crate) fn clip_host_command(call: &mut Call<'_>) -> CommandResult {
    // run.rs serves the host itself (it needs standard input and output for the frames).
    call.fail(
        EXIT_USAGE,
        "host_mode",
        &tr!(
            "brulion::cli",
            "clip host speaks native messaging: a browser starts it"
        ),
        Object::new(),
    )
}

// ---- native messaging host (`cliphost.cpp`) -------------------------------------------------------

fn write_frame(stdout: &mut dyn Write, message: &Object) {
    let mut frame = encode_frame(message, MAX_OUTGOING_BYTES);
    if frame.is_empty() {
        let mut fallback = Object::new();
        fallback.insert("type", "error");
        let id = message.value("id");
        if !id.is_undefined() {
            fallback.insert("id", id.clone());
        }
        fallback.insert("code", "answer_too_large");
        fallback.insert("message", "The answer is larger than a browser takes");
        frame = encode_frame(&fallback, MAX_OUTGOING_BYTES);
    }
    let _ = stdout.write_all(&frame);
    let _ = stdout.flush();
}

fn error_message(id: &Value, code: &str, message: &str, details: &Object) -> Object {
    let mut o = Object::new();
    o.insert("type", "error");
    if !id.is_undefined() {
        o.insert("id", id.clone());
    }
    o.insert("code", code);
    o.insert("message", message);
    if !details.is_empty() {
        o.insert("details", details.clone());
    }
    o
}

/// The notebooks a clip may go to: the app's current one and its recent ones (not the app's
/// documentation), and `BRULION_VAULT` / `--vault`: `[{path, name, current, exists}]`.
fn known_notebooks(context: &Context) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let fs = StdFs::new();
    let data = context.app_data_dir();
    let current = context.settings_value("vaults/current");
    let mut add = |raw: &str, is_current: bool| -> usize {
        let t = trimmed(raw);
        let path = clean_path(t);
        if t.is_empty() || !docs_notebook_language(&data, &path).is_empty() {
            return out.len();
        }
        let id = Vault::id_for_path(&fs, &path);
        if seen.contains(&id) {
            return out.len();
        }
        seen.push(id);
        let mut o = Object::new();
        o.insert("path", native_separators(&path));
        o.insert("name", folder_name(&path));
        o.insert("current", is_current);
        o.insert("exists", Path::new(&path).is_dir());
        out.push(Value::Object(o));
        out.len()
    };
    let env_vault = context.env("BRULION_VAULT").unwrap_or_default();
    let flag_empty = trimmed(&context.globals.vault).is_empty();
    let env_empty = trimmed(&env_vault).is_empty();
    if !flag_empty {
        add(&context.globals.vault, true);
    }
    if !env_empty {
        add(&env_vault, flag_empty);
    }
    add(&current, flag_empty && env_empty);
    for recent in context.recent_vaults() {
        if add(&recent, false) >= 50 {
            break;
        }
    }
    out
}

/// The program of the app (to start it for "Open in Brulion"): the AppImage, `brulion` next to
/// this program or on `PATH`; `""` when there is none.
fn app_program(ctx: &Context) -> String {
    if let Some(app_image) = ctx.env("APPIMAGE")
        && !app_image.is_empty()
    {
        return app_image;
    }
    let self_path = current_exe_path(ctx);
    let name = folder_name(&self_path);
    if name == "brulion" || name == "brulion.exe" {
        return self_path;
    }
    if let Some(dir) = Path::new(&self_path).parent().and_then(|p| p.to_str()) {
        let exe_name = if name.ends_with(".exe") {
            "brulion.exe"
        } else {
            "brulion"
        };
        let beside = format!("{dir}/{exe_name}");
        if is_executable(&beside) {
            return beside;
        }
    }
    let path_env = ctx.env("PATH").unwrap_or_default();
    let sep = if cfg!(windows) { ';' } else { ':' };
    let exe_name = if cfg!(windows) {
        "brulion.exe"
    } else {
        "brulion"
    };
    for dir in path_env.split(sep).filter(|d| !d.is_empty()) {
        let candidate = format!("{dir}/{exe_name}");
        if is_executable(&candidate) {
            return candidate;
        }
    }
    String::new()
}

/// Show `path` (a vault path) of the call's notebook in the app.
fn open_in_app(call: &mut Call<'_>, path: &str, line: i32) -> CommandResult {
    // Without brulion-ipc on the Rust side yet, treat the desktop app as not running and fall
    // straight through to launching the app binary next to brulion-cli (same as C++ when
    // app.open reports app_not_running).
    let program = app_program(call.ctx);
    if program.is_empty() {
        return call.fail(
            EXIT_UNAVAILABLE,
            "no_app",
            &tr!(
                "brulion::cli",
                "Brulion's app is not installed next to brulion-cli"
            ),
            Object::new(),
        );
    }
    let mut route = Object::new();
    route.insert("view", "page");
    route.insert("path", path);
    if line > 0 {
        route.insert("line", i64::from(line));
    }
    let mut arguments: Vec<String> = Vec::new();
    let current = call.ctx.settings_value("vaults/current");
    let fs = StdFs::new();
    if current.is_empty()
        || Vault::id_for_path(&fs, &current) != Vault::id_for_path(&fs, call.ctx.vault_root())
    {
        arguments.push("--vault".into());
        arguments.push(call.ctx.vault_root().to_owned());
    }
    arguments.push("--route".into());
    arguments.push(to_json(&Value::Object(route), JsonFormat::Compact));
    if call.dry_run() {
        let mut o = Object::new();
        o.insert("dryRun", true);
        o.insert("program", program.as_str());
        o.insert(
            "arguments",
            arguments
                .iter()
                .map(|a| Value::from(a.as_str()))
                .collect::<Vec<_>>(),
        );
        return call.ok(o, "");
    }
    let mut cmd = std::process::Command::new(&program);
    cmd.args(arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if cmd.spawn().is_err() {
        return call.fail(
            EXIT_UNAVAILABLE,
            "app_not_started",
            &tr!("brulion::cli", "Could not start %1", program),
            Object::new(),
        );
    }
    let mut o = Object::new();
    o.insert("opened", true);
    o.insert("via", "launch");
    o.insert("program", program.as_str());
    call.ok(o, "")
}

struct ClipHost<'a> {
    base: &'a Context,
    contexts: BTreeMap<String, Context>,
}

impl<'a> ClipHost<'a> {
    fn new(base: &'a Context) -> Self {
        Self {
            base,
            contexts: BTreeMap::new(),
        }
    }

    fn handle(&mut self, message: &Object, stdout: &mut dyn Write) {
        let id = message.value("id").clone();
        let kind = message.value("type").to_qstring();
        if kind == "hello" {
            let reply = self.hello(&id, message);
            write_frame(stdout, &reply);
            return;
        }
        if matches!(
            kind.as_str(),
            "folders" | "pages" | "headings" | "templates" | "preview" | "clip" | "open"
        ) {
            let reply = self.with_notebook(&kind, &id, message, stdout);
            write_frame(stdout, &reply);
            return;
        }
        let reply = error_message(
            &id,
            "unknown_type",
            &format!("Unknown request: {}", cut_text(&kind, 40)),
            &Object::new(),
        );
        write_frame(stdout, &reply);
    }

    fn context_for(&mut self, vault: &str, id: &Value) -> Result<&mut Context, Object> {
        let trimmed_vault = trimmed(vault);
        let key = if !trimmed_vault.is_empty() {
            let fs = StdFs::new();
            let cleaned = clean_path(trimmed_vault);
            let wanted = Vault::id_for_path(&fs, &cleaned);
            let known = known_notebooks(self.base)
                .iter()
                .any(|n| Vault::id_for_path(&fs, &n.get("path").to_qstring()) == wanted);
            if !known {
                return Err(error_message(
                    id,
                    "unknown_notebook",
                    &format!(
                        "{} is not one of the app's notebooks",
                        cut_text(trimmed_vault, 300)
                    ),
                    &Object::new(),
                ));
            }
            wanted
        } else {
            String::new()
        };

        let ctx = self.contexts.entry(key).or_insert_with(|| {
            let override_vault = (!trimmed_vault.is_empty()).then(|| clean_path(trimmed_vault));
            self.base.spawn_for_vault(override_vault.as_deref())
        });
        if let Err(e) = ctx.resolve_vault() {
            return Err(error_message(id, &e.code, &e.message, &e.details));
        }
        Ok(ctx)
    }

    fn notebook_json(call: &mut Call<'_>) -> Object {
        let root = call.ctx.vault_root().to_owned();
        let Some(nb) = call.nb() else {
            return Object::new();
        };
        let config = nb.vault().config();
        let mut o = Object::new();
        o.insert("path", native_separators(&root));
        o.insert("name", folder_name(&root));
        o.insert("newPagesFolder", config.new_pages_folder.as_str());
        o.insert("journalsFolder", config.journals_folder.as_str());
        o.insert("attachmentsFolder", config.attachments_folder.as_str());
        o.insert("templatesFolder", config.templates_folder.as_str());
        o
    }

    fn hello(&mut self, id: &Value, message: &Object) -> Object {
        let mut out = Object::new();
        out.insert("type", "hello");
        if !id.is_undefined() {
            out.insert("id", id.clone());
        }
        out.insert("version", env!("CARGO_PKG_VERSION"));
        out.insert("protocol", PROTOCOL);
        out.insert("notebooks", known_notebooks(self.base));

        let vault = message.value("vault").to_qstring();
        let ctx = match self.context_for(&vault, id) {
            Ok(c) => c,
            Err(err) => {
                out.insert("notebookError", err);
                return out;
            }
        };
        let cmd = find_command("clip.save").expect("clip.save is registered");
        let mut call = Call::new(ctx, cmd, Object::new());
        out.insert("notebook", Self::notebook_json(&mut call));
        out.insert("templates", clip_templates(&mut call));
        if let Some(nb) = call.nb() {
            let folders: Vec<Value> = folder_paths(nb.vault())
                .into_iter()
                .take(2000)
                .map(|f| Value::from(f.as_str()))
                .collect();
            out.insert("folders", folders);
        }
        out.insert("language", call.ctx.language());
        if let Some(err) = &call.error {
            out.insert(
                "notebookError",
                error_message(id, &err.code, &err.message, &Object::new()),
            );
        }
        out
    }

    fn with_notebook(
        &mut self,
        kind: &str,
        id: &Value,
        message: &Object,
        stdout: &mut dyn Write,
    ) -> Object {
        let vault = message.value("vault").to_qstring();
        let ctx = match self.context_for(&vault, id) {
            Ok(c) => c,
            Err(err) => return err,
        };
        let cmd = find_command("clip.save").expect("clip.save is registered");
        let mut call = Call::new(ctx, cmd, Object::new());
        if call.nb().is_none() {
            let (code, msg) = match &call.error {
                Some(e) => (e.code.as_str(), e.message.as_str()),
                None => ("no_vault", ""),
            };
            return error_message(id, code, msg, &Object::new());
        }
        let mut out = Object::new();
        out.insert("type", kind);
        if !id.is_undefined() {
            out.insert("id", id.clone());
        }
        match kind {
            "folders" => {
                if let Some(nb) = call.nb() {
                    let folders: Vec<Value> = folder_paths(nb.vault())
                        .into_iter()
                        .take(5000)
                        .map(|f| Value::from(f.as_str()))
                        .collect();
                    out.insert("folders", folders);
                }
                return out;
            }
            "templates" => {
                out.insert("templates", clip_templates(&mut call));
                return out;
            }
            "pages" => {
                if let Some(nb) = call.nb() {
                    return Self::pages(out, nb.vault(), message);
                }
                return out;
            }
            "headings" => return Self::headings(&mut call, out, id, message),
            "open" => {
                let raw_path = message.value("path").to_qstring();
                let Some(path) = call.vault_path(&raw_path) else {
                    let err = call.error.as_ref();
                    return error_message(
                        id,
                        err.map_or("invalid_path", |e| e.code.as_str()),
                        err.map_or("", |e| e.message.as_str()),
                        &Object::new(),
                    );
                };
                let r = open_in_app(&mut call, &path, message.value("line").to_int_or(0));
                if let Some(err) = r.error {
                    return error_message(id, &err.code, &err.message, &err.details);
                }
                out.insert("result", r.value);
                return out;
            }
            _ => {}
        }
        // preview, clip
        let Some(clip_obj) = message.value("clip").as_object() else {
            return error_message(id, "bad_request", "clip is not an object", &Object::new());
        };
        let request = match parse_clip_request(clip_obj) {
            Ok(req) => req,
            Err(problem) => {
                let mut details = Object::new();
                details.insert("field", problem.field.as_str());
                return error_message(id, &problem.code, &problem.message, &details);
            }
        };
        let send_progress = kind == "clip" && message.value("progress").to_bool();
        let mut on_progress = |done: usize, total: usize| {
            let mut po = Object::new();
            po.insert("type", "progress");
            if !id.is_undefined() {
                po.insert("id", id.clone());
            }
            po.insert("done", int(done));
            po.insert("total", int(total));
            write_frame(stdout, &po);
        };
        let r = run_clip(
            &mut call,
            &request,
            kind == "preview",
            if send_progress {
                Some(&mut on_progress as ClipProgress<'_>)
            } else {
                None
            },
        );
        if let Some(err) = r.error {
            return error_message(id, &err.code, &err.message, &err.details);
        }
        out.insert("result", r.value);
        let mut warnings = call.warnings;
        for w in r.warnings {
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
        out.insert("warnings", warnings);
        out
    }

    fn pages(mut out: Object, v: &Vault, message: &Object) -> Object {
        let raw_query = cut_text(&message.value("query").to_qstring(), 200);
        let query = fold_key(trimmed(&raw_query));
        let limit =
            usize::try_from(message.value("limit").to_int_or(30).clamp(1, 200)).unwrap_or(30);
        let mut files = v.markdown_files();
        // Recently changed pages first: the page a reading list grows in.
        files.sort_by_key(|f| std::cmp::Reverse(f.mtime));
        let mut starts = Vec::new();
        let mut contains = Vec::new();
        for f in &files {
            if paths::is_conflict_copy(&f.path) {
                continue;
            }
            let title = paths::page_title(&f.path);
            let key = fold_key(title);
            let mut page = Object::new();
            page.insert("path", f.path.as_str());
            page.insert("title", title);
            if query.is_empty() || key.starts_with(&query) {
                starts.push(Value::Object(page));
            } else if key.contains(&query) || fold_key(&f.path).contains(&query) {
                contains.push(Value::Object(page));
            }
            if starts.len() >= limit {
                break;
            }
        }
        for p in contains {
            if starts.len() >= limit {
                break;
            }
            starts.push(p);
        }
        out.insert("pages", starts);
        out
    }

    fn headings(call: &mut Call<'_>, mut out: Object, id: &Value, message: &Object) -> Object {
        let raw_page = message.value("page").to_qstring();
        let Some(path) = call.vault_path(&raw_page) else {
            let err = call.error.as_ref();
            return error_message(
                id,
                err.map_or("invalid_path", |e| e.code.as_str()),
                err.map_or("", |e| e.message.as_str()),
                &Object::new(),
            );
        };
        let Some(nb) = call.nb() else {
            return error_message(id, "no_vault", "", &Object::new());
        };
        let current = nb.read(&path);
        if let Some(reason) = &current.read_error {
            let error = unreadable_error(&path, reason);
            return error_message(id, &error.code, &error.message, &error.details);
        }
        if !current.exists {
            return error_message(
                id,
                "page_not_found",
                &format!("No page {path}"),
                &Object::new(),
            );
        }
        let doc = BlockDocument::new(&current.text);
        let mut list = Vec::new();
        for i in 0..doc.count() {
            if list.len() >= 500 {
                break;
            }
            let e = doc.at(i);
            if e.heading_level > 0 && e.prefix.is_empty() {
                let first = e.body.split('\n').next().unwrap_or("");
                let text = trimmed(first.trim_start_matches('#'));
                let mut ho = Object::new();
                ho.insert("level", int(e.heading_level));
                ho.insert("text", text);
                list.push(Value::Object(ho));
            }
        }
        out.insert("headings", list);
        out.insert("page", path.as_str());
        out
    }
}

/// The native messaging host on `stdin` and `stdout` until the browser closes it.
pub(crate) fn serve_clip_host(
    context: &Context,
    stdin: &mut dyn BufRead,
    stdout: &mut dyn Write,
) -> i32 {
    let mut host = ClipHost::new(context);
    let mut decoder = FrameDecoder::default();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        while let Some(frame) = decoder.next_frame() {
            if frame.error == FrameError::TooLarge {
                let msg = error_message(
                    &Value::Null,
                    frame_error_code(frame.error),
                    &format!(
                        "A message of {} bytes is larger than the host reads ({})",
                        frame.length, MAX_INCOMING_BYTES
                    ),
                    &Object::new(),
                );
                write_frame(stdout, &msg);
                return EXIT_USAGE;
            }
            if frame.error != FrameError::None {
                let msg = error_message(
                    &Value::Null,
                    frame_error_code(frame.error),
                    "The message is no JSON object",
                    &Object::new(),
                );
                write_frame(stdout, &msg);
                continue;
            }
            host.handle(&frame.message, stdout);
        }
        match stdin.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => decoder.feed(&buffer[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    if decoder.finish() == FrameError::Truncated {
        let msg = error_message(
            &Value::Null,
            frame_error_code(FrameError::Truncated),
            "The input ended inside a message",
            &Object::new(),
        );
        write_frame(stdout, &msg);
        return EXIT_USAGE;
    }
    EXIT_OK
}

// ---- host manifest installation (`clipinstall.cpp`) -----------------------------------------------

fn current_exe_path(ctx: &Context) -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(from_native_separators))
        .unwrap_or_else(|| ctx.program.clone())
}

fn environment_of(ctx: &Context) -> Environment {
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let env_folder = |name: &str| from_native_separators(&ctx.env(name).unwrap_or_default());
    Environment {
        home: env_folder(home_var),
        xdg_config_home: env_folder("XDG_CONFIG_HOME"),
        local_app_data: env_folder("LOCALAPPDATA"),
        app_data: env_folder("APPDATA"),
        program_data: env_folder("ProgramData"),
        system_root: String::new(),
    }
}

fn chosen_browsers(call: &mut Call<'_>) -> Option<Vec<Browser>> {
    let raw_all = call.str("browser");
    let t = trimmed(&raw_all);
    if !call.has("browser") || t.is_empty() || raw_all == "all" {
        return Some(all_browsers().to_vec());
    }
    let mut out = Vec::new();
    for raw in raw_all.split(',').filter(|s| !s.is_empty()) {
        let part = trimmed(raw);
        let Some(b) = parse_browser(part) else {
            let known: Vec<Value> = all_browsers()
                .iter()
                .map(|&k| Value::from(browser_id(k)))
                .collect();
            let mut details = Object::new();
            details.insert("browsers", known);
            call.set_error(
                EXIT_USAGE,
                "unknown_browser",
                &tr!("brulion::cli", "Unknown browser: %1", part),
                details,
            );
            return None;
        };
        if !out.contains(&b) {
            out.push(b);
        }
    }
    Some(out)
}

fn host_program(call: &Call<'_>) -> String {
    let given = trimmed(&call.str("program")).to_owned();
    if call.has("program") && !given.is_empty() {
        return clean_path(&call.ctx.absolute_file_path(&given));
    }
    let exe = current_exe_path(call.ctx);
    let app_image = call.ctx.env("APPIMAGE").unwrap_or_default();
    let path = call.ctx.env("PATH").unwrap_or_default();
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = from_native_separators(&call.ctx.env(home_var).unwrap_or_default());
    default_host_program_in(&exe, &app_image, &path, &home)
}

fn setup_of(call: &Call<'_>) -> HostSetup {
    let extra: Vec<String> = call
        .str("extensionId")
        .split(',')
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    HostSetup {
        os: current_os(),
        scope: if call.flag("system") {
            Scope::System
        } else {
            Scope::User
        },
        env: environment_of(call.ctx),
        program: host_program(call),
        extra_chrome_ids: extra,
        dry_run: call.dry_run(),
    }
}

fn entry_json(l: &HostLocation) -> Object {
    let mut o = Object::new();
    o.insert("browser", browser_id(l.browser));
    o.insert("name", browser_name(l.browser));
    o.insert("manifest", native_separators(&l.manifest_path));
    if !l.registry_key.is_empty() {
        o.insert("registry", l.registry_key.as_str());
    }
    o
}

pub(crate) fn clip_install(call: &mut Call<'_>) -> CommandResult {
    let Some(browsers) = chosen_browsers(call) else {
        return call.failed();
    };
    let setup = setup_of(call);
    if setup.scope == Scope::System && setup.os == Os::Linux && is_nix_os() {
        return call.fail(
            EXIT_REFUSED,
            "nixos_module",
            &tr!(
                "brulion::cli",
                "On NixOS the system's browsers find the host through the module: programs.brulion (docs/NIXOS.md); for yourself run clip install without --system"
            ),
            Object::new(),
        );
    }
    if !is_executable(&setup.program) {
        let mut details = Object::new();
        details.insert("program", setup.program.as_str());
        call.warn(
            "program_missing",
            &tr!(
                "brulion::cli",
                "%1 is not a program that can be run",
                setup.program
            ),
            details,
        );
    }
    if setup.program.starts_with("/nix/store/") {
        call.warn(
            "store_path",
            &tr!(
                "brulion::cli",
                "The manifests name a program in the Nix store, which an upgrade replaces: run clip install again after one, or install Brulion with the NixOS module"
            ),
            Object::new(),
        );
    }
    let explicit_browsers = call.has("browser") && call.str("browser") != "all";
    let all_flag = call.flag("all");
    let extra_refs: Vec<&str> = setup.extra_chrome_ids.iter().map(String::as_str).collect();
    let mut registry = NoRegistry;
    let mut installed = Vec::new();
    let mut skipped = Vec::new();
    let mut failed = Vec::new();
    for b in browsers {
        let before = host_state(
            b,
            setup.os,
            setup.scope,
            &setup.env,
            &setup.program,
            &registry,
        );
        let mut entry = entry_json(&before.location);
        if setup.scope == Scope::User && !explicit_browsers && !all_flag && !before.browser_found {
            entry.insert("reason", "not_found");
            skipped.push(Value::Object(entry));
            continue;
        }
        let native_prog = native_separators(&setup.program);
        entry.insert("program", native_prog.as_str());
        if setup.dry_run {
            entry.insert("dryRun", true);
            entry.insert(
                "content",
                host_manifest(family_of(b), &native_prog, &extra_refs),
            );
            installed.push(Value::Object(entry));
            continue;
        }
        let after = install_host(b, &setup, &mut registry);
        if !after.error.is_empty() {
            entry.insert("error", after.error.as_str());
            failed.push(Value::Object(entry));
            continue;
        }
        installed.push(Value::Object(entry));
    }
    let first_error = failed
        .first()
        .map(|v| v.get("error").to_qstring())
        .unwrap_or_default();
    let any_failed = !failed.is_empty();
    let none_installed = installed.is_empty();
    let mut text = String::new();
    for e in &installed {
        text.push_str(&format!(
            "{}: {}\n",
            e.get("name").to_qstring(),
            e.get("manifest").to_qstring()
        ));
    }
    let mut out = Object::new();
    out.insert("installed", installed);
    out.insert("skipped", skipped);
    out.insert("failed", failed);
    out.insert("program", native_separators(&setup.program));
    out.insert("os", os_id(setup.os));
    out.insert(
        "scope",
        if setup.scope == Scope::System {
            "system"
        } else {
            "user"
        },
    );
    if any_failed && none_installed {
        return call.fail(
            EXIT_UNAVAILABLE,
            "install_failed",
            &tr!(
                "brulion::cli",
                "No browser could be connected: %1",
                first_error
            ),
            out,
        );
    }
    if none_installed {
        call.warn(
            "no_browser",
            &tr!(
                "brulion::cli",
                "No browser found for this user: name one with --browser, or use --all"
            ),
            Object::new(),
        );
    }
    call.ok(out, &text)
}

pub(crate) fn clip_uninstall(call: &mut Call<'_>) -> CommandResult {
    let Some(browsers) = chosen_browsers(call) else {
        return call.failed();
    };
    let setup = setup_of(call);
    let keep: Vec<Browser> = all_browsers()
        .into_iter()
        .filter(|b| !browsers.contains(b))
        .collect();
    let mut registry = NoRegistry;
    let mut removed = Vec::new();
    let mut absent = Vec::new();
    let mut failed = Vec::new();
    for b in browsers {
        let before = host_state(
            b,
            setup.os,
            setup.scope,
            &setup.env,
            &setup.program,
            &registry,
        );
        let mut entry = entry_json(&before.location);
        if !before.installed && !Path::new(&before.location.manifest_path).exists() {
            absent.push(Value::Object(entry));
            continue;
        }
        let after = uninstall_host(b, &setup, &keep, &mut registry);
        if !after.error.is_empty() {
            entry.insert("error", after.error.as_str());
            failed.push(Value::Object(entry));
            continue;
        }
        if setup.dry_run {
            entry.insert("dryRun", true);
        }
        if after.installed && !setup.dry_run {
            absent.push(Value::Object(entry));
        } else {
            removed.push(Value::Object(entry));
        }
    }
    let first_error = failed
        .first()
        .map(|v| v.get("error").to_qstring())
        .unwrap_or_default();
    let any_failed = !failed.is_empty();
    let none_removed = removed.is_empty();
    let mut out = Object::new();
    out.insert("removed", removed);
    out.insert("absent", absent);
    out.insert("failed", failed);
    if any_failed && none_removed {
        return call.fail(EXIT_UNAVAILABLE, "uninstall_failed", &first_error, out);
    }
    call.ok(out, "")
}

pub(crate) fn clip_status(call: &mut Call<'_>) -> CommandResult {
    let Some(browsers) = chosen_browsers(call) else {
        return call.failed();
    };
    let setup = setup_of(call);
    let self_program = current_exe_path(call.ctx);
    let registry = NoRegistry;
    let mut list = Vec::new();
    let mut text = String::new();
    for b in browsers {
        let s = host_state(
            b,
            setup.os,
            setup.scope,
            &setup.env,
            &self_program,
            &registry,
        );
        let mut entry = entry_json(&s.location);
        entry.insert("browserFound", s.browser_found);
        entry.insert("installed", s.installed);
        let state = if s.installed {
            entry.insert("program", s.program.as_str());
            entry.insert("programExists", s.program_exists);
            entry.insert("thisProgram", s.this_program);
            entry.insert("extensionAllowed", s.extension_allowed);
            if s.program_exists {
                tr!("brulion::cli", "connected: %1", s.program)
            } else {
                tr!("brulion::cli", "broken: %1 is missing", s.program)
            }
        } else {
            tr!("brulion::cli", "not connected")
        };
        list.push(Value::Object(entry));
        text.push_str(&format!("{}: {state}\n", browser_name(b)));
    }
    let mut out = Object::new();
    out.insert("browsers", list);
    out.insert("host", host_name());
    out.insert("chromeExtension", chrome_extension_id());
    out.insert("firefoxExtension", firefox_extension_id());
    call.ok(out, &text)
}

pub(crate) fn clip_manifest(call: &mut Call<'_>) -> CommandResult {
    let browser_arg = call.str("browser");
    let Some(browser) = parse_browser(&browser_arg) else {
        return call.fail(
            EXIT_USAGE,
            "unknown_browser",
            &tr!("brulion::cli", "Unknown browser: %1", browser_arg),
            Object::new(),
        );
    };
    let extra_owned: Vec<String> = call
        .str("extensionId")
        .split(',')
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    let extra: Vec<&str> = extra_owned.iter().map(String::as_str).collect();
    let manifest = host_manifest(
        family_of(browser),
        &native_separators(&host_program(call)),
        &extra,
    );
    let text = to_json(&Value::Object(manifest.clone()), JsonFormat::Indented);
    let mut r = call.ok(manifest, &text);
    r.raw = true;
    r
}
