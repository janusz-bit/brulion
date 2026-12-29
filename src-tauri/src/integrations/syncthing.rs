//! Syncthing live daemon status and `.stignore` generation helpers.

use std::cell::RefCell;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use brulion_sync::http::{HttpTransport, TransportResponse};
use brulion_sync::request::NowMs;
use brulion_sync::syncthing::{
    SyncthingClient, SyncthingError, SyncthingFolder, SyncthingStatus, stignore_template,
};

use crate::paths::{
    PersistedSyncthingConfig, TEMP_PREFIX, err, io_err, normalize_root_str, validate_root,
};
use crate::sync::{SyncEventLoop, build_http_client};

use super::config::validate_syncthing_config;
use super::dto::{SyncthingStatusDto, SyncthingStignoreResultDto};
use super::http::{QueuedReqwestHttpTransport, TransportObserver};
use super::{PROBE_TIMEOUT_MS, STIGNORE_WRITE_SEQ};

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct SyncthingFileCounts {
    pub(super) need_files: u64,
    pub(super) global_files: u64,
}

pub(super) fn syncthing_counts_observer(
    counts: Rc<RefCell<SyncthingFileCounts>>,
) -> TransportObserver {
    Rc::new(move |url: &str, resp: &TransportResponse| {
        if !url.contains("/rest/db/status") || !(200..300).contains(&resp.status) {
            return;
        }
        if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&resp.body) {
            let need_files = val
                .get("needFiles")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let global_files = val
                .get("globalFiles")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            *counts.borrow_mut() = SyncthingFileCounts {
                need_files,
                global_files,
            };
        }
    })
}

fn current_home_dir() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

pub(super) fn query_syncthing_status_with_transport(
    cfg: &PersistedSyncthingConfig,
    vault_root: Option<&str>,
    transport: Rc<dyn HttpTransport>,
    lp: &Rc<SyncEventLoop>,
    counts: &Rc<RefCell<SyncthingFileCounts>>,
) -> SyncthingStatusDto {
    let api_url = match validate_syncthing_config(cfg) {
        Ok(u) => u,
        Err(message) => {
            return SyncthingStatusDto {
                ok: false,
                state: "offline".to_owned(),
                folder_id: cfg.folder_id.clone(),
                folder_label: String::new(),
                completion_percent: 0.0,
                need_files: 0,
                global_files: 0,
                need_bytes: 0,
                global_bytes: 0,
                connected_devices: 0,
                errors: 0,
                message,
            };
        }
    };

    let started = Instant::now();
    let now_ms: NowMs =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let client = SyncthingClient::new(
        cfg.api_key.trim(),
        Some(transport),
        &api_url,
        lp.post(),
        now_ms,
    );
    client.set_timeout(PROBE_TIMEOUT_MS);
    let home = current_home_dir();
    if !home.is_empty() {
        client.set_home(&home);
    }

    let mut folder_id = cfg.folder_id.trim().to_owned();
    let mut folder_label = String::new();

    if folder_id.is_empty()
        && let Some(root) = vault_root.filter(|r| !r.trim().is_empty())
    {
        type FolderLookupResult = (Option<SyncthingFolder>, SyncthingError);
        let slot: Rc<RefCell<Option<FolderLookupResult>>> = Rc::new(RefCell::new(None));
        let sink = Rc::clone(&slot);
        client.find_folder_for_path(
            root,
            Box::new(move |res| {
                *sink.borrow_mut() = Some(res);
            }),
        );
        lp.run_until(|| slot.borrow().is_some());
        if let Some((Some(found), err)) = slot.borrow_mut().take()
            && !err.is_error()
        {
            folder_id = found.id;
            folder_label = found.label;
        }
    }

    let status_slot: Rc<RefCell<Option<SyncthingStatus>>> = Rc::new(RefCell::new(None));
    let status_sink = Rc::clone(&status_slot);
    client.status(
        &folder_id,
        Box::new(move |st| {
            *status_sink.borrow_mut() = Some(st);
        }),
    );
    lp.run_until(|| status_slot.borrow().is_some());

    let Some(st) = status_slot.borrow_mut().take() else {
        return SyncthingStatusDto {
            ok: false,
            state: "offline".to_owned(),
            folder_id,
            folder_label,
            completion_percent: 0.0,
            need_files: 0,
            global_files: 0,
            need_bytes: 0,
            global_bytes: 0,
            connected_devices: 0,
            errors: 0,
            message: "Syncthing status request did not complete".to_owned(),
        };
    };

    let file_counts = *counts.borrow();
    let ok = st.state != "offline" && st.error.is_empty();
    let connected_devices = u32::try_from(st.connected.unwrap_or(0).max(0)).unwrap_or(0);
    let errors = u32::try_from(st.errors.max(0)).unwrap_or(0);
    let need_bytes = u64::try_from(st.need_bytes.max(0)).unwrap_or(0);
    let global_bytes = u64::try_from(st.global_bytes.max(0)).unwrap_or(0);

    let resolved_folder_id = if st.folder_id.is_empty() {
        folder_id
    } else {
        st.folder_id
    };
    let message = if !ok {
        if st.error.is_empty() {
            format!("Syncthing is not reachable at {api_url}")
        } else {
            st.error
        }
    } else if resolved_folder_id.is_empty() {
        format!(
            "Syncthing daemon reachable ({connected_devices} connected peer(s); no matching folder detected)"
        )
    } else {
        format!(
            "Folder '{resolved_folder_id}': {} ({:.1}% in sync, {connected_devices} connected peer(s))",
            st.state, st.completion
        )
    };

    SyncthingStatusDto {
        ok,
        state: st.state,
        folder_id: resolved_folder_id,
        folder_label,
        completion_percent: st.completion,
        need_files: file_counts.need_files,
        global_files: file_counts.global_files,
        need_bytes,
        global_bytes,
        connected_devices,
        errors,
        message,
    }
}

/// Polls live Syncthing daemon/folder status synchronously on a blocking thread.
pub fn query_syncthing_status_blocking(
    cfg: &PersistedSyncthingConfig,
    vault_root: Option<&str>,
) -> SyncthingStatusDto {
    let http_client = match build_http_client() {
        Ok(c) => c,
        Err(message) => {
            return SyncthingStatusDto {
                ok: false,
                state: "offline".to_owned(),
                folder_id: cfg.folder_id.clone(),
                folder_label: String::new(),
                completion_percent: 0.0,
                need_files: 0,
                global_files: 0,
                need_bytes: 0,
                global_bytes: 0,
                connected_devices: 0,
                errors: 0,
                message,
            };
        }
    };
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
    let observer = syncthing_counts_observer(Rc::clone(&counts));
    let transport: Rc<dyn HttpTransport> = Rc::new(QueuedReqwestHttpTransport::new(
        http_client,
        handle,
        lp.post(),
        Some(observer),
    ));
    query_syncthing_status_with_transport(cfg, vault_root, transport, &lp, &counts)
}

/// Returns whether `<vault>/.stignore` exists in `vault_root`.
pub fn vault_has_stignore(vault_root: Option<&str>) -> bool {
    let Some(root) = vault_root else {
        return false;
    };
    let Ok(path) = validate_root(root) else {
        return false;
    };
    path.join(".stignore").is_file()
}

/// Writes Brulion's recommended Syncthing `.stignore` template to `<vault>/.stignore`, refusing to
/// overwrite an existing file unless `overwrite` is `true`.
pub fn write_stignore_to_vault(
    vault_root: &str,
    overwrite: bool,
) -> Result<SyncthingStignoreResultDto, String> {
    let vault_path = validate_root(vault_root)?;
    let target = vault_path.join(".stignore");
    let target_str = normalize_root_str(&target.to_string_lossy());
    let already_existed = target.exists();
    if already_existed && !overwrite {
        return Ok(SyncthingStignoreResultDto {
            written: false,
            path: target_str,
            already_existed: true,
        });
    }

    let content = stignore_template();
    let pid = std::process::id();
    let mut tmp_path = None;
    let mut file = None;
    for _ in 0..32 {
        let seq = STIGNORE_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = vault_path.join(format!("{TEMP_PREFIX}stignore-{pid}-{seq}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => {
                tmp_path = Some(candidate);
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_err(&e, &candidate.to_string_lossy())),
        }
    }
    let (tmp_path, mut file) = match (tmp_path, file) {
        (Some(p), Some(f)) => (p, f),
        _ => {
            return Err(err(
                "EEXIST",
                "could not allocate temporary .stignore file",
                &target_str,
            ));
        }
    };

    let write_res = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &tmp_path.to_string_lossy()));
    }
    if let Err(e) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &target_str));
    }

    Ok(SyncthingStignoreResultDto {
        written: true,
        path: target_str,
        already_existed,
    })
}
