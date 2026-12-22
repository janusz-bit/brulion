//! Where the device state of a notebook lives, and the move of an older place's state into it.
//!
//! A notebook's device state — the version history (`history/`), the local store
//! (`store.json`), the App Lock's file (`applock.json`), the index cache (`index-cache.bin`) — is
//! this device's alone: never synced, never among the notes. A host with a data folder of its own
//! (the Tauri app: [`DeviceStateConfig`]) keeps it in `<app data>/vaults/<vault id>`
//! ([`brulion_notebook::device_state_path`]), the folder `brulion-cli` uses for the same notebook,
//! so the two share the history, the store, the index cache and the command line's write lock. A
//! host without one (the browser build, whose notebook lives in memory; tests) keeps it in the
//! notebook's own `.brulion/state` ([`vault_device_state_dir`]).
//!
//! Up to version 0.48 the app kept it in `<notebook>/.brulion/state` on every host. Opening a
//! notebook moves what is there into the app's data folder ([`adopt_notebook_state`]): the
//! history is merged with the one `brulion-cli` wrote, the store's keys are added to the ones
//! there, every other file moves unless the folder holds one of its name already. Nothing in the
//! app's data folder is ever replaced, and what cannot be moved stays where it was for the next
//! open.

use std::sync::Arc;

use brulion_notebook::device_state_path;
use brulion_vault::util::{is_leftover_temp_name, save_atomically};
use brulion_vault::{History, LocalStore, VaultClock, VaultFs};

use crate::index_cache::INDEX_CACHE_FILE;
use crate::lifecycle::vault_device_state_dir;

/// Files in a notebook's `.brulion/state` that are not the shell's device state and stay there:
/// the Tauri host's semantic search index, which it reads and writes by the notebook's path.
const STAYS_IN_NOTEBOOK: [&str; 2] = ["semantic-index.bin", "semantic-meta.json"];

/// A host's data folder for the device state of its notebooks ([`crate::ShellConfig`]'s
/// `device_state`; `None` keeps each notebook's state in its own `.brulion/state`: the browser
/// build, tests).
#[derive(Clone)]
pub struct DeviceStateConfig {
    /// The app's data folder (absolute, "/" separators): a notebook's state is
    /// `<app_data_dir>/vaults/<vault id>`. On a computer it is the one `brulion-cli` computes
    /// (`brulion_ipc::profile::app_data_dir`), so both use one folder for a notebook.
    pub app_data_dir: String,
    /// Called with a notebook's state folder before the notebook is opened on it: the host makes
    /// the folder and closes it to the device's other users
    /// (`brulion_notebook::keep_device_state_private`) — the shell itself touches the disk only
    /// through its `VaultFs`. `None`: the folder is made as any other.
    pub keep_private: Option<fn(&str)>,
}

impl DeviceStateConfig {
    /// The device state kept in `app_data_dir`, its folders made as any other.
    pub fn in_app_data(app_data_dir: impl Into<String>) -> Self {
        Self {
            app_data_dir: app_data_dir.into(),
            keep_private: None,
        }
    }
}

impl std::fmt::Debug for DeviceStateConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceStateConfig")
            .field("app_data_dir", &self.app_data_dir)
            .field("keep_private", &self.keep_private.is_some())
            .finish()
    }
}

/// `<app data>/vaults/<vault id>` for the notebook at `clean_root`: `None` when the host named
/// no data folder, and for a notebook that holds the app's data folder (its state would lie
/// among its notes).
fn app_data_state_dir(
    fs: &dyn VaultFs,
    config: Option<&DeviceStateConfig>,
    clean_root: &str,
) -> Option<String> {
    let app_data_dir = config?.app_data_dir.trim();
    if app_data_dir.is_empty() {
        return None;
    }
    let dir = device_state_path(fs, app_data_dir, clean_root);
    let notebook_prefix = format!("{}/", clean_root.trim_end_matches('/'));
    (!dir.starts_with(&notebook_prefix)).then_some(dir)
}

/// The device state folder of the notebook at `clean_root`, made when it is missing:
/// `<app data>/vaults/<vault id>` when the host named its data folder, else the notebook's own
/// `.brulion/state` — also when the folder cannot be made in the app's data folder (the
/// notebook's history must not fail with it).
pub(crate) fn resolve_device_state_dir(
    fs: &dyn VaultFs,
    config: Option<&DeviceStateConfig>,
    clean_root: &str,
) -> String {
    let in_notebook = vault_device_state_dir(clean_root);
    let Some(dir) = app_data_state_dir(fs, config, clean_root) else {
        return in_notebook;
    };
    if let Some(keep_private) = config.and_then(|config| config.keep_private) {
        keep_private(&dir);
    }
    if fs.create_dir_all(&dir) {
        dir
    } else {
        in_notebook
    }
}

/// The folder the app's data holds of the notebook at `clean_root`, for a notebook whose files
/// are about to be deleted: its state goes with them ([`remove_state_of_deleted_notebook`]).
/// Asked before the files go — the vault's id is that of the folder as it is on disk. `None`
/// when the state is in the notebook itself (deleted with it) or there is none.
pub(crate) fn state_of_notebook_to_delete(
    fs: &dyn VaultFs,
    config: Option<&DeviceStateConfig>,
    clean_root: &str,
) -> Option<String> {
    app_data_state_dir(fs, config, clean_root).filter(|dir| {
        fs.metadata(dir)
            .is_some_and(|m| m.is_dir() && !m.is_symlink)
    })
}

/// Every file the local store of the notebook at `clean_root` can be kept in: in the app's data
/// and in the notebook's own `.brulion/state`. Made of paths only: nothing is created.
pub(crate) fn store_files_of_notebook(
    fs: &dyn VaultFs,
    config: Option<&DeviceStateConfig>,
    clean_root: &str,
) -> Vec<String> {
    let mut files = vec![format!("{}/store.json", vault_device_state_dir(clean_root))];
    if let Some(dir) = app_data_state_dir(fs, config, clean_root) {
        files.push(format!("{dir}/store.json"));
    }
    files
}

/// Removes the device state of a notebook whose files were deleted: its history holds the
/// notes' earlier versions, and a notebook made at that path later must not inherit its store
/// or its App Lock.
pub(crate) fn remove_state_of_deleted_notebook(fs: &dyn VaultFs, state_dir: &str) {
    if !fs.remove_dir_all(state_dir) {
        log::warn!("cannot remove the device state of a deleted notebook: {state_dir}");
    }
}

/// Moves the device state an earlier version left in the notebook's own `.brulion/state` into
/// `state_dir` (see the module's comment). A no-op when `state_dir` is that folder or nothing is
/// there. Returns what could not be moved (English, for the host's log).
pub(crate) fn adopt_notebook_state(
    fs: &Arc<dyn VaultFs>,
    clock: &Arc<dyn VaultClock>,
    clean_root: &str,
    state_dir: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    let old = vault_device_state_dir(clean_root);
    // (A link in its place was put there by the user: where it leads is not ours to empty.)
    if old == state_dir
        || !fs
            .metadata(&old)
            .is_some_and(|m| m.is_dir() && !m.is_symlink)
    {
        return problems;
    }
    let names = match fs.read_dir(&old) {
        Ok(names) => names,
        Err(error) => {
            problems.push(format!("Cannot list {old}: {error}"));
            return problems;
        }
    };
    for name in names {
        let from = format!("{old}/{name}");
        let to = format!("{state_dir}/{name}");
        if name == INDEX_CACHE_FILE || is_leftover_temp_name(&name) {
            // Not moved: the cache is built again from the notes (another version's is not read
            // anyway), and a temporary file is what an interrupted write left.
            if fs.metadata(&from).is_some_and(|m| m.is_file()) {
                fs.remove_file(&from);
            }
        } else if STAYS_IN_NOTEBOOK.contains(&name.as_str()) {
            // The host's own file, read by the notebook's path.
        } else if name == "history" {
            adopt_history(fs, clock, &from, &to, &mut problems);
        } else if name == "store.json" {
            adopt_store(fs, &from, &to, &mut problems);
        } else {
            move_entry(&**fs, &from, &to, &mut problems);
        }
    }
    // (Removed only when nothing is left in it.)
    fs.remove_dir(&old);
    problems
}

/// The version history in `from` joins the one in `to`: the folder moves whole when `to` has
/// none, else each path's versions are merged in the order of their times.
fn adopt_history(
    fs: &Arc<dyn VaultFs>,
    clock: &Arc<dyn VaultClock>,
    from: &str,
    to: &str,
    problems: &mut Vec<String>,
) {
    if !fs
        .metadata(from)
        .is_some_and(|m| m.is_dir() && !m.is_symlink)
    {
        return;
    }
    if fs.metadata(to).is_none() && fs.rename(from, to) {
        return;
    }
    let history = History::new(Arc::clone(fs), Arc::clone(clock), to);
    if !history.adopt(from) {
        problems.push(format!(
            "Cannot move the version history in {from}: {}",
            history.error_string()
        ));
        return;
    }
    for folder in [format!("{from}/index"), format!("{from}/objects")] {
        fs.remove_dir(&folder);
    }
    fs.remove_dir(from);
}

/// The local store in `from` joins the one in `to`: the file moves when `to` has none, else the
/// keys only `from` has are added (`brulion-cli` wrote a store for this notebook; a key both
/// have keeps the value in `to`).
fn adopt_store(fs: &Arc<dyn VaultFs>, from: &str, to: &str, problems: &mut Vec<String>) {
    if !fs
        .metadata(from)
        .is_some_and(|m| m.is_file() && !m.is_symlink)
    {
        return;
    }
    if fs.metadata(to).is_none() {
        move_entry(&**fs, from, to, problems);
        return;
    }
    let old = LocalStore::new(Arc::clone(fs), from);
    let mut store = LocalStore::new(Arc::clone(fs), to);
    for key in old.keys("") {
        if !store.contains(&key) {
            store.set(&key, old.get(&key));
        }
    }
    drop(old);
    if store.flush() {
        fs.remove_file(from);
    } else {
        problems.push(format!(
            "Cannot add the local store {from} to {to}: {}",
            store.error_string()
        ));
    }
}

/// Moves the file or folder `from` to `to`, never over what is at `to` already: such a file is
/// left where it was. A link is left too (it may lead anywhere).
fn move_entry(fs: &dyn VaultFs, from: &str, to: &str, problems: &mut Vec<String>) {
    let Some(meta) = fs.metadata(from) else {
        return;
    };
    if meta.is_symlink {
        return;
    }
    if meta.is_dir() {
        if fs.metadata(to).is_none() && fs.rename(from, to) {
            return;
        }
        if !fs.create_dir_all(to) {
            problems.push(format!("Cannot create {to}"));
            return;
        }
        match fs.read_dir(from) {
            Ok(names) => {
                for name in names {
                    move_entry(
                        fs,
                        &format!("{from}/{name}"),
                        &format!("{to}/{name}"),
                        problems,
                    );
                }
                fs.remove_dir(from);
            }
            Err(error) => problems.push(format!("Cannot list {from}: {error}")),
        }
        return;
    }
    if !meta.is_file() || fs.metadata(to).is_some() || fs.rename(from, to) {
        return;
    }
    // Another file system (a notebook on a card, the app's data in the home folder): written
    // there whole, then removed here.
    match fs.read(from, u64::MAX) {
        Ok(Some(bytes)) => match save_atomically(fs, to, &bytes) {
            Ok(()) => {
                fs.remove_file(from);
            }
            Err(error) => problems.push(format!("Cannot write {to}: {error}")),
        },
        Ok(None) => problems.push(format!("Cannot read {from}")),
        Err(error) => problems.push(format!("Cannot read {from}: {error}")),
    }
}
