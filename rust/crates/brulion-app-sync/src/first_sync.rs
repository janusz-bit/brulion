//! Initial copy of a device folder into a new notebook before it opens
//! (`devicefolderfirstsync.h`, `devicefolderfirstsync.cpp`): the folder's notes and settings arrive
//! first, with the same `SyncEngine` and device-state bookkeeping that [`crate::WorkspaceSync`]
//! continues with, so nothing written for a new empty notebook gets merged into the folder's
//! existing notes.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_qt::clean_path;
use brulion_sync::http::HttpTransport;
use brulion_sync::{
    FolderDavTransport, FolderStorage, Remote, StoreLocker, SyncEngine, SyncProgress, SyncReport,
    SyncRunOptions, SyncTrigger, WebDavClient, device_folder_id, device_folder_url,
};
use brulion_vault::{LocalStore, Vault, VaultClock, VaultFs};

use crate::host::{SyncRuntime, monotonic_from_runtime, post_from_runtime};
use crate::types::FirstSyncEvent;

struct Inner {
    notebook: String,
    runtime: Rc<dyn SyncRuntime>,
    vault: Option<Rc<RefCell<Vault>>>,
    store: Option<Rc<RefCell<LocalStore>>>,
    transport: Option<Rc<FolderDavTransport>>,
    client: Option<Rc<WebDavClient>>,
    engine: Option<Rc<SyncEngine>>,
    started: bool,
    events: Vec<FirstSyncEvent>,
}

/// Runs the first sync of a new notebook against a device folder before the notebook is opened.
pub struct DeviceFolderFirstSync {
    inner: Rc<RefCell<Inner>>,
}

impl std::fmt::Debug for DeviceFolderFirstSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.inner.borrow();
        f.debug_struct("DeviceFolderFirstSync")
            .field("notebook", &inner.notebook)
            .field("started", &inner.started)
            .finish_non_exhaustive()
    }
}

impl DeviceFolderFirstSync {
    /// Creates a first-sync controller for `notebook` (existing folder) with device state in
    /// `state_dir`, syncing against `storage` (identified by `address`), naming this device
    /// `device` in conflict copies.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        notebook: &str,
        state_dir: &str,
        storage: Rc<dyn FolderStorage>,
        address: &str,
        device: &str,
        fs: Arc<dyn VaultFs>,
        vault_clock: Arc<dyn VaultClock>,
        runtime: Rc<dyn SyncRuntime>,
    ) -> Self {
        let state_clean = if state_dir.is_empty() {
            String::new()
        } else {
            clean_path(state_dir)
        };
        if !state_clean.is_empty() {
            let _ = fs.create_dir_all(&state_clean);
        }
        let store_path = if state_clean.is_empty() {
            String::new()
        } else {
            format!("{state_clean}/store.json")
        };
        let vault = Rc::new(RefCell::new(Vault::new(
            notebook,
            &state_clean,
            Arc::clone(&fs),
            vault_clock,
        )));
        let store = Rc::new(RefCell::new(LocalStore::new(fs, &store_path)));
        let base = device_folder_url(&device_folder_id(address));
        let post = post_from_runtime(&runtime);
        let now_ms = monotonic_from_runtime(&runtime);
        let rt_clock = Rc::clone(&runtime);
        let clock = Rc::new(move || rt_clock.now());
        let transport = Rc::new(FolderDavTransport::new(Some(storage), &base, post.clone()));
        let client = Rc::new(WebDavClient::new(
            &base,
            "device",
            "",
            Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
            post.clone(),
            now_ms.clone(),
        ));
        client.set_list_concurrency(1);
        let remote: Rc<dyn Remote> = Rc::clone(&client) as Rc<dyn Remote>;
        let engine = Rc::new(SyncEngine::new(
            &vault, &remote, &store, device, post, clock, now_ms,
        ));
        engine.set_concurrency(1);

        let inner = Rc::new(RefCell::new(Inner {
            notebook: notebook.to_owned(),
            runtime,
            vault: Some(vault),
            store: Some(store),
            transport: Some(transport),
            client: Some(client),
            engine: Some(Rc::clone(&engine)),
            started: false,
            events: Vec::new(),
        }));

        let weak = Rc::downgrade(&inner);
        engine.on_progress(Box::new(move |p: &SyncProgress| {
            if let Some(rc) = weak.upgrade() {
                rc.borrow_mut().events.push(FirstSyncEvent::Progress {
                    done: p.done,
                    total: p.total,
                });
            }
        }));

        Self { inner }
    }

    /// Optional cross-process store lock for the underlying [`SyncEngine`].
    pub fn set_store_locker(&self, locker: Option<StoreLocker>) {
        let engine = self.inner.borrow().engine.clone();
        if let Some(engine) = engine {
            engine.set_store_locker(locker);
        }
    }

    pub fn notebook(&self) -> String {
        self.inner.borrow().notebook.clone()
    }

    /// Takes queued [`FirstSyncEvent`]s in emission order.
    pub fn take_events(&self) -> Vec<FirstSyncEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    /// Starts the initial copy; [`FirstSyncEvent::Finished`] follows once from the event loop.
    pub fn start(&self) {
        let (vault, engine, runtime, describe, notebook) = {
            let mut inner = self.inner.borrow_mut();
            if inner.started {
                return;
            }
            inner.started = true;
            let describe = inner
                .transport
                .as_ref()
                .and_then(|t| t.storage())
                .map(|s| s.describe())
                .unwrap_or_default();
            (
                inner.vault.clone(),
                inner.engine.clone(),
                Rc::clone(&inner.runtime),
                describe,
                inner.notebook.clone(),
            )
        };
        if let Some(vault) = vault {
            let _ = vault.borrow_mut().open();
        }
        log::info!(
            target: "brulion.sync",
            "Folder sync: the first copy of {describe} into {notebook}"
        );
        let Some(engine) = engine else {
            return;
        };
        let weak = Rc::downgrade(&self.inner);
        let options = SyncRunOptions {
            trigger: SyncTrigger::Manual,
            ..SyncRunOptions::default()
        };
        engine.sync(
            options,
            Some(Box::new(move |report: &SyncReport| {
                let report = report.clone();
                let weak_done = weak.clone();
                runtime.post(Box::new(move || {
                    if let Some(rc) = weak_done.upgrade() {
                        finish(&rc, &report);
                    }
                }));
            })),
        );
    }
}

fn finish(inner: &Rc<RefCell<Inner>>, report: &SyncReport) {
    let ok = !report.failed() && !report.cancelled;
    if ok {
        log::info!(
            target: "brulion.sync",
            "Folder sync: {} file(s) copied from the folder, {} sent to it",
            report.downloaded,
            report.uploaded
        );
    } else {
        log::warn!(
            target: "brulion.sync",
            "Folder sync: the first copy failed ({}): {}",
            report.failure_code(),
            report.failure_message()
        );
    }
    // Tear down engine -> client -> store (flushed) -> vault -> transport outside the borrow.
    let (engine, client, store, vault, transport) = {
        let mut s = inner.borrow_mut();
        let engine = s.engine.take();
        let client = s.client.take();
        let store = s.store.take();
        let vault = s.vault.take();
        let transport = s.transport.take();
        (engine, client, store, vault, transport)
    };
    drop(engine);
    drop(client);
    if let Some(store) = store {
        store.borrow_mut().flush();
        drop(store);
    }
    drop(vault);
    drop(transport);

    inner.borrow_mut().events.push(FirstSyncEvent::Finished {
        ok,
        downloaded: report.downloaded,
        code: report.failure_code().to_owned(),
        message: report.failure_message().to_owned(),
    });
}

impl Drop for DeviceFolderFirstSync {
    fn drop(&mut self) {
        // Engine (it may still run) before client, client before transport.
        let (engine, client, store, vault, transport) = {
            let mut s = self.inner.borrow_mut();
            (
                s.engine.take(),
                s.client.take(),
                s.store.take(),
                s.vault.take(),
                s.transport.take(),
            )
        };
        drop(engine);
        drop(client);
        drop(store);
        drop(vault);
        drop(transport);
    }
}
