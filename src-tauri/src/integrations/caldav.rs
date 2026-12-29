//! CalDAV account discovery, store configuration synchronization, and sync orchestration.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use brulion_caldav::calendarsync::{CalendarRunReport, CalendarSync};
use brulion_caldav::client::{CalDavClient, Discovery};
use brulion_caldav::feed::feed_url;
use brulion_caldav::files::StdFiles;
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarStore, Subscription,
};
use brulion_crypto::sha256_hex;
use brulion_index::{Links, VaultIndex, reads_text};
use brulion_notebook::dialect_config;
use brulion_qurl::Url as QUrl;
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::http::HttpTransport;
use brulion_util::paths as vault_paths;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use tauri::{AppHandle, Manager, Runtime};

use crate::backend::AppBackend;
use crate::paths::{PersistedCalDavConfig, normalize_root_str, validate_root};
use crate::sync::{SyncEventLoop, build_http_client};

use super::config::{validate_caldav_config, validate_http_url};
use super::dto::{CalDavDiscoveredCalendarDto, CalDavSyncResultDto, CalDavTestResultDto};
use super::http::QueuedReqwestHttpTransport;
use super::{DEFAULT_CALDAV_TASK_PAGE, PROBE_TIMEOUT_MS};

pub(super) fn format_caldav_error(err: &WebDavError) -> String {
    match err.code {
        WebDavErrorCode::Auth => {
            "CalDAV authentication failed (401): check username and app password".to_owned()
        }
        WebDavErrorCode::Forbidden => {
            "CalDAV access denied (403): insufficient permissions".to_owned()
        }
        WebDavErrorCode::NotFound => {
            "CalDAV server or calendar collection not found (404)".to_owned()
        }
        WebDavErrorCode::Timeout => "CalDAV connection timed out".to_owned(),
        WebDavErrorCode::Parse => {
            "Server did not return a valid CalDAV / iCalendar response".to_owned()
        }
        WebDavErrorCode::Network => {
            if err.message.is_empty() {
                "Network error: unable to reach CalDAV server".to_owned()
            } else {
                format!("Network error: {}", err.message)
            }
        }
        _ => {
            if err.message.is_empty() {
                format!("CalDAV error (HTTP {})", err.status)
            } else {
                err.message.clone()
            }
        }
    }
}

/// Resolves the device-local base directory for CalDAV calendar caches and ICS subscriptions:
/// `backend.state_dir()` (the parent of `shell-state.json`, i.e. `app_config_dir()` on Linux,
/// macOS, Windows, and Android), falling back to `app_data_dir()` and then `app_config_dir()`
/// when `backend` has no persisted state file.
///
/// CalDAV sync, calendar commands, desktop [`crate::reminders::ReminderEngine`], and Android
/// `reminders_android_caldav_alarms` all share this resolver so every writer and reader addresses
/// the same `CalendarStore` directory.
pub fn caldav_state_dir<R: Runtime>(app: &AppHandle<R>, backend: &AppBackend) -> Option<PathBuf> {
    backend.state_dir().or_else(|| {
        app.path()
            .app_data_dir()
            .or_else(|_| app.path().app_config_dir())
            .ok()
    })
}

/// Resolves the device-local directory storing CalDAV sync caches and ICS feeds for a vault.
pub fn caldav_store_dir(state_dir: Option<&Path>, vault_root: &str, vault_id: &str) -> PathBuf {
    if let Some(dir) = state_dir {
        dir.join("calendars").join(vault_id)
    } else {
        Path::new(vault_root).join(".brulion").join("calendars")
    }
}

/// Discovers CalDAV calendars and task lists using [`CalDavClient`] synchronously on a blocking
/// thread.
pub fn test_caldav_connection_blocking(cfg: &PersistedCalDavConfig) -> CalDavTestResultDto {
    if let Err(message) = validate_caldav_config(cfg) {
        return CalDavTestResultDto {
            ok: false,
            message,
            calendars: Vec::new(),
        };
    }

    let server_url = match validate_http_url(&cfg.server_url, "CalDAV server URL") {
        Ok(u) => u,
        Err(message) => {
            return CalDavTestResultDto {
                ok: false,
                message,
                calendars: Vec::new(),
            };
        }
    };

    let http_client = match build_http_client() {
        Ok(c) => c,
        Err(message) => {
            return CalDavTestResultDto {
                ok: false,
                message,
                calendars: Vec::new(),
            };
        }
    };

    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let transport: Rc<dyn HttpTransport> = Rc::new(QueuedReqwestHttpTransport::new(
        http_client,
        handle,
        lp.post(),
        None,
    ));
    let client = CalDavClient::new(
        transport,
        &QUrl::new(&server_url),
        cfg.username.trim(),
        &cfg.password,
    );
    client.set_timeout(PROBE_TIMEOUT_MS);

    let slot: Rc<RefCell<Option<Discovery>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    client.discover(move |discovery| {
        *sink.borrow_mut() = Some(discovery);
    });
    lp.run_until(|| slot.borrow().is_some());

    let Some(discovery) = slot.borrow_mut().take() else {
        return CalDavTestResultDto {
            ok: false,
            message: "CalDAV discovery did not complete".to_owned(),
            calendars: Vec::new(),
        };
    };

    if discovery.error.is_error() {
        return CalDavTestResultDto {
            ok: false,
            message: format_caldav_error(&discovery.error),
            calendars: Vec::new(),
        };
    }

    let calendars: Vec<CalDavDiscoveredCalendarDto> = discovery
        .calendars
        .iter()
        .map(|cal| CalDavDiscoveredCalendarDto {
            url: cal.url.clone(),
            display_name: if cal.name.trim().is_empty() {
                cal.url.clone()
            } else {
                cal.name.trim().to_owned()
            },
            supports_events: cal.holds_events(),
            supports_tasks: cal.holds_tasks(),
        })
        .collect();

    let message = if calendars.is_empty() {
        "Connected to CalDAV server, but no calendars were advertised".to_owned()
    } else {
        format!("Connected — discovered {} calendar(s)", calendars.len())
    };

    CalDavTestResultDto {
        ok: true,
        message,
        calendars,
    }
}

pub(super) fn ensure_trailing_slash(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.ends_with('/') {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/")
    }
}

pub(super) fn caldav_account_passwords(cfg: &PersistedCalDavConfig) -> HashMap<String, String> {
    let mut map = HashMap::new();
    map.insert("a-primary".to_owned(), cfg.password.clone());
    for acct in &cfg.extra_accounts {
        map.insert(acct.id.clone(), acct.password.clone());
    }
    map
}

pub(super) fn caldav_has_any_sources(cfg: &PersistedCalDavConfig) -> bool {
    let primary_has = !cfg.calendar_url.trim().is_empty()
        || (cfg.sync_tasks_bidirectional && !cfg.task_list_url.trim().is_empty());
    let extra_has = cfg.extra_accounts.iter().any(|a| {
        a.enabled
            && (!a.calendar_url.trim().is_empty()
                || (a.sync_tasks_bidirectional && !a.task_list_url.trim().is_empty()))
    });
    primary_has || extra_has || cfg.ics_feed_urls.iter().any(|u| !u.trim().is_empty())
}

pub(super) fn caldav_any_tasks_bidirectional(cfg: &PersistedCalDavConfig) -> bool {
    let primary_tasks = cfg.sync_tasks_bidirectional
        && (!cfg.task_list_url.trim().is_empty() || !cfg.calendar_url.trim().is_empty());
    let extra_tasks = cfg.extra_accounts.iter().any(|a| {
        a.enabled
            && a.sync_tasks_bidirectional
            && (!a.task_list_url.trim().is_empty() || !a.calendar_url.trim().is_empty())
    });
    primary_tasks || extra_tasks
}

struct AccountCollectionSpec<'a> {
    account_id: &'a str,
    account_label: &'a str,
    server: &'a str,
    username: &'a str,
    addresses: Vec<String>,
    cal_url: &'a str,
    cal_label: &'a str,
    cal_id: &'a str,
    task_url: &'a str,
    task_cal_id: &'a str,
    sync_tasks_bidirectional: bool,
    alarms_enabled: bool,
}

fn push_account_collections(
    prev: &CalendarSettings,
    next: &mut CalendarSettings,
    active_ids: &mut HashSet<String>,
    event_cal_ids: &mut Vec<String>,
    spec: AccountCollectionSpec<'_>,
) -> Result<(), String> {
    let cal_url = spec.cal_url.trim();
    let task_url = spec.task_url.trim();
    let server = spec.server.trim();
    let has_caldav_collection =
        !cal_url.is_empty() || (spec.sync_tasks_bidirectional && !task_url.is_empty());
    if !has_caldav_collection {
        return Ok(());
    }

    let account_server = if !server.is_empty() {
        validate_http_url(server, "CalDAV server URL")?
    } else if !cal_url.is_empty() {
        validate_http_url(cal_url, "Calendar URL")?
    } else {
        validate_http_url(task_url, "Task list URL")?
    };

    next.accounts.push(Account {
        id: spec.account_id.to_owned(),
        server: account_server,
        user: spec.username.trim().to_owned(),
        name: if spec.account_label.trim().is_empty() {
            "CalDAV".to_owned()
        } else {
            spec.account_label.trim().to_owned()
        },
        addresses: spec.addresses,
        ..Account::default()
    });

    let norm_cal_url = if cal_url.is_empty() {
        String::new()
    } else {
        ensure_trailing_slash(&validate_http_url(cal_url, "Calendar URL")?)
    };
    let norm_task_url = if task_url.is_empty() {
        String::new()
    } else {
        ensure_trailing_slash(&validate_http_url(task_url, "Task list URL")?)
    };

    let same_collection = spec.sync_tasks_bidirectional
        && !norm_cal_url.is_empty()
        && (norm_task_url.is_empty() || norm_task_url == norm_cal_url);

    if !norm_cal_url.is_empty() {
        let prev_cal = prev.calendar(spec.cal_id);
        let fallback_name = if !spec.cal_label.trim().is_empty() {
            spec.cal_label.trim().to_owned()
        } else if !spec.account_label.trim().is_empty() {
            spec.account_label.trim().to_owned()
        } else {
            "CalDAV".to_owned()
        };
        let resolved_name = prev_cal
            .map(|c| c.name.clone())
            .filter(|n| !n.is_empty() && n != "CalDAV")
            .unwrap_or(fallback_name);
        let color = prev_cal.map_or_else(String::new, |c| c.color.clone());
        let read_only = prev_cal.is_some_and(|c| c.read_only);
        next.calendars.push(CalendarEntry {
            id: spec.cal_id.to_owned(),
            account: spec.account_id.to_owned(),
            url: norm_cal_url,
            name: resolved_name,
            color,
            read_only,
            show_events: true,
            alarms: spec.alarms_enabled,
            sync_tasks: same_collection,
            task_page: if same_collection {
                DEFAULT_CALDAV_TASK_PAGE.to_owned()
            } else {
                String::new()
            },
            visible: true,
            ..CalendarEntry::default()
        });
        active_ids.insert(spec.cal_id.to_owned());
        event_cal_ids.push(spec.cal_id.to_owned());
    }

    if spec.sync_tasks_bidirectional && !norm_task_url.is_empty() && !same_collection {
        let prev_name = prev
            .calendar(spec.task_cal_id)
            .map(|c| c.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| {
                if spec.account_label.trim().is_empty() {
                    "CalDAV Tasks".to_owned()
                } else {
                    format!("{} Tasks", spec.account_label.trim())
                }
            });
        next.calendars.push(CalendarEntry {
            id: spec.task_cal_id.to_owned(),
            account: spec.account_id.to_owned(),
            url: norm_task_url,
            name: prev_name,
            components: vec!["VTODO".to_owned()],
            show_events: false,
            alarms: false,
            sync_tasks: true,
            task_page: DEFAULT_CALDAV_TASK_PAGE.to_owned(),
            visible: true,
            ..CalendarEntry::default()
        });
        active_ids.insert(spec.task_cal_id.to_owned());
    }

    Ok(())
}

pub fn sync_store_settings_from_config(
    store: &mut CalendarStore,
    cfg: &PersistedCalDavConfig,
) -> Result<Vec<String>, String> {
    let prev = store.settings();
    let mut next = CalendarSettings::default();
    let mut active_ids: HashSet<String> = HashSet::new();
    let mut event_cal_ids: Vec<String> = Vec::new();

    push_account_collections(
        &prev,
        &mut next,
        &mut active_ids,
        &mut event_cal_ids,
        AccountCollectionSpec {
            account_id: "a-primary",
            account_label: "CalDAV",
            server: &cfg.server_url,
            username: &cfg.username,
            addresses: cfg.primary_effective_addresses(),
            cal_url: &cfg.calendar_url,
            cal_label: "",
            cal_id: "c-events",
            task_url: &cfg.task_list_url,
            task_cal_id: "c-tasks",
            sync_tasks_bidirectional: cfg.sync_tasks_bidirectional,
            alarms_enabled: cfg.alarms_enabled,
        },
    )?;

    for acct in &cfg.extra_accounts {
        if !acct.enabled {
            continue;
        }
        let cal_id = format!("c-events-{}", acct.id);
        let task_cal_id = format!("c-tasks-{}", acct.id);
        let acct_label = if acct.label.trim().is_empty() {
            "CalDAV"
        } else {
            acct.label.trim()
        };
        push_account_collections(
            &prev,
            &mut next,
            &mut active_ids,
            &mut event_cal_ids,
            AccountCollectionSpec {
                account_id: &acct.id,
                account_label: acct_label,
                server: &acct.server_url,
                username: &acct.username,
                addresses: acct.effective_addresses(),
                cal_url: &acct.calendar_url,
                cal_label: &acct.calendar_name,
                cal_id: &cal_id,
                task_url: &acct.task_list_url,
                task_cal_id: &task_cal_id,
                sync_tasks_bidirectional: acct.sync_tasks_bidirectional,
                alarms_enabled: acct.alarms_enabled,
            },
        )?;
    }

    for raw_feed in &cfg.ics_feed_urls {
        let trimmed = raw_feed.trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = feed_url(trimmed)
            .map_err(|e| format!("Invalid ICS feed URL '{trimmed}': {e}"))?
            .to_encoded();
        let digest = sha256_hex(normalized.as_bytes());
        let id = format!("s-{}", &digest[..12]);
        if !active_ids.insert(id.clone()) {
            continue;
        }
        let prev_sub = prev.subscription(&id);
        next.subscriptions.push(Subscription {
            id,
            url: normalized,
            name: prev_sub.map_or_else(String::new, |s| s.name.clone()),
            color: prev_sub.map_or_else(String::new, |s| s.color.clone()),
            visible: true,
            alarms: cfg.alarms_enabled,
            ..Subscription::default()
        });
    }

    // Forget any calendars/subscriptions removed from settings.
    for old_cal in &prev.calendars {
        if !active_ids.contains(&old_cal.id) {
            store.forget(&old_cal.id);
        }
    }
    for old_sub in &prev.subscriptions {
        if !active_ids.contains(&old_sub.id) {
            store.forget(&old_sub.id);
        }
    }

    if !store.save_settings(&next) {
        return Err("Could not save CalDAV calendar store settings".to_owned());
    }
    Ok(event_cal_ids)
}

fn build_vault_index(vault: &mut Vault) -> VaultIndex {
    let all_files = vault.files();
    let mut index = VaultIndex::new(dialect_config(vault.config()));
    index.begin_batch(Links::Now);
    for stat in &all_files {
        if vault_paths::is_ignored(&stat.path) || vault_paths::is_conflict_copy(&stat.path) {
            continue;
        }
        if reads_text(&stat.path) {
            let text = vault.read_text(&stat.path).unwrap_or_default();
            index.update(&stat.path, &text);
        } else {
            index.update(&stat.path, "");
        }
    }
    index.end_batch(Links::Now);
    index
}

/// The English fallback text of a finished CalDAV sync (`CalDavSyncResultDto::message`). The
/// interface words the result itself in its language from the counts; this text is for readers
/// that only see the message (logs, scripts) and for the connection's error text, which it never
/// replaces.
pub(super) fn caldav_sync_message(
    failed_sources: u32,
    events: u32,
    tasks: Option<(u32, u32)>,
) -> String {
    let plural = |n: u32, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    if failed_sources > 0 {
        let noun = if failed_sources == 1 {
            "source"
        } else {
            "sources"
        };
        return format!("CalDAV sync finished with {failed_sources} failed {noun}");
    }
    match tasks {
        Some((pulled, pushed)) => format!(
            "Synced {}, tasks ↓{pulled} ↑{pushed}",
            plural(events, "event", "events")
        ),
        None => format!(
            "Synced {}",
            plural(events, "calendar event", "calendar events")
        ),
    }
}

/// Syncs CalDAV calendars, ICS subscriptions, and (optionally) bidirectional CalDAV tasks against
/// `vault_root` synchronously on a blocking thread.
///
/// Returns `(result, vault_changed)`.
pub fn run_caldav_sync_blocking(
    vault_root: &str,
    cfg: &PersistedCalDavConfig,
    state_dir: Option<&Path>,
) -> Result<(CalDavSyncResultDto, bool), String> {
    validate_caldav_config(cfg)?;

    if !caldav_has_any_sources(cfg) {
        return Err(
            "Configure a CalDAV calendar URL, task list URL, or at least one ICS feed URL first"
                .to_owned(),
        );
    }

    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", fs, clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for CalDAV sync: {e}"))?;
    let vault_id = vault.id().to_owned();

    let store_dir = caldav_store_dir(state_dir, &vault_root_norm, &vault_id);
    let store_folder = store_dir.to_string_lossy().into_owned();
    let mut store = CalendarStore::new(&store_folder, Rc::new(StdFiles));
    let event_cal_ids = sync_store_settings_from_config(&mut store, cfg)?;

    // Snapshot existing VEVENT signatures so we can tell VEVENT downloads apart from VTODO task
    // downloads when one CalDAV collection holds both.
    let mut before_vevents: HashMap<(String, String), (String, usize)> = HashMap::new();
    for cal_id in &event_cal_ids {
        let st = store.state(cal_id);
        for (path, res) in &st.resources {
            if res.kind == "VEVENT" {
                before_vevents.insert(
                    (cal_id.clone(), path.clone()),
                    (res.etag.clone(), res.data.len()),
                );
            }
        }
    }

    let any_tasks_bidi = caldav_any_tasks_bidirectional(cfg);
    let index_opt = if any_tasks_bidi {
        Some(Rc::new(RefCell::new(build_vault_index(&mut vault))))
    } else {
        None
    };
    let vault_rc = Rc::new(RefCell::new(vault));
    let store_rc = Rc::new(RefCell::new(store));

    let http_client = build_http_client()?;
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let transport: Rc<dyn HttpTransport> = Rc::new(QueuedReqwestHttpTransport::new(
        http_client,
        handle,
        lp.post(),
        None,
    ));

    let sync = CalendarSync::new(Rc::clone(&store_rc), lp.post());
    sync.set_transports(Some(Rc::clone(&transport)), Some(transport));
    let passwords = caldav_account_passwords(cfg);
    sync.set_passwords(move |account_id| passwords.get(account_id).cloned().unwrap_or_default());
    sync.set_zone(Some(TimeZone::system()));
    sync.set_clock(Timestamp::now);
    if let Some(index_rc) = index_opt.as_ref() {
        sync.set_vault(Some(&vault_rc), Some(index_rc));
    }

    let report_slot: Rc<RefCell<Option<CalendarRunReport>>> = Rc::new(RefCell::new(None));
    let report_sink = Rc::clone(&report_slot);
    sync.run(true, false, move |report| {
        *report_sink.borrow_mut() = Some(report.clone());
    });
    lp.run_until(|| report_slot.borrow().is_some());

    let report = report_slot
        .borrow_mut()
        .take()
        .ok_or_else(|| "CalDAV sync did not produce a report".to_owned())?;

    let mut delta_vevents: i32 = 0;
    let mut total_events_in_store: u32 = 0;
    {
        let st_ref = store_rc.borrow();
        let settings = st_ref.settings();
        for cal in &settings.calendars {
            if !cal.show_events {
                continue;
            }
            let st = st_ref.state(&cal.id);
            let mut seen_paths: HashSet<&str> = HashSet::new();
            for (path, res) in &st.resources {
                if res.kind == "VEVENT" {
                    total_events_in_store = total_events_in_store.saturating_add(1);
                    seen_paths.insert(path.as_str());
                    let changed = before_vevents
                        .get(&(cal.id.clone(), path.clone()))
                        .is_none_or(|(etag, len)| etag != &res.etag || *len != res.data.len());
                    if changed {
                        delta_vevents += 1;
                    }
                }
            }
            for (cid, path) in before_vevents.keys() {
                if cid == &cal.id && !seen_paths.contains(path.as_str()) {
                    delta_vevents += 1;
                }
            }
        }
        for sub in &settings.subscriptions {
            let meta = st_ref.feed_meta(&sub.id);
            total_events_in_store = total_events_in_store
                .saturating_add(u32::try_from(meta.events.max(0)).unwrap_or(0));
        }
    }

    let tasks_pulled = if any_tasks_bidi {
        u32::try_from((report.downloaded - delta_vevents).max(0)).unwrap_or(0)
    } else {
        0
    };
    let tasks_pushed = if any_tasks_bidi {
        u32::try_from(report.uploaded.max(0)).unwrap_or(0)
    } else {
        0
    };
    let vault_changed = !report.changed_notes.is_empty();

    let ok = report.failed.is_empty() && !report.error.is_error();
    let failed_sources = if !ok && !report.error.is_error() {
        u32::try_from(report.failed.len()).unwrap_or(u32::MAX)
    } else {
        0
    };
    let message = if !ok && report.error.is_error() {
        format_caldav_error(&report.error)
    } else {
        caldav_sync_message(
            failed_sources,
            total_events_in_store,
            any_tasks_bidi.then_some((tasks_pulled, tasks_pushed)),
        )
    };

    Ok((
        CalDavSyncResultDto {
            ok,
            events_synced: total_events_in_store,
            tasks_pulled,
            tasks_pushed,
            tasks_synced: any_tasks_bidi,
            failed_sources,
            message,
        },
        vault_changed,
    ))
}
