//! Atomic live hot-swap (`pluginApply`) for compiled WASM plugins.
//!
//! Runs zero-WASI import validation + read-only manifest probe (`validate_manifest_v2`), preserves
//! the active `old_gen` untouched on any validation or instantiation failure, and enforces explicit
//! UI approval (`pending_ephemeral` + `brulion://ephemeral-plugin-approval`) whenever a privileged
//! plugin introduces a new hash or escalated permissions.

use brulion_wasm_plugins::wasm_plugin_hash;

use super::dto::{LiveExtensionSnapshot, LiveLoadOutcome, LiveLoadResultDto};
use super::ephemeral_approval::{
    build_pending_ephemeral, requires_ephemeral_approval, validate_and_probe_ephemeral_wasm,
};
use super::session::VmSession;

impl VmSession {
    /// Atomically hot-swaps a compiled WASM plugin via IPC `pluginApply`.
    ///
    /// - Validates zero-WASI imports and ABI v1/v2 manifest (`declaredCaps` vs `permissions`)
    ///   before touching the live `WasmEngine` — any failure leaves `old_gen` completely intact.
    /// - Read-only plugins swap immediately (`old_gen -> new_gen` with rollback on engine error).
    /// - Privileged plugins (`write`, `ai`, `app`) with a new binary hash or escalated permissions
    ///   stage in memory (`pending_ephemeral`, keeping `old_gen` untouched until approved in UI).
    /// - Re-applying the exact same already-approved `(bytes, permissions)` hash in this session
    ///   commits directly without re-prompting.
    pub(super) fn apply_plugin_wasm(
        &mut self,
        spec: LiveExtensionSnapshot,
        dark: bool,
    ) -> LiveLoadOutcome {
        let clean_id = spec.id.trim().to_owned();
        let effective_title = if spec.title.trim().is_empty() {
            clean_id.clone()
        } else {
            spec.title.trim().to_owned()
        };
        let run_id = self.live_run_id(&clean_id);
        let replaced = self.live_overrides.contains_key(&clean_id)
            || self.meta.iter().any(|m| m.is_named(&clean_id));
        let prev_live = self.live_overrides.get(&clean_id).cloned();

        let fail_dto = |session: &Self, err_msg: String| LiveLoadOutcome {
            result: LiveLoadResultDto {
                ok: false,
                id: clean_id.clone(),
                title: effective_title.clone(),
                replaced: false,
                commands: Vec::new(),
                views: Vec::new(),
                hooks: Vec::new(),
                contributions: 0,
                permissions: spec.permissions.clone(),
                theme: None,
                input_rules: None,
                tag_styles: None,
                replaced_views: None,
                error: Some(err_msg),
                line: None,
                generation: session.wasm_engine.generation_of(&run_id),
                abi_version: session.wasm_engine.abi_version_of(&run_id),
                pending_approval: false,
                state: Some("error".to_owned()),
                sha256: None,
                declared_caps: Vec::new(),
            },
            previous: None,
            overlay: session.collect_host_overlay(dark),
            pending_approval: None,
        };

        let Some(raw_b64) = spec.wasm_base64.as_deref() else {
            return fail_dto(
                self,
                "pluginApply requires non-empty `wasmBase64` payload".to_owned(),
            );
        };

        let candidate = match validate_and_probe_ephemeral_wasm(
            &run_id,
            &effective_title,
            raw_b64,
            &spec.permissions,
            &self.locale,
        ) {
            Ok(c) => c,
            Err(err_msg) => {
                self.console_log
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("error", &err_msg, &clean_id);
                return fail_dto(self, err_msg);
            }
        };

        let who = if spec.who.trim().is_empty() {
            "agent".to_owned()
        } else {
            spec.who.trim().to_owned()
        };

        let needs_approval =
            requires_ephemeral_approval(&spec.permissions, &candidate.summary.declared_caps);
        let same_approved_hash = prev_live.as_ref().is_some_and(|prev| {
            prev.wasm_bytes
                .as_deref()
                .is_some_and(|b| wasm_plugin_hash(b, &prev.permissions) == candidate.sha256)
        });

        if needs_approval && !same_approved_hash {
            let pending = build_pending_ephemeral(
                clean_id.clone(),
                effective_title.clone(),
                who,
                spec.permissions.clone(),
                candidate,
            );
            let pending_dto = pending.to_dto();
            let sha256 = pending.sha256.clone();
            let declared_caps = pending.declared_caps.clone();
            let abi_version = pending.abi_version;
            let commands: Vec<String> = pending.commands.iter().map(|c| c.id.clone()).collect();
            let views: Vec<String> = pending.views.iter().map(|v| v.id.clone()).collect();
            let contributions = pending.contributions.len();
            self.pending_ephemeral.insert(clean_id.clone(), pending);
            self.sync_live_registry();

            return LiveLoadOutcome {
                result: LiveLoadResultDto {
                    ok: true,
                    id: clean_id,
                    title: effective_title,
                    replaced: false,
                    commands,
                    views,
                    hooks: Vec::new(),
                    contributions,
                    permissions: spec.permissions,
                    theme: None,
                    input_rules: None,
                    tag_styles: None,
                    replaced_views: None,
                    error: None,
                    line: None,
                    generation: self.wasm_engine.generation_of(&run_id),
                    abi_version: Some(abi_version),
                    pending_approval: true,
                    state: Some("pending_approval".to_owned()),
                    sha256: Some(sha256),
                    declared_caps,
                },
                previous: None,
                overlay: self.collect_host_overlay(dark),
                pending_approval: Some(pending_dto),
            };
        }

        // Read-only (or exact same already-approved hash): supersede any pending entry and swap
        // atomically (`old_gen -> new_gen`, rolling back cleanly on engine failure).
        self.pending_ephemeral.remove(&clean_id);
        let declared_caps = candidate.summary.declared_caps;
        self.commit_live_wasm(
            clean_id,
            effective_title,
            run_id,
            replaced,
            prev_live,
            candidate.cleaned_b64,
            candidate.bytes,
            spec.permissions,
            who,
            declared_caps,
            dark,
        )
    }
}
