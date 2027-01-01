//! Plugin Kernel Stage 5 commands (`brulion-cli plugin new | check | test | apply | export | inspect | docs`):
//! dual-track (Blood + Rust) WASM plugin authoring, fail-closed zero-WASI & ABI v2 manifest
//! validation, prose-preserving vault note packing (never auto-approving `ext-approvals.json`),
//! atomic live hot-swap (`pluginApply`), and ephemeral promotion (`pluginExport`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_extensions::Host;
use brulion_extensions::notebookhost::NotebookHost;
use brulion_extensions::pageextension::{extension_id, permissions_from};
use brulion_extensions::{Variant, VariantMap, vtext};
use brulion_markdown::parse_note;
use brulion_notebook::Notebook;
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::ChangeSource;
use brulion_wasm_plugins::{
    BLOOD_TOOLCHAIN_UNAVAILABLE_CODE, MAX_WASM_BYTES, PackPluginOptions, PluginManifest,
    WasmEngine, WasmLimits, WasmPayloadSource, WasmPlugin, compile_module, default_plugin_folder,
    discover_blood_toolchain, inspect_wasm_compiled, inspect_wasm_imports, is_valid_plugin_id,
    is_wasm_plugin_folder, is_wasm_plugin_page, new_wasmi_engine, pack_wasm_plugin_note,
    read_wasm_plugin_page, relink_brulion_wasm_imports, update_wasm_plugin_note_preserving_prose,
    validate_blood_package_caps, validate_dependency_graph, validate_manifest_v2,
    validate_zero_wasi, wasm_plugin_hash,
};
use jiff::tz::TimeZone;

use crate::commands::common::extension_host_options;
use crate::commands::plugin_scaffolds::{blood_plugin_scaffold, rust_plugin_scaffold};
use crate::context::Call;
use crate::notes::trimmed;
use crate::types::{
    CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_USAGE,
};

static TEMP_BUILD_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempBuildDir {
    path: PathBuf,
}

impl TempBuildDir {
    fn create(prefix: &str) -> Result<Self, String> {
        let seq = TEMP_BUILD_SEQ.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "brulion-plugin-{prefix}-{}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&base).map_err(|e| format!("cannot create temp build dir: {e}"))?;
        Ok(Self { path: base })
    }
}

impl Drop for TempBuildDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug)]
pub(crate) struct PipelineError {
    pub exit: i32,
    pub code: &'static str,
    pub message: String,
    pub details: Object,
}

impl PipelineError {
    fn new(exit: i32, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            exit,
            code,
            message: message.into(),
            details: Object::new(),
        }
    }

    fn into_result(self, call: &mut Call<'_>) -> CommandResult {
        call.fail(self.exit, self.code, &self.message, self.details)
    }
}

#[derive(Debug)]
struct ResolvedPluginArtifact {
    id_hint: String,
    title_hint: String,
    source_kind: &'static str,
    wasm_bytes: Vec<u8>,
    effective_permissions: Vec<String>,
    static_blood_caps: Vec<String>,
    path_leak_warnings: Vec<String>,
    source_vault_note: Option<String>,
}

fn parse_permissions_arg(raw: &str) -> Result<Vec<String>, PipelineError> {
    let words: Vec<String> = raw
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let mut bad = Vec::new();
    let parsed = permissions_from(&words, Some(&mut bad));
    if !bad.is_empty() {
        return Err(PipelineError::new(
            EXIT_USAGE,
            "unknown_permission",
            format!("Unknown permissions: {}", bad.join(", ")),
        ));
    }
    Ok(parsed)
}

fn read_bounded_wasm_file(path: &Path) -> Result<Vec<u8>, PipelineError> {
    let meta = std::fs::metadata(path).map_err(|e| {
        PipelineError::new(
            EXIT_NOT_FOUND,
            "file_not_found",
            format!("Cannot read {}: {e}", path.display()),
        )
    })?;
    if meta.len() > MAX_WASM_BYTES as u64 {
        return Err(PipelineError::new(
            EXIT_USAGE,
            "too_large",
            format!(
                "WASM binary exceeds maximum size ({} > {MAX_WASM_BYTES} bytes)",
                meta.len()
            ),
        ));
    }
    std::fs::read(path).map_err(|e| {
        PipelineError::new(
            EXIT_NOT_FOUND,
            "read_failed",
            format!("Cannot read {}: {e}", path.display()),
        )
    })
}

fn find_newest_wasm_in(dir: &Path) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    let mut found: Vec<PathBuf> = Vec::new();
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("wasm"))
            {
                found.push(p);
            }
        }
    }
    found.sort();
    found.pop()
}

fn scan_local_path_leaks(wasm_bytes: &[u8], project_dir: &Path) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut needles: Vec<(String, &'static str)> = Vec::new();
    if let Ok(canon) = std::fs::canonicalize(project_dir) {
        let s = canon.to_string_lossy().into_owned();
        if s.len() >= 4 {
            needles.push((s, "project directory"));
        }
    }
    if let Ok(home) = std::env::var("HOME")
        && home.len() >= 4
    {
        needles.push((home, "$HOME"));
    }
    for (needle, label) in needles {
        let nb = needle.as_bytes();
        if !nb.is_empty() && wasm_bytes.windows(nb.len()).any(|w| w == nb) {
            warnings.push(format!(
                "compiled WASM binary contains local {label} path bytes (`{needle}`)"
            ));
        }
    }
    warnings
}

fn compile_blood_project(
    project_dir: &Path,
    permissions: &[String],
) -> Result<(Vec<u8>, Vec<String>), PipelineError> {
    let pkg_path = project_dir.join("package.blood");
    let pkg_src = std::fs::read_to_string(&pkg_path).map_err(|e| {
        PipelineError::new(
            EXIT_NOT_FOUND,
            "read_failed",
            format!("Cannot read {}: {e}", pkg_path.display()),
        )
    })?;
    // Fail-closed static capability check BEFORE invoking external compiler.
    let static_caps = validate_blood_package_caps(&pkg_src, permissions).map_err(|e| {
        let mut pe = PipelineError::new(EXIT_PARSE, "capability_violation", e);
        pe.details
            .insert("package", pkg_path.to_string_lossy().as_ref());
        pe
    })?;

    let tc = discover_blood_toolchain(None).map_err(|err| {
        let mut pe = PipelineError::new(
            EXIT_NOT_FOUND,
            BLOOD_TOOLCHAIN_UNAVAILABLE_CODE,
            err.message,
        );
        if let Some(bp) = err.blood_path {
            pe.details.insert("bloodPath", bp.as_str());
        }
        if let Some(ld) = err.wasm_ld_path {
            pe.details.insert("wasmLdPath", ld.as_str());
        }
        pe
    })?;

    let tmp = TempBuildDir::create("blood")
        .map_err(|e| PipelineError::new(EXIT_INTERNAL, "temp_dir_failed", e))?;
    let out_wasm = tmp.path.join("plugin.raw.wasm");

    let output = Command::new(&tc.blood_bin)
        .arg("build")
        .arg(project_dir)
        .args([
            "--target",
            "wasm32-unknown",
            "--emit",
            "cdylib",
            "--opt=z",
            "--lto=full",
            "-o",
        ])
        .arg(&out_wasm)
        .env("BLOOD_CPU", "-mno-simd128")
        .env("BLOOD_WASM_LD", &tc.wasm_ld)
        .output()
        .map_err(|e| {
            PipelineError::new(
                EXIT_INTERNAL,
                "blood_compile_failed",
                format!("Failed to launch blood compiler: {e}"),
            )
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_owned()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_owned()
        } else {
            format!("blood build exited with status {}", output.status)
        };
        return Err(PipelineError::new(EXIT_PARSE, "blood_compile_failed", msg));
    }

    let raw_path = if out_wasm.is_file() {
        out_wasm
    } else {
        find_newest_wasm_in(&tmp.path)
            .or_else(|| find_newest_wasm_in(project_dir))
            .ok_or_else(|| {
                PipelineError::new(
                    EXIT_INTERNAL,
                    "missing_wasm_output",
                    "blood build succeeded but no .wasm artifact was found",
                )
            })?
    };

    let raw_bytes = read_bounded_wasm_file(&raw_path)?;
    let relinked = relink_brulion_wasm_imports(&raw_bytes).map_err(|e| {
        PipelineError::new(
            EXIT_PARSE,
            "wasm_relink_failed",
            format!("WASM Section-2 relink failed: {e}"),
        )
    })?;
    Ok((relinked, static_caps))
}

fn compile_rust_project(project_dir: &Path) -> Result<(Vec<u8>, Vec<String>), PipelineError> {
    let manifest_path = project_dir.join("Cargo.toml");
    let tmp = TempBuildDir::create("rust")
        .map_err(|e| PipelineError::new(EXIT_INTERNAL, "temp_dir_failed", e))?;

    let mut rustflags_parts: Vec<String> = Vec::new();
    if let Ok(canon) = std::fs::canonicalize(project_dir) {
        rustflags_parts.push(format!("--remap-path-prefix={}=/plugin", canon.display()));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        rustflags_parts.push(format!("--remap-path-prefix={home}=/home"));
    }
    let encoded_flags = rustflags_parts.join("\x1f");

    let mut cmd = Command::new("cargo");
    cmd.args([
        "build",
        "--release",
        "--target",
        "wasm32-unknown-unknown",
        "--manifest-path",
    ])
    .arg(&manifest_path)
    .arg("--target-dir")
    .arg(&tmp.path);
    if !encoded_flags.is_empty() {
        cmd.env("CARGO_ENCODED_RUSTFLAGS", encoded_flags);
    }

    let output = cmd.output().map_err(|e| {
        PipelineError::new(
            EXIT_INTERNAL,
            "cargo_compile_failed",
            format!("Failed to launch cargo: {e}"),
        )
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(PipelineError::new(
            EXIT_PARSE,
            "cargo_compile_failed",
            if stderr.trim().is_empty() {
                format!("cargo build exited with status {}", output.status)
            } else {
                stderr.trim().to_owned()
            },
        ));
    }

    let release_dir = tmp.path.join("wasm32-unknown-unknown").join("release");
    let wasm_path = find_newest_wasm_in(&release_dir).ok_or_else(|| {
        PipelineError::new(
            EXIT_INTERNAL,
            "missing_wasm_output",
            "cargo build succeeded but no .wasm cdylib artifact was found",
        )
    })?;

    let bytes = read_bounded_wasm_file(&wasm_path)?;
    let leaks = scan_local_path_leaks(&bytes, project_dir);
    Ok((bytes, leaks))
}

/// Compiles a Blood or Rust plugin project directory into validated zero-WASI `.wasm` bytes.
/// Shared with `app load --project <dir>`.
pub(crate) fn compile_project_to_wasm_bytes(
    project_dir: &Path,
    permissions: &[String],
) -> Result<Vec<u8>, PipelineError> {
    if !project_dir.is_dir() {
        return Err(PipelineError::new(
            EXIT_NOT_FOUND,
            "not_a_directory",
            format!("Project directory not found: {}", project_dir.display()),
        ));
    }
    let bytes = if project_dir.join("package.blood").is_file() {
        let (relinked, _) = compile_blood_project(project_dir, permissions)?;
        relinked
    } else if project_dir.join("Cargo.toml").is_file() {
        let (built, _) = compile_rust_project(project_dir)?;
        built
    } else {
        return Err(PipelineError::new(
            EXIT_USAGE,
            "unknown_project_type",
            format!(
                "Directory {} contains neither package.blood nor Cargo.toml",
                project_dir.display()
            ),
        ));
    };
    validate_zero_wasi(&bytes).map_err(|e| {
        PipelineError::new(
            EXIT_PARSE,
            "disallowed_import",
            format!("Zero-WASI import validation failed: {e}"),
        )
    })?;
    Ok(bytes)
}

fn resolve_plugin_artifact(
    call: &mut Call<'_>,
    raw_path: &str,
    cli_permissions: &[String],
    has_cli_permissions: bool,
) -> Result<ResolvedPluginArtifact, PipelineError> {
    let trimmed_path = trimmed(raw_path);
    if trimmed_path.is_empty() {
        return Err(PipelineError::new(
            EXIT_USAGE,
            "missing_path",
            "Specify a .wasm file, plugin note path, or Blood/Rust project directory",
        ));
    }

    let expanded = call.ctx.expand_home(trimmed_path);
    let fs_path = PathBuf::from(&expanded);

    // 1. Directory -> Blood (`package.blood`) or Rust (`Cargo.toml`).
    if fs_path.is_dir() {
        let dir_name = fs_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("plugin")
            .to_owned();
        let id_hint = extension_id(&dir_name);
        if fs_path.join("package.blood").is_file() {
            let (wasm_bytes, static_blood_caps) = compile_blood_project(&fs_path, cli_permissions)?;
            return Ok(ResolvedPluginArtifact {
                id_hint,
                title_hint: dir_name,
                source_kind: "blood-project",
                wasm_bytes,
                effective_permissions: cli_permissions.to_vec(),
                static_blood_caps,
                path_leak_warnings: Vec::new(),
                source_vault_note: None,
            });
        }
        if fs_path.join("Cargo.toml").is_file() {
            let (wasm_bytes, path_leak_warnings) = compile_rust_project(&fs_path)?;
            return Ok(ResolvedPluginArtifact {
                id_hint,
                title_hint: dir_name,
                source_kind: "rust-project",
                wasm_bytes,
                effective_permissions: cli_permissions.to_vec(),
                static_blood_caps: Vec::new(),
                path_leak_warnings,
                source_vault_note: None,
            });
        }
        return Err(PipelineError::new(
            EXIT_USAGE,
            "unknown_project_type",
            format!(
                "Directory {} contains neither package.blood nor Cargo.toml",
                fs_path.display()
            ),
        ));
    }

    // 2. Existing file on host filesystem (`.wasm` or `.md` plugin note).
    if fs_path.is_file() {
        let is_md = fs_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if is_md {
            let content = std::fs::read_to_string(&fs_path).map_err(|e| {
                PipelineError::new(
                    EXIT_NOT_FOUND,
                    "read_failed",
                    format!("Cannot read {}: {e}", fs_path.display()),
                )
            })?;
            let virt_path = format!(
                "Plugins/{}",
                fs_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("plugin.md")
            );
            let note = parse_note(&virt_path, &content, &Default::default(), &TimeZone::UTC);
            let page = read_wasm_plugin_page(&virt_path, &note, &content);
            let wasm_bytes = match &page.payload {
                WasmPayloadSource::Embedded { bytes, .. } => bytes.clone(),
                WasmPayloadSource::CompanionFile(rel) => {
                    let comp_name = rel.rsplit_once('/').map(|(_, f)| f).unwrap_or(rel);
                    let comp_abs = fs_path
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(comp_name);
                    read_bounded_wasm_file(&comp_abs)?
                }
                WasmPayloadSource::Missing => {
                    let msg = page
                        .problems
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "no WASM payload in plugin note".to_owned());
                    return Err(PipelineError::new(EXIT_PARSE, "invalid_wasm_page", msg));
                }
            };
            let effective_permissions = if has_cli_permissions {
                cli_permissions.to_vec()
            } else {
                page.permissions.clone()
            };
            return Ok(ResolvedPluginArtifact {
                id_hint: page.id,
                title_hint: page.title,
                source_kind: "note-file",
                wasm_bytes,
                effective_permissions,
                static_blood_caps: Vec::new(),
                path_leak_warnings: Vec::new(),
                source_vault_note: None,
            });
        }

        let wasm_bytes = read_bounded_wasm_file(&fs_path)?;
        let stem = fs_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("plugin")
            .to_owned();
        return Ok(ResolvedPluginArtifact {
            id_hint: extension_id(&stem),
            title_hint: stem,
            source_kind: "wasm-file",
            wasm_bytes,
            effective_permissions: cli_permissions.to_vec(),
            static_blood_caps: Vec::new(),
            path_leak_warnings: Vec::new(),
            source_vault_note: None,
        });
    }

    // 3. Vault-relative special-folder plugin note (`Plugins/...`, `Wtyczki/...`, `Erweiterungen/...`).
    let norm = paths::normalize(trimmed_path);
    if is_wasm_plugin_folder(&norm) {
        let nb = call.nb().ok_or_else(|| {
            PipelineError::new(
                EXIT_NOT_FOUND,
                "vault_required",
                "Specify --vault to resolve a vault-relative plugin note path",
            )
        })?;
        let current = nb.read(&norm);
        if !current.exists {
            return Err(PipelineError::new(
                EXIT_NOT_FOUND,
                "note_not_found",
                format!("Plugin note not found in vault: {norm}"),
            ));
        }
        let note = parse_note(&norm, &current.text, &Default::default(), &TimeZone::UTC);
        if !is_wasm_plugin_page(&norm, &note, &current.text) {
            return Err(PipelineError::new(
                EXIT_PARSE,
                "not_a_wasm_plugin",
                format!("Note is not a WASM plugin note: {norm}"),
            ));
        }
        let page = read_wasm_plugin_page(&norm, &note, &current.text);
        let wasm_bytes = match &page.payload {
            WasmPayloadSource::Embedded { bytes, .. } => bytes.clone(),
            WasmPayloadSource::CompanionFile(rel) => {
                let (vault, _) = nb.vault_and_index();
                vault.read_binary(rel).ok_or_else(|| {
                    PipelineError::new(
                        EXIT_NOT_FOUND,
                        "missing_wasm",
                        format!("Companion WASM file not found: {rel}"),
                    )
                })?
            }
            WasmPayloadSource::Missing => {
                let msg = page
                    .problems
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "missing WASM payload".to_owned());
                return Err(PipelineError::new(EXIT_PARSE, "invalid_wasm_page", msg));
            }
        };
        let effective_permissions = if has_cli_permissions {
            cli_permissions.to_vec()
        } else {
            page.permissions.clone()
        };
        return Ok(ResolvedPluginArtifact {
            id_hint: page.id,
            title_hint: page.title,
            source_kind: "vault-note",
            wasm_bytes,
            effective_permissions,
            static_blood_caps: Vec::new(),
            path_leak_warnings: Vec::new(),
            source_vault_note: Some(norm),
        });
    }

    Err(PipelineError::new(
        EXIT_NOT_FOUND,
        "path_not_found",
        format!("No plugin file, project directory, or vault note found at: {trimmed_path}"),
    ))
}

struct AuditedArtifact {
    id: String,
    abi_version: i32,
    source_lang: String,
    sha256: String,
    imports: Vec<String>,
    manifest: PluginManifest,
    warnings: Vec<String>,
}

fn audit_wasm_artifact(
    id_hint: &str,
    wasm_bytes: &[u8],
    permissions: &[String],
    ui_lang: &str,
) -> Result<AuditedArtifact, PipelineError> {
    // 1. Fail-closed zero-WASI & binary structural validation.
    validate_zero_wasi(wasm_bytes).map_err(|e| {
        PipelineError::new(
            EXIT_PARSE,
            "disallowed_import",
            format!("Zero-WASI import validation failed: {e}"),
        )
    })?;
    let imports: Vec<String> = inspect_wasm_imports(wasm_bytes)
        .map_err(|e| PipelineError::new(EXIT_PARSE, "invalid_wasm", e.to_string()))?
        .into_iter()
        .map(|imp| format!("{}.{}", imp.module, imp.name))
        .collect();

    // 2. Compile & probe `brulion_manifest()` inside `wasmi` (enforces 64 KiB manifest cap).
    let probe_id = if is_valid_plugin_id(id_hint) {
        id_hint.to_owned()
    } else {
        "plugin".to_owned()
    };
    let wasmi_engine = new_wasmi_engine();
    let module = compile_module(&wasmi_engine, &probe_id, wasm_bytes).map_err(|e| {
        PipelineError::new(
            EXIT_PARSE,
            "invalid_wasm",
            format!("WASM compilation failed: {e}"),
        )
    })?;

    // Inspect with empty permissions first? No: `WasmEngine::load_compiled` runs
    // `validate_manifest_v2` against `plugin.permissions`, so passing `permissions` enforces
    // `declaredCaps` vs `permissions` strictly!
    let summary = inspect_wasm_compiled(
        &wasmi_engine,
        &probe_id,
        &probe_id,
        permissions,
        module.clone(),
        ui_lang,
    )
    .map_err(|e| PipelineError::new(EXIT_PARSE, "manifest_validation_failed", e))?;

    // Load a fresh probe to obtain the full typed `PluginManifest` for explicit `validate_manifest_v2`
    // and dependency cycle checks.
    let manifest = {
        struct NullProbeHost {
            lang: String,
        }
        impl Host for NullProbeHost {
            fn pages(&mut self, _tag: &str) -> Vec<String> {
                Vec::new()
            }
            fn read(&mut self, _page: &str) -> Option<String> {
                None
            }
            fn page(&mut self, _page: &str) -> VariantMap {
                VariantMap::new()
            }
            fn blocks(&mut self, _query: &brulion_extensions::host::BlockQuery) -> Vec<Variant> {
                Vec::new()
            }
            fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
                Vec::new()
            }
            fn query(
                &mut self,
                _source: &str,
                _limit: usize,
            ) -> Result<VariantMap, brulion_extensions::host::HostError> {
                Err("probe host".into())
            }
            fn write(
                &mut self,
                _extension: &str,
                _page: &str,
                _content: &str,
            ) -> Result<(), brulion_extensions::host::HostError> {
                Err("read-only probe".into())
            }
            fn append_to_journal(
                &mut self,
                _extension: &str,
                _date: &str,
                _markdown: &str,
            ) -> Result<(), brulion_extensions::host::HostError> {
                Err("read-only probe".into())
            }
            fn replace_block(
                &mut self,
                _extension: &str,
                _reference: &str,
                _text: &str,
                _task: Option<&str>,
            ) -> Result<String, brulion_extensions::host::HostError> {
                Err("read-only probe".into())
            }
            fn today(&mut self) -> String {
                "2027-01-01".into()
            }
            fn language(&mut self) -> String {
                self.lang.clone()
            }
            fn ui_language(&mut self) -> String {
                self.lang.clone()
            }
            fn timer(&mut self, _extension: &str, _seconds: i64, _label: &str) {}
            fn log(&mut self, _extension: &str, _message: &str) {}
        }

        let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(NullProbeHost {
            lang: ui_lang.to_owned(),
        }));
        let engine = WasmEngine::new();
        engine
            .start_with_engine(wasmi_engine, host, WasmLimits::default())
            .map_err(|e| PipelineError::new(EXIT_INTERNAL, "engine_unavailable", e))?;
        let plugin =
            WasmPlugin::new(&probe_id, Vec::new()).permissions(permissions.iter().cloned());
        let loaded = engine.load_compiled(&plugin, module);
        if !loaded.ok() {
            return Err(PipelineError::new(
                EXIT_PARSE,
                "manifest_validation_failed",
                loaded.error,
            ));
        }
        engine.manifest_of(&probe_id).unwrap_or_default()
    };

    let effective_id = if !manifest.id.trim().is_empty() {
        manifest.id.trim().to_owned()
    } else {
        probe_id
    };

    // 3. Explicit `validate_manifest_v2` + dependency cycle check.
    let warnings = validate_manifest_v2(&effective_id, &manifest, permissions)
        .map_err(|e| PipelineError::new(EXIT_PARSE, "manifest_validation_failed", e))?;

    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    graph.insert(effective_id.clone(), manifest.requires.clone());
    validate_dependency_graph(&graph)
        .map_err(|e| PipelineError::new(EXIT_PARSE, "dependency_cycle", e))?;

    let sha256 = wasm_plugin_hash(wasm_bytes, permissions);
    Ok(AuditedArtifact {
        id: effective_id,
        abi_version: summary.abi_version,
        source_lang: summary.source_lang,
        sha256,
        imports,
        manifest,
        warnings,
    })
}

fn str_array(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| Value::from(s.as_str())).collect())
}

fn audit_to_object(artifact: &ResolvedPluginArtifact, audit: &AuditedArtifact) -> Object {
    let mut out = Object::new();
    out.insert("ok", true);
    out.insert("id", audit.id.as_str());
    out.insert("sourceKind", artifact.source_kind);
    out.insert("abiVersion", i64::from(audit.abi_version));
    out.insert("sourceLang", audit.source_lang.as_str());
    out.insert("bytes", artifact.wasm_bytes.len() as i64);
    out.insert("sha256", audit.sha256.as_str());
    out.insert("permissions", str_array(&artifact.effective_permissions));
    out.insert("declaredCaps", str_array(&audit.manifest.declared_caps));
    out.insert("staticBloodCaps", str_array(&artifact.static_blood_caps));
    out.insert("imports", str_array(&audit.imports));
    out.insert(
        "commands",
        Value::Array(
            audit
                .manifest
                .commands
                .iter()
                .map(|c| Value::from(c.name.as_str()))
                .collect(),
        ),
    );
    out.insert(
        "views",
        Value::Array(
            audit
                .manifest
                .views
                .iter()
                .map(|v| Value::from(v.name.as_str()))
                .collect(),
        ),
    );
    out.insert(
        "toolsets",
        Value::Array(
            audit
                .manifest
                .toolsets
                .iter()
                .map(|t| Value::from(t.id.as_str()))
                .collect(),
        ),
    );
    out.insert(
        "seams",
        Value::Array(
            audit
                .manifest
                .seams
                .iter()
                .map(|s| Value::from(format!("{}:{}", s.seam, s.key)))
                .collect(),
        ),
    );
    out.insert("middleware", str_array(&audit.manifest.middleware));
    let mut all_warnings = audit.warnings.clone();
    all_warnings.extend(artifact.path_leak_warnings.clone());
    out.insert("warnings", str_array(&all_warnings));
    out
}

/// `brulion-cli plugin new <name> --lang <blood|rust> [--dir <path>] [--permissions <list>] [--force]`
pub(crate) fn plugin_new(call: &mut Call<'_>) -> CommandResult {
    if call.ctx.serving {
        return call.fail(
            EXIT_USAGE,
            "bad_arguments",
            &tr!(
                "brulion::cli",
                "Host filesystem scaffolding is not allowed when serving"
            ),
            Object::new(),
        );
    }
    let raw_name = trimmed(&call.str("name")).to_owned();
    if !is_valid_plugin_id(&raw_name) {
        return call.fail(
            EXIT_USAGE,
            "invalid_plugin_id",
            &format!(
                "Invalid plugin id `{raw_name}` (expected lowercase [a-z0-9][a-z0-9._-]{{0,63}})"
            ),
            Object::new(),
        );
    }
    let lang = trimmed(&call.str("lang")).to_ascii_lowercase();
    if lang != "blood" && lang != "rust" {
        return call.fail(
            EXIT_USAGE,
            "invalid_lang",
            "Specify --lang blood or --lang rust",
            Object::new(),
        );
    }
    let permissions = match parse_permissions_arg(&call.str("permissions")) {
        Ok(p) => p,
        Err(e) => return e.into_result(call),
    };

    let dir_arg = trimmed(&call.str("dir")).to_owned();
    let target_dir = if dir_arg.is_empty() {
        PathBuf::from(&raw_name)
    } else {
        PathBuf::from(call.ctx.expand_home(&dir_arg))
    };
    let force = call.flag("force");

    if target_dir.exists() {
        if !target_dir.is_dir() {
            return call.fail(
                EXIT_CONFLICT,
                "target_exists",
                &format!(
                    "Target path already exists and is not a directory: {}",
                    target_dir.display()
                ),
                Object::new(),
            );
        }
        let non_empty = std::fs::read_dir(&target_dir)
            .ok()
            .and_then(|mut it| it.next())
            .is_some();
        if non_empty && !force {
            return call.fail(
                EXIT_CONFLICT,
                "target_not_empty",
                &format!(
                    "Target directory is not empty: {} (pass --force to overwrite)",
                    target_dir.display()
                ),
                Object::new(),
            );
        }
    }

    let files = if lang == "blood" {
        blood_plugin_scaffold(&raw_name, &permissions)
    } else {
        rust_plugin_scaffold(&raw_name, &permissions)
    };

    let dry_run = call.dry_run();
    if !dry_run {
        if let Err(e) = std::fs::create_dir_all(&target_dir) {
            return call.fail(
                EXIT_INTERNAL,
                "write_failed",
                &format!("Cannot create directory {}: {e}", target_dir.display()),
                Object::new(),
            );
        }
        for file in &files {
            let full = target_dir.join(&file.rel_path);
            if let Some(parent) = full.parent()
                && let Err(e) = std::fs::create_dir_all(parent)
            {
                return call.fail(
                    EXIT_INTERNAL,
                    "write_failed",
                    &format!("Cannot create directory {}: {e}", parent.display()),
                    Object::new(),
                );
            }
            if let Err(e) = std::fs::write(&full, &file.content) {
                return call.fail(
                    EXIT_INTERNAL,
                    "write_failed",
                    &format!("Cannot write {}: {e}", full.display()),
                    Object::new(),
                );
            }
        }
    }

    let file_paths: Vec<String> = files.iter().map(|f| f.rel_path.clone()).collect();
    let mut out = Object::new();
    out.insert("id", raw_name.as_str());
    out.insert("lang", lang.as_str());
    out.insert("dir", target_dir.to_string_lossy().as_ref());
    out.insert("abiVersion", 2);
    out.insert("permissions", str_array(&permissions));
    out.insert("files", str_array(&file_paths));
    out.insert("dryRun", dry_run);
    let summary = format!(
        "Scaffolded ABI v2 {lang} plugin `{raw_name}` in {} ({} files)",
        target_dir.display(),
        files.len()
    );
    call.ok(out, &summary)
}

/// `brulion-cli plugin check <path> [--permissions <list>]`
pub(crate) fn plugin_check(call: &mut Call<'_>) -> CommandResult {
    let raw_path = call.str("path");
    let has_cli_permissions = call.has("permissions");
    let cli_permissions = match parse_permissions_arg(&call.str("permissions")) {
        Ok(p) => p,
        Err(e) => return e.into_result(call),
    };
    let artifact =
        match resolve_plugin_artifact(call, &raw_path, &cli_permissions, has_cli_permissions) {
            Ok(a) => a,
            Err(e) => return e.into_result(call),
        };
    let ui_lang = call.ctx.language();
    let audit = match audit_wasm_artifact(
        &artifact.id_hint,
        &artifact.wasm_bytes,
        &artifact.effective_permissions,
        &ui_lang,
    ) {
        Ok(a) => a,
        Err(e) => return e.into_result(call),
    };

    let out = audit_to_object(&artifact, &audit);
    let summary = format!(
        "OK: {} (ABI v{}, {} B, {} command(s), {} view(s), {} toolset(s))",
        audit.id,
        audit.abi_version,
        artifact.wasm_bytes.len(),
        audit.manifest.commands.len(),
        audit.manifest.views.len(),
        audit.manifest.toolsets.len()
    );
    call.ok(out, &summary)
}

/// `brulion-cli plugin test <path> [--permissions <list>]`
pub(crate) fn plugin_test(call: &mut Call<'_>) -> CommandResult {
    let raw_path = trimmed(&call.str("path")).to_owned();
    let has_cli_permissions = call.has("permissions");
    let cli_permissions = match parse_permissions_arg(&call.str("permissions")) {
        Ok(p) => p,
        Err(e) => return e.into_result(call),
    };
    let expanded = call.ctx.expand_home(&raw_path);
    let fs_path = PathBuf::from(&expanded);

    // 1. Run guest unit tests when given a Rust or Blood project directory.
    let mut unit_test_runner = "none";
    let mut unit_test_output = String::new();
    if fs_path.is_dir() {
        if fs_path.join("package.blood").is_file() {
            unit_test_runner = "blood test";
            let pkg_src = match std::fs::read_to_string(fs_path.join("package.blood")) {
                Ok(s) => s,
                Err(e) => {
                    return call.fail(
                        EXIT_NOT_FOUND,
                        "read_failed",
                        &format!("Cannot read package.blood: {e}"),
                        Object::new(),
                    );
                }
            };
            if let Err(e) = validate_blood_package_caps(&pkg_src, &cli_permissions) {
                return call.fail(EXIT_PARSE, "capability_violation", &e, Object::new());
            }
            let tc = match discover_blood_toolchain(None) {
                Ok(t) => t,
                Err(err) => {
                    return call.fail(
                        EXIT_NOT_FOUND,
                        BLOOD_TOOLCHAIN_UNAVAILABLE_CODE,
                        &err.message,
                        Object::new(),
                    );
                }
            };
            let output = match Command::new(&tc.blood_bin)
                .arg("test")
                .arg(&fs_path)
                .output()
            {
                Ok(o) => o,
                Err(e) => {
                    return call.fail(
                        EXIT_INTERNAL,
                        "blood_test_failed",
                        &format!("Failed to launch blood test: {e}"),
                        Object::new(),
                    );
                }
            };
            unit_test_output = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if !output.status.success() {
                let mut details = Object::new();
                details.insert("runner", unit_test_runner);
                details.insert("output", unit_test_output.as_str());
                return call.fail(
                    EXIT_PARSE,
                    "unit_tests_failed",
                    &format!("blood test failed with status {}", output.status),
                    details,
                );
            }
        } else if fs_path.join("Cargo.toml").is_file() {
            unit_test_runner = "cargo test";
            let output = match Command::new("cargo")
                .arg("test")
                .arg("--manifest-path")
                .arg(fs_path.join("Cargo.toml"))
                .output()
            {
                Ok(o) => o,
                Err(e) => {
                    return call.fail(
                        EXIT_INTERNAL,
                        "cargo_test_failed",
                        &format!("Failed to launch cargo test: {e}"),
                        Object::new(),
                    );
                }
            };
            unit_test_output = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if !output.status.success() {
                let mut details = Object::new();
                details.insert("runner", unit_test_runner);
                details.insert("output", unit_test_output.as_str());
                return call.fail(
                    EXIT_PARSE,
                    "unit_tests_failed",
                    &format!("cargo test failed with status {}", output.status),
                    details,
                );
            }
        }
    }

    // 2. Build / resolve & run full `plugin check` validation.
    let artifact =
        match resolve_plugin_artifact(call, &raw_path, &cli_permissions, has_cli_permissions) {
            Ok(a) => a,
            Err(e) => return e.into_result(call),
        };
    let ui_lang = call.ctx.language();
    let audit = match audit_wasm_artifact(
        &artifact.id_hint,
        &artifact.wasm_bytes,
        &artifact.effective_permissions,
        &ui_lang,
    ) {
        Ok(a) => a,
        Err(e) => return e.into_result(call),
    };

    // 3. Dry-run `wasmi` smoke checks for declared views and palette commands over a dry-run NotebookHost.
    let mut host_opts = extension_host_options(call);
    host_opts.dry_run = true;
    let temp_vault_dir = match TempBuildDir::create("smoke-vault") {
        Ok(d) => d,
        Err(e) => return call.fail(EXIT_INTERNAL, "temp_dir_failed", &e, Object::new()),
    };
    let mut smoke_nb = match Notebook::open(
        &temp_vault_dir.path.to_string_lossy(),
        brulion_notebook::NotebookOptions {
            watch: false,
            index_cache: false,
            ..brulion_notebook::NotebookOptions::default()
        },
        std::sync::Arc::new(brulion_vault::StdFs::new()),
        std::sync::Arc::new(brulion_vault::SystemClock),
    ) {
        Ok(nb) => nb,
        Err((_, msg)) => {
            return call.fail(EXIT_INTERNAL, "smoke_vault_failed", &msg, Object::new());
        }
    };
    let smoke_limits = WasmLimits {
        fuel: 50_000_000,
        ..WasmLimits::default()
    };

    let smoke_results: Result<Vec<Value>, String> = smoke_nb.with_shared_parts(|vault, index| {
        let host: Rc<RefCell<dyn Host>> =
            Rc::new(RefCell::new(NotebookHost::new(vault, index, host_opts)));
        let engine = WasmEngine::new();
        engine.start(host, smoke_limits)?;
        let plugin = WasmPlugin::new(&audit.id, artifact.wasm_bytes.clone())
            .permissions(artifact.effective_permissions.clone());
        let loaded = engine.load(&plugin);
        if !loaded.ok() {
            return Err(loaded.error);
        }
        let mut checks = Vec::new();
        for view in &audit.manifest.views {
            let res = engine.render(&audit.id, &view.name, &VariantMap::new());
            let mut item = Object::new();
            item.insert("kind", "view");
            item.insert("name", view.name.as_str());
            item.insert("ok", res.ok());
            item.insert("status", res.status.name());
            if !res.error.is_empty() {
                item.insert("error", res.error.as_str());
            }
            checks.push(Value::Object(item));
        }
        for cmd in &audit.manifest.commands {
            if !cmd.palette {
                continue;
            }
            let mut ctx = VariantMap::new();
            ctx.insert("page".into(), vtext(""));
            ctx.insert("selection".into(), vtext(""));
            ctx.insert("args".into(), Variant::Map(VariantMap::new()));
            let res = engine.run_command(&audit.id, &cmd.name, &ctx);
            let mut item = Object::new();
            item.insert("kind", "command");
            item.insert("name", cmd.name.as_str());
            item.insert("ok", res.ok());
            item.insert("status", res.status.name());
            if !res.error.is_empty() {
                item.insert("error", res.error.as_str());
            }
            checks.push(Value::Object(item));
        }
        Ok(checks)
    });

    let checks = match smoke_results {
        Ok(c) => c,
        Err(err) => return call.fail(EXIT_PARSE, "smoke_test_failed", &err, Object::new()),
    };
    let all_smoke_ok = checks.iter().all(|c| {
        let st = c.get("status").to_qstring();
        c.get("ok").to_bool() || st == "waiting" || st == "ask" || st == "choose" || st == "form"
    });

    let mut out = audit_to_object(&artifact, &audit);
    out.insert("unitTestRunner", unit_test_runner);
    if !unit_test_output.trim().is_empty() {
        out.insert("unitTestOutput", unit_test_output.trim());
    }
    out.insert("smokeChecks", Value::Array(checks.clone()));
    out.insert("ok", all_smoke_ok);

    if all_smoke_ok {
        call.ok(
            out,
            &format!(
                "PASS: {} ({} smoke check(s), unit runner: {unit_test_runner})",
                audit.id,
                checks.len()
            ),
        )
    } else {
        call.fail(
            EXIT_PARSE,
            "smoke_test_failed",
            "One or more plugin dry-run smoke checks failed",
            out,
        )
    }
}

/// `brulion-cli plugin apply <path> [--id <id>] [--title <title>] [--permissions <list>] [--vault-note] [--out <Plugins/...md>] [--raw|--link] [--app]`
pub(crate) fn plugin_apply(call: &mut Call<'_>) -> CommandResult {
    if call.ctx.serving {
        return call.fail(
            EXIT_USAGE,
            "bad_arguments",
            &tr!("brulion::cli", "File paths are not allowed when serving"),
            Object::new(),
        );
    }
    let raw_path = trimmed(&call.str("path")).to_owned();
    let raw_mode = call.flag("raw");
    let link_mode = call.flag("link");
    if raw_mode && link_mode {
        return call.fail(
            EXIT_USAGE,
            "bad_arguments",
            "Specify at most one of --raw or --link",
            Object::new(),
        );
    }

    let has_cli_permissions = call.has("permissions");
    let cli_permissions = match parse_permissions_arg(&call.str("permissions")) {
        Ok(p) => p,
        Err(e) => return e.into_result(call),
    };

    let to_app = call.flag("app");
    let out_arg = trimmed(&call.str("out")).to_owned();
    let path_is_plugin_folder = is_wasm_plugin_folder(&paths::normalize(&raw_path));
    let to_vault_note = call.flag("vaultNote") || !out_arg.is_empty() || path_is_plugin_folder;

    if !to_vault_note && !to_app {
        return call.fail(
            EXIT_USAGE,
            "missing_target",
            "Specify --vault-note (write/update note in Plugins/) or --app (hot-swap into running app)",
            Object::new(),
        );
    }

    let artifact =
        match resolve_plugin_artifact(call, &raw_path, &cli_permissions, has_cli_permissions) {
            Ok(a) => a,
            Err(e) => return e.into_result(call),
        };
    let ui_lang = call.ctx.language();
    let audit = match audit_wasm_artifact(
        &artifact.id_hint,
        &artifact.wasm_bytes,
        &artifact.effective_permissions,
        &ui_lang,
    ) {
        Ok(a) => a,
        Err(e) => return e.into_result(call),
    };

    let id_override = trimmed(&call.str("id")).to_owned();
    let plugin_id = if !id_override.is_empty() {
        if !is_valid_plugin_id(&id_override) {
            return call.fail(
                EXIT_USAGE,
                "invalid_plugin_id",
                &format!("Invalid plugin id `{id_override}`"),
                Object::new(),
            );
        }
        id_override
    } else {
        audit.id.clone()
    };

    let title_override = trimmed(&call.str("title")).to_owned();
    let title = if !title_override.is_empty() {
        title_override
    } else if !artifact.title_hint.is_empty() {
        artifact.title_hint.clone()
    } else {
        plugin_id.clone()
    };

    // Mode A: `--vault-note` (pack or prose-preserving repack; NEVER writes `ext-approvals.json`).
    if to_vault_note {
        let folder = default_plugin_folder(&ui_lang);
        let note_path = if !out_arg.is_empty() {
            let norm = paths::normalize(&out_arg);
            if norm.ends_with(".md") {
                norm
            } else {
                format!("{norm}.md")
            }
        } else if let Some(existing_rel) = &artifact.source_vault_note {
            existing_rel.clone()
        } else {
            format!("{folder}/{title}.md")
        };

        if !is_wasm_plugin_folder(&note_path) {
            return call.fail(
                EXIT_USAGE,
                "invalid_folder",
                &format!(
                    "WASM plugin notes must be written inside {folder}/ (or Plugins/ / Wtyczki/ / Erweiterungen/): {note_path}"
                ),
                Object::new(),
            );
        }

        let companion_name = if link_mode {
            Some(format!("{}.wasm", extension_id(&title)))
        } else {
            None
        };

        let dry_run = call.dry_run();
        let nb = match call.nb() {
            Some(nb) => nb,
            None => return call.failed(),
        };
        let current = nb.read(&note_path);
        let existed = current.exists && !current.text.trim().is_empty();
        let pack_opts = PackPluginOptions {
            title: title.clone(),
            description: audit.manifest.description.clone(),
            permissions: artifact.effective_permissions.clone(),
            overrides: String::new(),
            gzip: !raw_mode,
            companion_file: companion_name.clone(),
            ui_lang: ui_lang.clone(),
        };

        let note_text = if existed {
            update_wasm_plugin_note_preserving_prose(
                &current.text,
                &artifact.wasm_bytes,
                &pack_opts,
            )
        } else {
            pack_wasm_plugin_note(&artifact.wasm_bytes, &pack_opts)
        };
        let note_text = match note_text {
            Ok(md) => md,
            Err(err) => return call.fail(EXIT_PARSE, "invalid_wasm", &err, Object::new()),
        };

        if !dry_run {
            if let Some(comp) = &companion_name {
                let dir = note_path.rsplit_once('/').map(|(d, _)| d).unwrap_or(folder);
                let bin_rel = format!("{dir}/{comp}");
                let abs = format!(
                    "{}/{}",
                    nb.vault().root_path().trim_end_matches('/'),
                    bin_rel
                );
                if let Some(parent) = Path::new(&abs).parent()
                    && let Err(e) = std::fs::create_dir_all(parent)
                {
                    return call.fail(EXIT_INTERNAL, "write_failed", &e.to_string(), Object::new());
                }
                if let Err(e) = std::fs::write(&abs, &artifact.wasm_bytes) {
                    return call.fail(EXIT_INTERNAL, "write_failed", &e.to_string(), Object::new());
                }
            }
            // Security invariant: NEVER write `.brulion/ext-approvals.json` here; device-local
            // SHA-256 approval in the UI stays mandatory.
            let (vault, _) = nb.vault_and_index();
            if !vault.write_text(&note_path, &note_text, ChangeSource::External) {
                return call.fail(
                    EXIT_INTERNAL,
                    "write_failed",
                    &tr!("brulion::cli", "Could not write %1", note_path),
                    Object::new(),
                );
            }
        }

        let mut app_reloaded = false;
        if to_app && !dry_run {
            let reload = crate::commands::app::app_result(call, "reload", &Object::new(), 20_000);
            if reload.error.is_none() {
                app_reloaded = true;
            }
        }

        let mut out = audit_to_object(&artifact, &audit);
        out.insert("id", plugin_id.as_str());
        out.insert("path", note_path.as_str());
        out.insert("updated", existed);
        out.insert("preservedProse", existed);
        out.insert("requiresApproval", true);
        out.insert("dryRun", dry_run);
        if let Some(comp) = &companion_name {
            out.insert("companion", comp.as_str());
        }
        if to_app {
            out.insert("appReloaded", app_reloaded);
        }
        let summary = format!(
            "{} {} ({} B, sha256:{}) — requires device approval in Brulion",
            if existed { "Updated" } else { "Packed" },
            note_path,
            artifact.wasm_bytes.len(),
            &audit.sha256[..12.min(audit.sha256.len())]
        );
        return call.ok(out, &summary);
    }

    // Mode B: `--app` (hot-swap via IPC `pluginApply` with atomic generation rollback).
    let b64 = brulion_crypto::encode_base64(&artifact.wasm_bytes);
    let mut params = Object::new();
    params.insert("id", plugin_id.as_str());
    params.insert("wasmBase64", b64.as_str());
    if !title.is_empty() {
        params.insert("title", title.as_str());
    }
    if !artifact.effective_permissions.is_empty() {
        params.insert(
            "permissions",
            Value::Array(
                artifact
                    .effective_permissions
                    .iter()
                    .map(|p| Value::from(p.as_str()))
                    .collect(),
            ),
        );
    }
    crate::commands::app::app_plugin_apply(call, &params)
}

/// `brulion-cli plugin export <id> [--title <title>] [--out <Plugins/...md>] [--raw|--link]`
pub(crate) fn plugin_export(call: &mut Call<'_>) -> CommandResult {
    let id = trimmed(&call.str("id")).to_owned();
    if id.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_id",
            "Specify the active ephemeral plugin id to export",
            Object::new(),
        );
    }
    let raw_mode = call.flag("raw");
    let link_mode = call.flag("link");
    if raw_mode && link_mode {
        return call.fail(
            EXIT_USAGE,
            "bad_arguments",
            "Specify at most one of --raw or --link",
            Object::new(),
        );
    }

    let mut params = Object::new();
    params.insert("id", id.as_str());
    let title = trimmed(&call.str("title")).to_owned();
    if !title.is_empty() {
        params.insert("title", title.as_str());
    }
    let out_path = trimmed(&call.str("out")).to_owned();
    if !out_path.is_empty() {
        params.insert("out", out_path.as_str());
    }
    if raw_mode {
        params.insert("raw", true);
    }
    if link_mode {
        params.insert("link", true);
    }
    crate::commands::app::app_result(call, "pluginExport", &params, 30_000)
}

/// `brulion-cli plugin inspect [--app]` (alias of `wasm inspect`).
pub(crate) fn plugin_inspect(call: &mut Call<'_>) -> CommandResult {
    crate::commands::wasm::wasm_inspect(call)
}

/// `brulion-cli plugin docs [plugin] [--topic T] [--outline] [--section H] [--app]` (alias of `wasm docs`).
pub(crate) fn plugin_docs(call: &mut Call<'_>) -> CommandResult {
    crate::commands::wasm::wasm_docs(call)
}
