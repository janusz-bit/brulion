//! Which RPC methods are about the open notebook, for a host with more than one window.
//!
//! One notebook is open at a time, and a window can outlive its own (a note's window whose text
//! could not be saved). The names in a call, such as a page's id, mean something in one notebook
//! only, so a host lets such a window call the few methods here and refuses the rest with
//! [`crate::RpcError::other_vault`] (docs/TAURI.md "Each window has its notebook").

/// The methods that answer the same whichever notebook is open: the app's lock, and those that
/// choose the notebook and name it themselves. `tests/notebook_scope.rs` puts every method of the
/// table on one side; a method that is on neither is taken for one about the notebook.
const ABOUT_THE_APP: &[&str] = &[
    "lock.status",
    "lock.unlock",
    "lock.lock",
    "lock.activity",
    "vault.open",
    "vault.create",
    "vault.delete",
    "vault.openDocs",
];

/// Whether a call of `method` reads or writes the notebook that is open.
pub fn is_about_open_notebook(method: &str) -> bool {
    !ABOUT_THE_APP.contains(&method)
}

/// Whether two paths of a notebook, as the shell reports them, name the same one.
pub fn is_same_notebook(a: &str, b: &str) -> bool {
    crate::shell::same_root_path(a, b)
}
