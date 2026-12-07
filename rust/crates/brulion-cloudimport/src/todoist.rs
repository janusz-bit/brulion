//! Todoist's Sync API (`TodoistDownload`): `POST https://api.todoist.com/api/v1/sync` with
//! `sync_token=*` and the resource types projects, items, sections, labels, notes, project_notes
//! and reminders, with a personal API token (Todoist: Settings → Integrations → Developer), then
//! the files of comments. The files: `todoist.json` (the answer, marked
//! `{"brulion": "todoist-export"}`) and `_attachments/<hash>/<name>`.
//!
//! Only api.todoist.com and other *.todoist.com hosts are asked, with the token; a file stored
//! elsewhere stays linked.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::{ParsingMode, Url, UrlQuery};
use brulion_tr::tr;

use crate::apiclient::{ApiRequest, CloudHost, HostFn, is_https_domain};
use crate::download::{Core, Download, attachment_input_path, object_of};

const API_URL: &str = "https://api.todoist.com/api/v1/sync";

/// `(url, file name)` of a file to download.
type FileJob = (String, String);

pub struct TodoistDownload {
    download: Download,
    core: Rc<Core>,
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

impl TodoistDownload {
    pub fn new(host: CloudHost) -> TodoistDownload {
        let core = Core::new(host, "Todoist");
        let todoist: HostFn = Rc::new(|url| is_https_domain(url, "todoist.com"));
        core.client.set_hosts(todoist.clone(), todoist);
        TodoistDownload {
            download: Download::new(core.clone()),
            core,
        }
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
            "[\"projects\",\"items\",\"sections\",\"labels\",\"notes\",\"project_notes\",\"reminders\"]",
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
                o.insert("brulion", "todoist-export");
                o.remove("user"); // the account's details are not needed
                o.remove("sync_token");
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
                fetch_files(&core, Rc::new(RefCell::new(queue)));
            }),
        );
    }
}

/// The files of comments, one after the other, then the end.
pub(crate) fn fetch_files(core: &Rc<Core>, queue: Rc<RefCell<VecDeque<FileJob>>>) {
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
