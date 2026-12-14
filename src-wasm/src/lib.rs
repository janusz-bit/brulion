//! Standalone browser WebAssembly shell (`brulion-wasm`) wrapping Brulion's shared pure-Rust
//! [`brulion_app_shell::AppShell`] over [`brulion_vault::MemFs`] and [`clock::BrowserClock`].
//!
//! - On native targets (`cargo test`, `cargo clippy --all-targets`), [`bridge::BrowserShell`],
//!   [`clock::BrowserClock`], and [`demo`] compile and run without any browser runtime.
//! - On `wasm32-unknown-unknown`, `WasmAppShell` and `install_global_bridge` expose the
//!   `wasm-bindgen` API matching `web/src/rpc/transports/wasm.ts`'s `WasmBridge` contract 1:1.

#![forbid(unsafe_code)]

pub mod bridge;
pub mod clock;
pub mod demo;

pub use bridge::{BrowserShell, SNAPSHOT_VERSION, SnapshotEntry, VaultFileEntry, VaultSnapshot};
pub use clock::BrowserClock;
pub use demo::{DEFAULT_BACKUPS_FOLDER, DEFAULT_VAULT_PATH, parse_language, seed_demo_vault};

/// Build identifier baked into this `brulion-wasm` binary at compile time
/// (`BRULION_WASM_BUILD_ID`, falling back to `CARGO_PKG_VERSION`). Used by the browser frontend
/// at boot to confirm that the loaded WASM shell matches the active frontend build.
pub const BUILD_ID: &str = match option_env!("BRULION_WASM_BUILD_ID") {
    Some(id) if !id.is_empty() => id,
    _ => env!("CARGO_PKG_VERSION"),
};

/// Returns the compile-time build identifier embedded in this `brulion-wasm` binary.
pub const fn build_id() -> &'static str {
    BUILD_ID
}

#[cfg(target_arch = "wasm32")]
mod wasm_api {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    use js_sys::Function;
    use wasm_bindgen::prelude::*;

    use crate::bridge::BrowserShell;

    /// Browser WebAssembly shell wrapping [`BrowserShell`] (`brulion-app-shell` over `MemFs`).
    ///
    /// Matches `web/src/rpc/transports/wasm.ts`'s `WasmBridge` contract:
    /// - `rpc(method, paramsJson)` dispatches any of the 133 typed JSON-RPC methods and
    ///   immediately delivers drained `ShellEvent` JSON payloads to subscribed JS listeners.
    /// - `subscribe(callback)` / `unsubscribe(id)` manage reactive event listeners.
    /// - `export_snapshot()` / `import_snapshot(snapshotJson)` persist and restore the full
    ///   in-memory vault for IndexedDB, OPFS, or `localStorage`.
    #[wasm_bindgen]
    #[derive(Debug)]
    pub struct WasmAppShell {
        inner: BrowserShell,
        next_listener_id: u32,
        listeners: BTreeMap<u32, Function>,
    }

    #[wasm_bindgen]
    impl WasmAppShell {
        /// Create a new browser shell seeded with a localized starter notebook (`/brulion-web`).
        #[wasm_bindgen(constructor)]
        pub fn new(language: Option<String>) -> Result<WasmAppShell, JsValue> {
            let lang = language.as_deref().unwrap_or("pl");
            let inner = BrowserShell::try_new_demo(lang).map_err(|err| JsValue::from_str(&err))?;
            Ok(Self {
                inner,
                next_listener_id: 1,
                listeners: BTreeMap::new(),
            })
        }

        /// Dispatch a JSON-RPC request and immediately invoke every subscribed listener with any
        /// `ShellEvent` JSON payloads emitted during the call.
        pub fn rpc(&mut self, method: &str, params_json: &str) -> Result<String, JsValue> {
            let response = self
                .inner
                .rpc_json_structured(method, params_json)
                .map_err(rpc_error_to_js)?;
            let (events, callbacks) = self.take_pending_dispatch();
            dispatch_callbacks(events, callbacks);
            Ok(response)
        }

        /// Register a JS event listener `(eventJson: string) => void` and return its listener id.
        pub fn subscribe(&mut self, callback: Function) -> u32 {
            let id = self.next_listener_id;
            self.next_listener_id = self.next_listener_id.wrapping_add(1).max(1);
            self.listeners.insert(id, callback);
            id
        }

        /// Remove a previously registered JS event listener by id.
        pub fn unsubscribe(&mut self, id: u32) {
            self.listeners.remove(&id);
        }

        /// Serialize all files in the in-memory vault as a JSON snapshot (`utf8` / `base64`).
        pub fn export_snapshot(&self) -> Result<String, JsValue> {
            self.inner
                .export_snapshot_json()
                .map_err(|err| JsValue::from_str(&err))
        }

        /// Restore a previously exported JSON snapshot into the in-memory vault, rebuild the live
        /// `VaultIndex`, and notify subscribed listeners with `vault.changed`.
        pub fn import_snapshot(&mut self, snapshot_json: &str) -> Result<(), JsValue> {
            self.inner
                .import_snapshot_json(snapshot_json)
                .map_err(|err| JsValue::from_str(&err))?;
            let (events, callbacks) = self.take_pending_dispatch();
            dispatch_callbacks(events, callbacks);
            Ok(())
        }

        /// Read the raw ZIP bytes of a backup stored in `DEFAULT_BACKUPS_FOLDER`.
        pub fn read_backup_bytes(&self, backup_name: &str) -> Result<Vec<u8>, JsValue> {
            self.inner
                .read_backup_bytes(backup_name)
                .map_err(|err| JsValue::from_str(&err))
        }

        /// List all syncable files in the active user vault as a JSON array of
        /// `{ path, size, mtime }`.
        pub fn list_vault_files(&self) -> Result<String, JsValue> {
            self.inner
                .list_vault_files_json()
                .map_err(|err| JsValue::from_str(&err))
        }

        /// Read raw bytes of a syncable relative file from the active user vault (`undefined` when
        /// absent).
        pub fn read_vault_file(&self, rel_path: &str) -> Result<Option<Vec<u8>>, JsValue> {
            self.inner
                .read_vault_file_bytes(rel_path)
                .map_err(|err| JsValue::from_str(&err))
        }

        /// Write raw bytes to an exact syncable relative path inside the active user vault.
        pub fn write_vault_file(&mut self, rel_path: &str, bytes: &[u8]) -> Result<(), JsValue> {
            self.inner
                .write_vault_file_bytes(rel_path, bytes)
                .map_err(|err| JsValue::from_str(&err))
        }

        /// Delete a syncable relative file from the active user vault.
        pub fn delete_vault_file(&mut self, rel_path: &str) -> Result<bool, JsValue> {
            self.inner
                .delete_vault_file(rel_path)
                .map_err(|err| JsValue::from_str(&err))
        }

        /// Re-open the active user vault so `VaultIndex` and listeners reflect batch file updates.
        pub fn reload_vault(&mut self) -> Result<(), JsValue> {
            self.inner
                .reload_active_vault()
                .map_err(|err| JsValue::from_str(&err))?;
            let (events, callbacks) = self.take_pending_dispatch();
            dispatch_callbacks(events, callbacks);
            Ok(())
        }

        /// Monotonic revision counter covering filesystem writes and in-memory shell settings/state
        /// changes, used by JS persistence to detect dirty state reliably.
        pub fn persistence_revision(&self) -> f64 {
            self.inner.persistence_revision() as f64
        }

        /// Return the compile-time build identifier baked into this WASM shell binary.
        pub fn build_id(&self) -> String {
            crate::BUILD_ID.to_string()
        }

        /// Clear all event listeners and close the active in-memory vault.
        pub fn dispose(&mut self) {
            self.listeners.clear();
            let _ = self.inner.rpc_json("vault.close", "{}");
            let _ = self.inner.drain_events_json();
        }
    }

    /// Return the compile-time build identifier baked into this WASM shell binary so the frontend
    /// can verify compatibility before instantiating [`WasmAppShell`].
    #[wasm_bindgen]
    pub fn wasm_build_id() -> String {
        crate::BUILD_ID.to_string()
    }

    impl WasmAppShell {
        fn take_pending_dispatch(&mut self) -> (Vec<String>, Vec<Function>) {
            let events = self.inner.drain_events_json();
            if events.is_empty() || self.listeners.is_empty() {
                return (Vec::new(), Vec::new());
            }
            let callbacks = self.listeners.values().cloned().collect();
            (events, callbacks)
        }
    }

    fn rpc_error_to_js(err: brulion_app_shell::RpcError) -> JsValue {
        let json = serde_json::to_string(&err).unwrap_or_else(|_| err.to_string());
        JsValue::from_str(&json)
    }

    fn bridge_error_js(code: &str, message: &str) -> JsValue {
        rpc_error_to_js(brulion_app_shell::RpcError::new(code, message))
    }

    fn dispatch_callbacks(events: Vec<String>, callbacks: Vec<Function>) {
        if events.is_empty() || callbacks.is_empty() {
            return;
        }
        for event_json in events {
            let arg = JsValue::from_str(&event_json);
            for callback in &callbacks {
                let _ = callback.call1(&JsValue::NULL, &arg);
            }
        }
    }

    /// Attach `shell` onto `globalThis.__BRULION_WASM__` with the exact `WasmBridge` interface
    /// expected by `web/src/rpc/transports/wasm.ts`:
    ///
    /// - `rpc(method: string, paramsJson: string): string`
    /// - `subscribe(listener: (eventJson: string) => void): () => void`
    /// - `dispose(): void`
    /// - `exportSnapshot(): string`
    /// - `importSnapshot(snapshotJson: string): void`
    #[wasm_bindgen]
    pub fn install_global_bridge(shell: WasmAppShell) -> Result<(), JsValue> {
        let shared = Rc::new(RefCell::new(Some(shell)));
        let bridge = js_sys::Object::new();

        // Use `Fn` (not `FnMut`) closures because all mutable state lives behind `Rc<RefCell<_>>`
        // and the `RefCell` guard is dropped before `dispatch_callbacks`; `FnMut` triggers
        // wasm-bindgen's recursive-invocation guard whenever an event listener (e.g. `vault.changed`
        // -> `refreshCoreData`) synchronously invokes `rpc()` or `exportSnapshot()`.
        let rpc_shell = Rc::clone(&shared);
        let rpc_closure: Closure<dyn Fn(String, String) -> Result<String, JsValue>> =
            Closure::own_assert_unwind_safe(move |method: String, params_json: String| {
                let (response, events, callbacks) = {
                    let mut guard = rpc_shell.try_borrow_mut().map_err(|_| {
                        bridge_error_js("bridge_busy", "brulion-wasm bridge is busy")
                    })?;
                    let shell = guard.as_mut().ok_or_else(|| {
                        bridge_error_js("bridge_disposed", "brulion-wasm bridge has been disposed")
                    })?;
                    let response = shell
                        .inner
                        .rpc_json_structured(&method, &params_json)
                        .map_err(rpc_error_to_js)?;
                    let (events, callbacks) = shell.take_pending_dispatch();
                    (response, events, callbacks)
                };
                dispatch_callbacks(events, callbacks);
                Ok(response)
            });

        let sub_shell = Rc::clone(&shared);
        let sub_closure: Closure<dyn Fn(Function) -> Result<JsValue, JsValue>> =
            Closure::own_assert_unwind_safe(move |callback: Function| {
                let id = {
                    let mut guard = sub_shell
                        .try_borrow_mut()
                        .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                    let shell = guard.as_mut().ok_or_else(|| {
                        JsValue::from_str("brulion-wasm bridge has been disposed")
                    })?;
                    shell.subscribe(callback)
                };
                let unsub_shell = Rc::clone(&sub_shell);
                let unsub: Closure<dyn Fn()> = Closure::own_assert_unwind_safe(move || {
                    if let Ok(mut guard) = unsub_shell.try_borrow_mut()
                        && let Some(shell) = guard.as_mut()
                    {
                        shell.unsubscribe(id);
                    }
                });
                Ok(unsub.into_js_value())
            });

        let export_shell = Rc::clone(&shared);
        let export_closure: Closure<dyn Fn() -> Result<String, JsValue>> =
            Closure::own_assert_unwind_safe(move || {
                let guard = export_shell
                    .try_borrow()
                    .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                let shell = guard
                    .as_ref()
                    .ok_or_else(|| JsValue::from_str("brulion-wasm bridge has been disposed"))?;
                shell.export_snapshot()
            });

        let import_shell = Rc::clone(&shared);
        let import_closure: Closure<dyn Fn(String) -> Result<(), JsValue>> =
            Closure::own_assert_unwind_safe(move |snapshot_json: String| {
                let (events, callbacks) = {
                    let mut guard = import_shell
                        .try_borrow_mut()
                        .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                    let shell = guard.as_mut().ok_or_else(|| {
                        JsValue::from_str("brulion-wasm bridge has been disposed")
                    })?;
                    shell
                        .inner
                        .import_snapshot_json(&snapshot_json)
                        .map_err(|err| JsValue::from_str(&err))?;
                    shell.take_pending_dispatch()
                };
                dispatch_callbacks(events, callbacks);
                Ok(())
            });

        let read_backup_shell = Rc::clone(&shared);
        let read_backup_closure: Closure<dyn Fn(String) -> Result<js_sys::Uint8Array, JsValue>> =
            Closure::own_assert_unwind_safe(move |backup_name: String| {
                let guard = read_backup_shell
                    .try_borrow()
                    .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                let shell = guard
                    .as_ref()
                    .ok_or_else(|| JsValue::from_str("brulion-wasm bridge has been disposed"))?;
                let bytes = shell.read_backup_bytes(&backup_name)?;
                Ok(js_sys::Uint8Array::from(bytes.as_slice()))
            });

        let rev_shell = Rc::clone(&shared);
        let rev_closure: Closure<dyn Fn() -> Result<f64, JsValue>> =
            Closure::own_assert_unwind_safe(move || {
                let guard = rev_shell
                    .try_borrow()
                    .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                let shell = guard
                    .as_ref()
                    .ok_or_else(|| JsValue::from_str("brulion-wasm bridge has been disposed"))?;
                Ok(shell.persistence_revision())
            });

        let list_files_shell = Rc::clone(&shared);
        let list_files_closure: Closure<dyn Fn() -> Result<String, JsValue>> =
            Closure::own_assert_unwind_safe(move || {
                let guard = list_files_shell
                    .try_borrow()
                    .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                let shell = guard
                    .as_ref()
                    .ok_or_else(|| JsValue::from_str("brulion-wasm bridge has been disposed"))?;
                shell.list_vault_files()
            });

        let read_file_shell = Rc::clone(&shared);
        let read_file_closure: Closure<dyn Fn(String) -> Result<JsValue, JsValue>> =
            Closure::own_assert_unwind_safe(move |rel_path: String| {
                let guard = read_file_shell
                    .try_borrow()
                    .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                let shell = guard
                    .as_ref()
                    .ok_or_else(|| JsValue::from_str("brulion-wasm bridge has been disposed"))?;
                match shell.read_vault_file(&rel_path)? {
                    Some(bytes) => Ok(js_sys::Uint8Array::from(bytes.as_slice()).into()),
                    None => Ok(JsValue::NULL),
                }
            });

        let write_file_shell = Rc::clone(&shared);
        let write_file_closure: Closure<dyn Fn(String, js_sys::Uint8Array) -> Result<(), JsValue>> =
            Closure::own_assert_unwind_safe(move |rel_path: String, bytes: js_sys::Uint8Array| {
                let mut guard = write_file_shell
                    .try_borrow_mut()
                    .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                let shell = guard
                    .as_mut()
                    .ok_or_else(|| JsValue::from_str("brulion-wasm bridge has been disposed"))?;
                shell.write_vault_file(&rel_path, &bytes.to_vec())
            });

        let delete_file_shell = Rc::clone(&shared);
        let delete_file_closure: Closure<dyn Fn(String) -> Result<bool, JsValue>> =
            Closure::own_assert_unwind_safe(move |rel_path: String| {
                let mut guard = delete_file_shell
                    .try_borrow_mut()
                    .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                let shell = guard
                    .as_mut()
                    .ok_or_else(|| JsValue::from_str("brulion-wasm bridge has been disposed"))?;
                shell.delete_vault_file(&rel_path)
            });

        let reload_vault_shell = Rc::clone(&shared);
        let reload_vault_closure: Closure<dyn Fn() -> Result<(), JsValue>> =
            Closure::own_assert_unwind_safe(move || {
                let (events, callbacks) = {
                    let mut guard = reload_vault_shell
                        .try_borrow_mut()
                        .map_err(|_| JsValue::from_str("brulion-wasm bridge is busy"))?;
                    let shell = guard.as_mut().ok_or_else(|| {
                        JsValue::from_str("brulion-wasm bridge has been disposed")
                    })?;
                    shell
                        .inner
                        .reload_active_vault()
                        .map_err(|err| JsValue::from_str(&err))?;
                    shell.take_pending_dispatch()
                };
                dispatch_callbacks(events, callbacks);
                Ok(())
            });

        let dispose_shell = Rc::clone(&shared);
        let dispose_closure: Closure<dyn Fn()> = Closure::own_assert_unwind_safe(move || {
            if let Ok(mut guard) = dispose_shell.try_borrow_mut()
                && let Some(mut shell) = guard.take()
            {
                shell.dispose();
            }
        });

        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("rpc"),
            &rpc_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("subscribe"),
            &sub_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("dispose"),
            &dispose_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("exportSnapshot"),
            &export_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("importSnapshot"),
            &import_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("readBackupBytes"),
            &read_backup_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("persistenceRevision"),
            &rev_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("listVaultFiles"),
            &list_files_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("readVaultFile"),
            &read_file_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("writeVaultFile"),
            &write_file_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("deleteVaultFile"),
            &delete_file_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("reloadVault"),
            &reload_vault_closure.into_js_value(),
        )?;
        js_sys::Reflect::set(
            &bridge,
            &JsValue::from_str("buildId"),
            &JsValue::from_str(crate::BUILD_ID),
        )?;

        let global = js_sys::global();
        js_sys::Reflect::set(&global, &JsValue::from_str("__BRULION_WASM__"), &bridge)?;
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
pub use wasm_api::{WasmAppShell, install_global_bridge, wasm_build_id};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_id_is_non_empty_and_matches_const() {
        assert!(!BUILD_ID.is_empty());
        assert_eq!(build_id(), BUILD_ID);
        if option_env!("BRULION_WASM_BUILD_ID").is_none_or(str::is_empty) {
            assert_eq!(BUILD_ID, env!("CARGO_PKG_VERSION"));
        }
    }
}
