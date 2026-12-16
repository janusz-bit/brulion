//! Todoist's API v1 (`TodoistDownload`) with a personal API token (Todoist: Settings →
//! Integrations → Developer):
//!
//! 1. the Sync API: `POST https://api.todoist.com/api/v1/sync` with `sync_token=*` and the
//!    resource types projects, items, sections, labels, notes, project_notes, reminders and user
//!    (only the account's `joined_at` is read; the rest of it is dropped);
//! 2. the archived projects: `GET /api/v1/projects/archived` (cursor pages of 200), so that the
//!    completed tasks of an archived project have a page to go to;
//! 3. the completed tasks: `GET /api/v1/tasks/completed/by_completion_date` (cursor pages of
//!    200), which answers for at most 3 months at a time: windows of 12 weeks, newest first, back
//!    to the day the account joined Todoist (2007 when that is unknown). Each becomes an item of
//!    `items` with `checked: true` and its `completed_at` (the importer writes `- [x] … ✅ date`);
//!    a task already among the active ones (a recurring task's completion) is not added twice;
//! 4. the comments of completed tasks, which the Sync API's `notes` leave out:
//!    `GET /api/v1/comments?task_id=…` (cursor pages of 200) for each completed task whose
//!    `note_count` is above 0 and that has no comment among the Sync API's `notes` yet. Each
//!    comment joins `notes` with its task's id as `item_id` (one already there by its id is not
//!    added twice; a deleted one is left out), so the importer writes it under the task;
//! 5. the files of comments.
//!
//! Steps 2 to 4 are not needed for the active tasks: when one fails, the import goes on with a
//! warning (what was downloaded before the failure is kept). The completed tasks and their
//! comments stay within the download's [`crate::FileBudget`]: once `todoist.json` would outgrow
//! it, the older tasks, or the comments not downloaded yet, are left out (a warning).
//!
//! Every listing (the archived projects, each window of the completed tasks, each task's
//! comments) has a page budget of its own, so that a server that keeps sending cursors ends one
//! listing without cutting the next; a listing cut while it goes on warns like the budget does.
//!
//! The files: `todoist.json` (the answers, marked `{"brulion": "todoist-export"}`) and
//! `_attachments/<hash>/<name>`.
//!
//! Only api.todoist.com and other *.todoist.com hosts are asked, with the token; a file stored
//! elsewhere stays linked.

use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use brulion_qt::date_time_from_iso;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::{ParsingMode, Url, UrlQuery};
use brulion_tr::tr;

use crate::apiclient::{ApiRequest, CloudHost, HostFn, NowMs, is_https_domain};
use crate::download::{Core, Download, attachment_input_path, object_of, segment};

const API_URL: &str = "https://api.todoist.com/api/v1/sync";
const ARCHIVED_URL: &str = "https://api.todoist.com/api/v1/projects/archived";
const COMPLETED_URL: &str = "https://api.todoist.com/api/v1/tasks/completed/by_completion_date";
const COMMENTS_URL: &str = "https://api.todoist.com/api/v1/comments";
/// Items per page of the archived projects and the completed tasks (the API's largest).
const PAGE_LIMIT: usize = 200;
/// One request of the completed tasks spans at most 3 months: 12 weeks.
const WINDOW_MS: i64 = 84 * 86_400_000;
/// 2007-01-01T00:00:00Z: no Todoist account is older (the floor when `joined_at` is unknown).
const EARLIEST_MS: i64 = 1_167_609_600_000;
/// Pages of one listing at most — the archived projects, one window of the completed tasks
/// (a server that keeps sending cursors ends here, with a warning).
const MAX_PAGES: usize = 10_000;
/// Pages of one task's comments at most (20 000 comments).
const MAX_COMMENT_PAGES: usize = 100;
/// What `"notes":[]` and its comma add to `todoist.json` when the Sync API sent no `notes`.
const NOTES_KEY_BYTES: i64 = 11;

/// `(url, file name)` of a file to download.
type FileJob = (String, String);

pub struct TodoistDownload {
    download: Download,
    core: Rc<Core>,
    now_ms: NowMs,
    /// `(MAX_PAGES, MAX_COMMENT_PAGES)` unless a test lowers them.
    max_pages: Cell<(usize, usize)>,
}

impl std::fmt::Debug for TodoistDownload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TodoistDownload")
    }
}

impl std::ops::Deref for TodoistDownload {
    type Target = Download;

    fn deref(&self) -> &Download {
        &self.download
    }
}

/// What the run has gathered for `todoist.json`.
struct Export {
    /// The Sync API's answer without its `items` and `projects`.
    rest: Object,
    items: Vec<Value>,
    projects: Vec<Value>,
    item_ids: HashSet<String>,
    project_ids: HashSet<String>,
    /// The size of `todoist.json` so far (compact), for the budget.
    bytes: i64,
    /// `(since, until)` in ms, newest first.
    windows: Vec<(i64, i64)>,
    completed: usize,
    /// Pages of one listing at most ([`MAX_PAGES`] unless a test lowers it).
    max_pages: usize,
    /// Pages of one task's comments at most ([`MAX_COMMENT_PAGES`] unless a test lowers it).
    max_comment_pages: usize,
    /// The ids of the comments in `notes` (the Sync API's and those downloaded since).
    note_ids: HashSet<String>,
    /// The tasks the Sync API's `notes` already have comments of.
    noted_tasks: HashSet<String>,
    /// Whether the Sync API's answer has a `notes` array.
    has_notes: bool,
    /// The completed tasks whose comments to download, in the order they were added.
    comment_tasks: Vec<String>,
    /// The comments of completed tasks downloaded so far (they join `notes`).
    comments: Vec<Value>,
}

type Run = Rc<RefCell<Export>>;
/// What a page of a listing comes to: its object, or `None` when it failed.
type PageFn = Box<dyn FnOnce(&Rc<Core>, Option<Object>)>;

impl TodoistDownload {
    pub fn new(host: CloudHost) -> TodoistDownload {
        let now_ms = host.now_ms.clone();
        let core = Core::new(host, "Todoist");
        let todoist: HostFn = Rc::new(|url| is_https_domain(url, "todoist.com"));
        core.client.set_hosts(todoist.clone(), todoist);
        TodoistDownload {
            download: Download::new(core.clone()),
            core,
            now_ms,
            max_pages: Cell::new((MAX_PAGES, MAX_COMMENT_PAGES)),
        }
    }

    /// Lowers the page guards of the next [`start`](Self::start): `listing` pages of the
    /// archived projects and of each window of the completed tasks, `comments` pages of each
    /// task's comments (at least 1 each). For tests, which cannot page 10 000 times.
    #[doc(hidden)]
    pub fn set_max_pages(&self, listing: usize, comments: usize) {
        self.max_pages.set((listing.max(1), comments.max(1)));
    }

    pub fn start(&self, api_token: &str) {
        let core = &self.core;
        let token = api_token.trim();
        core.begin(token);
        if token.is_empty() {
            core.fail(
                "unauthorized",
                &tr!("CloudMessages", "Enter the Todoist API token first."),
            );
            return;
        }
        core.emit_progress(0, 1, "Todoist");
        let mut form = UrlQuery::new();
        form.add_query_item("sync_token", "*");
        form.add_query_item(
            "resource_types",
            "[\"projects\",\"items\",\"sections\",\"labels\",\"notes\",\"project_notes\",\"reminders\",\"user\"]",
        );
        let request = ApiRequest {
            method: "POST".to_owned(),
            url: Url::new(API_URL),
            headers: vec![
                (
                    "Content-Type".to_owned(),
                    "application/x-www-form-urlencoded".to_owned(),
                ),
                ("Accept".to_owned(), "application/json".to_owned()),
            ],
            body: form.query().into_bytes(),
        };
        let generation = core.generation();
        let weak = Rc::downgrade(core);
        let now_ms = (self.now_ms)();
        let (max_pages, max_comment_pages) = self.max_pages.get();
        core.client.send(
            request,
            Box::new(move |response| {
                let Some(core) = weak.upgrade() else {
                    return;
                };
                if !core.current(generation) {
                    return;
                }
                if !(200..300).contains(&response.status) {
                    core.fail_with(&response);
                    return;
                }
                let mut o: Object = match parse(&response.body) {
                    Ok(Value::Object(o)) if o.value("items").is_array() => o,
                    _ => {
                        core.fail(
                            "server",
                            &tr!(
                                "CloudMessages",
                                "%1 sent an answer Brulion does not understand.",
                                core.service()
                            ),
                        );
                        return;
                    }
                };
                let joined = o.value("user").get("joined_at").to_qstring();
                o.insert("brulion", "todoist-export");
                o.remove("user"); // the account's details are not needed
                o.remove("sync_token");
                let bytes = json_size(&Value::Object(o.clone()));
                let items = take_array(&mut o, "items");
                let projects = take_array(&mut o, "projects");
                let notes = o.value("notes").as_array().cloned().unwrap_or_default();
                let has_notes = o.value("notes").is_array();
                let run = Rc::new(RefCell::new(Export {
                    item_ids: items.iter().map(id_key).collect(),
                    project_ids: projects.iter().map(id_key).collect(),
                    rest: o,
                    items,
                    projects,
                    bytes,
                    windows: completed_windows(now_ms, &joined),
                    completed: 0,
                    max_pages,
                    max_comment_pages,
                    note_ids: notes
                        .iter()
                        .map(id_key)
                        .filter(|id| !id.is_empty())
                        .collect(),
                    noted_tasks: notes.iter().map(|n| id_text(n.get("item_id"))).collect(),
                    has_notes,
                    comment_tasks: Vec::new(),
                    comments: Vec::new(),
                }));
                fetch_archived(&core, run, String::new(), 0);
            }),
        );
    }
}

/// The windows of the completed tasks, newest first: back from now to the account's
/// `joined_at` (2007 when it is unknown), 12 weeks each.
fn completed_windows(now_ms: i64, joined_at: &str) -> Vec<(i64, i64)> {
    // `until` is exclusive: the next whole second keeps a task completed just now.
    let mut until = (now_ms.div_euclid(1000) + 1) * 1000;
    let joined = date_time_from_iso(joined_at.trim()).map(|d| d.utc_ms(0).div_euclid(1000) * 1000);
    let mut floor = joined.unwrap_or(EARLIEST_MS).max(EARLIEST_MS);
    if floor >= until {
        // A join date in the future (a wrong clock): the last 12 weeks.
        floor = until - WINDOW_MS;
    }
    let mut windows = Vec::new();
    while until > floor {
        let since = (until - WINDOW_MS).max(floor);
        windows.push((since, until));
        until = since;
    }
    windows
}

/// "2026-10-21T07:27:31Z" of milliseconds since the epoch (UTC, whole seconds).
fn iso_utc(ms: i64) -> String {
    let seconds = ms.div_euclid(1000);
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Hinnant's `civil_from_days`.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

fn take_array(o: &mut Object, key: &str) -> Vec<Value> {
    match o.remove(key) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    }
}

/// A task's or project's id as text (v1 ids are strings; older ones numbers).
fn id_key(v: &Value) -> String {
    id_text(v.get("id"))
}

/// An id as text.
fn id_text(v: &Value) -> String {
    match v {
        Value::Integer(n) => n.to_string(),
        Value::Double(d) => (*d as i64).to_string(),
        other => other.to_qstring(),
    }
}

/// The bytes a value adds to `todoist.json` (and its comma).
fn json_size(v: &Value) -> i64 {
    to_json(v, JsonFormat::Compact).len() as i64 + 1
}

/// GET one page of a listing; `done` gets its object, or `None` for any failure (an error
/// status, a dropped connection, an answer that is no JSON object): the caller goes on.
fn get_page(core: &Rc<Core>, url: Url, done: PageFn) {
    let request = ApiRequest::get(url).with_header("Accept", "application/json");
    let generation = core.generation();
    let weak = Rc::downgrade(core);
    core.client.send(
        request,
        Box::new(move |response| {
            let Some(core) = weak.upgrade() else {
                return;
            };
            if !core.current(generation) {
                return;
            }
            let page = if (200..300).contains(&response.status) {
                match parse(&response.body) {
                    Ok(Value::Object(o)) => Some(o),
                    _ => None,
                }
            } else {
                None
            };
            done(&core, page);
        }),
    );
}

/// The warning about the archived projects left out (a failed or a cut listing).
fn archived_left_out() -> String {
    tr!(
        "CloudMessages",
        "Todoist's archived projects could not be downloaded: their completed tasks were left out."
    )
}

/// The warning about the older completed tasks left out (over the budget, or a cut window).
fn older_completed_left_out() -> String {
    tr!(
        "CloudMessages",
        "Todoist's older completed tasks were left out: together they are too large to import at once."
    )
}

/// The warning about comments of completed tasks left out (over the budget, or a cut listing).
fn comments_left_out() -> String {
    tr!(
        "CloudMessages",
        "Some of Todoist's comments of completed tasks were left out: together they are too large to import at once."
    )
}

/// The next page's cursor of a listing, "" when the listing is over: no cursor, the same one
/// again, or `max` pages of this listing (`pages`, this one included) — a listing cut there
/// while it goes on warns with `cut`. Each listing counts its own pages: one that never ends
/// cuts only itself.
fn next_cursor(
    core: &Core,
    page: &Object,
    cursor: &str,
    pages: usize,
    max: usize,
    cut: fn() -> String,
) -> String {
    let next = page.value("next_cursor").to_qstring();
    if next.is_empty() || next == cursor {
        String::new()
    } else if pages >= max {
        core.warn(cut());
        String::new()
    } else {
        next
    }
}

/// The archived projects, page after page (`pages` of them so far), then the completed tasks.
fn fetch_archived(core: &Rc<Core>, run: Run, cursor: String, pages: usize) {
    let mut address = format!("{ARCHIVED_URL}?limit={PAGE_LIMIT}");
    if !cursor.is_empty() {
        address.push_str("&cursor=");
        address.push_str(&segment(&cursor));
    }
    get_page(
        core,
        Url::new(&address),
        Box::new(move |core, page| {
            let Some(page) = page.filter(|p| p.value("results").is_array()) else {
                core.warn(archived_left_out());
                fetch_completed(core, run, 0, String::new(), 0);
                return;
            };
            {
                let mut r = run.borrow_mut();
                for v in page.value("results").as_array().into_iter().flatten() {
                    let id = id_key(v);
                    if !v.is_object() || id.is_empty() || r.project_ids.contains(&id) {
                        continue;
                    }
                    r.bytes += json_size(v);
                    r.project_ids.insert(id);
                    r.projects.push(v.clone());
                }
            }
            let pages = pages + 1;
            let max = run.borrow().max_pages;
            let more = next_cursor(core, &page, &cursor, pages, max, archived_left_out);
            if more.is_empty() {
                fetch_completed(core, run, 0, String::new(), 0);
            } else {
                fetch_archived(core, run, more, pages);
            }
        }),
    );
}

/// The completed tasks of window `window`, page after page (`pages` of this window so far), then
/// the next window; after the last, `todoist.json` and the files.
fn fetch_completed(core: &Rc<Core>, run: Run, window: usize, cursor: String, pages: usize) {
    let current = {
        let r = run.borrow();
        r.windows
            .get(window)
            .map(|&(since, until)| (since, until, r.windows.len()))
    };
    let Some((since, until, total)) = current else {
        fetch_comments(core, run, 0, String::new(), 0);
        return;
    };
    if cursor.is_empty() {
        core.emit_progress(
            window,
            total,
            &tr!("CloudMessages", "Todoist's completed tasks"),
        );
    }
    let mut address = format!(
        "{COMPLETED_URL}?since={}&until={}&limit={PAGE_LIMIT}",
        iso_utc(since),
        iso_utc(until)
    );
    if !cursor.is_empty() {
        address.push_str("&cursor=");
        address.push_str(&segment(&cursor));
    }
    get_page(
        core,
        Url::new(&address),
        Box::new(move |core, page| {
            let Some(page) = page.filter(|p| p.value("items").is_array()) else {
                let none_yet = run.borrow().completed == 0;
                core.warn(if none_yet {
                    tr!(
                        "CloudMessages",
                        "Todoist's completed tasks could not be downloaded: only the active tasks were imported."
                    )
                } else {
                    tr!(
                        "CloudMessages",
                        "Todoist's older completed tasks could not be downloaded: only the newer ones were imported."
                    )
                });
                fetch_comments(core, run, 0, String::new(), 0);
                return;
            };
            let mut over_budget = false;
            {
                let mut r = run.borrow_mut();
                for v in page.value("items").as_array().into_iter().flatten() {
                    let id = id_key(v);
                    let Value::Object(item) = v else {
                        continue;
                    };
                    if id.is_empty() || r.item_ids.contains(&id) {
                        continue;
                    }
                    let mut item = item.clone();
                    item.insert("checked", true);
                    let item = Value::Object(item);
                    let size = json_size(&item);
                    if !core.fits_quietly(r.bytes + size) {
                        over_budget = true;
                        break;
                    }
                    r.bytes += size;
                    if item.get("note_count").to_integer_or(0) > 0 && !r.noted_tasks.contains(&id) {
                        r.comment_tasks.push(id.clone());
                    }
                    r.item_ids.insert(id);
                    r.items.push(item);
                    r.completed += 1;
                }
            }
            if over_budget {
                core.warn(older_completed_left_out());
                fetch_comments(core, run, 0, String::new(), 0);
                return;
            }
            let pages = pages + 1;
            let max = run.borrow().max_pages;
            let more = next_cursor(core, &page, &cursor, pages, max, older_completed_left_out);
            if more.is_empty() {
                fetch_completed(core, run, window + 1, String::new(), 0);
            } else {
                fetch_completed(core, run, window, more, pages);
            }
        }),
    );
}

/// The comments of completed task `task` (an index of `comment_tasks`), page after page, then
/// the next task's; after the last, `todoist.json` and the files. `pages`: the pages of this
/// task's comments so far.
fn fetch_comments(core: &Rc<Core>, run: Run, task: usize, cursor: String, pages: usize) {
    let current = {
        let r = run.borrow();
        r.comment_tasks
            .get(task)
            .map(|id| (id.clone(), r.comment_tasks.len()))
    };
    let Some((task_id, total)) = current else {
        finish_export(core, &run);
        return;
    };
    if cursor.is_empty() {
        core.emit_progress(
            task,
            total,
            &tr!("CloudMessages", "Todoist's comments of completed tasks"),
        );
    }
    let mut address = format!(
        "{COMMENTS_URL}?task_id={}&limit={PAGE_LIMIT}",
        segment(&task_id)
    );
    if !cursor.is_empty() {
        address.push_str("&cursor=");
        address.push_str(&segment(&cursor));
    }
    get_page(
        core,
        Url::new(&address),
        Box::new(move |core, page| {
            let Some(page) = page.filter(|p| p.value("results").is_array()) else {
                core.warn(tr!(
                    "CloudMessages",
                    "Some of Todoist's comments of completed tasks could not be downloaded: the ones downloaded before were kept."
                ));
                finish_export(core, &run);
                return;
            };
            let mut over_budget = false;
            {
                let mut r = run.borrow_mut();
                for v in page.value("results").as_array().into_iter().flatten() {
                    let Value::Object(comment) = v else {
                        continue;
                    };
                    let id = id_key(v);
                    if comment.value("is_deleted").to_bool()
                        || (!id.is_empty() && r.note_ids.contains(&id))
                    {
                        continue;
                    }
                    let mut comment = comment.clone();
                    // The task it was asked for (v1 may name it differently, or leave it out).
                    comment.insert("item_id", task_id.clone());
                    let comment = Value::Object(comment);
                    let mut size = json_size(&comment);
                    if !r.has_notes && r.comments.is_empty() {
                        size += NOTES_KEY_BYTES;
                    }
                    if !core.fits_quietly(r.bytes + size) {
                        over_budget = true;
                        break;
                    }
                    r.bytes += size;
                    if !id.is_empty() {
                        r.note_ids.insert(id);
                    }
                    r.comments.push(comment);
                }
            }
            if over_budget {
                core.warn(comments_left_out());
                finish_export(core, &run);
                return;
            }
            let pages = pages + 1;
            let max = run.borrow().max_comment_pages;
            let next = next_cursor(core, &page, &cursor, pages, max, comments_left_out);
            if next.is_empty() {
                fetch_comments(core, run, task + 1, String::new(), 0);
            } else {
                fetch_comments(core, run, task, next, pages);
            }
        }),
    );
}

/// `todoist.json`, then the files of comments.
fn finish_export(core: &Rc<Core>, run: &Run) {
    let o = {
        let mut r = run.borrow_mut();
        let mut o = std::mem::take(&mut r.rest);
        o.insert("projects", Value::Array(std::mem::take(&mut r.projects)));
        o.insert("items", Value::Array(std::mem::take(&mut r.items)));
        let comments = std::mem::take(&mut r.comments);
        if !comments.is_empty() {
            let mut notes = take_array(&mut o, "notes");
            notes.extend(comments);
            o.insert("notes", Value::Array(notes));
        }
        o
    };
    core.add_file(
        "todoist.json",
        to_json(&Value::Object(o.clone()), JsonFormat::Compact).as_bytes(),
    );
    let mut queue: VecDeque<FileJob> = VecDeque::new();
    for kind in ["notes", "project_notes"] {
        let notes = o.value(kind).as_array().cloned().unwrap_or_default();
        for v in &notes {
            let file = object_of(object_of(v).value("file_attachment"));
            let url = file.value("file_url").to_qstring().trim().to_owned();
            if !url.is_empty() {
                queue.push_back((url, file.value("file_name").to_qstring()));
            }
        }
    }
    fetch_files(core, Rc::new(RefCell::new(queue)));
}

/// The files of comments, one after the other, then the end.
fn fetch_files(core: &Rc<Core>, queue: Rc<RefCell<VecDeque<FileJob>>>) {
    loop {
        let next = queue.borrow_mut().pop_front();
        let Some((url, name)) = next else {
            core.finish();
            return;
        };
        let target = Url::parse(&url, ParsingMode::Tolerant);
        if !core.client.allowed(&target) {
            core.warn(tr!(
                "CloudMessages",
                "Files stored outside Todoist were linked, not downloaded."
            ));
            continue;
        }
        let generation = core.generation();
        let weak = Rc::downgrade(core);
        core.client.send(
            ApiRequest::get(target),
            Box::new(move |response| {
                let Some(core) = weak.upgrade() else {
                    return;
                };
                if !core.current(generation) {
                    return;
                }
                let ok = (200..300).contains(&response.status);
                if ok && core.fits(response.body.len() as i64) {
                    core.add_file(&attachment_input_path(&url, &name), &response.body);
                } else if !ok {
                    core.warn(tr!(
                        "CloudMessages",
                        "Some files of comments could not be downloaded."
                    ));
                }
                fetch_files(&core, queue);
            }),
        );
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_utc_writes_whole_seconds_in_utc() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_792_567_651_000), "2026-10-21T07:27:31Z");
        assert_eq!(iso_utc(EARLIEST_MS), "2007-01-01T00:00:00Z");
        assert_eq!(iso_utc(951_782_400_000), "2000-02-29T00:00:00Z");
        assert_eq!(iso_utc(-1000), "1969-12-31T23:59:59Z");
    }

    #[test]
    fn windows_reach_back_to_the_join_date_in_twelve_weeks() {
        let now = 1_792_567_650_250; // 2026-10-21T07:27:30.250Z
        let w = completed_windows(now, "2026-06-01T10:00:00.000000Z");
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].1, 1_792_567_651_000);
        assert_eq!(w[0].1 - w[0].0, WINDOW_MS);
        assert_eq!(w[1].1, w[0].0);
        assert_eq!(iso_utc(w[1].0), "2026-06-01T10:00:00Z");
        for (since, until) in &w {
            assert!(until - since <= WINDOW_MS && since < until);
        }
        // Unknown or nonsense join dates: back to 2007; one in the future: one window.
        let all = completed_windows(now, "");
        assert_eq!(all.last().map(|w| w.0), Some(EARLIEST_MS));
        assert_eq!(all.len(), 87);
        assert_eq!(completed_windows(now, "zła data ąę").len(), 87);
        assert_eq!(completed_windows(now, "1999-01-01T00:00:00Z").len(), 87);
        assert_eq!(
            completed_windows(now, "2030-01-01T00:00:00Z"),
            [(1_792_567_651_000 - WINDOW_MS, 1_792_567_651_000)]
        );
        // Joined less than 12 weeks ago: one window from the join date.
        let recent = completed_windows(now, "2026-09-01T00:00:00+02:00");
        assert_eq!(recent.len(), 1);
        assert_eq!(iso_utc(recent[0].0), "2026-08-31T22:00:00Z");
    }
}
