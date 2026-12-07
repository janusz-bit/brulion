//! Host-side Nextcloud/WebDAV notebook sync scheduler (`src/cli/hostsync.{h,cpp}`).
//!
//! Keeps an `acp serve` host's local notebook synced with Nextcloud as an additional device using
//! `brulion-sync`'s URL calculation and report types behind a narrow R7 [`SyncRunner`] seam. Runs
//! never overlap: a request arriving during a run sets a follow-up run so every caller waits for
//! a run that started *after* its call.

use std::fmt;

use brulion_qtjson::Object;
use brulion_sync::{SyncReport, nextcloud_dav_url};

use crate::host::{ClockHandle, LogSink};

/// Configuration options for [`HostSync`] (`HostSyncOptions` in `src/cli/hostsync.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSyncOptions {
    /// Nextcloud server address (as accepted by the app) or full WebDAV folder URL.
    pub server: String,
    pub user: String,
    /// Notebook folder on Nextcloud (e.g. `"Brulion"`).
    pub folder: String,
    /// App password (read from `--nextcloud-password-file`).
    pub password: String,
    /// Device name used in conflict copies and server logs (`"brulion-cli"` when empty).
    pub device: String,
    /// Periodic sync interval in seconds (clamped to at least 30 s).
    pub interval_seconds: i32,
    /// Debounce delay after local file changes (`changed()`), in milliseconds.
    pub after_change_ms: i32,
    /// Run timeout in milliseconds; runs lasting longer are cancelled.
    pub timeout_ms: i32,
}

impl Default for HostSyncOptions {
    fn default() -> Self {
        Self {
            server: String::new(),
            user: String::new(),
            folder: String::new(),
            password: String::new(),
            device: String::new(),
            interval_seconds: 300,
            after_change_ms: 3000,
            timeout_ms: 10 * 60 * 1000,
        }
    }
}

/// Summary of a completed sync run consumed by [`HostSync::on_finished`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncOutcomeReport {
    pub uploaded: i32,
    pub downloaded: i32,
    pub merged: i32,
    pub conflicts: usize,
    pub duration_ms: i64,
    pub cancelled: bool,
    pub needs_confirmation: bool,
    pub failed: bool,
    pub failure_code: String,
    pub failure_message: String,
}

impl From<&SyncReport> for SyncOutcomeReport {
    fn from(report: &SyncReport) -> Self {
        Self {
            uploaded: report.uploaded,
            downloaded: report.downloaded,
            merged: report.merged,
            conflicts: report.conflicts.len(),
            duration_ms: report.duration_ms,
            cancelled: report.cancelled,
            needs_confirmation: report.needs_confirmation,
            failed: report.failed(),
            failure_code: report.failure_code().to_owned(),
            failure_message: report.failure_message().to_owned(),
        }
    }
}

/// Narrow R7 seam that actually drives a sync engine (e.g. `brulion_sync::SyncEngine` in
/// production or a deterministic fake in unit tests).
pub trait SyncRunner {
    fn start_sync(&mut self);
    fn cancel(&mut self);
}

/// Callback invoked once a sync run started after `sync_now` completes (`ok == true` on success).
pub type SyncDoneCallback = Box<dyn FnOnce(bool)>;

/// Pure R7 scheduler keeping an `acp serve` host's notebook synchronized with Nextcloud/WebDAV.
pub struct HostSync {
    options: HostSyncOptions,
    dav_url: String,
    clock: ClockHandle,
    runner: Option<Box<dyn SyncRunner>>,
    log: Option<LogSink>,
    running: bool,
    again: bool,
    interval_deadline: Option<u64>,
    after_change_deadline: Option<u64>,
    timeout_deadline: Option<u64>,
    current: Vec<SyncDoneCallback>,
    next: Vec<SyncDoneCallback>,
    last_iso: Option<String>,
    last_ok: bool,
    last_error: String,
    uploaded: i32,
    downloaded: i32,
}

impl fmt::Debug for HostSync {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostSync")
            .field("dav_url", &self.dav_url)
            .field("enabled", &self.runner.is_some())
            .field("running", &self.running)
            .field("again", &self.again)
            .field("last_iso", &self.last_iso)
            .field("last_ok", &self.last_ok)
            .field("last_error", &self.last_error)
            .field("uploaded", &self.uploaded)
            .field("downloaded", &self.downloaded)
            .finish()
    }
}

impl Drop for HostSync {
    fn drop(&mut self) {
        if self.running
            && let Some(runner) = &mut self.runner
        {
            runner.cancel();
        }
    }
}

impl HostSync {
    pub fn new(options: HostSyncOptions, clock: ClockHandle) -> Self {
        let server = options.server.trim();
        let dav_url = if server.is_empty() {
            String::new()
        } else {
            nextcloud_dav_url(server, options.user.trim(), options.folder.trim())
        };
        Self {
            options,
            dav_url,
            clock,
            runner: None,
            log: None,
            running: false,
            again: false,
            interval_deadline: None,
            after_change_deadline: None,
            timeout_deadline: None,
            current: Vec::new(),
            next: Vec::new(),
            last_iso: None,
            last_ok: false,
            last_error: String::new(),
            uploaded: 0,
            downloaded: 0,
        }
    }

    pub fn set_log(&mut self, sink: LogSink) {
        self.log = Some(sink);
    }

    /// Configured WebDAV URL (empty when no server address was supplied).
    pub fn dav_url(&self) -> &str {
        &self.dav_url
    }

    /// Device name passed to the sync engine (`"brulion-cli"` when omitted).
    pub fn device_name(&self) -> &str {
        if self.options.device.is_empty() {
            "brulion-cli"
        } else {
            &self.options.device
        }
    }

    pub fn options(&self) -> &HostSyncOptions {
        &self.options
    }

    pub fn is_enabled(&self) -> bool {
        self.runner.is_some()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Validates options, attaches `runner`, arms the periodic timer, and kicks off the first run.
    pub fn start(&mut self, runner: Box<dyn SyncRunner>) -> Result<(), String> {
        if self.dav_url.is_empty() || self.options.user.trim().is_empty() {
            return Err("--nextcloud needs the server's address and --nextcloud-user".to_owned());
        }
        if self.options.password.is_empty() {
            return Err("--nextcloud needs an app password (--nextcloud-password-file)".to_owned());
        }
        self.runner = Some(runner);
        let now = self.clock.monotonic_ms();
        let interval_ms = u64::try_from(self.options.interval_seconds.max(30)).unwrap_or(30) * 1000;
        self.interval_deadline = Some(now.saturating_add(interval_ms));
        self.sync_now(None);
        Ok(())
    }

    /// Requests a sync run now (or immediately after the currently running one). `done(ok)` fires
    /// once a run that started after this call finishes.
    pub fn sync_now(&mut self, done: Option<SyncDoneCallback>) {
        if self.runner.is_none() {
            if let Some(cb) = done {
                cb(false);
            }
            return;
        }
        if self.running {
            self.again = true;
            if let Some(cb) = done {
                self.next.push(cb);
            }
            return;
        }
        if let Some(cb) = done {
            self.current.push(cb);
        }
        self.run();
    }

    /// Notes that local files changed; schedules a debounced sync after `after_change_ms`.
    pub fn changed(&mut self) {
        if self.runner.is_some() && self.after_change_deadline.is_none() {
            let now = self.clock.monotonic_ms();
            let delay = u64::try_from(self.options.after_change_ms.max(0)).unwrap_or(0);
            self.after_change_deadline = Some(now.saturating_add(delay));
        }
    }

    /// Delivers the completion of an active sync run from `brulion-sync`.
    pub fn on_sync_report(&mut self, report: &SyncReport) {
        self.on_finished(&SyncOutcomeReport::from(report));
    }

    /// Delivers the completion of an active sync run.
    pub fn on_finished(&mut self, report: &SyncOutcomeReport) {
        self.timeout_deadline = None;
        self.running = false;
        self.last_iso = Some(format_local_iso(self.clock.now_local()));
        self.last_ok = !report.failed && !report.cancelled;
        self.last_error = if report.failed {
            report.failure_code.clone()
        } else if report.cancelled {
            "cancelled".to_owned()
        } else {
            String::new()
        };
        self.uploaded = report.uploaded;
        self.downloaded = report.downloaded + report.merged;

        if let Some(sink) = &mut self.log {
            let mut line = format!(
                "sync: {} up, {} down, {} conflicts in {} ms",
                report.uploaded,
                report.downloaded + report.merged,
                report.conflicts,
                report.duration_ms
            );
            if report.failed {
                line.push_str(&format!(
                    ", failed: {} ({})",
                    report.failure_code, report.failure_message
                ));
            }
            if report.needs_confirmation {
                line.push_str(
                    ", deletions held back (more than the guard allows: confirm them in the app)",
                );
            }
            sink(&line);
        }

        let ok = self.last_ok;
        let finished_waiters = std::mem::take(&mut self.current);
        for cb in finished_waiters {
            cb(ok);
        }
        self.current = std::mem::take(&mut self.next);
        if self.again || !self.current.is_empty() {
            self.run();
        }
    }

    /// Advances due timers (run timeout, after-change debounce, periodic interval).
    pub fn poll(&mut self) {
        let now = self.clock.monotonic_ms();

        if self.timeout_deadline.is_some_and(|d| d <= now) {
            self.timeout_deadline = None;
            if self.running
                && let Some(runner) = &mut self.runner
            {
                if let Some(sink) = &mut self.log {
                    sink(&format!(
                        "sync: cancelled after {} s",
                        self.options.timeout_ms / 1000
                    ));
                }
                runner.cancel();
            }
        }

        if self.after_change_deadline.is_some_and(|d| d <= now) {
            self.after_change_deadline = None;
            self.sync_now(None);
        }

        if self.interval_deadline.is_some_and(|d| d <= now) {
            let interval_ms =
                u64::try_from(self.options.interval_seconds.max(30)).unwrap_or(30) * 1000;
            self.interval_deadline = Some(now.saturating_add(interval_ms));
            self.sync_now(None);
        }
    }

    /// Earliest monotonic timestamp at which [`HostSync::poll`] has work to do.
    pub fn next_wakeup(&self) -> Option<u64> {
        [
            self.timeout_deadline,
            self.after_change_deadline,
            self.interval_deadline,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Status JSON reported in `acp serve`'s `GET info`:
    /// `{enabled, running, [last, ok, uploaded, downloaded, [error]]}`.
    pub fn status(&self) -> Object {
        let mut o = Object::new();
        o.insert("enabled", self.runner.is_some());
        o.insert("running", self.running);
        if let Some(last) = &self.last_iso {
            o.insert("last", last.as_str());
            o.insert("ok", self.last_ok);
            o.insert("uploaded", self.uploaded);
            o.insert("downloaded", self.downloaded);
            if !self.last_error.is_empty() {
                o.insert("error", self.last_error.as_str());
            }
        }
        o
    }

    fn run(&mut self) {
        let Some(runner) = &mut self.runner else {
            return;
        };
        self.running = true;
        self.again = false;
        let now = self.clock.monotonic_ms();
        let timeout = u64::try_from(self.options.timeout_ms.max(0)).unwrap_or(0);
        self.timeout_deadline = Some(now.saturating_add(timeout));
        runner.start_sync();
    }
}

fn format_local_iso(dt: jiff::civil::DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}
