//! Event log controller (`src/app/diag/logcontroller.h/.cpp`, QML singleton `Logs`): copy,
//! share, save to Downloads / chosen URL, browser download, open folder, clear, export header,
//! and detailed verbosity switching. Platform actions go through [`DiagHost`]; Qt signals become
//! [`LogControllerEvent`]s.

use std::rc::Rc;

use brulion_log::{EXPORT_MAX_BYTES, Verbosity};
use brulion_qt::dir_file_path;
use brulion_tr::tr;

use crate::export::{
    DEFAULT_CLIPBOARD_CAP_BYTES, ExportInfo, cap_for_clipboard, export_header, suggested_file_name,
};
use crate::host::{DiagHost, LogSource, PlatformKind, local_file_url};
use crate::model::LogModel;

/// Maximum log file size in normal verbosity mode (1 MiB).
pub const NORMAL_FILE_BYTES: i64 = 1024 * 1024;

/// Maximum log file size in detailed verbosity mode (3 MiB).
pub const DETAILED_FILE_BYTES: i64 = 3 * 1024 * 1024;

/// Events emitted by [`LogController`] in place of its Qt signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogControllerEvent {
    CountsChanged,
    DetailedChanged,
    Done(String),
    Failed(String),
}

/// Controller for the Event Log screen (`Logs`).
#[derive(Debug)]
pub struct LogController {
    logger: Option<Rc<dyn LogSource>>,
    host: Rc<dyn DiagHost>,
    problems: i32,
    has_earlier: bool,
    events: Vec<LogControllerEvent>,
}

impl LogController {
    pub fn new(logger: Option<Rc<dyn LogSource>>, host: Rc<dyn DiagHost>) -> Self {
        let (problems, has_earlier) = logger
            .as_ref()
            .map_or((0, false), |l| (l.problem_count(), l.has_earlier_entries()));
        Self {
            logger,
            host,
            problems,
            has_earlier,
            events: Vec::new(),
        }
    }

    pub fn events(&self) -> &[LogControllerEvent] {
        &self.events
    }

    pub fn take_events(&mut self) -> Vec<LogControllerEvent> {
        std::mem::take(&mut self.events)
    }

    /// True when a [`LogSource`] is attached.
    pub fn available(&self) -> bool {
        self.logger.is_some()
    }

    /// Warnings, errors and fatals recorded since start or clear.
    pub fn problem_count(&self) -> i32 {
        self.problems
    }

    /// True when the log files hold entries from earlier sessions.
    pub fn has_earlier(&self) -> bool {
        self.has_earlier
    }

    /// Desktop: the folder containing `brulion.log` with native separators; empty on Android,
    /// WebAssembly, or without a file sink.
    pub fn location(&self) -> String {
        match self.host.platform() {
            PlatformKind::Android | PlatformKind::Wasm => String::new(),
            PlatformKind::Desktop => self
                .logger
                .as_ref()
                .map(|l| l.directory())
                .filter(|d| !d.is_empty())
                .map(|d| self.host.to_native_separators(&d))
                .unwrap_or_default(),
        }
    }

    /// Actions offered on this platform (`"copy"`, `"share"`, `"downloads"`, `"saveAs"`,
    /// `"download"`, `"openFolder"`).
    pub fn actions(&self) -> Vec<&'static str> {
        match self.host.platform() {
            PlatformKind::Android => vec!["copy", "share", "downloads", "saveAs"],
            PlatformKind::Wasm => vec!["copy", "download"],
            PlatformKind::Desktop => {
                let mut out = vec!["copy", "saveAs"];
                if !self.location().is_empty() {
                    out.push("openFolder");
                }
                out
            }
        }
    }

    pub fn detailed(&self) -> bool {
        self.logger
            .as_ref()
            .is_some_and(|l| l.verbosity() == Verbosity::Detailed)
    }

    pub fn set_detailed(&mut self, on: bool) {
        let Some(logger) = &self.logger else {
            return;
        };
        if on == self.detailed() {
            return;
        }
        let verbosity = if on {
            Verbosity::Detailed
        } else {
            Verbosity::Normal
        };
        logger.set_max_file_bytes(if on {
            DETAILED_FILE_BYTES
        } else {
            NORMAL_FILE_BYTES
        });
        logger.set_verbosity(verbosity);
        self.host.persist_verbosity(verbosity.name());
        self.events.push(LogControllerEvent::DetailedChanged);
    }

    pub fn suggested_file_name(&self) -> String {
        suggested_file_name(self.host.now().date_time)
    }

    /// Suggested local path where "Save as" starts: Downloads, else Documents, else home folder,
    /// joined with [`Self::suggested_file_name`].
    pub fn suggested_save_file_path(&self) -> String {
        let mut dir = self.host.downloads_dir();
        if dir.is_empty() {
            dir = self.host.documents_dir();
        }
        if dir.is_empty() {
            dir = self.host.home_dir();
        }
        dir_file_path(&dir, &self.suggested_file_name())
    }

    /// Suggested `file://` URL where "Save as" starts (`LogController::suggestedSaveFile`).
    pub fn suggested_save_file_url(&self) -> String {
        local_file_url(&self.suggested_save_file_path())
    }

    /// The translated header lines that start every export.
    pub fn export_header(&self) -> Vec<String> {
        export_header(&ExportInfo {
            version: self.host.app_version(),
            device: self.host.device_description(),
            qt_version: self.host.qt_version(),
            created: self.host.now(),
            detailed: self.detailed(),
            recent_syncs: self.host.recent_syncs(),
        })
    }

    /// Whole redacted export: header + files (or memory ring). Empty without a logger.
    pub fn export_text(&self) -> String {
        let Some(logger) = &self.logger else {
            return String::new();
        };
        let header = self.export_header();
        let refs: Vec<&str> = header.iter().map(String::as_str).collect();
        logger.export_text(&refs, EXPORT_MAX_BYTES)
    }

    /// Copies the shown entries of `model` (or the whole export when `None`) to the clipboard,
    /// capped to [`DEFAULT_CLIPBOARD_CAP_BYTES`]. Emits [`LogControllerEvent::Done`] or
    /// [`LogControllerEvent::Failed`].
    pub fn copy(&mut self, model: Option<&LogModel>) -> bool {
        if !self.available() {
            return false;
        }
        let text = match model {
            Some(log_model) => format!(
                "{}\n----\n{}",
                self.export_header().join("\n"),
                log_model.visible_text()
            ),
            None => self.export_text(),
        };
        let capped = cap_for_clipboard(&text, DEFAULT_CLIPBOARD_CAP_BYTES);
        if !self.host.set_clipboard(&capped) {
            self.events.push(LogControllerEvent::Failed(tr!(
                "brulion::diag::LogController",
                "The clipboard is not available."
            )));
            return false;
        }
        let message = if capped.len() < text.len() {
            tr!(
                "brulion::diag::LogController",
                "Copied the newest part of the event log."
            )
        } else {
            tr!("brulion::diag::LogController", "Copied the event log.")
        };
        self.events.push(LogControllerEvent::Done(message));
        true
    }

    /// Copies arbitrary text (e.g. "copy line", "copy details") capped for the clipboard; no toast.
    pub fn copy_text(&self, text: &str) -> bool {
        let capped = cap_for_clipboard(text, DEFAULT_CLIPBOARD_CAP_BYTES);
        self.host.set_clipboard(&capped)
    }

    /// Android: writes the export into `<appLocalData>/share/` and opens the system share sheet.
    pub fn share(&mut self) -> bool {
        if self.host.platform() != PlatformKind::Android || !self.available() {
            return false;
        }
        let share_dir = format!("{}/share", self.host.app_local_data_dir());
        let name = self.suggested_file_name();
        let data = self.export_text().into_bytes();
        let path = match self.host.prepare_share_file(&share_dir, &name, &data) {
            Ok(path) => path,
            Err(_) => {
                self.events.push(LogControllerEvent::Failed(tr!(
                    "brulion::diag::LogController",
                    "Could not prepare the event log for sharing."
                )));
                return false;
            }
        };
        let subject = tr!("brulion::diag::LogController", "Brulion — event log");
        let chooser = tr!("brulion::diag::LogController", "Send the event log");
        if !self
            .host
            .share_file(&path, "text/plain", &subject, &chooser)
        {
            self.events.push(LogControllerEvent::Failed(tr!(
                "brulion::diag::LogController",
                "Could not open the share menu."
            )));
            return false;
        }
        true
    }

    /// Android: saves the export into Downloads (MediaStore, falling back to a plain file write on
    /// Android 9 when `DownloadResult::unsupported` is true).
    pub fn save_to_downloads(&mut self) -> bool {
        if self.host.platform() != PlatformKind::Android || !self.available() {
            return false;
        }
        let name = self.suggested_file_name();
        let data = self.export_text().into_bytes();
        let result = self.host.save_to_downloads(&name, "text/plain", &data);
        if result.unsupported {
            let dir = self.host.downloads_dir();
            if !dir.is_empty() {
                let target = local_file_url(&dir_file_path(&dir, &name));
                match self.host.write_to_url(&target, &data) {
                    Ok(()) => {
                        self.events.push(LogControllerEvent::Done(tr!(
                            "brulion::diag::LogController",
                            "Saved “%1” in Downloads.",
                            name
                        )));
                        return true;
                    }
                    Err(error) => {
                        self.events.push(LogControllerEvent::Failed(tr!(
                            "brulion::diag::LogController",
                            "Could not save the event log: %1",
                            error
                        )));
                        return false;
                    }
                }
            }
            self.events.push(LogControllerEvent::Failed(tr!(
                "brulion::diag::LogController",
                "Could not save the event log: %1",
                ""
            )));
            return false;
        }
        if !result.ok {
            self.events.push(LogControllerEvent::Failed(tr!(
                "brulion::diag::LogController",
                "Could not save the event log: %1",
                result.error
            )));
            return false;
        }
        self.events.push(LogControllerEvent::Done(tr!(
            "brulion::diag::LogController",
            "Saved “%1” in Downloads.",
            result.name
        )));
        true
    }

    /// Desktop / Android "Save as": writes the export to `url`.
    pub fn save_to(&mut self, url: &str) -> bool {
        if !self.available() || url.is_empty() {
            return false;
        }
        if let Err(error) = self.host.write_to_url(url, self.export_text().as_bytes()) {
            self.events.push(LogControllerEvent::Failed(tr!(
                "brulion::diag::LogController",
                "Could not save the event log: %1",
                error
            )));
            return false;
        }
        self.events.push(LogControllerEvent::Done(tr!(
            "brulion::diag::LogController",
            "Saved the event log."
        )));
        true
    }

    /// WebAssembly: offers the export as a browser download.
    pub fn download(&self) {
        if self.host.platform() == PlatformKind::Wasm && self.available() {
            self.host
                .download_file(self.export_text().as_bytes(), &self.suggested_file_name());
        }
    }

    /// Desktop: opens the folder holding `brulion.log` in the file manager.
    pub fn open_folder(&self) {
        let folder = self.location();
        if !folder.is_empty() {
            self.host.open_folder(&local_file_url(&folder));
        }
    }

    /// Clears the log (ring and files) and emits [`LogControllerEvent::Done`].
    pub fn clear(&mut self) {
        let Some(logger) = self.logger.clone() else {
            return;
        };
        logger.clear();
        self.on_cleared();
        self.events.push(LogControllerEvent::Done(tr!(
            "brulion::diag::LogController",
            "The event log was cleared."
        )));
    }

    /// Host hook matching `Logger::appended`: refreshes [`Self::problem_count`].
    pub fn on_appended(&mut self) {
        let problems = self.logger.as_ref().map_or(0, |l| l.problem_count());
        if problems != self.problems {
            self.problems = problems;
            self.events.push(LogControllerEvent::CountsChanged);
        }
    }

    /// Host hook matching `Logger::cleared`: clears `has_earlier`, updates `problem_count`, and
    /// emits [`LogControllerEvent::CountsChanged`].
    pub fn on_cleared(&mut self) {
        self.has_earlier = false;
        self.problems = self.logger.as_ref().map_or(0, |l| l.problem_count());
        self.events.push(LogControllerEvent::CountsChanged);
    }

    /// Host hook matching `Logger::verbosityChanged` when changed outside this controller.
    pub fn on_verbosity_changed(&mut self) {
        self.events.push(LogControllerEvent::DetailedChanged);
    }
}
