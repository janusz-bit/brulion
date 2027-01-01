//! Non-bypassable memory-only ephemeral WASM plugin approval, staging, and vault-note export.
//!
//! Security invariants:
//! - Privileged ephemeral WASM plugins (`write`, `ai`, `app` in requested permissions or declared
//!   capabilities) NEVER activate directly from IPC `load` / `pluginApply`. They are staged
//!   strictly in memory inside `VmSession::pending_ephemeral` and NEVER written to
//!   `.brulion/ext-approvals.json`, `shell-state.json`, or the notebook.
//! - Approval (`ext_vm_approve_ephemeral`) and rejection (`ext_vm_reject_ephemeral`) are Tauri
//!   WebView commands ONLY — never exposed on the IPC control socket or any `GrantScope`, and
//!   refused behind App Lock.
//! - `approve_ephemeral` checks `pending.sha256 == expected_sha256` (case-insensitive 64-hex);
//!   on mismatch it fails closed with `outcome: "changed"` so a concurrent IPC swap can never
//!   hijack an in-flight user click.
//! - Exporting a live ephemeral plugin to a vault note (`ext_vm_export_ephemeral` / IPC
//!   `pluginExport`) packs into `Plugins/` (`Wtyczki/` / `Erweiterungen/` per UI language) and
//!   NEVER writes `.brulion/ext-approvals.json` (`requiresApproval: true`).

use brulion_app_shell::{ExtensionAppOverlayDto, one_line_label};
use brulion_crypto::{Base64Mode, decode_base64};
use brulion_wasm_plugins::{
    MAX_WASM_BYTES, PackPluginOptions, WASM_MAGIC, WasmInspectSummary, canonical_cap_permission,
    compile_module, default_plugin_folder, inspect_wasm_compiled, is_wasm_plugin_folder,
    new_wasmi_engine, pack_wasm_plugin_note, update_wasm_plugin_note_preserving_prose,
    validate_zero_wasi, wasm_plugin_hash,
};

use super::dto::{
    EphemeralApproveOutcome, EphemeralApproveResultDto, EphemeralExportResultDto,
    ExtensionCommandRefDto, ExtensionViewRefDto, PendingEphemeralApprovalDto,
};
use super::session::VmSession;

/// Tauri window event emitted whenever a privileged ephemeral WASM plugin is staged in memory
/// waiting for explicit user approval in `ShellExtensionApproval.tsx`.
pub const EPHEMERAL_PLUGIN_APPROVAL_EVENT: &str = "brulion://ephemeral-plugin-approval";

/// Memory-only staged privileged ephemeral plugin awaiting explicit UI approval.
#[derive(Debug, Clone)]
pub(super) struct PendingEphemeralPlugin {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) who: String,
    pub(super) sha256: String,
    pub(super) wasm_base64: String,
    pub(super) bytes: Vec<u8>,
    pub(super) permissions: Vec<String>,
    pub(super) declared_caps: Vec<String>,
    pub(super) source_lang: String,
    pub(super) abi_version: i32,
    pub(super) commands: Vec<ExtensionCommandRefDto>,
    pub(super) views: Vec<ExtensionViewRefDto>,
    pub(super) contributions: Vec<String>,
    pub(super) decorators: Vec<String>,
    pub(super) toolset_ids: Vec<String>,
    pub(super) seam_keys: Vec<String>,
    pub(super) middleware: Vec<String>,
    pub(super) created_at: String,
}

impl PendingEphemeralPlugin {
    pub(super) fn to_dto(&self) -> PendingEphemeralApprovalDto {
        PendingEphemeralApprovalDto {
            id: self.id.clone(),
            title: self.title.clone(),
            who: self.who.clone(),
            sha256: self.sha256.clone(),
            byte_len: self.bytes.len(),
            source_lang: self.source_lang.clone(),
            abi_version: self.abi_version,
            permissions: self.permissions.clone(),
            declared_caps: self.declared_caps.clone(),
            commands: self.commands.clone(),
            views: self.views.clone(),
            contributions: self.contributions.clone(),
            decorators: self.decorators.clone(),
            toolset_ids: self.toolset_ids.clone(),
            seam_keys: self.seam_keys.clone(),
            middleware: self.middleware.clone(),
            created_at: Some(self.created_at.clone()),
        }
    }
}

/// Decoded, zero-WASI-checked, and manifest-probed WASM candidate ready to either commit
/// immediately (read-only) or stage for explicit UI approval (privileged).
pub(super) struct ValidatedWasmCandidate {
    pub(super) cleaned_b64: String,
    pub(super) bytes: Vec<u8>,
    pub(super) sha256: String,
    pub(super) summary: WasmInspectSummary,
}

/// Returns `true` when an ephemeral plugin requests or declares any privileged permission
/// (`write`, `ai`, `app`) and therefore MUST be explicitly approved in the UI before running.
pub(super) fn requires_ephemeral_approval(
    requested_permissions: &[String],
    declared_caps: &[String],
) -> bool {
    if requested_permissions.iter().any(|p| {
        matches!(
            p.trim().to_ascii_lowercase().as_str(),
            "write" | "ai" | "app"
        )
    }) {
        return true;
    }
    declared_caps
        .iter()
        .any(|cap| canonical_cap_permission(cap).is_some())
}

/// Decodes `raw_b64`, enforces size & magic bounds, verifies zero-WASI Section-2 imports, and
/// probes the manifest in an isolated read-only `wasmi` instance (zero live side effects) while
/// running `validate_manifest_v2` against `permissions`.
pub(super) fn validate_and_probe_ephemeral_wasm(
    run_id: &str,
    effective_title: &str,
    raw_b64: &str,
    permissions: &[String],
    locale: &str,
) -> Result<ValidatedWasmCandidate, String> {
    let cleaned_b64: String = raw_b64.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = decode_base64(&cleaned_b64, Base64Mode::Forgiving)
        .ok_or_else(|| "Invalid base64 in wasmBase64 payload".to_owned())?;
    if bytes.is_empty() {
        return Err("WASM payload is empty".to_owned());
    }
    if bytes.len() > MAX_WASM_BYTES {
        return Err(format!(
            "WASM payload exceeds maximum size of {} bytes",
            MAX_WASM_BYTES
        ));
    }
    if bytes.len() < 8 || &bytes[..4] != WASM_MAGIC {
        return Err("WASM payload missing \\0asm magic header".to_owned());
    }
    validate_zero_wasi(&bytes)
        .map_err(|err| format!("{effective_title}: zero-WASI check failed: {err}"))?;

    let wasmi_engine = new_wasmi_engine();
    let module = compile_module(&wasmi_engine, run_id, &bytes)?;
    let summary = inspect_wasm_compiled(
        &wasmi_engine,
        run_id,
        effective_title,
        permissions,
        module,
        locale,
    )?;

    let sha256 = wasm_plugin_hash(&bytes, permissions);
    Ok(ValidatedWasmCandidate {
        cleaned_b64,
        bytes,
        sha256,
        summary,
    })
}

/// Builds a memory-only [`PendingEphemeralPlugin`] from a validated candidate.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_pending_ephemeral(
    id: String,
    title: String,
    who: String,
    permissions: Vec<String>,
    candidate: ValidatedWasmCandidate,
) -> PendingEphemeralPlugin {
    let summary = candidate.summary;
    let source_lang = if summary.source_lang.trim().is_empty() {
        "wasm".to_owned()
    } else {
        summary.source_lang
    };
    let commands = summary
        .commands
        .into_iter()
        .map(|c| ExtensionCommandRefDto {
            label: one_line_label(&c.label, &c.name),
            id: c.name,
        })
        .collect();
    let views = summary
        .views
        .into_iter()
        .map(|v| ExtensionViewRefDto {
            title: one_line_label(&v.label, &v.name),
            panel: (!v.panel.is_empty()).then_some(v.panel),
            id: v.name,
        })
        .collect();
    let contributions = summary
        .contributions
        .into_iter()
        .map(|c| format!("{}:{}", c.slot, c.id))
        .collect();
    let decorators = summary
        .decorators
        .into_iter()
        .map(|d| format!("{}:{}", d.slot, d.id))
        .collect();

    PendingEphemeralPlugin {
        id,
        title,
        who,
        sha256: candidate.sha256,
        wasm_base64: candidate.cleaned_b64,
        bytes: candidate.bytes,
        permissions,
        declared_caps: summary.declared_caps,
        source_lang,
        abi_version: summary.abi_version,
        commands,
        views,
        contributions,
        decorators,
        toolset_ids: summary.toolset_ids,
        seam_keys: summary.seam_keys,
        middleware: summary.middleware,
        created_at: jiff::Timestamp::now().to_string(),
    }
}

/// Sanitizes a human title or plugin id into a safe single-segment filename stem (preserving UTF-8
/// letters such as Polish diacritics while rejecting path separators and control characters).
fn sanitize_plugin_filename_stem(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_control()
            || matches!(
                ch,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
            )
        {
            out.push('-');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim().trim_matches('.').trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_owned()
    } else {
        trimmed.chars().take(80).collect()
    }
}

/// Validates and normalizes an explicit or default export note path inside the special plugin
/// folder (`Plugins/`, `Wtyczki/`, or `Erweiterungen/`). Rejects traversal and absolute paths.
pub(super) fn resolve_export_note_path(
    out_path: Option<&str>,
    title: &str,
    id: &str,
    locale: &str,
) -> Result<String, String> {
    if let Some(raw) = out_path.map(str::trim).filter(|s| !s.is_empty()) {
        if raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
            return Err(format!(
                "Export path `{raw}` must be a vault-relative path inside Plugins/ (no leading slash or backslashes)"
            ));
        }
        let mut segments = Vec::new();
        for seg in raw.split('/') {
            if seg.is_empty() || seg == "." || seg == ".." {
                return Err(format!(
                    "Export path `{raw}` contains invalid path traversal segment"
                ));
            }
            if seg.chars().any(char::is_control) {
                return Err(format!("Export path `{raw}` contains control characters"));
            }
            segments.push(seg);
        }
        let mut normalized = segments.join("/");
        if !normalized.to_ascii_lowercase().ends_with(".md") {
            normalized.push_str(".md");
        }
        if !is_wasm_plugin_folder(&normalized) {
            return Err(format!(
                "Export path `{normalized}` must live inside Plugins/, Wtyczki/, or Erweiterungen/"
            ));
        }
        Ok(normalized)
    } else {
        let folder = default_plugin_folder(locale);
        let stem =
            sanitize_plugin_filename_stem(title, &sanitize_plugin_filename_stem(id, "plugin"));
        Ok(format!("{folder}/{stem}.md"))
    }
}

impl VmSession {
    /// Lists all staged privileged ephemeral plugins currently awaiting UI approval.
    pub(super) fn pending_ephemeral_dtos(&self) -> Vec<PendingEphemeralApprovalDto> {
        self.pending_ephemeral
            .values()
            .map(PendingEphemeralPlugin::to_dto)
            .collect()
    }

    /// Approves a staged privileged ephemeral plugin after verifying `expected_sha256` matches
    /// the staged binary + permissions hash. Never writes `.brulion/ext-approvals.json`.
    pub(super) fn approve_ephemeral(
        &mut self,
        id: &str,
        expected_sha256: &str,
        dark: bool,
    ) -> EphemeralApproveOutcome {
        let clean_id = id.trim();
        let wanted_hash = expected_sha256.trim().to_ascii_lowercase();
        let Some(staged) = self.pending_ephemeral.get(clean_id).cloned() else {
            return EphemeralApproveOutcome {
                result: EphemeralApproveResultDto {
                    ok: false,
                    outcome: "not_found".to_owned(),
                    id: clean_id.to_owned(),
                    sha256: None,
                    generation: None,
                    message: Some(format!(
                        "No pending ephemeral approval found for `{clean_id}`."
                    )),
                    error: Some(format!("No pending ephemeral approval `{clean_id}`")),
                },
                previous: None,
                title: String::new(),
                permissions: Vec::new(),
                who: String::new(),
                overlay: None,
            };
        };

        let run_id = self.live_run_id(&staged.id);
        if wanted_hash.len() != 64 || !staged.sha256.eq_ignore_ascii_case(&wanted_hash) {
            // Fail closed: keep the latest pending entry staged so the UI can refresh and show
            // the stale-hash banner instead of activating unreviewed bytes.
            return EphemeralApproveOutcome {
                result: EphemeralApproveResultDto {
                    ok: false,
                    outcome: "changed".to_owned(),
                    id: staged.id.clone(),
                    sha256: Some(staged.sha256.clone()),
                    generation: self.wasm_engine.generation_of(&run_id),
                    message: Some(
                        "The staged plugin changed before approval. Review the updated version."
                            .to_owned(),
                    ),
                    error: Some("staged plugin digest mismatch".to_owned()),
                },
                previous: None,
                title: staged.title,
                permissions: staged.permissions,
                who: staged.who,
                overlay: None,
            };
        }

        // Remove from pending before committing; if commit fails, the old generation stays live.
        self.pending_ephemeral.remove(clean_id);
        let replaced = self.live_overrides.contains_key(&staged.id)
            || self.meta.iter().any(|m| m.is_named(&staged.id));
        let prev_live = self.live_overrides.get(&staged.id).cloned();

        let load_outcome = self.commit_live_wasm(
            staged.id.clone(),
            staged.title.clone(),
            run_id,
            replaced,
            prev_live,
            staged.wasm_base64,
            staged.bytes,
            staged.permissions.clone(),
            staged.who.clone(),
            staged.declared_caps,
            dark,
        );

        if load_outcome.result.ok {
            EphemeralApproveOutcome {
                result: EphemeralApproveResultDto {
                    ok: true,
                    outcome: "ok".to_owned(),
                    id: load_outcome.result.id,
                    sha256: load_outcome.result.sha256.or(Some(staged.sha256)),
                    generation: load_outcome.result.generation,
                    message: None,
                    error: None,
                },
                previous: load_outcome.previous,
                title: staged.title,
                permissions: staged.permissions,
                who: staged.who,
                overlay: Some(load_outcome.overlay),
            }
        } else {
            EphemeralApproveOutcome {
                result: EphemeralApproveResultDto {
                    ok: false,
                    outcome: "error".to_owned(),
                    id: staged.id,
                    sha256: Some(staged.sha256),
                    generation: load_outcome.result.generation,
                    message: load_outcome.result.error.clone(),
                    error: load_outcome.result.error,
                },
                previous: None,
                title: staged.title,
                permissions: staged.permissions,
                who: staged.who,
                overlay: Some(load_outcome.overlay),
            }
        }
    }

    /// Discards a staged privileged ephemeral plugin without activating it.
    pub(super) fn reject_ephemeral(
        &mut self,
        id: &str,
        dark: bool,
    ) -> (bool, Option<ExtensionAppOverlayDto>) {
        let clean_id = id.trim();
        let removed = self.pending_ephemeral.remove(clean_id).is_some();
        if removed {
            self.sync_live_registry();
            (true, Some(self.collect_host_overlay(dark)))
        } else {
            (false, None)
        }
    }

    /// Exports an active ephemeral session WASM plugin into a durable vault Markdown note under
    /// `Plugins/` (`Wtyczki/` / `Erweiterungen/` per UI language).
    ///
    /// Security invariant: NEVER writes `.brulion/ext-approvals.json` (`requires_approval: true`).
    pub(super) fn export_ephemeral_to_vault_note(
        &mut self,
        id: &str,
        title_override: Option<&str>,
        out_path: Option<&str>,
        raw: bool,
        link: bool,
    ) -> Result<(EphemeralExportResultDto, Vec<String>), String> {
        if raw && link {
            return Err("export accepts either `raw` or `link`, not both".to_owned());
        }
        let named = id.trim();
        let clean_id = self
            .meta
            .iter()
            .filter(|m| m.id == named)
            .find_map(|m| m.live.as_ref())
            .filter(|_| !self.live_overrides.contains_key(named))
            .map_or_else(|| named.to_owned(), |(live_id, _)| live_id.clone());

        let Some(live) = self.live_overrides.get(&clean_id).cloned() else {
            return Err(format!("No active ephemeral plugin `{named}`"));
        };
        let Some(bytes) = live.wasm_bytes.as_ref() else {
            return Err(format!(
                "Live extension `{clean_id}` has no WebAssembly binary to export"
            ));
        };

        let title = title_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&live.title)
            .to_owned();
        let note_path = resolve_export_note_path(out_path, &title, &clean_id, &self.locale)?;
        let run_id = self.live_run_id(&clean_id);
        let description = self
            .wasm_engine
            .manifest_of(&run_id)
            .map(|m| m.description)
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| "Exported from ephemeral session plugin.".to_owned());

        let mut mutated = Vec::new();
        let companion_file = if link {
            let parent = note_path
                .rsplit_once('/')
                .map(|(dir, _)| dir)
                .unwrap_or("Plugins");
            let stem = note_path
                .rsplit_once('/')
                .map(|(_, file)| file)
                .unwrap_or(&note_path)
                .strip_suffix(".md")
                .unwrap_or(&clean_id);
            let companion_name = format!("{stem}.wasm");
            let companion_rel = format!("{parent}/{companion_name}");
            let wrote = self.vault.borrow_mut().write_binary(
                &companion_rel,
                bytes,
                brulion_vault::ChangeSource::User,
            );
            if !wrote {
                return Err(format!("Failed writing companion WASM `{companion_rel}`"));
            }
            mutated.push(companion_rel);
            Some(companion_name)
        } else {
            None
        };

        let opts = PackPluginOptions {
            title,
            description,
            permissions: live.permissions.clone(),
            overrides: String::new(),
            gzip: !raw,
            companion_file,
            ui_lang: self.locale.clone(),
        };

        let existing = self
            .vault
            .borrow_mut()
            .read_binary(&note_path)
            .and_then(|raw_bytes| String::from_utf8(raw_bytes).ok());

        let markdown = match existing.as_deref() {
            Some(prev) => update_wasm_plugin_note_preserving_prose(prev, bytes, &opts)?,
            None => pack_wasm_plugin_note(bytes, &opts)?,
        };

        let wrote_note = self.vault.borrow_mut().write_text(
            &note_path,
            &markdown,
            brulion_vault::ChangeSource::User,
        );
        if !wrote_note {
            return Err(format!("Failed writing plugin note `{note_path}`"));
        }
        mutated.push(note_path.clone());
        self.sync_from_disk();

        let sha256 = wasm_plugin_hash(bytes, &live.permissions);
        Ok((
            EphemeralExportResultDto {
                ok: true,
                path: note_path,
                sha256,
                requires_approval: true,
                error: None,
            },
            mutated,
        ))
    }
}
