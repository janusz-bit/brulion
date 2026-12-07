//! The files of a CSV's attachment cells (`UrlFilesDownload`: "photo.jpg (https://…)"): each https
//! address downloaded without credentials, within the budget, as `_attachments/<hash>/<name>`.
//! Failures are warnings (the cell keeps its address).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use brulion_qurl::{ParsingMode, Url};
use brulion_tr::tr;

use crate::apiclient::{ApiRequest, CloudHost, HostFn};
use crate::download::{Core, Download, attachment_input_path};

/// `(url, file name)`.
type FileJob = (String, String);

pub struct UrlFilesDownload {
    download: Download,
    core: Rc<Core>,
}

impl std::fmt::Debug for UrlFilesDownload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UrlFilesDownload")
    }
}

impl std::ops::Deref for UrlFilesDownload {
    type Target = Download;

    fn deref(&self) -> &Download {
        &self.download
    }
}

impl UrlFilesDownload {
    pub fn new(host: CloudHost) -> UrlFilesDownload {
        let core = Core::new(host, &tr!("CloudMessages", "The server"));
        // Any https server; no credentials ever.
        let any_https: HostFn = Rc::new(|url| {
            url.scheme() == "https" && url.user_info_is_empty() && !url.host().is_empty()
        });
        let never: HostFn = Rc::new(|_| false);
        core.client.set_hosts(any_https, never);
        UrlFilesDownload {
            download: Download::new(core.clone()),
            core,
        }
    }

    /// `files`: `(url, file name)`.
    pub fn start(&self, files: &[(String, String)]) {
        self.core.begin("");
        let total = files.len();
        let queue: VecDeque<FileJob> = files.iter().cloned().collect();
        next(&self.core, Rc::new(RefCell::new(queue)), total);
    }
}

fn next(core: &Rc<Core>, queue: Rc<RefCell<VecDeque<FileJob>>>, total: usize) {
    loop {
        let (job, left) = {
            let mut q = queue.borrow_mut();
            (q.pop_front(), q.len())
        };
        let Some((url, name)) = job else {
            core.finish();
            return;
        };
        core.emit_progress(total - left - 1, total, &name);
        if !core.active() {
            return;
        }
        let target = Url::parse(&url, ParsingMode::Tolerant);
        if !core.client.allowed(&target) {
            core.warn(tr!(
                "CloudMessages",
                "Addresses that are not https were not downloaded."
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
                        "Some attachments could not be downloaded (the links may have expired); their addresses were kept."
                    ));
                }
                next(&core, queue, total);
            }),
        );
        return;
    }
}
