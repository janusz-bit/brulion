//! Sync run presentation (`workspacesyncruns.cpp`): throttled live progress, persisted run
//! history (`SyncHistory` in `<device state>/sync-history.json`), run details, plain-text copy,
//! and translated trigger/phase/error/count labels.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_dates::{decimal_comma, ui_locale_or};
use brulion_log::redact;
use brulion_qt::number_f;
use brulion_sync::{
    ProgressPhase, SyncAction, SyncHistory, SyncOutcome, SyncPhase, SyncReport, SyncRunRecord,
    needs_user, sync_outcome_name, sync_phase_name, sync_trigger_name,
};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::LocalStore;

use crate::host::{hh_mm, iso_of, short_date_time};
use crate::types::{
    HistoryRowView, LiveSyncView, RunConflictView, RunCountsView, RunDetailsView, RunPhaseView,
    RunStatsView, SlowRequestView, SyncEvent, SyncFileErrorView,
};
use crate::workspace_sync::{Inner, WorkspaceSync};

const LIVE_COALESCE_MS: i64 = 250;
const LIVE_TICK_MS: i64 = 1000;

fn progress_phase_id(phase: ProgressPhase) -> &'static str {
    match phase {
        ProgressPhase::Connecting => "connecting",
        ProgressPhase::Listing => "listing",
        ProgressPhase::ListingLocal => "listing-local",
        ProgressPhase::Comparing => "comparing",
        ProgressPhase::Syncing => "syncing",
        ProgressPhase::Saving => "saving",
        ProgressPhase::Done => "done",
    }
}

fn title_of(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        paths::page_title(path).to_owned()
    }
}

/// Formats a decimal number with 1 digit after the separator, respecting the UI locale's comma.
fn format_one_decimal(value: f64, language: &str) -> String {
    let mut s = number_f(value, 1);
    if decimal_comma(ui_locale_or(language)) {
        s = s.replace('.', ",");
    }
    s
}

/// Formats bytes like `QLocale::formattedDataSize(bytes, 1, QLocale::DataSizeTraditionalFormat)`.
fn format_traditional_bytes(bytes: i64, language: &str) -> String {
    let clamped = bytes.max(0);
    let magnitude = clamped as u64;
    let power = if magnitude == 0 {
        0
    } else {
        (63 - magnitude.leading_zeros() as usize) / 10
    };
    if power == 0 {
        return format!("{clamped} bytes");
    }
    const UNITS: [&str; 6] = ["kB", "MB", "GB", "TB", "PB", "EB"];
    let unit = UNITS[(power - 1).min(UNITS.len() - 1)];
    let scaled = (clamped as f64) / 1024_f64.powi(power as i32);
    format!("{} {unit}", format_one_decimal(scaled, language))
}

impl Inner {
    pub(crate) fn trigger_text(&self, trigger: &str) -> String {
        match trigger {
            "start" => tr!("brulion::shell::WorkspaceSync", "after start"),
            "timer" => tr!("brulion::shell::WorkspaceSync", "scheduled"),
            "retry" => tr!("brulion::shell::WorkspaceSync", "retry"),
            "manual" => tr!("brulion::shell::WorkspaceSync", "by hand"),
            "edit" => tr!("brulion::shell::WorkspaceSync", "after an edit"),
            "network" => tr!("brulion::shell::WorkspaceSync", "network is back"),
            "foreground" => tr!("brulion::shell::WorkspaceSync", "back in the app"),
            "background" => tr!(
                "brulion::shell::WorkspaceSync",
                "before going to the background"
            ),
            "confirm" => tr!("brulion::shell::WorkspaceSync", "deletions confirmed"),
            _ => String::new(),
        }
    }

    pub(crate) fn phase_text(&self, phase: &str) -> String {
        let folder = self.uses_device_folder();
        match phase {
            "connect" | "connecting" => {
                if folder {
                    tr!("brulion::shell::WorkspaceSync", "Opening the folder")
                } else {
                    tr!("brulion::shell::WorkspaceSync", "Connecting to the server")
                }
            }
            "list-remote" | "listing" => {
                if folder {
                    tr!(
                        "brulion::shell::WorkspaceSync",
                        "Checking files in the folder"
                    )
                } else {
                    tr!(
                        "brulion::shell::WorkspaceSync",
                        "Checking files on the server"
                    )
                }
            }
            "list-local" | "listing-local" => tr!(
                "brulion::shell::WorkspaceSync",
                "Checking files on this device"
            ),
            "compare" | "comparing" => tr!("brulion::shell::WorkspaceSync", "Comparing changes"),
            "transfer" | "syncing" => tr!(
                "brulion::shell::WorkspaceSync",
                "Sending and downloading changes"
            ),
            "save-state" | "saving" => {
                tr!("brulion::shell::WorkspaceSync", "Saving the sync state")
            }
            _ => tr!("brulion::shell::WorkspaceSync", "Finishing"),
        }
    }

    pub(crate) fn file_error_text(&self, code: &str, status: i32) -> String {
        if self.uses_device_folder() {
            match code {
                "forbidden" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "Brulion has no access to this file in the folder any more."
                    );
                }
                "server" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "The file cannot be written or read in the folder — Brulion will try again."
                    );
                }
                "conflict" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "A folder is missing in the synced folder — Brulion will create it again."
                    );
                }
                "insufficient-storage" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "There is no space left on the folder's storage."
                    );
                }
                "remote-busy" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "The file keeps changing in the folder — the next sync tries again."
                    );
                }
                "timeout" | "network" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "The folder did not answer — Brulion will try again."
                    );
                }
                "oversized" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "The file in the folder is larger than Brulion accepts."
                    );
                }
                _ => {}
            }
        }
        match code {
            "locked" => tr!(
                "brulion::shell::WorkspaceSync",
                "The file is locked on the server (open in another app?)."
            ),
            "forbidden" => tr!(
                "brulion::shell::WorkspaceSync",
                "The server does not allow saving this file."
            ),
            "too-large" => tr!(
                "brulion::shell::WorkspaceSync",
                "The file is too large for the server."
            ),
            "insufficient-storage" => tr!(
                "brulion::shell::WorkspaceSync",
                "There is no space left on the server."
            ),
            "oversized" => tr!(
                "brulion::shell::WorkspaceSync",
                "The server sent more than this file should hold — the next sync tries again."
            ),
            "server" => tr!(
                "brulion::shell::WorkspaceSync",
                "The server reported an error — Brulion will try again."
            ),
            "conflict" => tr!(
                "brulion::shell::WorkspaceSync",
                "A folder is missing on the server — Brulion will create it again."
            ),
            "read-failed" => tr!(
                "brulion::shell::WorkspaceSync",
                "The file cannot be read on this device."
            ),
            "write-failed" => tr!(
                "brulion::shell::WorkspaceSync",
                "The file cannot be written on this device."
            ),
            "case-clash" => tr!(
                "brulion::shell::WorkspaceSync",
                "Another file has the same name in different letter case — rename one of them."
            ),
            "unseen-local-file" => tr!(
                "brulion::shell::WorkspaceSync",
                "The file appeared on this device during the sync — the next sync takes it."
            ),
            "remote-busy" => tr!(
                "brulion::shell::WorkspaceSync",
                "The file keeps changing on the server — the next sync tries again."
            ),
            "conflict-copy-failed" => tr!(
                "brulion::shell::WorkspaceSync",
                "The conflict copy cannot be saved."
            ),
            "timeout" | "network" => tr!(
                "brulion::shell::WorkspaceSync",
                "No answer from the server — Brulion will try again."
            ),
            "auth" => tr!(
                "brulion::shell::WorkspaceSync",
                "Wrong user name or app password."
            ),
            _ if status > 0 => tr!(
                "brulion::shell::WorkspaceSync",
                "The file could not be synced (HTTP %1).",
                status
            ),
            "" => tr!(
                "brulion::shell::WorkspaceSync",
                "The file could not be synced."
            ),
            other => tr!(
                "brulion::shell::WorkspaceSync",
                "The file could not be synced (%1).",
                other
            ),
        }
    }

    pub(crate) fn duration_text(&self, ms: i64) -> String {
        let m = ms.max(0);
        if m < 10_000 {
            return tr!(
                "brulion::shell::WorkspaceSync",
                "%1 s",
                format_one_decimal((m as f64) / 1000.0, &self.language)
            );
        }
        let s = (m + 500) / 1000;
        if s < 60 {
            return tr!("brulion::shell::WorkspaceSync", "%1 s", s);
        }
        if s < 3600 {
            return tr!(
                "brulion::shell::WorkspaceSync",
                "%1 min %2 s",
                s / 60,
                s % 60
            );
        }
        tr!(
            "brulion::shell::WorkspaceSync",
            "%1 h %2 min",
            s / 3600,
            (s % 3600) / 60
        )
    }

    pub(crate) fn bytes_text(&self, bytes: i64) -> String {
        format_traditional_bytes(bytes, &self.language)
    }

    pub(crate) fn short_error_text(&self, code: &str) -> String {
        if self.uses_device_folder() {
            match code {
                "forbidden" => {
                    return tr!("brulion::shell::WorkspaceSync", "no access to the folder");
                }
                "not-found" => return tr!("brulion::shell::WorkspaceSync", "the folder is gone"),
                "server" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "the folder cannot be reached"
                    );
                }
                "timeout" | "stalled" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "the folder stopped answering"
                    );
                }
                "remote-empty" => {
                    return tr!("brulion::shell::WorkspaceSync", "the folder is empty");
                }
                _ => {}
            }
        }
        match code {
            "network" => tr!("brulion::shell::WorkspaceSync", "cannot reach the server"),
            "timeout" => tr!(
                "brulion::shell::WorkspaceSync",
                "the server did not answer in time"
            ),
            "stalled" => tr!(
                "brulion::shell::WorkspaceSync",
                "the server stopped answering"
            ),
            "auth" => tr!(
                "brulion::shell::WorkspaceSync",
                "wrong user name or app password"
            ),
            "forbidden" => tr!("brulion::shell::WorkspaceSync", "access refused"),
            "not-found" => tr!("brulion::shell::WorkspaceSync", "folder not found"),
            "parse" => tr!("brulion::shell::WorkspaceSync", "not a WebDAV address"),
            "insufficient-storage" => {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "no space left on the server"
                )
            }
            "oversized" => tr!(
                "brulion::shell::WorkspaceSync",
                "the server sent too much data"
            ),
            "server" => tr!("brulion::shell::WorkspaceSync", "server error"),
            "local-empty" => tr!(
                "brulion::shell::WorkspaceSync",
                "the notebook folder looks empty"
            ),
            "remote-empty" => tr!(
                "brulion::shell::WorkspaceSync",
                "the server folder is empty"
            ),
            "vault-unavailable" => tr!(
                "brulion::shell::WorkspaceSync",
                "the notebook folder is not available"
            ),
            "other-process" => tr!(
                "brulion::shell::WorkspaceSync",
                "the background check was syncing"
            ),
            "" => tr!("brulion::shell::WorkspaceSync", "unknown error"),
            other => other.to_owned(),
        }
    }

    pub(crate) fn outcome_text(&self, r: &SyncRunRecord) -> String {
        match r.outcome {
            SyncOutcome::Ok => {
                if !r.is_quiet() {
                    return tr!("brulion::shell::WorkspaceSync", "Synced");
                }
                if r.repeats > 1 {
                    tr!("brulion::shell::WorkspaceSync", "No changes ×%1", r.repeats)
                } else {
                    tr!("brulion::shell::WorkspaceSync", "No changes")
                }
            }
            SyncOutcome::Conflicts => tr!(
                "brulion::shell::WorkspaceSync",
                "Conflict in %n note(s) — merge the versions"
            )
            .replace("%n", &r.conflicts.to_string()),
            SyncOutcome::FileErrors => tr!(
                "brulion::shell::WorkspaceSync",
                "Synced with errors: %n file(s)"
            )
            .replace("%n", &r.file_errors.to_string()),
            SyncOutcome::NeedsConfirmation => tr!(
                "brulion::shell::WorkspaceSync",
                "Waiting for your decision: %n file(s) to delete"
            )
            .replace("%n", &r.pending_deletions.to_string()),
            SyncOutcome::Refused => tr!(
                "brulion::shell::WorkspaceSync",
                "Paused: %1",
                self.short_error_text(&r.error_code)
            ),
            SyncOutcome::Failed => tr!(
                "brulion::shell::WorkspaceSync",
                "Failed: %1",
                self.short_error_text(&r.error_code)
            ),
            SyncOutcome::Cancelled => tr!(
                "brulion::shell::WorkspaceSync",
                "Stopped — what was synced stays synced"
            ),
        }
    }

    pub(crate) fn history_row(&self, r: &SyncRunRecord) -> HistoryRowView {
        let user = needs_user(r.outcome, &r.error_code);
        let tone = match r.outcome {
            SyncOutcome::Ok => "success",
            SyncOutcome::Conflicts | SyncOutcome::FileErrors | SyncOutcome::NeedsConfirmation => {
                "warning"
            }
            SyncOutcome::Refused => "danger",
            SyncOutcome::Failed => {
                if user {
                    "danger"
                } else {
                    "warning"
                }
            }
            SyncOutcome::Cancelled => "info",
        };
        let duration = self.duration_text(r.duration_ms);
        let mut parts: Vec<String> = Vec::new();
        if r.uploaded > 0 {
            parts.push(format!("↑{}", r.uploaded));
        }
        if r.downloaded > 0 {
            parts.push(format!("↓{}", r.downloaded));
        }
        if r.merged > 0 {
            parts.push(
                tr!("brulion::shell::WorkspaceSync", "%n merged")
                    .replace("%n", &r.merged.to_string()),
            );
        }
        let deleted = r.deleted_local + r.deleted_remote;
        if deleted > 0 {
            parts.push(
                tr!("brulion::shell::WorkspaceSync", "%n deleted")
                    .replace("%n", &deleted.to_string()),
            );
        }
        let folders_moved = r.folders_moved + r.folders_moved_here;
        if folders_moved > 0 {
            parts.push(
                tr!("brulion::shell::WorkspaceSync", "%n folder(s) moved")
                    .replace("%n", &folders_moved.to_string()),
            );
        }
        let files_moved = r.files_moved + r.files_moved_here;
        if files_moved > 0 {
            parts.push(
                tr!("brulion::shell::WorkspaceSync", "%n file(s) moved")
                    .replace("%n", &files_moved.to_string()),
            );
        }
        if r.folders_created > 0 {
            parts.push(
                tr!("brulion::shell::WorkspaceSync", "%n new folder(s)")
                    .replace("%n", &r.folders_created.to_string()),
            );
        }
        if r.folders_deleted > 0 {
            parts.push(
                tr!("brulion::shell::WorkspaceSync", "%n folder(s) deleted")
                    .replace("%n", &r.folders_deleted.to_string()),
            );
        }
        if r.is_quiet() && r.repeats > 1 && r.first_started.is_some() {
            parts.push(format!(
                "{}–{}",
                hh_mm(r.first_started.as_ref()),
                hh_mm(r.finished.as_ref())
            ));
        }
        parts.push(duration.clone());

        let error = match r.outcome {
            SyncOutcome::Refused | SyncOutcome::Failed => {
                self.error_text(&r.error_code, &r.error_message)
            }
            SyncOutcome::FileErrors => r
                .errors
                .first()
                .map(|first| {
                    format!(
                        "{}: {}",
                        title_of(&first.path),
                        self.file_error_text(&first.code, first.status)
                    )
                })
                .unwrap_or_default(),
            SyncOutcome::NeedsConfirmation => tr!(
                "brulion::shell::WorkspaceSync",
                "%n file(s) would be deleted. Check the list and confirm in the sync center."
            )
            .replace("%n", &r.pending_deletions.to_string()),
            SyncOutcome::Conflicts => tr!(
                "brulion::shell::WorkspaceSync",
                "Both versions were kept. Merge them in Conflicts."
            ),
            SyncOutcome::Ok | SyncOutcome::Cancelled => String::new(),
        };

        let trigger = sync_trigger_name(r.trigger);
        HistoryRowView {
            number: r.number,
            started: iso_of(r.started.as_ref()),
            started_text: self.human(r.started.as_ref()),
            finished: iso_of(r.finished.as_ref()),
            duration_ms: r.duration_ms,
            duration_text: duration,
            trigger: trigger.to_owned(),
            trigger_text: self.trigger_text(trigger),
            outcome: sync_outcome_name(r.outcome).to_owned(),
            outcome_text: self.outcome_text(r),
            tone: tone.to_owned(),
            summary: parts.join(" · "),
            error_code: r.error_code.clone(),
            error_text: error,
            needs_user: user,
            repeats: r.repeats,
            quiet: r.is_quiet(),
        }
    }

    pub(crate) fn folder_counts_text(
        &self,
        created: i32,
        deleted: i32,
        moved: i32,
        moved_here: i32,
    ) -> String {
        let mut parts = Vec::new();
        if created > 0 {
            parts.push(
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "%n new",
                    disambiguation = "folders"
                )
                .replace("%n", &created.to_string()),
            );
        }
        if deleted > 0 {
            parts.push(
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "%n deleted",
                    disambiguation = "folders"
                )
                .replace("%n", &deleted.to_string()),
            );
        }
        if moved > 0 {
            let text = if self.uses_device_folder() {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "%n moved in the folder",
                    disambiguation = "folders"
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "%n moved on the server",
                    disambiguation = "folders"
                )
            };
            parts.push(text.replace("%n", &moved.to_string()));
        }
        if moved_here > 0 {
            parts.push(
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "%n moved here",
                    disambiguation = "folders"
                )
                .replace("%n", &moved_here.to_string()),
            );
        }
        if parts.is_empty() {
            String::new()
        } else {
            tr!(
                "brulion::shell::WorkspaceSync",
                "Folders: %1",
                parts.join(", ")
            )
        }
    }

    pub(crate) fn file_moves_text(&self, moved: i32, moved_here: i32) -> String {
        let mut parts = Vec::new();
        if moved > 0 {
            let text = if self.uses_device_folder() {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "%n moved in the folder",
                    disambiguation = "files"
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "%n moved on the server",
                    disambiguation = "files"
                )
            };
            parts.push(text.replace("%n", &moved.to_string()));
        }
        if moved_here > 0 {
            parts.push(
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "%n moved here",
                    disambiguation = "files"
                )
                .replace("%n", &moved_here.to_string()),
            );
        }
        if parts.is_empty() {
            String::new()
        } else {
            tr!(
                "brulion::shell::WorkspaceSync",
                "Files: %1",
                parts.join(", ")
            )
        }
    }

    pub(crate) fn run_details(&self, number: i32) -> Option<RunDetailsView> {
        let r = self.history.as_ref()?.run(number)?;
        let row = self.history_row(r);
        let mut phases = Vec::with_capacity(r.phases.len());
        for p in &r.phases {
            let id = sync_phase_name(p.phase);
            let mut detail = match p.phase {
                SyncPhase::ListRemote => tr!("brulion::shell::WorkspaceSync", "%n folder(s)")
                    .replace("%n", &p.items.to_string()),
                SyncPhase::ListLocal => tr!("brulion::shell::WorkspaceSync", "%n file(s)")
                    .replace("%n", &p.items.to_string()),
                SyncPhase::Compare => tr!("brulion::shell::WorkspaceSync", "%n tracked file(s)")
                    .replace("%n", &p.items.to_string()),
                SyncPhase::Transfer => tr!("brulion::shell::WorkspaceSync", "%n file(s) checked")
                    .replace("%n", &p.items.to_string()),
                SyncPhase::Connect | SyncPhase::SaveState => String::new(),
            };
            if p.bytes > 0 && matches!(p.phase, SyncPhase::ListRemote | SyncPhase::Transfer) {
                detail.push_str(" · ");
                detail.push_str(&self.bytes_text(p.bytes));
            }
            let share = if r.duration_ms > 0 {
                (p.duration_ms as f64 / r.duration_ms as f64).clamp(0.0, 1.0)
            } else {
                0.0
            };
            phases.push(RunPhaseView {
                id: id.to_owned(),
                text: self.phase_text(id),
                duration_ms: p.duration_ms,
                duration_text: self.duration_text(p.duration_ms),
                share,
                items: p.items,
                detail_text: detail,
            });
        }

        let st = &r.stats;
        let methods: Vec<String> = st
            .requests_by_method
            .iter()
            .map(|(method, count)| format!("{method} {count}"))
            .collect();
        let requests_text = if methods.is_empty() {
            st.requests.to_string()
        } else {
            format!("{} ({})", st.requests, methods.join(", "))
        };
        let slowest = st
            .slowest
            .iter()
            .map(|t| SlowRequestView {
                method: t.method.clone(),
                path: t.path.clone(),
                title: if t.path.is_empty() {
                    tr!("brulion::shell::WorkspaceSync", "the notebook folder")
                } else {
                    t.path.clone()
                },
                status: t.status,
                ms_text: self.duration_text(t.ms),
            })
            .collect();
        let stats = RunStatsView {
            requests: st.requests,
            requests_text,
            average_text: if st.requests > 0 {
                self.duration_text(st.request_ms / i64::from(st.requests))
            } else {
                String::new()
            },
            bytes_text: format!(
                "↑ {} · ↓ {}",
                self.bytes_text(st.bytes_sent),
                self.bytes_text(st.bytes_received)
            ),
            protocol: st.protocol.clone(),
            timeouts: st.timeouts,
            failed_requests: st.failed_requests,
            stall_text: if st.longest_stall_ms >= 5000 {
                self.duration_text(st.longest_stall_ms)
            } else {
                String::new()
            },
            slowest,
        };

        let errors: Vec<SyncFileErrorView> = r
            .errors
            .iter()
            .map(|e| SyncFileErrorView {
                path: e.path.clone(),
                title: title_of(&e.path),
                code: e.code.clone(),
                text: self.file_error_text(&e.code, e.status),
                message: redact(&e.message),
            })
            .collect();
        let more_errors = (r.file_errors - errors.len() as i32).max(0);
        let conflicts = r
            .conflict_paths
            .iter()
            .map(|path| RunConflictView {
                path: path.clone(),
                title: title_of(path),
            })
            .collect();
        let counts = RunCountsView {
            uploaded: r.uploaded,
            downloaded: r.downloaded,
            merged: r.merged,
            deleted_local: r.deleted_local,
            deleted_remote: r.deleted_remote,
            folders_created: r.folders_created,
            folders_deleted: r.folders_deleted,
            folders_moved: r.folders_moved,
            folders_moved_here: r.folders_moved_here,
            files_moved: r.files_moved,
            files_moved_here: r.files_moved_here,
            conflicts: r.conflicts,
            file_errors: r.file_errors,
            skipped: r.skipped,
        };
        let from = if r.repeats > 1 && r.first_started.is_some() {
            r.first_started.as_ref()
        } else {
            r.started.as_ref()
        };
        let from_ms = from.map_or(0, |t| self.utc_ms_of(t) - 2000);
        let to_ms = r.finished.as_ref().map_or(0, |t| self.utc_ms_of(t) + 2000);

        Some(RunDetailsView {
            row,
            phases,
            stats,
            errors,
            more_errors,
            conflicts,
            error_message: redact(&r.error_message),
            counts,
            from_ms,
            to_ms,
        })
    }
}

impl WorkspaceSync {
    pub(crate) fn open_history(&self) {
        let vault = self.inner.borrow().vault.clone();
        let history = vault.map(|v| {
            let v = v.borrow();
            let dir = v.device_state_path();
            let file = if dir.is_empty() {
                String::new()
            } else {
                format!("{dir}/sync-history.json")
            };
            let store = LocalStore::new(v.fs(), &file);
            SyncHistory::new(Some(store), SyncHistory::DEFAULT_CAPACITY as i32)
        });
        let mut inner = self.inner.borrow_mut();
        inner.history = history;
        if inner.history.is_some() {
            inner.emit(SyncEvent::HistoryChanged);
        }
    }

    pub fn history(&self) -> Vec<HistoryRowView> {
        let inner = self.inner.borrow();
        let Some(history) = &inner.history else {
            return Vec::new();
        };
        history
            .runs()
            .iter()
            .map(|r| inner.history_row(r))
            .collect()
    }

    pub fn last_run(&self) -> Option<HistoryRowView> {
        let inner = self.inner.borrow();
        let first = inner.history.as_ref()?.runs().first()?;
        Some(inner.history_row(first))
    }

    /// Forgets every run, written to the history file at once (as a finished run is): nothing
    /// runs the store's debounce timer, so the cleared runs would otherwise come back in the
    /// next session if this one ended without dropping the store (a killed process).
    pub fn clear_history(&self) {
        let mut inner = self.inner.borrow_mut();
        let changed = inner.history.as_mut().is_some_and(|history| {
            let changed = history.clear();
            if changed && let Some(store) = history.store_mut() {
                store.flush();
            }
            changed
        });
        if changed {
            inner.emit(SyncEvent::HistoryChanged);
        }
    }

    pub fn trigger_text(&self, trigger: &str) -> String {
        self.inner.borrow().trigger_text(trigger)
    }

    pub fn file_error_text(&self, code: &str, status: i32) -> String {
        self.inner.borrow().file_error_text(code, status)
    }

    pub fn folder_counts_text(
        &self,
        created: i32,
        deleted: i32,
        moved: i32,
        moved_here: i32,
    ) -> String {
        self.inner
            .borrow()
            .folder_counts_text(created, deleted, moved, moved_here)
    }

    pub fn file_moves_text(&self, moved: i32, moved_here: i32) -> String {
        self.inner.borrow().file_moves_text(moved, moved_here)
    }

    pub fn run_details(&self, number: i32) -> Option<RunDetailsView> {
        self.inner.borrow().run_details(number)
    }

    pub fn run_details_text(&self, number: i32) -> String {
        let inner = self.inner.borrow();
        let Some(d) = inner.run_details(number) else {
            return String::new();
        };
        let mut lines = vec![
            tr!(
                "brulion::shell::WorkspaceSync",
                "Sync #%1 · %2 · %3",
                number,
                &d.row.started_text,
                &d.row.trigger_text
            ),
            tr!(
                "brulion::shell::WorkspaceSync",
                "Result: %1",
                &d.row.outcome_text
            ),
        ];
        if !d.row.error_text.is_empty() {
            lines.push(d.row.error_text.clone());
        }
        if !d.row.error_code.is_empty() {
            lines.push(tr!(
                "brulion::shell::WorkspaceSync",
                "Code: %1",
                &d.row.error_code
            ));
        }
        if !d.error_message.is_empty() {
            lines.push(tr!(
                "brulion::shell::WorkspaceSync",
                "Details: %1",
                &d.error_message
            ));
        }
        lines.push(tr!(
            "brulion::shell::WorkspaceSync",
            "Duration: %1",
            &d.row.duration_text
        ));
        let c = &d.counts;
        lines.push(tr!(
            "brulion::shell::WorkspaceSync",
            "Sent %1 · downloaded %2 · merged %3 · deleted %4 here, %5 on the server · conflicts %6 · errors %7",
            c.uploaded,
            c.downloaded,
            c.merged,
            c.deleted_local,
            c.deleted_remote,
            c.conflicts,
            c.file_errors
        ));
        let folders = inner.folder_counts_text(
            c.folders_created,
            c.folders_deleted,
            c.folders_moved,
            c.folders_moved_here,
        );
        if !folders.is_empty() {
            lines.push(folders);
        }
        let files = inner.file_moves_text(c.files_moved, c.files_moved_here);
        if !files.is_empty() {
            lines.push(files);
        }
        for p in &d.phases {
            let mut line = format!("  {}: {}", p.text, p.duration_text);
            if !p.detail_text.is_empty() {
                line.push_str(" (");
                line.push_str(&p.detail_text);
                line.push(')');
            }
            lines.push(line);
        }
        lines.push(
            tr!(
                "brulion::shell::WorkspaceSync",
                "Requests: %1, average %2, %3 %4",
                &d.stats.requests_text,
                &d.stats.average_text,
                &d.stats.bytes_text,
                &d.stats.protocol
            )
            .trim()
            .to_owned(),
        );
        for s in &d.stats.slowest {
            lines.push(format!(
                "  {} {} → {} · {}",
                s.method, s.title, s.status, s.ms_text
            ));
        }
        for e in &d.errors {
            lines.push(format!(
                "  ✕ {}: {} [{}] {}",
                e.path, e.text, e.code, e.message
            ));
        }
        for conflict in &d.conflicts {
            lines.push(format!("  ⇄ {}", conflict.path));
        }
        redact(&lines.join("\n"))
    }

    pub fn history_lines(&self, max: usize) -> Vec<String> {
        let inner = self.inner.borrow();
        let Some(history) = &inner.history else {
            return Vec::new();
        };
        history
            .runs()
            .iter()
            .take(max)
            .map(|r| {
                let mut line = format!(
                    "#{} {} · {} · {} · {}",
                    r.number,
                    short_date_time(r.started.as_ref()),
                    inner.trigger_text(sync_trigger_name(r.trigger)),
                    inner.outcome_text(r),
                    inner.duration_text(r.duration_ms)
                );
                if !r.error_code.is_empty() {
                    line.push_str(" · ");
                    line.push_str(&r.error_code);
                }
                line
            })
            .collect()
    }
}

pub(crate) fn on_run_finished(inner_rc: &Rc<RefCell<Inner>>, report: &SyncReport, stalled: bool) {
    {
        let mut inner = inner_rc.borrow_mut();
        inner.suspend_pdf_readers(false);
        if let Some(history) = inner.history.as_mut() {
            history.add_report(report, stalled);
            if let Some(store) = history.store_mut() {
                store.flush();
            }
            inner.emit(SyncEvent::HistoryChanged);
        }
        let folders: Vec<String> = report
            .changes
            .iter()
            .filter(|c| {
                matches!(
                    c.action,
                    SyncAction::CreateFolderLocal | SyncAction::DeleteFolderLocal
                )
            })
            .map(|c| c.path.clone())
            .collect();
        if !folders.is_empty() {
            inner.emit(SyncEvent::FoldersChanged { paths: folders });
        }
        for mv in &report.local_folder_moves {
            inner.emit(SyncEvent::FolderMovedHere {
                from: mv.from.clone(),
                to: mv.to.clone(),
            });
        }
    }
    schedule_live(inner_rc);
}

pub(crate) fn schedule_live(inner_rc: &Rc<RefCell<Inner>>) {
    let runtime = {
        let inner = inner_rc.borrow();
        if inner.live_timer != 0 {
            return;
        }
        Rc::clone(&inner.runtime)
    };
    let weak = Rc::downgrade(inner_rc);
    let handle = runtime.start_timer(
        LIVE_COALESCE_MS,
        Box::new(move || {
            if let Some(rc) = weak.upgrade() {
                rc.borrow_mut().live_timer = 0;
                update_live(&rc);
            }
        }),
    );
    inner_rc.borrow_mut().live_timer = handle;
}

fn start_live_tick(inner_rc: &Rc<RefCell<Inner>>) {
    let runtime = {
        let mut inner = inner_rc.borrow_mut();
        if inner.live_tick_active {
            return;
        }
        inner.live_tick_active = true;
        Rc::clone(&inner.runtime)
    };
    arm_live_tick(inner_rc, &runtime);
}

fn arm_live_tick(inner_rc: &Rc<RefCell<Inner>>, runtime: &Rc<dyn crate::host::SyncRuntime>) {
    let weak = Rc::downgrade(inner_rc);
    let handle = runtime.start_timer(
        LIVE_TICK_MS,
        Box::new(move || {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let active = {
                let mut inner = rc.borrow_mut();
                inner.live_tick_timer = 0;
                inner.live_tick_active
            };
            if active {
                update_live(&rc);
                let (still_active, rt) = {
                    let inner = rc.borrow();
                    (inner.live_tick_active, Rc::clone(&inner.runtime))
                };
                if still_active {
                    arm_live_tick(&rc, &rt);
                }
            }
        }),
    );
    inner_rc.borrow_mut().live_tick_timer = handle;
}

fn stop_live_tick(inner_rc: &Rc<RefCell<Inner>>) {
    let mut inner = inner_rc.borrow_mut();
    inner.live_tick_active = false;
    let mut handle = inner.live_tick_timer;
    inner.live_tick_timer = 0;
    inner.cancel_timer(&mut handle);
}

pub(crate) fn update_live(inner_rc: &Rc<RefCell<Inner>>) {
    let (live, running) = {
        let inner = inner_rc.borrow();
        let running = inner.scheduler.as_ref().is_some_and(|s| s.is_running());
        let live = if running {
            let s = inner.scheduler.as_ref().expect("checked running").status();
            let p = s.progress.clone().unwrap_or_default();
            let phase = progress_phase_id(p.phase);
            let wall = s.run_started.map_or(0, |started| inner.now().ms - started);
            let elapsed = p.elapsed_ms.max(wall).max(0);
            let mut detail = String::new();
            let mut progress = -1.0;
            if p.phase == ProgressPhase::Listing && p.total > 0 {
                detail = tr!(
                    "brulion::shell::WorkspaceSync",
                    "folder %1 of about %2",
                    p.done,
                    p.total
                );
            } else if p.phase == ProgressPhase::Syncing && p.total > 0 {
                detail = tr!(
                    "brulion::shell::WorkspaceSync",
                    "%1 of %2 files checked · changes: %3",
                    p.done,
                    p.total,
                    p.changes
                );
                progress = (f64::from(p.done) / f64::from(p.total)).clamp(0.0, 1.0);
            }
            let titles: Vec<String> = p.active.iter().take(3).map(|path| title_of(path)).collect();
            let trigger = sync_trigger_name(s.trigger);
            let number = inner
                .engine
                .as_ref()
                .filter(|e| e.is_syncing())
                .map_or(0, |e| e.next_run_number() - 1);
            let stall_text = if s.abandoning {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "No answer for too long: the sync is being stopped and will be tried again."
                )
            } else if s.stalled {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "The server has not answered for %1. Brulion waits a little longer, then tries again.",
                    inner.duration_text(s.stalled_ms)
                )
            } else {
                String::new()
            };
            let active_text = if titles.is_empty() {
                String::new()
            } else {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "Now: %1",
                    titles.join(", ")
                )
            };
            Some(LiveSyncView {
                running: true,
                number,
                trigger: trigger.to_owned(),
                trigger_text: inner.trigger_text(trigger),
                phase: phase.to_owned(),
                phase_text: format!("{}…", inner.phase_text(phase)),
                detail_text: detail,
                done: p.done,
                total: p.total,
                progress,
                active: titles,
                active_text,
                elapsed_ms: elapsed,
                elapsed_text: tr!(
                    "brulion::shell::WorkspaceSync",
                    "Running for %1",
                    inner.duration_text(elapsed)
                ),
                bytes_text: if p.bytes_done > 0 {
                    inner.bytes_text(p.bytes_done)
                } else {
                    String::new()
                },
                changes: p.changes,
                errors: p.errors,
                stalled: s.stalled || s.abandoning,
                stall_text,
                waiting_for: s.waiting_for,
                abandoning: s.abandoning,
            })
        } else {
            None
        };
        (live, running)
    };

    if running {
        start_live_tick(inner_rc);
    } else {
        stop_live_tick(inner_rc);
    }

    let mut inner = inner_rc.borrow_mut();
    if live != inner.live {
        inner.live = live;
        inner.emit(SyncEvent::LiveChanged);
    }
    let text = inner.status_text();
    if text != inner.last_status_text {
        inner.last_status_text = text;
        inner.emit(SyncEvent::StatusChanged);
    }
}
